import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ConnectionStatus, Server } from "@/types";
import { getServerKey, isSameServer, listServerDisplayNames } from "@/utils/server";
import { hasSystemTray } from "@/utils/platform";

interface UseConnectionArgs {
  // все узлы: серверы подписок + WireGuard-конфиги
  servers: Server[];
  killSwitch: boolean;
  pushToast: (text: string, kind?: "error" | "info") => void;
}

export function useConnection({ servers, killSwitch, pushToast }: UseConnectionArgs) {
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
      if (status.connected || status.kill_switch_active) {
        await invoke("disconnect");
      } else {
        if (!selectedServer) {
          setBusy(false);
          return;
        }
        // выбранный узел мог прийти из кеша подписок, а фоновое
        // обновление — сменить его пароль/хост: берём свежую версию с проверкой протокола
        const server = serversRef.current.find((item) => isSameServer(item, selectedServer)) ?? selectedServer;
        await invoke("connect", { server, killSwitch });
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
    const unlisten = listen("vpn-disconnected-unexpectedly", () => {
      pushToast("Connection lost", "error");
      void refreshStatus().catch(() => {});
    });
    return () => { void unlisten.then((dispose) => dispose()).catch(() => {}); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // подписку на "выбрать сервер"/"переключить подключение" из трея
  // держим через serversRef (список меняется часто — на каждый
  // пинг/обновление), а при смене подключения переподписываемся, это
  // происходит редко
  useEffect(() => {
    if (!hasSystemTray) return;
    const unlistenToggle = listen("tray-toggle-connection", () => {
      void toggleConnection();
    });
    const unlistenSelect = listen<string>("tray-select-server", ({ payload }) => {
      const list = serversRef.current;
      const { nameOf } = listServerDisplayNames(list);
      const found = list.find((server) => nameOf(server) === payload || getServerKey(server) === payload || server.name === payload);
      if (found) setSelectedServer(found);
    });
    return () => {
      void unlistenToggle.then((dispose) => dispose()).catch(() => {});
      void unlistenSelect.then((dispose) => dispose()).catch(() => {});
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [status.connected, status.kill_switch_active, selectedServer]);

  // зеркалим текущее состояние в меню трея
  useEffect(() => {
    if (!hasSystemTray) return;
    const { names, nameOf } = listServerDisplayNames(servers);
    void invoke("sync_tray", {
      connected: status.connected || Boolean(status.kill_switch_active),
      currentServer: status.connected || status.kill_switch_active
        ? status.server_name
        : selectedServer
          ? nameOf(selectedServer)
          : null,
      servers: names,
    }).catch(() => {});
  }, [status, selectedServer, servers]);

  return { status, selectedServer, setSelectedServer, busy, toggleConnection };
}
