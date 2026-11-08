import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { SecurityAuditReport, IpConsensusResult, ConnectionStatus } from "@/types";

export function TrayPopover() {
  const [status, setStatus] = useState<ConnectionStatus>({ connected: false, server_name: null });
  const [report, setReport] = useState<SecurityAuditReport | null>(null);
  const [loading, setLoading] = useState(false);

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

  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect
    fetchStatus();
    fetchAudit();

    const unlistenStatus = listen("vpn-disconnected-unexpectedly", () => {
      fetchStatus();
      fetchAudit();
    });

    const unlistenIp = listen<IpConsensusResult>("security-ip-updated", (event) => {
      setReport((prev) => (prev ? { ...prev, ipv4: event.payload } : null));
    });

    return () => {
      unlistenStatus.then((fn) => fn());
      unlistenIp.then((fn) => fn());
    };
  }, []);

  const handleOpenMain = () => {
    invoke("show_main_window");
  };

  const handleToggle = async () => {
    if (status.connected) {
      await invoke("disconnect");
    }
    fetchStatus();
    fetchAudit();
  };

  const ipv4 = report?.ipv4;
  const ipv6 = report?.ipv6;
  const dns = report?.dns;
  const timezone = report?.timezone;

  const isConnected = status.connected;

  return (
    <div
      style={{
        width: "100%",
        height: "100vh",
        background: "rgba(15, 15, 15, 0.94)",
        backdropFilter: "blur(24px)",
        WebkitBackdropFilter: "blur(24px)",
        border: "1px solid rgba(255, 255, 255, 0.12)",
        borderRadius: 18,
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
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", marginBottom: 14 }}>
        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
          <div
            style={{
              width: 10,
              height: 10,
              borderRadius: "50%",
              background: isConnected ? "#2ea043" : "#737371",
            }}
          />
          <span style={{ fontSize: 13, fontWeight: 700, letterSpacing: "0.02em" }}>vrox.vpn</span>
        </div>
        <button
          onClick={handleOpenMain}
          style={{
            background: "transparent",
            border: "none",
            color: "var(--fg-dim, #a0a0a0)",
            cursor: "pointer",
            fontSize: 12,
            padding: "4px 8px",
          }}
        >
          Панель ↗
        </button>
      </div>

      {/* Главная карточка статуса */}
      <div
        style={{
          background: isConnected ? "rgba(46, 160, 67, 0.1)" : "rgba(255, 255, 255, 0.04)",
          border: isConnected ? "1px solid rgba(46, 160, 67, 0.3)" : "1px solid rgba(255, 255, 255, 0.08)",
          borderRadius: 14,
          padding: 14,
          display: "flex",
          flexDirection: "column",
          gap: 6,
        }}
      >
        <div style={{ display: "flex", alignItems: "center", gap: 6, fontSize: 12, fontWeight: 600 }}>
          <span style={{ color: isConnected ? "#2ea043" : "#a0a0a0" }}>●</span>
          <span>{isConnected ? "Защита включена" : "Прямое подключение"}</span>
        </div>

        <div style={{ fontSize: 12, color: "var(--fg-muted, #a0a0a0)", display: "flex", alignItems: "center", gap: 6 }}>
          <span>{ipv4?.flag ?? "🌐"}</span>
          <span>
            {ipv4?.country_name ?? ipv4?.country_code ?? "Локация"} · {isConnected ? "разрешено" : "без шифрования"}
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
            margin: "4px 0",
          }}
        >
          {ipv4?.consensus_ip ?? "Загрузка..."}
        </div>

        {/* Чипы статуса */}
        <div style={{ display: "flex", flexWrap: "wrap", gap: 6, marginTop: 4 }}>
          {ipv6?.ip && (
            <div style={{ fontSize: 10, padding: "2px 6px", borderRadius: 4, background: "rgba(255,255,255,0.06)" }}>
              IPv6: {ipv6.country_code ?? "OK"}
            </div>
          )}
          {dns?.matches_exit && (
            <div style={{ fontSize: 10, padding: "2px 6px", borderRadius: 4, background: "rgba(46, 160, 67, 0.2)", color: "#2ea043" }}>
              ✓ DNS в той же стране
            </div>
          )}
          {timezone && !timezone.matches && (
            <div style={{ fontSize: 10, padding: "2px 6px", borderRadius: 4, background: "rgba(227, 169, 50, 0.2)", color: "#e3a932" }}>
              ! Часовой пояс выдаёт VPN
            </div>
          )}
        </div>
      </div>

      {/* Быстрые действия */}
      <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr 1fr", gap: 8, marginTop: 14 }}>
        <button
          onClick={handleToggle}
          style={{
            background: "rgba(255, 255, 255, 0.05)",
            border: "1px solid rgba(255, 255, 255, 0.08)",
            borderRadius: 10,
            padding: "10px 4px",
            color: "var(--fg, #ffffff)",
            fontSize: 11,
            cursor: "pointer",
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            gap: 4,
          }}
        >
          <span>{isConnected ? "⏸" : "▶"}</span>
          <span>{isConnected ? "Пауза" : "Включить"}</span>
        </button>

        <button
          onClick={fetchAudit}
          disabled={loading}
          style={{
            background: "rgba(255, 255, 255, 0.05)",
            border: "1px solid rgba(255, 255, 255, 0.08)",
            borderRadius: 10,
            padding: "10px 4px",
            color: "var(--fg, #ffffff)",
            fontSize: 11,
            cursor: loading ? "wait" : "pointer",
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            gap: 4,
          }}
        >
          <span>🔄</span>
          <span>{loading ? "..." : "Проверить"}</span>
        </button>

        <button
          onClick={handleOpenMain}
          style={{
            background: "rgba(255, 255, 255, 0.05)",
            border: "1px solid rgba(255, 255, 255, 0.08)",
            borderRadius: 10,
            padding: "10px 4px",
            color: "var(--fg, #ffffff)",
            fontSize: 11,
            cursor: "pointer",
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            gap: 4,
          }}
        >
          <span>🛡</span>
          <span>Аудит</span>
        </button>
      </div>

      {/* Футер */}
      <div style={{ marginTop: "auto", borderTop: "1px solid rgba(255, 255, 255, 0.08)", paddingTop: 12 }}>
        <button
          onClick={handleOpenMain}
          style={{
            width: "100%",
            background: "transparent",
            border: "none",
            color: "var(--fg, #ffffff)",
            fontSize: 13,
            fontWeight: 600,
            cursor: "pointer",
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
          }}
        >
          <span>Открыть панель</span>
          <span>→</span>
        </button>
      </div>
    </div>
  );
}
