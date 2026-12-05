import { useEffect, useState, useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { SecurityAuditReport, IpConsensusResult } from "@/types";
import { supportsSecurityAudit } from "@/utils/platform";

export function useSecurityAudit(active: boolean, connected: boolean, expectedCountry?: string) {
  const [report, setReport] = useState<SecurityAuditReport | null>(null);
  const [loading, setLoading] = useState(false);
  const revision = useRef(0);

  const runAudit = useCallback(
    async (countryOverride?: string) => {
      if (!supportsSecurityAudit) return;
      const request = ++revision.current;
      setLoading(true);
      try {
        const res = await invoke<SecurityAuditReport>("get_security_audit_report", {
          expectedCountry: countryOverride ?? expectedCountry ?? null,
        });
        if (request === revision.current) setReport(res);
        return res;
      } catch (err) {
        console.error("Failed to run security audit:", err);
      } finally {
        if (request === revision.current) setLoading(false);
      }
    },
    [expectedCountry],
  );

  useEffect(() => {
    if (!active || !supportsSecurityAudit) return;
    // eslint-disable-next-line react-hooks/set-state-in-effect
    void runAudit();
  }, [active, connected, runAudit]);

  useEffect(() => {
    if (!active || !supportsSecurityAudit) return;
    const unlistenIp = listen<IpConsensusResult>(
      "security-ip-updated",
      ({ payload }) => setReport((previous) => previous ? { ...previous, ipv4: payload } : null),
    );

    return () => {
      void unlistenIp.then((unlisten) => unlisten()).catch(() => {});
    };
  }, [active]);

  return { report, loading, runAudit };
}
