import { useEffect, useRef, useState, useMemo } from "react";
import { invoke } from "@tauri-apps/api/core";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import type { LogEntry } from "@/types";

type LogFilter = "ALL" | "DESYNC" | "ROUTE" | "DNS" | "ERRORS";

const FILTERS: LogFilter[] = ["ALL", "DESYNC", "ROUTE", "DNS", "ERRORS"];

const LEVEL_COLORS: Record<string, string> = {
  DESYNC: "#c084fc",
  ROUTE: "#4ade80",
  DNS: "#38bdf8",
  DIAL: "#22d3ee",
  ERROR: "var(--danger)",
  WARN: "#fbbf24",
  INFO: "var(--fg-dim)",
};

interface LogsScreenProps {
  onBack: () => void;
  pushToast: (text: string, kind?: "error" | "info") => void;
}

export function LogsScreen({ onBack, pushToast }: LogsScreenProps) {
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [filter, setFilter] = useState<LogFilter>("ALL");
  const scrollRef = useRef<HTMLDivElement>(null);
  const userScrolledUp = useRef(false);

  useEffect(() => {
    let active = true;
    const fetchLogs = async () => {
      try {
        const result = await invoke<LogEntry[]>("get_logs");
        if (active) {
          setLogs(result);
        }
      } catch {
        // tunnel not active or error
      }
    };
    fetchLogs();
    const interval = setInterval(fetchLogs, 1500);
    return () => {
      active = false;
      clearInterval(interval);
    };
  }, []);

  const filtered = useMemo(() => {
    if (filter === "ALL") return logs;
    if (filter === "ERRORS") return logs.filter((l) => l.level === "ERROR" || l.level === "WARN");
    return logs.filter((l) => l.level === filter);
  }, [logs, filter]);

  useEffect(() => {
    if (!userScrolledUp.current && scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [filtered.length]);

  const handleScroll = () => {
    if (!scrollRef.current) return;
    const { scrollTop, scrollHeight, clientHeight } = scrollRef.current;
    userScrolledUp.current = scrollHeight - (scrollTop + clientHeight) > 40;
  };

  const handleCopy = async () => {
    if (filtered.length === 0) return;
    const text = filtered.map((l) => `[${l.time}] [${l.level}] ${l.msg}`).join("\n");
    try {
      await writeText(text);
      pushToast("Logs copied to clipboard", "info");
    } catch {
      pushToast("Failed to copy logs", "error");
    }
  };

  const handleClear = async () => {
    try {
      await invoke("clear_logs");
      setLogs([]);
      pushToast("Logs cleared", "info");
    } catch {
      pushToast("Failed to clear logs", "error");
    }
  };

  return (
    <div className="vrox-screen" style={{ display: "flex", flexDirection: "column", height: "100%" }}>
      <div style={{ padding: "var(--screen-top) 20px 8px" }}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 12 }}>
          <button onClick={onBack} className="btn-ghost" style={{ padding: 0 }}>← Back</button>
          <div className="mono" style={{ fontSize: 10, color: "var(--fg-dim)", letterSpacing: "0.16em" }}>
            {filtered.length} ENTRIES
          </div>
        </div>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-end" }}>
          <h2 className="display" style={{ fontSize: 32, fontWeight: 600, margin: 0, letterSpacing: "-0.02em" }}>Logs.</h2>
          <div style={{ display: "flex", gap: 8 }}>
            <button onClick={handleCopy} className="pill-btn mono">COPY</button>
            <button onClick={handleClear} className="pill-btn mono">CLEAR</button>
          </div>
        </div>
      </div>

      <div style={{ display: "flex", gap: 6, padding: "8px 20px", overflowX: "auto" }}>
        {FILTERS.map((f) => (
          <button
            key={f}
            onClick={() => setFilter(f)}
            className="mono"
            style={{
              padding: "4px 10px",
              borderRadius: 999,
              border: "1px solid " + (filter === f ? "var(--fg)" : "var(--line)"),
              background: filter === f ? "var(--fg)" : "transparent",
              color: filter === f ? "var(--bg)" : "var(--fg-dim)",
              fontSize: 10,
              cursor: "pointer",
            }}
          >
            {f}
          </button>
        ))}
      </div>

      <div
        ref={scrollRef}
        onScroll={handleScroll}
        style={{
          flex: 1,
          margin: "8px 20px 20px",
          padding: 12,
          background: "var(--bg-elev-1)",
          border: "1px solid var(--line)",
          borderRadius: 16,
          overflowY: "auto",
          fontFamily: "JetBrains Mono, monospace",
          fontSize: 11,
          lineHeight: 1.5,
        }}
      >
        {filtered.length === 0 ? (
          <div style={{ color: "var(--fg-dim)", textAlign: "center", marginTop: 40 }}>No logs recorded yet</div>
        ) : (
          filtered.map((l, idx) => (
            <div key={idx} style={{ marginBottom: 6, wordBreak: "break-all" }}>
              <span style={{ color: "var(--fg-dim)", marginRight: 6 }}>[{l.time}]</span>
              <span style={{ color: LEVEL_COLORS[l.level] || "var(--fg)", fontWeight: 600, marginRight: 6 }}>
                [{l.level}]
              </span>
              <span style={{ color: "var(--fg)" }}>{l.msg}</span>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
