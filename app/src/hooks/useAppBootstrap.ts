import { useEffect, type Dispatch, type SetStateAction } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Server, Settings } from "@/types";
import { getServerKey } from "@/utils/server";
import type { useSettings } from "./useSettings";
import type { useSubscriptions } from "./subscriptions";
import type { useManualServers } from "./manual";

interface UseAppBootstrapArgs {
  settings: ReturnType<typeof useSettings>;
  subs: ReturnType<typeof useSubscriptions>;
  manual: ReturnType<typeof useManualServers>;
  setSelectedServer: Dispatch<SetStateAction<Server | null>>;
}

// Подгрузка сохранённых настроек/подписок при старте — тот же
// settings.json, что у старого Python-приложения (core/settings.py в
// ветке main).
export function useAppBootstrap({ settings, subs, manual, setSelectedServer }: UseAppBootstrapArgs) {
  useEffect(() => {
    let active = true;
    const manualServers = manual.load();
    (async () => {
      const saved = await invoke<Settings>("get_settings").catch(() => null);
      if (!active || !saved) return;
      settings.setKillSwitch(saved.kill_switch_enabled);
      function restoreSelection(servers: Server[]) {
        if (!active || !saved?.last_selected_server) return;
        const key = saved.last_selected_server;
        const lastSelected = servers.find((server) => getServerKey(server) === key) ??
          servers.find((server) => server.raw_uri === key || server.name === key);
        if (lastSelected) setSelectedServer((current) => current ?? lastSelected);
      }
      void manualServers.then(restoreSelection);
      void subs.loadFromMetas(saved.subscriptions ?? [], restoreSelection);
    })();
    return () => { active = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
}
