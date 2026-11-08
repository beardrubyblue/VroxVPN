import { useEffect, useState, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { SecurityAuditReport, IpConsensusResult } from "@/types";

export function useSecurityAudit(connected: boolean, expectedCountry?: string) {
  const [report, setReport] = useState<SecurityAuditReport | null>(null);
  const [loading, setLoading] = useState(false);

  const runAudit = useCallback(
    async (countryOverride?: string) => {
      setLoading(true);
      try {
        const res = await invoke<SecurityAuditReport>("get_security_audit_report", {
          expectedCountry: countryOverride ?? expectedCountry ?? null,
        });
        setReport(res);
        return res;
      } catch (err) {
        console.error("Failed to run security audit:", err);
      } finally {
        setLoading(false);
      }
    },
    [expectedCountry],
  );

  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect
    runAudit();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [connected]);

  useEffect(() => {
    let unlistenReport: (() => void) | undefined;
    let unlistenIp: (() => void) | undefined;

    (async () => {
      unlistenReport = await listen<SecurityAuditReport>(
        "security-audit-report-updated",
        (event) => {
          setReport(event.payload);
        },
      );

      unlistenIp = await listen<IpConsensusResult>(
        "security-ip-updated",
        (event) => {
          setReport((prev) => {
            if (!prev) return null;
            return {
              ...prev,
              ipv4: event.payload,
            };
          });
        },
      );
    })();

    return () => {
      unlistenReport?.();
      unlistenIp?.();
    };
  }, []);

  return { report, loading, runAudit };
}
