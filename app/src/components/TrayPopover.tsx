import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, emit } from "@tauri-apps/api/event";
import type {
  SecurityAuditReport,
  IpConsensusResult,
  ConnectionStatus,
  ProtectedAppItem,
  CurrentNetworkInfo,
  AllowedRulesState,
} from "@/types";

export function TrayPopover() {
  const [status, setStatus] = useState<ConnectionStatus>({ connected: false, server_name: null });
  const [report, setReport] = useState<SecurityAuditReport | null>(null);
  const [loading, setLoading] = useState(false);
  const [protectedApps, setProtectedApps] = useState<ProtectedAppItem[]>([]);
  const [networkInfo, setNetworkInfo] = useState<CurrentNetworkInfo | null>(null);
  const [rules, setRules] = useState<AllowedRulesState | null>(null);

  const fetchStatus = async () => {
    try {
      const s = await invoke<ConnectionStatus>("get_status");
      setStatus(s);
    } catch {
      /* ignore */
    }
  };

  const fetchAudit = async () => {
    setLoading(true);
    try {
      const res = await invoke<SecurityAuditReport>("get_security_audit_report", { expectedCountry: null });
      setReport(res);
    } catch {
      /* ignore */
    } finally {
      setLoading(false);
    }
  };

  const fetchExtraInfo = async () => {
    try {
      const apps = await invoke<ProtectedAppItem[]>("list_protected_apps");
      setProtectedApps(apps);
    } catch {
      /* ignore */
    }
    try {
      const net = await invoke<CurrentNetworkInfo>("get_current_network");
      setNetworkInfo(net);
    } catch {
      /* ignore */
    }
    try {
      const r = await invoke<AllowedRulesState>("get_allowed_rules");
      setRules(r);
    } catch {
      /* ignore */
    }
  };

  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect
    fetchStatus();
    fetchAudit();
    fetchExtraInfo();

    const handleBlur = () => {
      invoke("hide_popover");
    };
    window.addEventListener("blur", handleBlur);

    const unlistenStatus = listen("vpn-disconnected-unexpectedly", () => {
      fetchStatus();
      fetchAudit();
      fetchExtraInfo();
    });

    const unlistenIp = listen<IpConsensusResult>("security-ip-updated", (event) => {
      setReport((prev) =>
        prev
          ? { ...prev, ipv4: event.payload }
          : ({
              ipv4: event.payload,
              ipv6: { ip: null, country_code: null, flag: null, status: "disabled" },
              dns: { dns_ip: null, geo: null, country_code: null, matches_exit: true },
              timezone: { client_timezone: "", ip_timezone: null, matches: true, warning: null },
              ai_routes: [],
              direct_apps: { system_proxy_set: false, details: "" },
              overall_status: "secure",
              checked_at: Math.floor(Date.now() / 1000),
            } as SecurityAuditReport),
      );
      fetchExtraInfo();
    });

    const unlistenFrozen = listen("apps-protection-frozen", () => {
      fetchExtraInfo();
    });

    const interval = setInterval(() => {
      fetchStatus();
      fetchExtraInfo();
    }, 3000);

    return () => {
      window.removeEventListener("blur", handleBlur);
      clearInterval(interval);
      unlistenStatus.then((fn) => fn());
      unlistenIp.then((fn) => fn());
      unlistenFrozen.then((fn) => fn());
    };
  }, []);

  const handleOpenMain = () => {
    invoke("show_main_window");
  };

  const handleToggle = async () => {
    await emit("tray-toggle-connection");
    setTimeout(() => {
      fetchStatus();
      fetchAudit();
    }, 600);
  };

  const handleTrustNetwork = async () => {
    if (networkInfo?.router_mac) {
      try {
        const updated = await invoke<CurrentNetworkInfo>("add_trusted_network", {
          mac: networkInfo.router_mac,
          name: networkInfo.trusted_name ?? "Домашняя сеть",
        });
        setNetworkInfo(updated);
      } catch {
        /* ignore */
      }
    }
  };

  const ipv4 = report?.ipv4;
  const ipv6 = report?.ipv6;
  const dns = report?.dns;
  const timezone = report?.timezone;

  const activeProfile = rules?.profiles.find((p) => p.name === rules.active_profile) ?? rules?.profiles[0];
  const isIpAllowed = Boolean(
    ipv4?.consensus_ip &&
      activeProfile &&
      (activeProfile.allowed_ips.includes(ipv4.consensus_ip) ||
        (ipv4.country_code &&
          activeProfile.allowed_countries.some(
            (c) => c.toUpperCase() === ipv4.country_code?.toUpperCase(),
          ))),
  );

  const isConnected = status.connected;
  const runningProtected = protectedApps.filter((a) => a.enabled && a.is_running);

  return (
    <div
      style={{
        width: "100%",
        height: "100%",
        background: "rgba(18, 18, 18, 0.96)",
        backdropFilter: "blur(28px)",
        WebkitBackdropFilter: "blur(28px)",
        border: "1px solid rgba(255, 255, 255, 0.12)",
        borderRadius: 20,
        display: "flex",
        flexDirection: "column",
        padding: 16,
        color: "var(--fg, #ffffff)",
        fontFamily: "var(--font-ui, system-ui, sans-serif)",
        userSelect: "none",
        boxSizing: "border-box",
        overflow: "hidden",
      }}
    >
      {/* Шапка */}
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", marginBottom: 12 }}>
        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
          <div
            style={{
              width: 9,
              height: 9,
              borderRadius: "50%",
              background: isConnected ? "#2ea043" : "#737371",
              boxShadow: isConnected ? "0 0 8px rgba(46,160,67,0.6)" : "none",
            }}
          />
          <span style={{ fontSize: 13, fontWeight: 700, letterSpacing: "0.02em" }}>vrox.vpn</span>
        </div>
        <button
          onClick={handleOpenMain}
          title="Открыть главное окно"
          style={{
            background: "transparent",
            border: "1px solid rgba(255, 255, 255, 0.12)",
            borderRadius: 6,
            color: "var(--fg-dim, #a0a0a0)",
            cursor: "pointer",
            fontSize: 11,
            padding: "3px 7px",
            display: "flex",
            alignItems: "center",
            gap: 4,
          }}
        >
          <span>⤢</span>
        </button>
      </div>

      {/* Главная карточка статуса (Hero Card) */}
      <div
        style={{
          background: isConnected
            ? isIpAllowed
              ? "rgba(46, 160, 67, 0.12)"
              : "rgba(227, 169, 50, 0.12)"
            : "rgba(255, 255, 255, 0.04)",
          border: isConnected
            ? isIpAllowed
              ? "1px solid rgba(46, 160, 67, 0.35)"
              : "1px solid rgba(227, 169, 50, 0.35)"
            : "1px solid rgba(255, 255, 255, 0.08)",
          borderRadius: 14,
          padding: 14,
          display: "flex",
          flexDirection: "column",
          gap: 6,
        }}
      >
        <div style={{ display: "flex", alignItems: "center", gap: 6, fontSize: 12, fontWeight: 600 }}>
          <span style={{ color: isConnected ? (isIpAllowed ? "#2ea043" : "#e3a932") : "#a0a0a0" }}>●</span>
          <span>
            {isConnected
              ? isIpAllowed
                ? "Защита включена (IP разрешён)"
                : "Внимание: IP не входит в разрешённые"
              : "Прямое подключение"}
          </span>
        </div>

        <div style={{ fontSize: 12, color: "var(--fg-muted, #a0a0a0)", display: "flex", alignItems: "center", gap: 6 }}>
          <span>{ipv4?.flag ?? "🌐"}</span>
          <span style={{ color: isIpAllowed ? "inherit" : "#e3a932" }}>
            {ipv4?.country_name ?? ipv4?.country_code ?? "Локация"} · {isIpAllowed ? "разрешено" : "не разрешено"}
          </span>
        </div>

        {/* Крупный IP */}
        <div
          className="mono"
          style={{
            fontSize: 22,
            fontWeight: 800,
            letterSpacing: "-0.02em",
            fontFamily: "var(--font-mono, monospace)",
            margin: "2px 0 4px",
          }}
        >
          {ipv4?.consensus_ip ?? "Определяется..."}
        </div>

        {/* Чипы статуса */}
        <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
          <div
            style={{
              fontSize: 10,
              padding: "2px 7px",
              borderRadius: 5,
              background: "rgba(255,255,255,0.06)",
              display: "flex",
              alignItems: "center",
              gap: 4,
            }}
          >
            <span>☁️</span>
            <span>vroxcore {isConnected ? "на связи" : "готов"}</span>
          </div>

          <div
            style={{
              fontSize: 10,
              padding: "2px 7px",
              borderRadius: 5,
              background: ipv6?.status === "leaking" ? "rgba(235, 59, 59, 0.2)" : "rgba(255,255,255,0.06)",
              color: ipv6?.status === "leaking" ? "var(--danger)" : "inherit",
            }}
          >
            IPv6: {ipv6?.country_code ?? (ipv6?.status === "disabled" ? "выкл" : "OK")}
          </div>

          {dns?.matches_exit ? (
            <div
              style={{
                fontSize: 10,
                padding: "2px 7px",
                borderRadius: 5,
                background: "rgba(46, 160, 67, 0.2)",
                color: "#2ea043",
              }}
            >
              ✓ DNS в той же стране
            </div>
          ) : (
            dns && (
              <div
                style={{
                  fontSize: 10,
                  padding: "2px 7px",
                  borderRadius: 5,
                  background: "rgba(235, 59, 59, 0.2)",
                  color: "var(--danger)",
                }}
              >
                ! Сторонний DNS
              </div>
            )
          )}

          {timezone && !timezone.matches && (
            <div
              style={{
                fontSize: 10,
                padding: "2px 7px",
                borderRadius: 5,
                background: "rgba(227, 169, 50, 0.2)",
                color: "#e3a932",
              }}
            >
              ! Часовой пояс выдаёт VPN
            </div>
          )}
        </div>
      </div>

      {/* Блок ЗАЩИЩАЮ */}
      <div style={{ margin: "12px 2px 4px" }}>
        <div
          className="mono"
          style={{
            fontSize: 9,
            fontWeight: 700,
            letterSpacing: "0.14em",
            color: "var(--fg-dim, #737373)",
            textTransform: "uppercase",
            marginBottom: 4,
          }}
        >
          Защищаю
        </div>
        <div style={{ fontSize: 11, color: "var(--fg-muted, #a0a0a0)" }}>
          {runningProtected.length > 0 ? (
            runningProtected.some((a) => a.is_frozen) ? (
              <span style={{ color: "#e3a932" }}>
                ⏸️ На паузе: {runningProtected.filter((a) => a.is_frozen).map((a) => a.name).join(", ")}
              </span>
            ) : (
              <span style={{ color: "#2ea043" }}>
                ✓ Активны: {runningProtected.map((a) => a.name).join(", ")}
              </span>
            )
          ) : (
            "Защищаемые приложения не запущены"
          )}
        </div>
      </div>

      {/* Быстрые 3 действия */}
      <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr 1fr", gap: 8, marginTop: 10 }}>
        <button
          onClick={handleToggle}
          style={{
            background: "rgba(255, 255, 255, 0.05)",
            border: "1px solid rgba(255, 255, 255, 0.1)",
            borderRadius: 10,
            padding: "9px 4px",
            color: "var(--fg, #ffffff)",
            fontSize: 11,
            cursor: "pointer",
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            gap: 4,
          }}
        >
          <span style={{ fontSize: 14 }}>{isConnected ? "⏸" : "▶"}</span>
          <span>{isConnected ? "Пауза" : "Включить"}</span>
        </button>

        <button
          onClick={fetchAudit}
          disabled={loading}
          style={{
            background: "rgba(255, 255, 255, 0.05)",
            border: "1px solid rgba(255, 255, 255, 0.1)",
            borderRadius: 10,
            padding: "9px 4px",
            color: "var(--fg, #ffffff)",
            fontSize: 11,
            cursor: loading ? "wait" : "pointer",
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            gap: 4,
          }}
        >
          <span style={{ fontSize: 14 }}>🔄</span>
          <span>{loading ? "..." : "Проверить IP"}</span>
        </button>

        <button
          onClick={handleTrustNetwork}
          style={{
            background: networkInfo?.is_trusted ? "rgba(46, 160, 67, 0.15)" : "rgba(255, 255, 255, 0.05)",
            border: networkInfo?.is_trusted ? "1px solid rgba(46, 160, 67, 0.35)" : "1px solid rgba(255, 255, 255, 0.1)",
            borderRadius: 10,
            padding: "9px 4px",
            color: "var(--fg, #ffffff)",
            fontSize: 11,
            cursor: "pointer",
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            gap: 4,
          }}
        >
          <span style={{ fontSize: 14 }}>🏠</span>
          <span style={{ whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis", maxWidth: "90%" }}>
            {networkInfo?.is_trusted ? "Доверенная ✓" : "Доверять сети"}
          </span>
        </button>
      </div>

      {/* Футер */}
      <div
        style={{
          marginTop: "auto",
          borderTop: "1px solid rgba(255, 255, 255, 0.08)",
          paddingTop: 10,
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
        }}
      >
        <button
          onClick={handleOpenMain}
          style={{
            background: "transparent",
            border: "none",
            color: "var(--fg, #ffffff)",
            fontSize: 12,
            fontWeight: 600,
            cursor: "pointer",
            display: "flex",
            alignItems: "center",
            gap: 6,
            padding: 0,
          }}
        >
          <span>Открыть панель</span>
          <span>→</span>
        </button>

        <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
          <div
            style={{
              fontSize: 10,
              padding: "2px 6px",
              borderRadius: 4,
              background: "rgba(255, 255, 255, 0.06)",
              display: "flex",
              alignItems: "center",
              gap: 4,
              color: "var(--fg-dim, #888)",
            }}
          >
            <span>☁️</span>
            <span>vroxcore</span>
            <span style={{ color: isConnected ? "#2ea043" : "#888" }}>●</span>
          </div>
        </div>
      </div>
    </div>
  );
}
