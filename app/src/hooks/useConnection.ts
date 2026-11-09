import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ConnectionStatus, Server } from "@/types";
import { getServerDisplayName, getServerKey, isSameServer } from "@/utils/server";

interface UseConnectionArgs {
  // все узлы: серверы подписок + WireGuard-конфиги
  servers: Server[];
  ruBypass: boolean;
  killSwitch: boolean;
  pushToast: (text: string, kind?: "error" | "info") => void;
}

export function useConnection({ servers, ruBypass, killSwitch, pushToast }: UseConnectionArgs) {
  // актуальный список для слушателя трея — переподписываться на каждое
  // изменение списка (пинги, обновления) не нужно
  const serversRef = useRef<Server[]>(servers);
  useEffect(() => {
    serversRef.current = servers;
  }, [servers]);
  const [status, setStatus] = useState<ConnectionStatus>({ connected: false, server_name: null });
  const [selectedServer, setSelectedServer] = useState<Server | null>(null);
  const [busy, setBusy] = useState(false);

  async function refreshStatus() {
    setStatus(await invoke<ConnectionStatus>("get_status"));
  }

  async function toggleConnection() {
    if (busy) return;
    setBusy(true);
    try {
      if (status.connected) {
        await invoke("disconnect");
      } else {
        if (!selectedServer) {
          setBusy(false);
          return;
        }
        // выбранный узел мог прийти из кеша подписок, а фоновое
        // обновление — сменить его пароль/хост: берём свежую версию с проверкой протокола
        const server = serversRef.current.find((item) => isSameServer(item, selectedServer)) ?? selectedServer;
        await invoke("connect", { server, ruBypass, killSwitch });
        await invoke("set_setting", { key: "last_selected_server", value: getServerKey(selectedServer) });
      }
    } catch (err) {
      pushToast(String(err), "error");
    }
    setBusy(false);
    await refreshStatus();
  }

  // движок может разорвать соединение сам, не по нашей команде disconnect
  // (например, сервер уронил QUIC-сессию) — без этого слушателя UI
  // продолжал бы показывать "подключено" при мёртвом тоннеле, пока
  // пользователь не откроет приложение заново
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    (async () => {
      unlisten = await listen("vpn-disconnected-unexpectedly", () => {
        pushToast("Connection lost", "error");
        refreshStatus();
      });
    })();
    return () => unlisten?.();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // подписку на "выбрать сервер"/"переключить подключение" из трея
  // держим через serversRef (список меняется часто — на каждый
  // пинг/обновление), а на toggle и ruBypass переподписываемся, это
  // происходит редко
  useEffect(() => {
    let unlistenToggle: (() => void) | undefined;
    let unlistenSelect: (() => void) | undefined;
    (async () => {
      unlistenToggle = await listen("tray-toggle-connection", () => {
        toggleConnection();
      });
      unlistenSelect = await listen<string>("tray-select-server", (event) => {
        const payload = event.payload;
        const found = serversRef.current.find(
          (server) =>
            getServerDisplayName(server, serversRef.current) === payload ||
            getServerKey(server) === payload ||
            server.name === payload,
        );
        if (found) setSelectedServer(found);
      });
    })();
    return () => {
      unlistenToggle?.();
      unlistenSelect?.();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [status.connected, selectedServer, ruBypass]);

  // зеркалим текущее состояние в меню трея
  useEffect(() => {
    invoke("sync_tray", {
      connected: status.connected,
      currentServer: status.connected
        ? status.server_name
        : selectedServer
          ? getServerDisplayName(selectedServer, servers)
          : null,
      servers: servers.map((server) => getServerDisplayName(server, servers)),
    });
  }, [status, selectedServer, servers]);

  return { status, selectedServer, setSelectedServer, busy, toggleConnection };
}
