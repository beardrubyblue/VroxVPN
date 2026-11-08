import { useState } from "react";
import type { SecurityAuditReport } from "@/types";

interface SecurityScreenProps {
  report: SecurityAuditReport | null;
  loading: boolean;
  onRefresh: () => void;
}

export function SecurityScreen({ report, loading, onRefresh }: SecurityScreenProps) {
  const [showIpDetails, setShowIpDetails] = useState(false);

  const ipv4 = report?.ipv4;
  const ipv6 = report?.ipv6;
  const dns = report?.dns;
  const timezone = report?.timezone;
  const aiRoutes = report?.ai_routes ?? [];
  const directApps = report?.direct_apps;

  const isWarning = report?.overall_status === "warning";
  const isLeak = report?.overall_status === "leak";

  const bannerColor = isLeak ? "var(--danger)" : isWarning ? "#e3a932" : "#2ea043";
  const bannerTitle = isLeak
    ? "Обнаружена утечка"
    : isWarning
      ? "Есть на что посмотреть"
      : "Всё чисто и защищено";

  const checkedTimeStr = report?.checked_at
    ? new Date(report.checked_at * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" })
    : "--:--:--";

  return (
    <div
      style={{
        flex: 1,
        overflowY: "auto",
        padding: "calc(env(safe-area-inset-top, 0px) + 20px) 16px 40px",
        display: "flex",
        flexDirection: "column",
        gap: 16,
        color: "var(--fg)",
      }}
    >
      <div>
        <h1 style={{ fontSize: 24, fontWeight: 700, margin: "0 0 6px 0", letterSpacing: "-0.02em" }}>
          Проверка
        </h1>
        <div style={{ fontSize: 13, color: "var(--fg-muted)", lineHeight: 1.4 }}>
          Глубокая проверка: мульти-сервисный IP, IPv6, DNS, часовой пояс и маршруты к ИИ-ассистентам.
        </div>
      </div>

      {/* Верхний сводный баннер */}
      <div
        style={{
          background: "var(--bg-elev-1)",
          border: `1px solid var(--line)`,
          borderRadius: 16,
          padding: 16,
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: 12,
        }}
      >
        <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
          <div
            style={{
              width: 38,
              height: 38,
              borderRadius: "50%",
              background: `${bannerColor}20`,
              color: bannerColor,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              fontSize: 18,
              fontWeight: 700,
            }}
          >
            {isLeak ? "!" : isWarning ? "*" : "✓"}
          </div>
          <div>
            <div style={{ fontSize: 15, fontWeight: 600, color: "var(--fg)" }}>{bannerTitle}</div>
            <div className="mono" style={{ fontSize: 11, color: "var(--fg-dim)", marginTop: 2 }}>
              Проверено в {checkedTimeStr}
            </div>
          </div>
        </div>

        <button
          onClick={onRefresh}
          disabled={loading}
          style={{
            padding: "8px 14px",
            borderRadius: 10,
            border: "1px solid var(--line-strong)",
            background: "var(--bg-elev-2)",
            color: "var(--fg)",
            fontSize: 12,
            fontWeight: 500,
            cursor: loading ? "wait" : "pointer",
            opacity: loading ? 0.6 : 1,
            transition: "all 0.2s",
          }}
        >
          {loading ? "Проверка..." : "Проверить ещё раз"}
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
              <span style={{ color: ipv4?.is_consistent ? "#2ea043" : "#e3a932" }}>
                {ipv4?.is_consistent ? "✓" : "!"}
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
              {showIpDetails ? "скрыть ответы" : "ответы 5 сервисов"}
            </button>
          </div>
          <div className="mono" style={{ fontSize: 13, fontWeight: 600, marginTop: 4 }}>
            {ipv4?.consensus_ip ?? "Определяется..."} {ipv4?.flag} {ipv4?.country_name ?? ipv4?.country_code}
          </div>
          <div style={{ fontSize: 12, color: "var(--fg-muted)", marginTop: 2 }}>
            {ipv4?.is_consistent
              ? "Все независимые сервисы видят один и тот же адрес."
              : "Сервисы проверки видят разные адреса (признак раздельной маршрутизации)."}
          </div>
          {showIpDetails && ipv4?.service_responses && (
            <div
              style={{
                marginTop: 8,
                padding: 10,
                borderRadius: 8,
                background: "var(--bg-elev-2)",
                fontSize: 11,
                fontFamily: "var(--font-mono)",
                display: "flex",
                flexDirection: "column",
                gap: 4,
              }}
            >
              {Object.entries(ipv4.service_responses).map(([k, v]) => (
                <div key={k} style={{ display: "flex", justifyContent: "space-between" }}>
                  <span style={{ color: "var(--fg-dim)" }}>{k}:</span>
                  <span>{v}</span>
                </div>
              ))}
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
            {directApps?.details ?? "Системный прокси не задан — весь трафик идёт через адаптер vrox.vpn."}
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
              ? "DNS-сервер находится в той же стране, что и выходной IP."
              : "DNS утечка: DNS-запросы идут через сторонний или провайдерский сервер!"}
          </div>
        </div>

        {/* Часовой пояс */}
        <div style={{ padding: 14, borderBottom: "1px solid var(--line)" }}>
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

        {/* Маршрут до ИИ-сервисов */}
        <div style={{ padding: 14 }}>
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <span style={{ color: aiRoutes.every((r) => r.status === "ok") ? "#2ea043" : "#e3a932" }}>
              {aiRoutes.every((r) => r.status === "ok") ? "✓" : "!"}
            </span>
            <span style={{ fontSize: 13, fontWeight: 600 }}>Маршрут до ИИ-сервисов</span>
          </div>
          <div style={{ fontSize: 12, color: "var(--fg-muted)", marginTop: 4 }}>
            Проверка прямого ответа эндпоинтов Claude, ChatGPT, OpenAI и Perplexity:
          </div>
          <div style={{ display: "flex", flexWrap: "wrap", gap: 6, marginTop: 8 }}>
            {aiRoutes.map((r) => (
              <div
                key={r.service}
                style={{
                  padding: "4px 8px",
                  borderRadius: 6,
                  background: "var(--bg-elev-2)",
                  fontSize: 11,
                  display: "flex",
                  alignItems: "center",
                  gap: 6,
                }}
              >
                <span className="mono" style={{ fontWeight: 600 }}>{r.service}</span>
                <span
                  style={{
                    color: r.status === "ok" ? "#2ea043" : r.status === "blocked" ? "var(--danger)" : "var(--fg-dim)",
                    fontWeight: 600,
                  }}
                >
                  {r.loc ? `${r.loc}` : r.status}
                </span>
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
