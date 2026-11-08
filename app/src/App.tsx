import { useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ShieldScreen } from "@/components/screens/ShieldScreen";
import { NodesScreen } from "@/components/screens/NodesScreen";
import { StatsScreen } from "@/components/screens/StatsScreen";
import { SettingsScreen, type Theme } from "@/components/screens/SettingsScreen";
import { LogsScreen } from "@/components/screens/LogsScreen";
import { SecurityScreen } from "@/components/screens/SecurityScreen";
import { countryCodeFromName } from "@/design/country";
import { ToastStack } from "@/components/toast";
import { ViewSwitcher, type Page } from "@/components/ViewSwitcher";
import {
  useAppUpdate,
  useConnection,
  useGeoUpdates,
  useSettings,
  useSubscriptions,
  useToast,
  useTrafficStats,
  useAppBootstrap,
  useManualServers,
  useSecurityAudit,
} from "@/hooks";
import "./App.css";

const isDesktop = typeof window !== "undefined" && !/iPhone|iPad|iPod|Android/i.test(navigator.userAgent);

function App() {
  const [page, setPage] = useState<Page>("shield");
  const [logsPrevPage, setLogsPrevPage] = useState<Page>("settings");
  const [theme, setTheme] = useState<Theme>("dark");

  const { toasts, pushToast, dismissToast } = useToast();
  const subs = useSubscriptions(pushToast);
  const manual = useManualServers(pushToast);
  const settings = useSettings();
  // все узлы (подписки + добавленные вручную) — для трея и выбора из него; useMemo,
  // чтобы sync_tray (эффект в useConnection) не дёргался на каждый рендер
  const allServers = useMemo(
    () => [...subs.subscriptions.flatMap((subscription) => subscription.servers), ...manual.servers],
    [subs.subscriptions, manual.servers],
  );
  const connection = useConnection({
    servers: allServers,
    ruBypass: settings.ruBypass,
    killSwitch: settings.killSwitch,
    pushToast,
  });
  const { traffic, memoryBytes, memoryDebug } = useTrafficStats(connection.status.connected, pushToast);
  const update = useAppUpdate(pushToast);
  const geo = useGeoUpdates(pushToast);
  useAppBootstrap({ settings, subs, manual, setSelectedServer: connection.setSelectedServer });

  const expectedCountry = connection.selectedServer
    ? countryCodeFromName(connection.selectedServer.name)
    : undefined;
  const audit = useSecurityAudit(connection.status.connected, expectedCountry);

  const showTabs = page !== "nodes" && page !== "logs";

  const handleOpenLogs = () => {
    setLogsPrevPage(page);
    setPage("logs");
  };

  return (
    <div className={`window vrox-${theme} ${isDesktop ? "is-desktop" : ""}`}>
      <ToastStack toasts={toasts} onDismiss={dismissToast} />

      {isDesktop && (
        <div
          data-tauri-drag-region
          className="macos-drag-header"
          onMouseDown={(e) => {
            if (e.buttons === 1) {
              import("@tauri-apps/api/webviewWindow")
                .then(({ getCurrentWebviewWindow }) => {
                  getCurrentWebviewWindow().startDragging();
                })
                .catch(() => {});
            }
          }}
        >
          <span className="macos-drag-title">vrox.vpn</span>
        </div>
      )}

      {page === "shield" && (
        <ShieldScreen
          connected={connection.status.connected}
          busy={connection.busy}
          server={connection.selectedServer}
          onToggle={connection.toggleConnection}
          onOpenLocations={() => setPage("nodes")}
        />
      )}

      {page === "security" && (
        <SecurityScreen
          report={audit.report}
          loading={audit.loading}
          onRefresh={() => audit.runAudit(expectedCountry)}
        />
      )}

      {page === "nodes" && (
        <NodesScreen
          subs={subs}
          manual={manual}
          connection={connection}
          pushToast={pushToast}
          onPick={(server) => {
            connection.setSelectedServer(server);
            setPage("shield");
          }}
          onBack={() => setPage("shield")}
        />
      )}

      {page === "stats" && (
        <StatsScreen
          connected={connection.status.connected}
          traffic={traffic}
          memoryBytes={connection.status.connected ? memoryBytes : 0}
          memoryDebug={connection.status.connected ? memoryDebug : null}
          onOpenLogs={handleOpenLogs}
        />
      )}

      {page === "settings" && (
        <SettingsScreen
          theme={theme}
          setTheme={setTheme}
          ruBypass={settings.ruBypass}
          onRuBypassChange={settings.onRuBypassChange}
          killSwitch={settings.killSwitch}
          onKillSwitchChange={settings.onKillSwitchChange}
          dpiDesync={settings.dpiDesync}
          onDpiDesyncChange={settings.onDpiDesyncChange}
          connected={connection.status.connected}
          geoipLoading={geo.geoipLoading}
          onUpdateGeoip={geo.updateGeoip}
          geositeLoading={geo.geositeLoading}
          onUpdateGeosite={geo.updateGeosite}
          bypassStatus={geo.bypassStatus}
          updateChecking={update.checking}
          onCheckUpdate={update.check}
          updateInfo={update.info}
          updateInstalling={update.installing}
          onInstallUpdate={update.install}
          onOpenLogs={handleOpenLogs}
          onQuit={() => invoke("quit_app")}
        />
      )}

      {page === "logs" && (
        <LogsScreen
          pushToast={pushToast}
          onBack={() => setPage(logsPrevPage)}
        />
      )}

      {showTabs && <ViewSwitcher page={page} onChange={setPage} />}
    </div>
  );
}

export default App;
