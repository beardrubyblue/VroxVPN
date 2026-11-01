//! Корпоративная сеть Texstor — включается сама при подключении к узлу
//! «Texstor Corp» (inbound `in-11445-udp` в 3x-ui на Texstor), одинаково
//! на iOS/macOS, Android и Linux: Xray отправляет `10.0.1.0/24` в шлюз
//! внутри Docker-сети `dokploy-network` (compose `corp-gateway`: gost +
//! CoreDNS), а `10.8.0.53` — виртуальный адрес корпоративного DNS, который
//! Xray перенаправляет в CoreDNS (порт 53 — обычный DNS, 443 — DoH).
//! Адреса ниже менять синхронно с маршрутизацией 3x-ui, Corefile на
//! сервере и командой `corp-dns` в resources/privileged_helper.sh.
//!
//! Зачем приложению знать об этом: `base_excluded_routes` всегда пускает
//! 10.0.0.0/8 мимо тоннеля (домашние сети), поэтому без этого запросы к
//! базам и сервисам Docker до сервера просто не доходят. DNS по платформам:
//! - iOS/macOS — DoH (`CORP_DNS_URL`): обычный UDP-DNS занимает по relay на
//!   запрос, а на iPhone их не больше 32 (handler.go) — та же причина, по
//!   которой и обычный DNS тоннеля там DoH;
//! - Android — обычный DNS на `CORP_DNS_SERVER` (VpnService не умеет DoH,
//!   а лимита на relay у процесса приложения нет);
//! - Linux — split DNS через systemd-resolved: только корпоративные домены
//!   на `CORP_DNS_SERVER` (helper `corp-dns`), остальное как раньше.
//!
//! Первая версия включала режим ручным тумблером на любом узле — на NL/DE
//! DNS уходил на 10.8.0.53, которого там нет, и пропадал весь интернет;
//! тумблер убран, режим определяется узлом.

use vrox_core::subscription::Server;

/// Внутренняя сеть Docker на Texstor и виртуальный адрес DNS.
pub const CORP_SUBNETS: [&str; 2] = ["10.0.1.0/24", "10.8.0.53/32"];
pub const CORP_DNS_SERVER: &str = "10.8.0.53";
/// Имя в URL — домен, на который выписан сертификат CoreDNS (панели).
#[cfg(any(target_os = "macos", target_os = "ios"))]
const CORP_DNS_URL: &str = "https://panel.vroxory.com/dns-query";

/// Адрес узла «Texstor Corp» из подписки.
const CORP_NODE_HOST: &str = "186.246.3.115";
const CORP_NODE_PORT: u16 = 11445;

/// `10.8.0.53` и `10.0.1.0/24` существуют только за Xray этого узла.
pub fn is_corp_node(server: &Server) -> bool {
    server.host == CORP_NODE_HOST && server.port == CORP_NODE_PORT
}

/// iOS/macOS: корпоративные подсети в тоннель и DoH на корпоративный DNS —
/// `dnsServers`/`dnsURL` читает расширение (PacketTunnelProvider.swift),
/// Go эти поля игнорирует.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn apply_corp_network(excluded: &mut super::ExcludedRoutes, provider_config: &mut serde_json::Value) {
    super::keep_in_tunnel(excluded, &CORP_SUBNETS);
    provider_config["dnsServers"] = serde_json::json!([CORP_DNS_SERVER]);
    provider_config["dnsURL"] = CORP_DNS_URL.into();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_texstor_corp_node_is_corporate() {
        let mut server = Server { host: "186.246.3.115".into(), port: 11445, ..Default::default() };
        assert!(is_corp_node(&server));
        server.port = 10443; // NL через тот же релей
        assert!(!is_corp_node(&server));
    }

    #[cfg(any(target_os = "macos", target_os = "ios"))]
    #[test]
    fn corp_network_keeps_docker_subnet_and_sets_dns() {
        let mut excluded = crate::config_gen::ExcludedRoutes {
            ipv4: ["192.168.0.0/16", "10.0.0.0/8", "172.16.0.0/12", "186.246.3.115/32"].map(String::from).to_vec(),
            ipv6: vec![],
        };
        let mut config = serde_json::json!({ "server": "186.246.3.115:11445" });
        apply_corp_network(&mut excluded, &mut config);

        assert_eq!(excluded.ipv4, vec!["192.168.0.0/16", "172.16.0.0/12", "186.246.3.115/32"]);
        assert_eq!(config["dnsServers"][0], "10.8.0.53");
        assert_eq!(config["dnsURL"], "https://panel.vroxory.com/dns-query");
    }
}
