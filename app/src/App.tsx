import { lazy, Suspense, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ShieldScreen } from "@/components/screens/ShieldScreen";
import type { Theme } from "@/components/screens/SettingsScreen";
import { countryCodeFromName } from "@/design/country";
import { ToastStack } from "@/components/toast";
import { ViewSwitcher } from "@/components/ViewSwitcher";
import { isDesktop, supportsSecurityAudit } from "@/utils/platform";
import { usePageNavigation } from "@/hooks/usePageNavigation";
import {
  useAppUpdate,
  useConnection,
  useSettings,
  useSubscriptions,
  useToast,
  useTrafficStats,
  useAppBootstrap,
  useManualServers,
  useSecurityAudit,
} from "@/hooks";
import "./App.css";

const NodesScreen = lazy(() => import("@/components/screens/NodesScreen").then(({ NodesScreen }) => ({ default: NodesScreen })));
const StatsScreen = lazy(() => import("@/components/screens/StatsScreen").then(({ StatsScreen }) => ({ default: StatsScreen })));
const SettingsScreen = lazy(() => import("@/components/screens/SettingsScreen").then(({ SettingsScreen }) => ({ default: SettingsScreen })));
const LogsScreen = lazy(() => import("@/components/screens/LogsScreen").then(({ LogsScreen }) => ({ default: LogsScreen })));
const SecurityScreen = lazy(() => import("@/components/screens/SecurityScreen").then(({ SecurityScreen }) => ({ default: SecurityScreen })));

function App() {
  const { page, openPage, goBack, swipeBack } = usePageNavigation();
  const [theme, setTheme] = useState<Theme>("dark");

  const { toasts, pushToast, dismissToast } = useToast();
  const subs = useSubscriptions(pushToast);
  const manual = useManualServers(pushToast);
  const settings = useSettings();
  const allServers = useMemo(
    () => [...subs.subscriptions.flatMap((subscription) => subscription.servers), ...manual.servers],
    [subs.subscriptions, manual.servers],
  );
  const connection = useConnection({
    servers: allServers,
    killSwitch: settings.killSwitch,
    pushToast,
  });
  const { traffic, memoryBytes, memoryDebug } = useTrafficStats(connection.status.connected, pushToast);
  const update = useAppUpdate(pushToast);
  useAppBootstrap({ settings, subs, manual, setSelectedServer: connection.setSelectedServer });

  const expectedCountry = connection.selectedServer
    ? countryCodeFromName(connection.selectedServer.name)
    : undefined;
  const audit = useSecurityAudit(page === "security", connection.status.connected, expectedCountry);

  const showTabs = page !== "nodes" && page !== "logs";
  const handleOpenLogs = () => openPage("logs");
  return (
    <div className={`window vrox-${theme} ${isDesktop ? "is-desktop" : ""}`} {...swipeBack}>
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
          killSwitchActive={connection.status.kill_switch_active ?? false}
          busy={connection.busy}
          server={connection.selectedServer}
          onToggle={connection.toggleConnection}
          onOpenLocations={() => openPage("nodes")}
        />
      )}

      <Suspense fallback={<div className="vrox-screen" role="status" aria-label="Loading screen" />}>
        {supportsSecurityAudit && page === "security" && (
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
              openPage("shield");
            }}
            onBack={goBack}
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
            killSwitch={settings.killSwitch}
            onKillSwitchChange={settings.onKillSwitchChange}
            connected={connection.status.connected || Boolean(connection.status.kill_switch_active)}
            updateChecking={update.checking}
            onCheckUpdate={update.check}
            updateInfo={update.info}
            updateInstalling={update.installing}
            onInstallUpdate={update.install}
            onOpenLogs={handleOpenLogs}
            onQuit={() => invoke("quit_app")}
          />
        )}

        {page === "logs" && <LogsScreen pushToast={pushToast} onBack={goBack} />}
      </Suspense>

      {showTabs && <ViewSwitcher page={page} onChange={openPage} />}
    </div>
  );
}

export default App;
