import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  SecurityAuditReport,
  IpSourceDetail,
  ProtectedAppItem,
  AllowedRulesState,
  CurrentNetworkInfo,
  TrustedNetworkItem,
} from "@/types";

interface SecurityScreenProps {
  report: SecurityAuditReport | null;
  loading: boolean;
  onRefresh: () => void;
}

type SecuritySubTab = "audit" | "apps" | "allowed" | "networks";

const COUNTRY_NAMES_RU: Record<string, string> = {
  RU: "Россия",
  US: "США",
  NL: "Нидерланды",
  DE: "Германия",
  GB: "Великобритания",
  FR: "Франция",
  FI: "Финляндия",
  SE: "Швеция",
  PL: "Польша",
  UA: "Украина",
  KZ: "Казахстан",
  BY: "Беларусь",
  TR: "Турция",
  CH: "Швейцария",
  AT: "Австрия",
  ES: "Испания",
  IT: "Италия",
  JP: "Япония",
  SG: "Сингапур",
  CA: "Канада",
  AU: "Австралия",
  IE: "Ирландия",
  NO: "Норвегия",
  DK: "Дания",
  CZ: "Чехия",
};

function formatCountry(code?: string | null, name?: string | null): string {
  if (!code && !name) return "страна не определена";
  if (!code) return name || "страна не определена";
  const upper = code.toUpperCase();
  const ruName = COUNTRY_NAMES_RU[upper] || name;
  return ruName ? `${upper} (${ruName})` : upper;
}

function countryCodeToFlag(code?: string | null): string {
  if (!code || code.length !== 2) return "🌐";
  const upper = code.toUpperCase();
  const c1 = upper.charCodeAt(0) - 65 + 0x1F1E6;
  const c2 = upper.charCodeAt(1) - 65 + 0x1F1E6;
  return String.fromCodePoint(c1, c2);
}

const KNOWN_SERVICES = [
  "icanhazip.com",
  "checkip.amazonaws.com",
  "v4.ident.me",
  "ipinfo.io",
  "api.ipify.org",
  "cloudflare.com",
];

export function SecurityScreen({ report, loading, onRefresh }: SecurityScreenProps) {
  const [activeTab, setActiveTab] = useState<SecuritySubTab>("audit");
  const [showIpDetails, setShowIpDetails] = useState(true);
  const [disabledServices, setDisabledServices] = useState<Record<string, boolean>>(() => {
    try {
      const saved = localStorage.getItem("vrox_disabled_ip_services");
      return saved ? JSON.parse(saved) : {};
    } catch {
      return {};
    }
  });

  const toggleService = (name: string, enabled: boolean) => {
    setDisabledServices((prev) => {
      const next = { ...prev, [name]: !enabled };
      try {
        localStorage.setItem("vrox_disabled_ip_services", JSON.stringify(next));
      } catch {
        /* ignore */
      }
      return next;
    });
  };

  // Состояние приложений (Process Freeze)
  const [apps, setApps] = useState<ProtectedAppItem[]>([]);
  const [globalAppsEnabled, setGlobalAppsEnabled] = useState(true);

  // Состояние правил (Allowed rules)
  const [rules, setRules] = useState<AllowedRulesState | null>(null);
  const [newCountry, setNewCountry] = useState("");
  const [newIp, setNewIp] = useState("");

  // Состояние сетей (Networks)
  const [currentNet, setCurrentNet] = useState<CurrentNetworkInfo | null>(null);
  const [trustedNets, setTrustedNets] = useState<TrustedNetworkItem[]>([]);
  const [netNameInput, setNetNameInput] = useState("Домашняя сеть");

  const loadApps = async () => {
    try {
      const res = await invoke<ProtectedAppItem[]>("list_protected_apps");
      setApps(res);
    } catch {
      /* ignore */
    }
  };

  const loadRules = async () => {
    try {
      const res = await invoke<AllowedRulesState>("get_allowed_rules");
      setRules(res);
    } catch {
      /* ignore */
    }
  };

  const loadNetworks = async () => {
    try {
      const net = await invoke<CurrentNetworkInfo>("get_current_network");
      setCurrentNet(net);
      const list = await invoke<TrustedNetworkItem[]>("list_trusted_networks");
      setTrustedNets(list);
    } catch {
      /* ignore */
    }
  };

  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect
    loadApps();
    loadRules();
    loadNetworks();

    const unlistenIp = listen("security-ip-updated", () => {
      onRefresh();
      loadApps();
    });
    const unlistenFrozen = listen("apps-protection-frozen", () => {
      loadApps();
    });

    return () => {
      unlistenIp.then((fn) => fn());
      unlistenFrozen.then((fn) => fn());
    };
  }, []);

  const handleToggleApp = async (appId: string, currentVal: boolean) => {
    try {
      const updated = await invoke<ProtectedAppItem[]>("update_app_protection", {
        appId,
        enabled: !currentVal,
      });
      setApps(updated);
    } catch {
      /* ignore */
    }
  };

  const handleToggleAllApps = async () => {
    const nextVal = !globalAppsEnabled;
    setGlobalAppsEnabled(nextVal);
    await invoke("set_apps_protection_enabled", { enabled: nextVal });
    for (const a of apps) {
      if (a.enabled !== nextVal) {
        await invoke("update_app_protection", { appId: a.id, enabled: nextVal });
      }
    }
    loadApps();
  };

  const handleAddCountry = async () => {
    if (!newCountry.trim()) return;
    try {
      const updated = await invoke<AllowedRulesState>("add_allowed_country", { country: newCountry.trim() });
      setRules(updated);
      setNewCountry("");
    } catch {
      /* ignore */
    }
  };

  const handleRemoveCountry = async (country: string) => {
    try {
      const updated = await invoke<AllowedRulesState>("remove_allowed_country", { country });
      setRules(updated);
    } catch {
      /* ignore */
    }
  };

  const handleAddIp = async () => {
    if (!newIp.trim()) return;
    try {
      const updated = await invoke<AllowedRulesState>("add_allowed_ip", { ip: newIp.trim() });
      setRules(updated);
      setNewIp("");
    } catch {
      /* ignore */
    }
  };

  const handleRemoveIp = async (ip: string) => {
    try {
      const updated = await invoke<AllowedRulesState>("remove_allowed_ip", { ip });
      setRules(updated);
    } catch {
      /* ignore */
    }
  };

  const handleTrustCurrentNetwork = async () => {
    if (!currentNet?.router_mac) return;
    try {
      const updated = await invoke<CurrentNetworkInfo>("add_trusted_network", {
        mac: currentNet.router_mac,
        name: netNameInput || "Домашняя сеть",
      });
      setCurrentNet(updated);
      const list = await invoke<TrustedNetworkItem[]>("list_trusted_networks");
      setTrustedNets(list);
    } catch {
      /* ignore */
    }
  };

  const handleRemoveTrustedNetwork = async (mac: string) => {
    try {
      const updated = await invoke<CurrentNetworkInfo>("remove_trusted_network", { mac });
      setCurrentNet(updated);
      const list = await invoke<TrustedNetworkItem[]>("list_trusted_networks");
      setTrustedNets(list);
    } catch {
      /* ignore */
    }
  };

  const ipv4 = report?.ipv4;
  const ipv6 = report?.ipv6;
  const dns = report?.dns;
  const timezone = report?.timezone;
  const aiRoutes = report?.ai_routes ?? [];
  const directApps = report?.direct_apps;

  const sourcesList: IpSourceDetail[] =
    ipv4?.sources && ipv4.sources.length > 0
      ? ipv4.sources
      : Object.entries(ipv4?.service_responses ?? {}).map(([name, ip]) => ({
          name,
          ip,
          country_code: null,
          country_name: null,
          flag: null,
          matches_consensus: ip === ipv4?.consensus_ip,
          status: ip === ipv4?.consensus_ip ? "ok" : "mismatch",
        }));

  const displaySources: IpSourceDetail[] =
    sourcesList.length > 0
      ? sourcesList
      : KNOWN_SERVICES.map((name) => ({
          name,
          ip: null,
          country_code: null,
          country_name: null,
          flag: null,
          matches_consensus: false,
          status: "loading",
        }));

  const activeSources = displaySources.filter((s) => !disabledServices[s.name]);
  const matchingSourcesCount = activeSources.filter(
    (s) => s.ip && (s.matches_consensus ?? (s.ip === ipv4?.consensus_ip)),
  ).length;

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

  const hasIpMismatch = Boolean(ipv4?.consensus_ip && !isIpAllowed);
  const isWarning = report?.overall_status === "warning" || hasIpMismatch;
  const isLeak = report?.overall_status === "leak";

  const bannerColor = isLeak ? "var(--danger)" : isWarning ? "#e3a932" : "#2ea043";
  const bannerTitle = isLeak
    ? "Обнаружена утечка"
    : isWarning
      ? hasIpMismatch
        ? "IP не входит в разрешённые"
        : "Есть на что посмотреть"
      : "Всё чисто и защищено";

  const checkedTimeStr = report?.checked_at
    ? new Date(report.checked_at * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" })
    : "--:--:--";

  return (
    <div className="vrox-screen">
      <div
        className="scrollable"
        style={{
          flex: 1,
          minHeight: 0,
          overflowY: "auto",
        }}
      >
        <div
          style={{
            padding: "calc(env(safe-area-inset-top, 0px) + 16px) 16px 100px",
            display: "flex",
            flexDirection: "column",
            gap: 16,
            color: "var(--fg)",
          }}
        >
          {/* Верхний под-селектор вкладок (Kordon Tabs) */}
      <div
        style={{
          display: "flex",
          background: "var(--bg-elev-1)",
          padding: 3,
          borderRadius: 12,
          border: "1px solid var(--line)",
          gap: 2,
        }}
      >
        {(
          [
            { id: "audit", label: "Проверка" },
            { id: "apps", label: "Приложения" },
            { id: "allowed", label: "Разрешено" },
            { id: "networks", label: "Сети" },
          ] as const
        ).map((tab) => {
          const isActive = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              onClick={() => setActiveTab(tab.id)}
              style={{
                flex: 1,
                padding: "7px 4px",
                borderRadius: 9,
                border: "none",
                background: isActive ? "var(--bg-elev-2)" : "transparent",
                color: isActive ? "var(--fg)" : "var(--fg-dim)",
                fontSize: 11,
                fontWeight: isActive ? 600 : 400,
                cursor: "pointer",
                transition: "all 0.2s",
                boxShadow: isActive ? "0 1px 4px rgba(0,0,0,0.2)" : "none",
              }}
            >
              {tab.label}
            </button>
          );
        })}
      </div>

      {/* ── ВКЛАДКА 1: ПРОВЕРКА (DEEP AUDIT) ─────────────────── */}
      {activeTab === "audit" && (
        <>
          <div>
            <h1 style={{ fontSize: 22, fontWeight: 700, margin: "0 0 4px 0", letterSpacing: "-0.02em" }}>
              Проверка
            </h1>
            <div style={{ fontSize: 12, color: "var(--fg-muted)", lineHeight: 1.4 }}>
              Глубокая проверка: мульти-сервисный IP, IPv6, DNS, часовой пояс и маршруты к ИИ-ассистентам.
            </div>
          </div>

          {/* Верхний сводный баннер */}
          <div
            style={{
              background: "var(--bg-elev-1)",
              border: `1px solid var(--line)`,
              borderRadius: 16,
              padding: 14,
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: 12,
            }}
          >
            <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
              <div
                style={{
                  width: 36,
                  height: 36,
                  borderRadius: "50%",
                  background: `${bannerColor}20`,
                  color: bannerColor,
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                  fontSize: 16,
                  fontWeight: 700,
                }}
              >
                {isLeak ? "!" : isWarning ? "*" : "✓"}
              </div>
              <div>
                <div style={{ fontSize: 14, fontWeight: 600, color: "var(--fg)" }}>{bannerTitle}</div>
                <div className="mono" style={{ fontSize: 11, color: "var(--fg-dim)", marginTop: 2 }}>
                  Проверено в {checkedTimeStr}
                </div>
              </div>
            </div>

            <button
              onClick={onRefresh}
              disabled={loading}
              style={{
                padding: "7px 12px",
                borderRadius: 9,
                border: "1px solid var(--line-strong)",
                background: "var(--bg-elev-2)",
                color: "var(--fg)",
                fontSize: 11,
                fontWeight: 500,
                cursor: loading ? "wait" : "pointer",
                opacity: loading ? 0.6 : 1,
              }}
            >
              {loading ? "..." : "Проверить ещё раз"}
            </button>
          </div>

          {/* Список проверок */}
          <div
            style={{
              background: "var(--bg-elev-1)",
              border: "1px solid var(--line)",
              borderRadius: 16,
              overflow: "hidden",
              display: "flex",
              flexDirection: "column",
            }}
          >
            {/* Внешний IP */}
            <div style={{ padding: 14, borderBottom: "1px solid var(--line)" }}>
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
                <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                  <span style={{ color: isIpAllowed ? "#2ea043" : "#e3a932" }}>
                    {isIpAllowed ? "✓" : "!"}
                  </span>
                  <span style={{ fontSize: 13, fontWeight: 600 }}>Внешний IP</span>
                </div>
                <button
                  onClick={() => setShowIpDetails(!showIpDetails)}
                  style={{
                    background: "transparent",
                    border: "none",
                    fontSize: 11,
                    color: "var(--fg-dim)",
                    cursor: "pointer",
                  }}
                >
                  {showIpDetails ? "скрыть детали" : `ответы ${displaySources.length} зеркал`}
                </button>
              </div>
              <div className="mono" style={{ fontSize: 13, fontWeight: 600, marginTop: 4 }}>
                {ipv4?.consensus_ip ?? "Определяется..."} {ipv4?.flag} {ipv4?.country_name ?? ipv4?.country_code}
              </div>
              <div style={{ fontSize: 12, color: isIpAllowed ? "var(--fg-muted)" : "#e3a932", marginTop: 2 }}>
                {isIpAllowed
                  ? "Все сервисы видят один адрес, и он разрешён правилами."
                  : ipv4?.is_consistent
                    ? `Все сервисы видят один адрес (${ipv4.consensus_ip}), но он НЕ входит в список разрешённых стран/IP (${activeProfile?.allowed_countries.join(", ") || "нет разрешённых стран"}).`
                    : "Сервисы проверки видят разные адреса (признак раздельной маршрутизации)."}
              </div>
              {showIpDetails && (
                <div
                  style={{
                    marginTop: 10,
                    padding: 10,
                    borderRadius: 10,
                    background: "var(--bg-elev-2)",
                    display: "flex",
                    flexDirection: "column",
                    gap: 6,
                  }}
                >
                  <div style={{ fontSize: 11, fontWeight: 600, color: "var(--fg-dim)", marginBottom: 2 }}>
                    Ответы независимых зеркал проверки IP:
                  </div>
                  {displaySources.map((src) => {
                    const isExcluded = Boolean(disabledServices[src.name]);
                    const isMatch = src.matches_consensus ?? (src.ip === ipv4?.consensus_ip);
                    const flag = src.flag || countryCodeToFlag(src.country_code);
                    const countryText = src.country_code ? formatCountry(src.country_code, src.country_name) : null;
                    const isError = !src.ip;

                    return (
                      <div
                        key={src.name}
                        style={{
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "space-between",
                          fontSize: 12,
                          padding: "6px 8px",
                          borderRadius: 6,
                          background: "rgba(255, 255, 255, 0.03)",
                          opacity: isExcluded ? 0.5 : 1,
                        }}
                      >
                        <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                          <span style={{ color: isExcluded ? "var(--fg-dim)" : isMatch ? "#2ea043" : "#e3a932", fontSize: 11 }}>
                            {isExcluded ? "—" : isMatch ? "✓" : "!"}
                          </span>
                          <span style={{ fontWeight: 600, color: "var(--fg)" }}>{src.name}</span>
                          {flag && <span>{flag}</span>}
                          {countryText && (
                            <span style={{ fontSize: 11, color: "var(--fg-dim)" }}>
                              {countryText}
                            </span>
                          )}
                        </div>
                        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                          <span
                            className="mono selectable"
                            style={{
                              color: isExcluded ? "var(--fg-dim)" : isMatch ? "var(--fg)" : "#e3a932",
                              fontSize: 11,
                              fontWeight: 500,
                            }}
                          >
                            {src.ip ?? (src.status === "loading" ? "определяется..." : "нет ответа")}
                          </span>
                          <span
                            style={{
                              fontSize: 9,
                              padding: "1px 5px",
                              borderRadius: 4,
                              background: isExcluded
                                ? "rgba(255, 255, 255, 0.06)"
                                : isError
                                  ? "rgba(255, 255, 255, 0.06)"
                                  : isMatch
                                    ? "rgba(46, 160, 67, 0.15)"
                                    : "rgba(227, 169, 50, 0.15)",
                              color: isExcluded
                                ? "var(--fg-dim)"
                                : isError
                                  ? "var(--fg-dim)"
                                  : isMatch
                                    ? "#2ea043"
                                    : "#e3a932",
                              fontWeight: 600,
                            }}
                          >
                            {isExcluded ? "исключён" : isError ? "нет ответа" : isMatch ? "совпадает" : "расхождение"}
                          </span>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>

            {/* Программы без прокси */}
            <div style={{ padding: 14, borderBottom: "1px solid var(--line)" }}>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <span style={{ color: "#2ea043" }}>✓</span>
                <span style={{ fontSize: 13, fontWeight: 600 }}>Программы без прокси</span>
              </div>
              <div style={{ fontSize: 12, color: "var(--fg-muted)", marginTop: 4 }}>
                {directApps?.details ?? "Системный прокси не задан — все программы идут одним путём через адаптер vrox.vpn."}
              </div>
            </div>

            {/* IPv6 */}
            <div style={{ padding: 14, borderBottom: "1px solid var(--line)" }}>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <span style={{ color: ipv6?.status === "leaking" ? "var(--danger)" : "#2ea043" }}>
                  {ipv6?.status === "leaking" ? "!" : "✓"}
                </span>
                <span style={{ fontSize: 13, fontWeight: 600 }}>IPv6</span>
              </div>
              <div className="mono" style={{ fontSize: 13, fontWeight: 600, marginTop: 4 }}>
                {ipv6?.ip ? `${ipv6.ip} ${ipv6.flag ?? ""} (${ipv6.country_code ?? ""})` : "IPv6 отключён / нет утечки"}
              </div>
              <div style={{ fontSize: 12, color: "var(--fg-muted)", marginTop: 2 }}>
                {ipv6?.status === "leaking"
                  ? "Утечка: реальный IPv6 вашего домашнего провайдера идёт в обход туннеля!"
                  : ipv6?.ip
                    ? "IPv6 выходит через разрешённый адрес узла."
                    : "IPv6 безопасно заблокирован / недоступен."}
              </div>
            </div>

            {/* DNS */}
            <div style={{ padding: 14, borderBottom: "1px solid var(--line)" }}>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <span style={{ color: dns?.matches_exit ? "#2ea043" : "var(--danger)" }}>
                  {dns?.matches_exit ? "✓" : "!"}
                </span>
                <span style={{ fontSize: 13, fontWeight: 600 }}>DNS</span>
              </div>
              <div className="mono" style={{ fontSize: 13, fontWeight: 600, marginTop: 4 }}>
                {dns?.dns_ip ?? "Защищённый DNS"} {dns?.geo ? `· ${dns.geo}` : ""}
              </div>
              <div style={{ fontSize: 12, color: "var(--fg-muted)", marginTop: 2 }}>
                {dns?.matches_exit
                  ? "DNS-сервер в той же стране, что и IP."
                  : "DNS утечка: DNS-запросы идут через сторонний или провайдерский сервер!"}
              </div>
            </div>

            {/* Часовой пояс */}
            <div style={{ padding: 14 }}>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <span style={{ color: timezone?.matches ? "#2ea043" : "#e3a932" }}>
                  {timezone?.matches ? "✓" : "*"}
                </span>
                <span style={{ fontSize: 13, fontWeight: 600 }}>Часовой пояс</span>
              </div>
              <div style={{ fontSize: 12, color: "var(--fg-muted)", marginTop: 4, lineHeight: 1.4 }}>
                {timezone?.warning ? (
                  <span>{timezone.warning}</span>
                ) : (
                  <span>Часовой пояс системы ({timezone?.client_timezone}) совпадает с часовым поясом IP.</span>
                )}
              </div>
            </div>
          </div>

          {/* Ответы сервисов (Источники IP) - в точности как в Kordon */}
          <div
            style={{
              marginTop: 12,
              background: "var(--bg-elev-1)",
              border: "1px solid var(--line)",
              borderRadius: 16,
              padding: 14,
              display: "flex",
              flexDirection: "column",
              gap: 10,
            }}
          >
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <span style={{ color: matchingSourcesCount === activeSources.length && activeSources.length > 0 ? "#2ea043" : "#e3a932" }}>
                  {matchingSourcesCount === activeSources.length && activeSources.length > 0 ? "✓" : "!"}
                </span>
                <span style={{ fontSize: 13, fontWeight: 600 }}>Ответы сервисов</span>
              </div>
              <span style={{ fontSize: 11, color: "var(--fg-dim)" }}>
                {matchingSourcesCount}/{activeSources.length} совпадают
              </span>
            </div>

            <div style={{ fontSize: 12, color: "var(--fg-muted)" }}>
              Это сервисы, у которых vrox.vpn спрашивает ваш внешний IP:
            </div>

            <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
              {displaySources.map((src) => {
                const isExcluded = Boolean(disabledServices[src.name]);
                const isMatch = src.matches_consensus ?? (src.ip === ipv4?.consensus_ip);
                const flag = src.flag || countryCodeToFlag(src.country_code);
                const countryText = src.country_code ? formatCountry(src.country_code, src.country_name) : null;
                const isError = !src.ip;

                return (
                  <div
                    key={src.name}
                    style={{
                      padding: "8px 10px",
                      borderRadius: 8,
                      background: "var(--bg-elev-2)",
                      border: isExcluded
                        ? "1px solid rgba(255, 255, 255, 0.03)"
                        : !isMatch && !isError
                          ? "1px solid rgba(227, 169, 50, 0.3)"
                          : "1px solid rgba(255, 255, 255, 0.05)",
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      fontSize: 12,
                      opacity: isExcluded ? 0.5 : 1,
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                      <label
                        title="Участвует в проверке IP"
                        style={{ display: "flex", alignItems: "center", cursor: "pointer", margin: 0 }}
                        onClick={(e) => e.stopPropagation()}
                      >
                        <input
                          type="checkbox"
                          checked={!isExcluded}
                          onChange={(e) => toggleService(src.name, e.target.checked)}
                          style={{
                            width: 14,
                            height: 14,
                            accentColor: "var(--accent)",
                            cursor: "pointer",
                          }}
                        />
                      </label>
                      <span style={{ fontWeight: 600, color: "var(--fg)" }}>{src.name}</span>
                      {flag && <span>{flag}</span>}
                      {countryText && (
                        <span
                          style={{
                            fontSize: 10,
                            padding: "1px 5px",
                            borderRadius: 4,
                            background: !isMatch && !isError
                              ? "rgba(227, 169, 50, 0.15)"
                              : "rgba(46, 160, 67, 0.15)",
                            color: !isMatch && !isError ? "#e3a932" : "#2ea043",
                            fontWeight: 600,
                          }}
                        >
                          {countryText}
                        </span>
                      )}
                    </div>

                    <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                      <span className="mono selectable" style={{ fontSize: 11, color: "var(--fg-muted)" }}>
                        {src.ip ?? (src.status === "loading" ? "определяется..." : "нет ответа")}
                      </span>
                      <span
                        style={{
                          fontSize: 10,
                          padding: "2px 6px",
                          borderRadius: 4,
                          background: isExcluded
                            ? "rgba(255, 255, 255, 0.06)"
                            : isError
                              ? "rgba(255, 255, 255, 0.06)"
                              : isMatch
                                ? "rgba(46, 160, 67, 0.15)"
                                : "rgba(227, 169, 50, 0.15)",
                          color: isExcluded
                            ? "var(--fg-dim)"
                            : isError
                              ? "var(--fg-dim)"
                              : isMatch
                                ? "#2ea043"
                                : "#e3a932",
                          fontWeight: 600,
                        }}
                      >
                        {isExcluded
                          ? "исключён"
                          : isError
                            ? src.status === "loading" ? "..." : "нет ответа"
                            : isMatch
                              ? "совпадает"
                              : "расхождение"}
                      </span>
                    </div>
                  </div>
                );
              })}
            </div>

            <div style={{ fontSize: 11, color: "var(--fg-dim)", lineHeight: 1.4, marginTop: 4 }}>
              Это сервисы, у которых приложение спрашивает ваш внешний IP. Если весь трафик идёт через VPN, адреса совпадают. Если VPN пускает часть сайтов напрямую (например, российские), снимите галочку с сервисов, которые открываются напрямую, чтобы они не вызывали ложных предупреждений.
            </div>
          </div>

          {/* Маршрут до ИИ-сервисов - точно как в Kordon */}
          <div
            style={{
              marginTop: 12,
              background: "var(--bg-elev-1)",
              border: "1px solid var(--line)",
              borderRadius: 16,
              padding: 14,
              display: "flex",
              flexDirection: "column",
              gap: 10,
            }}
          >
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <span style={{ color: aiRoutes.every((r) => r.status === "ok") ? "#2ea043" : "#e3a932" }}>
                  {aiRoutes.every((r) => r.status === "ok") ? "✓" : "!"}
                </span>
                <span style={{ fontSize: 13, fontWeight: 600 }}>Маршрут до ИИ-сервисов</span>
              </div>
              <span style={{ fontSize: 11, color: "var(--fg-dim)" }}>
                {aiRoutes.filter((r) => r.status === "ok").length}/{aiRoutes.length} доступно
              </span>
            </div>
            <div style={{ fontSize: 12, color: "var(--fg-muted)" }}>
              Какой адрес и страну видят прямые серверы ИИ при подключении:
            </div>
            <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
              {aiRoutes.map((r) => {
                const isOk = r.status === "ok";
                const isBlocked = r.status === "blocked";
                return (
                  <div
                    key={r.service}
                    style={{
                      padding: "8px 10px",
                      borderRadius: 8,
                      background: "var(--bg-elev-2)",
                      border: isBlocked
                        ? "1px solid rgba(217, 74, 56, 0.3)"
                        : "1px solid rgba(255, 255, 255, 0.05)",
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      fontSize: 12,
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                      <span style={{ color: isOk ? "#2ea043" : isBlocked ? "var(--danger)" : "var(--fg-dim)" }}>
                        {isOk ? "✓" : isBlocked ? "!" : "?"}
                      </span>
                      <span style={{ fontWeight: 600, color: "var(--fg)" }}>{r.service}</span>
                      {r.flag && <span>{r.flag}</span>}
                      {r.loc && (
                        <span
                          style={{
                            fontSize: 10,
                            padding: "1px 5px",
                            borderRadius: 4,
                            background: isBlocked ? "rgba(217,74,56,0.2)" : "rgba(46,160,67,0.2)",
                            color: isBlocked ? "var(--danger)" : "#2ea043",
                            fontWeight: 600,
                          }}
                        >
                          {r.loc}
                        </span>
                      )}
                    </div>

                    <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                      <span className="mono" style={{ fontSize: 11, color: "var(--fg-muted)" }}>
                        {r.ip ?? "не отвечает"}
                      </span>
                      <span
                        style={{
                          fontSize: 10,
                          padding: "2px 6px",
                          borderRadius: 4,
                          background: isOk ? "rgba(46,160,67,0.15)" : "rgba(217,74,56,0.15)",
                          color: isOk ? "#2ea043" : "var(--danger)",
                          fontWeight: 600,
                        }}
                      >
                        {isOk ? "разрешён" : isBlocked ? "заблокирован" : "ошибка"}
                      </span>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        </>
      )}

      {/* ── ВКЛАДКА 2: ПРИЛОЖЕНИЯ (PROCESS FREEZE) ───────────── */}
      {activeTab === "apps" && (
        <>
          <div>
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
              <h1 style={{ fontSize: 22, fontWeight: 700, margin: "0 0 4px 0", letterSpacing: "-0.02em" }}>
                Приложения
              </h1>
              <button
                onClick={handleToggleAllApps}
                style={{
                  background: "transparent",
                  border: "none",
                  color: "var(--fg-dim)",
                  fontSize: 11,
                  cursor: "pointer",
                }}
              >
                {globalAppsEnabled ? "Отключить все" : "Защищать все"}
              </button>
            </div>
            <div style={{ fontSize: 12, color: "var(--fg-muted)", lineHeight: 1.4 }}>
              vrox.vpn замораживает (SIGSTOP) выбранные программы, когда сеть или IP не те. При включении разрешённой сети программы продолжают работу.
            </div>
          </div>

          <div
            style={{
              background: "var(--bg-elev-1)",
              border: "1px solid var(--line)",
              borderRadius: 16,
              overflow: "hidden",
              display: "flex",
              flexDirection: "column",
            }}
          >
            {apps.map((app, idx) => (
              <div
                key={app.id}
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  padding: "13px 16px",
                  borderBottom: idx < apps.length - 1 ? "1px solid var(--line)" : "none",
                }}
              >
                <div>
                  <div style={{ fontSize: 13, fontWeight: 600 }}>{app.name}</div>
                  <div className="mono" style={{ fontSize: 10, color: "var(--fg-dim)", marginTop: 2 }}>
                    {app.enabled && app.is_frozen
                      ? "❄️ заморожено (SIGSTOP)"
                      : app.is_running
                        ? "🟢 запущено"
                        : "⚪ не запущено"}
                  </div>
                </div>

                <div
                  onClick={() => handleToggleApp(app.id, app.enabled)}
                  style={{
                    width: 38,
                    height: 22,
                    borderRadius: 999,
                    background: app.enabled ? "var(--fg)" : "var(--line-strong)",
                    padding: 2,
                    cursor: "pointer",
                    transition: "background 0.2s",
                    display: "flex",
                    alignItems: "center",
                  }}
                >
                  <div
                    style={{
                      width: 18,
                      height: 18,
                      borderRadius: "50%",
                      background: app.enabled ? "var(--bg)" : "var(--bg-elev-1)",
                      transform: `translateX(${app.enabled ? 16 : 0}px)`,
                      transition: "transform 0.2s",
                    }}
                  />
                </div>
              </div>
            ))}
          </div>
        </>
      )}

      {/* ── ВКЛАДКА 3: РАЗРЕШЕНО (ALLOWED RULES) ─────────────── */}
      {activeTab === "allowed" && (
        <>
          <div>
            <h1 style={{ fontSize: 22, fontWeight: 700, margin: "0 0 4px 0", letterSpacing: "-0.02em" }}>
              Разрешено
            </h1>
            <div style={{ fontSize: 12, color: "var(--fg-muted)", lineHeight: 1.4 }}>
              Где приложениям можно работать. Если страна или IP подходят — программы работают свободно.
            </div>
          </div>

          {/* Страны */}
          <div
            style={{
              background: "var(--bg-elev-1)",
              border: "1px solid var(--line)",
              borderRadius: 16,
              padding: 14,
              display: "flex",
              flexDirection: "column",
              gap: 10,
            }}
          >
            <div style={{ fontSize: 13, fontWeight: 600 }}>Страны</div>
            <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
              {activeProfile?.allowed_countries.map((c) => (
                <div
                  key={c}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: 6,
                    padding: "4px 10px",
                    borderRadius: 8,
                    background: "var(--bg-elev-2)",
                    fontSize: 12,
                    border: "1px solid var(--line)",
                  }}
                >
                  <span>{c}</span>
                  <button
                    onClick={() => handleRemoveCountry(c)}
                    style={{
                      background: "transparent",
                      border: "none",
                      color: "var(--fg-dim)",
                      cursor: "pointer",
                      fontSize: 12,
                      padding: 0,
                    }}
                  >
                    ×
                  </button>
                </div>
              ))}
            </div>

            <div style={{ display: "flex", gap: 8, marginTop: 4 }}>
              <input
                type="text"
                placeholder="Код страны (например DE, NL, US)"
                value={newCountry}
                onChange={(e) => setNewCountry(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && handleAddCountry()}
                style={{
                  flex: 1,
                  background: "var(--bg-elev-2)",
                  border: "1px solid var(--line)",
                  borderRadius: 8,
                  padding: "8px 12px",
                  color: "var(--fg)",
                  fontSize: 12,
                }}
              />
              <button
                onClick={handleAddCountry}
                style={{
                  background: "var(--fg)",
                  color: "var(--bg)",
                  border: "none",
                  borderRadius: 8,
                  padding: "8px 14px",
                  fontSize: 12,
                  fontWeight: 600,
                  cursor: "pointer",
                }}
              >
                Добавить
              </button>
            </div>
          </div>

          {/* IP и подсети */}
          <div
            style={{
              background: "var(--bg-elev-1)",
              border: "1px solid var(--line)",
              borderRadius: 16,
              padding: 14,
              display: "flex",
              flexDirection: "column",
              gap: 10,
            }}
          >
            <div style={{ fontSize: 13, fontWeight: 600 }}>IP и подсети</div>
            <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
              {activeProfile?.allowed_ips.map((ip) => (
                <div
                  key={ip}
                  className="mono"
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: 6,
                    padding: "4px 10px",
                    borderRadius: 8,
                    background: "var(--bg-elev-2)",
                    fontSize: 11,
                    border: "1px solid var(--line)",
                  }}
                >
                  <span>{ip}</span>
                  <button
                    onClick={() => handleRemoveIp(ip)}
                    style={{
                      background: "transparent",
                      border: "none",
                      color: "var(--fg-dim)",
                      cursor: "pointer",
                      fontSize: 12,
                      padding: 0,
                    }}
                  >
                    ×
                  </button>
                </div>
              ))}
            </div>

            <div style={{ display: "flex", gap: 8, marginTop: 4 }}>
              <input
                type="text"
                placeholder="203.0.113.42 или 203.0.113.0/24"
                value={newIp}
                onChange={(e) => setNewIp(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && handleAddIp()}
                style={{
                  flex: 1,
                  background: "var(--bg-elev-2)",
                  border: "1px solid var(--line)",
                  borderRadius: 8,
                  padding: "8px 12px",
                  color: "var(--fg)",
                  fontSize: 12,
                }}
              />
              <button
                onClick={handleAddIp}
                style={{
                  background: "var(--fg)",
                  color: "var(--bg)",
                  border: "none",
                  borderRadius: 8,
                  padding: "8px 14px",
                  fontSize: 12,
                  fontWeight: 600,
                  cursor: "pointer",
                }}
              >
                Добавить
              </button>
            </div>
          </div>
        </>
      )}

      {/* ── ВКЛАДКА 4: СЕТИ (TRUSTED NETWORKS) ───────────────── */}
      {activeTab === "networks" && (
        <>
          <div>
            <h1 style={{ fontSize: 22, fontWeight: 700, margin: "0 0 4px 0", letterSpacing: "-0.02em" }}>
              Сети
            </h1>
            <div style={{ fontSize: 12, color: "var(--fg-muted)", lineHeight: 1.4 }}>
              В доверенных сетях (дом, офис) приложения работают без проверки IP. Сеть узнаётся по MAC-адресу роутера.
            </div>
          </div>

          {/* Текущая сеть */}
          <div
            style={{
              background: "var(--bg-elev-1)",
              border: "1px solid var(--line)",
              borderRadius: 16,
              padding: 14,
              display: "flex",
              flexDirection: "column",
              gap: 8,
            }}
          >
            <div style={{ fontSize: 13, fontWeight: 600 }}>Текущая сеть</div>
            <div className="mono" style={{ fontSize: 12, color: "var(--fg)" }}>
              Роутер: {currentNet?.router_mac ?? "Не определён"}
            </div>
            {currentNet?.router_ip && (
              <div className="mono" style={{ fontSize: 11, color: "var(--fg-dim)" }}>
                IP шлюза: {currentNet.router_ip} ({currentNet.interface ?? "en0"})
              </div>
            )}

            <div style={{ display: "flex", gap: 8, marginTop: 6 }}>
              <input
                type="text"
                placeholder="Название, например «Дом»"
                value={netNameInput}
                onChange={(e) => setNetNameInput(e.target.value)}
                style={{
                  flex: 1,
                  background: "var(--bg-elev-2)",
                  border: "1px solid var(--line)",
                  borderRadius: 8,
                  padding: "8px 12px",
                  color: "var(--fg)",
                  fontSize: 12,
                }}
              />
              <button
                onClick={handleTrustCurrentNetwork}
                disabled={!currentNet?.router_mac}
                style={{
                  background: currentNet?.is_trusted ? "#2ea043" : "var(--fg)",
                  color: "var(--bg)",
                  border: "none",
                  borderRadius: 8,
                  padding: "8px 14px",
                  fontSize: 12,
                  fontWeight: 600,
                  cursor: currentNet?.router_mac ? "pointer" : "default",
                  opacity: currentNet?.router_mac ? 1 : 0.5,
                }}
              >
                {currentNet?.is_trusted ? "Доверена ✓" : "Доверять этой сети"}
              </button>
            </div>
          </div>

          {/* Доверенные сети */}
          <div
            style={{
              background: "var(--bg-elev-1)",
              border: "1px solid var(--line)",
              borderRadius: 16,
              padding: 14,
              display: "flex",
              flexDirection: "column",
              gap: 8,
            }}
          >
            <div style={{ fontSize: 13, fontWeight: 600 }}>Доверенные сети</div>
            {trustedNets.length === 0 ? (
              <div style={{ fontSize: 12, color: "var(--fg-dim)", padding: "8px 0" }}>
                Доверенных сетей пока нет
              </div>
            ) : (
              <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                {trustedNets.map((t) => (
                  <div
                    key={t.mac}
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      padding: "8px 12px",
                      borderRadius: 8,
                      background: "var(--bg-elev-2)",
                      border: "1px solid var(--line)",
                    }}
                  >
                    <div>
                      <div style={{ fontSize: 13, fontWeight: 600 }}>{t.name}</div>
                      <div className="mono" style={{ fontSize: 10, color: "var(--fg-dim)" }}>
                        {t.mac}
                      </div>
                    </div>
                    <button
                      onClick={() => handleRemoveTrustedNetwork(t.mac)}
                      style={{
                        background: "transparent",
                        border: "none",
                        color: "var(--danger)",
                        cursor: "pointer",
                        fontSize: 11,
                      }}
                    >
                      Удалить
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </>
      )}
        </div>
      </div>
    </div>
  );
}
