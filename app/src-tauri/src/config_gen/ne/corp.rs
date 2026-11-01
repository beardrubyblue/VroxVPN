//! Корпоративная сеть Texstor — включается сама при подключении к узлу
//! «Texstor Corp» (только NE; inbound `in-11445-udp` в 3x-ui на Texstor):
//! Xray отправляет `10.0.1.0/24` в шлюз внутри Docker-сети
//! `dokploy-network` (compose `corp-gateway`: gost + CoreDNS), а
//! `10.8.0.53` — виртуальный адрес корпоративного DNS, который Xray
//! перенаправляет в CoreDNS. Адреса ниже менять синхронно с правилами
//! маршрутизации 3x-ui и Corefile на сервере.
//!
//! Зачем приложению знать об этом: `base_excluded_routes` всегда пускает
//! 10.0.0.0/8 мимо тоннеля (домашние сети), поэтому без этого запросы
//! к базам и сервисам Docker до сервера просто не доходят. DNS — DoH, а
//! не обычный UDP на 10.8.0.53: каждый UDP-запрос занимает отдельный
//! relay в netunnel, а на iPhone их не больше 32 (handler.go) — та же
//! причина, по которой обычный DNS туннеля тоже DoH (см.
//! PacketTunnelProvider.swift::makeDNSSettings). Имя в URL — домен, на
//! который выписан сертификат CoreDNS (сертификат панели из Traefik).

use serde_json::{json, Value};
use vrox_core::subscription::Server;

use super::routes::{keep_in_tunnel, ExcludedRoutes};

/// Внутренняя сеть Docker на Texstor и виртуальный адрес DNS.
const CORP_SUBNETS: [&str; 2] = ["10.0.1.0/24", "10.8.0.53/32"];
const CORP_DNS_SERVER: &str = "10.8.0.53";
const CORP_DNS_URL: &str = "https://panel.vroxory.com/dns-query";

/// Адрес узла «Texstor Corp» из подписки (inbound `in-11445-udp`).
const CORP_NODE_HOST: &str = "186.246.3.115";
const CORP_NODE_PORT: u16 = 11445;

/// Корпоративные настройки имеют смысл только на узле Texstor Corp:
/// `10.8.0.53` и `10.0.1.0/24` существуют лишь за его Xray. Первая версия
/// включала их ручным тумблером на любом узле — на NL/DE DNS уходил в
/// пустоту и пропадал весь интернет; тумблер убран, режим определяется
/// узлом.
pub fn is_corp_node(server: &Server) -> bool {
    server.host == CORP_NODE_HOST && server.port == CORP_NODE_PORT
}

/// Пустить корпоративные подсети в тоннель и переключить DNS тоннеля на
/// корпоративный: `dnsServers`/`dnsURL` читает расширение
/// (PacketTunnelProvider.swift), Go эти поля игнорирует.
pub fn apply_corp_network(excluded: &mut ExcludedRoutes, provider_config: &mut Value) {
    keep_in_tunnel(excluded, &CORP_SUBNETS);
    provider_config["dnsServers"] = json!([CORP_DNS_SERVER]);
    provider_config["dnsURL"] = CORP_DNS_URL.into();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corp_network_keeps_docker_subnet_and_sets_dns() {
        let mut excluded = ExcludedRoutes {
            ipv4: ["192.168.0.0/16", "10.0.0.0/8", "172.16.0.0/12", "186.246.3.115/32"].map(String::from).to_vec(),
            ipv6: vec![],
        };
        let mut config = json!({ "server": "186.246.3.115:11445" });
        apply_corp_network(&mut excluded, &mut config);

        assert_eq!(excluded.ipv4, vec!["192.168.0.0/16", "172.16.0.0/12", "186.246.3.115/32"]);
        assert_eq!(config["dnsServers"][0], "10.8.0.53");
        assert_eq!(config["dnsURL"], "https://panel.vroxory.com/dns-query");
        assert_eq!(config["server"], "186.246.3.115:11445");
    }

    #[test]
    fn only_texstor_corp_node_is_corporate() {
        let mut server = Server { host: "186.246.3.115".into(), port: 11445, ..Default::default() };
        assert!(is_corp_node(&server));
        server.port = 10443; // NL через тот же релей
        assert!(!is_corp_node(&server));
    }
}
