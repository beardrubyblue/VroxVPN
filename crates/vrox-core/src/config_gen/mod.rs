//! Генерация конфига hysteria2 для TUN-режима — порт core/config_gen.py
//! (ветка main) на Rust. Здесь общая часть клиента (Linux) и шлюза:
//! YAML целиком и исключения из тоннеля. Куда писать файл и NE-варианты
//! (JSON, excludedRoutes) решает приложение.

mod yaml;

use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs};

use crate::subscription::Server;

pub use yaml::generate_yaml;

/// Имя TUN-интерфейса hysteria2 — его же ждут nftables-правила шлюза.
pub const TUN_NAME: &str = "tun-vroxory";

/// Списки RU-обхода (`bypass::load_*`), уже прочитанные с диска.
#[derive(Default)]
pub struct RuBypass {
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
    pub domains: Vec<String>,
}

/// Приватные диапазоны и IP самого сервера — то, что не идёт в тоннель
/// никогда, независимо от RU-обхода. Для шлюза это ещё и его LAN: ответы
/// клиентам уходят напрямую, а не в тоннель.
pub fn base_excluded_routes(server: &Server) -> (Vec<String>, Vec<String>) {
    let (server_ipv4, server_ipv6) = resolve_server_addresses(&server.host);

    let mut ipv4: Vec<String> = vec![
        "192.168.0.0/16".into(),
        "10.0.0.0/8".into(),
        "172.16.0.0/12".into(),
        "127.0.0.0/8".into(),
    ];
    ipv4.extend(server_ipv4.iter().map(|ip| format!("{ip}/32")));

    let mut ipv6: Vec<String> = vec!["fc00::/7".into(), "fe80::/10".into()];
    ipv6.extend(server_ipv6.iter().map(|ip| format!("{ip}/128")));

    (ipv4, ipv6)
}

/// Вернуть в тоннель адреса из исключённых частных диапазонов: убирает из
/// `ipv4_exclude` каждый диапазон, в который попадает хотя бы один из
/// `addresses` (CIDR или голый IP). Исключение 10.0.0.0/8 и т.п. пропадает
/// целиком — точечно вырезать подсеть ни NE, ни sing-tun не умеют, а
/// прямой доступ к домашней сети на iOS/Android сохраняют их собственные
/// исключения локальной сети. Нужно подсети WireGuard-интерфейса и
/// корпоративной сети Texstor (обе внутри 10.0.0.0/8).
pub fn keep_in_tunnel(ipv4_exclude: &mut Vec<String>, addresses: &[impl AsRef<str>]) {
    let kept: Vec<u32> = addresses
        .iter()
        .filter_map(|address| parse_ipv4_cidr(address.as_ref()).map(|(ip, _)| ip))
        .collect();
    ipv4_exclude.retain(|range| match parse_ipv4_cidr(range) {
        Some((network, mask)) => !kept.iter().any(|ip| ip & mask == network & mask),
        None => true,
    });
}

/// Разбор IPv4 CIDR «10.8.0.14/24» → (адрес, маска); без префикса — /32.
fn parse_ipv4_cidr(cidr: &str) -> Option<(u32, u32)> {
    let (address, prefix) = cidr.split_once('/').unwrap_or((cidr, "32"));
    let address = u32::from(address.trim().parse::<Ipv4Addr>().ok()?);
    let prefix = prefix.trim().parse::<u32>().ok().filter(|prefix| *prefix <= 32)?;
    let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
    Some((address, mask))
}

/// Резолвит host в IPv4/IPv6 адреса — нужны для exclude-маршрутов, иначе
/// пакеты к самому VPN-серверу уйдут в TUN и получится routing loop.
pub fn resolve_server_addresses(host: &str) -> (Vec<String>, Vec<String>) {
    let mut ipv4 = Vec::new();
    let mut ipv6 = Vec::new();
    if let Ok(addrs) = format!("{host}:0").to_socket_addrs() {
        for addr in addrs {
            match addr {
                SocketAddr::V4(a) => {
                    let ip = a.ip().to_string();
                    if !ipv4.contains(&ip) {
                        ipv4.push(ip);
                    }
                }
                SocketAddr::V6(a) => {
                    let ip = a.ip().to_string();
                    if !ipv6.contains(&ip) {
                        ipv6.push(ip);
                    }
                }
            }
        }
    }
    (ipv4, ipv6)
}

#[cfg(test)]
mod tests {
    #[test]
    fn keep_in_tunnel_drops_ranges_containing_kept_addresses() {
        let mut excluded = ["192.168.0.0/16", "10.0.0.0/8", "172.16.0.0/12", "203.0.113.5/32"]
            .map(String::from)
            .to_vec();
        super::keep_in_tunnel(&mut excluded, &["10.0.1.0/24", "10.8.0.53"]);
        assert_eq!(excluded, vec!["192.168.0.0/16", "172.16.0.0/12", "203.0.113.5/32"]);
    }
}
