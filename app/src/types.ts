export interface ConnectionStatus {
  connected: boolean;
  server_name: string | null;
}

// Детальная разбивка памяти тоннеля — только macOS/iOS (см.
// engine::MemoryDebug в Rust). Поля зеркалят netunnel.go::GetStats.
export interface MemoryDebug {
  heap_in_use: number;
  heap_sys: number;
  goroutines: number;
  tcp_relays: number;
  udp_relays: number;
  registry_size: number;
  avail_mem: number;
  // только WireGuard: секунд с последнего рукопожатия (-1 — не было) и
  // последняя ошибка устройства
  handshake_age_sec?: number;
  wg_error?: string;
}

export interface TrafficTotals {
  upload_bytes: number;
  download_bytes: number;
  memory_bytes: number;
  debug?: MemoryDebug;
}

export interface TrafficDisplay {
  upSpeed: number;
  downSpeed: number;
  totalUp: number;
  totalDown: number;
}

export interface Server {
  name: string;
  host: string;
  port: number;
  password: string;
  sni: string;
  insecure: boolean;
  obfs: string;
  obfs_password: string;
  pin_sha256: string;
  quic: Record<string, unknown>;
  raw_uri: string;
  // Протокол: "hysteria2" | "wireguard" | "amneziawg" | "vless" | "tuic" | "masque"
  protocol?: string;
  // Есть — WireGuard/AmneziaWG-узел (.conf), нет — hysteria2. UI нужны
  // только параметры маскировки (есть — это AmneziaWG).
  wireguard?: { obfuscation?: Record<string, string> };
  // Есть — узел добавлен вручную (Rust manual/, группа «Added manually»),
  // это id для переименования/удаления; нет — узел из подписки.
  manual_id?: string;
}

export interface PingResult {
  name: string;
  latency_ms: number | null;
  error: string | null;
}

export interface SubscriptionMeta {
  url: string;
  name: string;
}

// Subscription-Userinfo от сервера подписки (байты и unix-время в
// секундах); 0 — поле не прислано.
export interface SubscriptionUsage {
  upload: number;
  download: number;
  total: number;
  expire: number;
}

// Ответ Rust-команды fetch_subscription (subscription.rs::SubscriptionData).
export interface SubscriptionData {
  servers: Server[];
  userinfo: { fields: Record<string, number> };
}

// Запись кеша узлов подписки (subscription_cache.rs): последний удачный
// ответ, updated_at — unix-время в мс.
export interface CachedSubscription extends SubscriptionData {
  updated_at: number;
}

export interface Subscription extends SubscriptionMeta {
  servers: Server[];
  pings: Record<string, PingResult>;
  usage: SubscriptionUsage | null;
  updatedAt: number | null;
  pinging: boolean;
  refreshing: boolean;
  error: string;
}

export interface Settings {
  subscriptions?: SubscriptionMeta[];
  last_selected_server: string;
  ru_bypass_enabled: boolean;
  kill_switch_enabled: boolean;
  dpi_desync_enabled?: boolean;
}

// День истории трафика (Rust traffic_history::DayTraffic, файл пишет
// расширение на iOS / Rust на Linux). date — локальная YYYY-MM-DD.
export interface DayTraffic {
  date: string;
  upload: number;
  download: number;
}

export interface UpdateCheck {
  current: string;
  latest: string;
  update_available: boolean;
  download_url: string;
  changelog: string;
  sha256: string;
  auto_installable: boolean;
}

export interface UpdateInfo {
  version: string;
  notes: string;
  downloadUrl: string;
  sha256: string;
  autoInstallable: boolean;
}

// Всплывающее уведомление (components/toast): text — заголовок, detail —
// необязательная строка пояснения; isLeaving — идёт анимация ухода.
export interface Toast {
  id: number;
  text: string;
  kind: "error" | "info";
  detail?: string;
  isLeaving: boolean;
}

export interface LogEntry {
  time: string;
  level: string; // "INFO" | "WARN" | "ERROR" | "ROUTE" | "DESYNC" | "DNS" | "DIAL"
  msg: string;
}

export interface IpSourceDetail {
  name: string;
  ip: string | null;
  country_code: string | null;
  country_name: string | null;
  flag: string | null;
  matches_consensus: boolean;
  status: string; // "ok" | "mismatch" | "error"
}

export interface IpConsensusResult {
  consensus_ip: string | null;
  country_code: string | null;
  country_name: string | null;
  city: string | null;
  flag: string;
  timezone: string | null;
  service_responses: Record<string, string>;
  sources?: IpSourceDetail[];
  is_consistent: boolean;
}

export interface Ipv6Result {
  ip: string | null;
  country_code: string | null;
  flag: string | null;
  status: string; // "ok" | "leaking" | "disabled"
}

export interface DnsAuditResult {
  dns_ip: string | null;
  geo: string | null;
  country_code: string | null;
  matches_exit: boolean;
}

export interface TimezoneResult {
  client_timezone: string;
  ip_timezone: string | null;
  matches: boolean;
  warning: string | null;
}

export interface AiRouteResult {
  service: string;
  url: string;
  ip: string | null;
  loc: string | null;
  flag?: string | null;
  status: string; // "ok" | "error" | "blocked"
}

export interface DirectAppsAuditResult {
  system_proxy_set: boolean;
  details: string;
}

export interface SecurityAuditReport {
  ipv4: IpConsensusResult;
  ipv6: Ipv6Result;
  dns: DnsAuditResult;
  timezone: TimezoneResult;
  ai_routes: AiRouteResult[];
  direct_apps: DirectAppsAuditResult;
  overall_status: string; // "secure" | "warning" | "leak"
  checked_at: number;
}

export interface ProtectedAppItem {
  id: string;
  name: string;
  category: string;
  process_patterns: string[];
  enabled: boolean;
  is_running: boolean;
  is_frozen: boolean;
}

export interface CurrentNetworkInfo {
  router_mac: string | null;
  router_ip: string | null;
  interface: string | null;
  is_trusted: boolean;
  trusted_name: string | null;
}

export interface TrustedNetworkItem {
  mac: string;
  name: string;
  added_at: number;
}

export interface RuleProfile {
  name: string;
  allowed_countries: string[];
  allowed_ips: string[];
}

export interface AllowedRulesState {
  active_profile: string;
  profiles: RuleProfile[];
}


