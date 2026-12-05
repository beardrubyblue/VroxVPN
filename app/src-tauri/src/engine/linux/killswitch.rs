//! Kill switch — nftables-таблица с `policy drop` на output, пропускающая
//! только TUN/loopback/локальные сети/сам VPN-сервер.

use std::net::{IpAddr, SocketAddr, ToSocketAddrs};

use super::TUN_IFACE;

const KILLSWITCH_TABLE: &str = "vroxory_killswitch";

/// Резолвит host сервера в один IPv4-литерал для kill switch-правила —
/// порт core/kill_switch.py::_safe_server_ip. Непроверенная строка из
/// подписки никогда не должна попадать прямо в текст nft-правил,
/// выполняемых от root, поэтому при неудаче резолва возвращаем
/// заведомо нерабочий адрес, а не исходную строку.
fn safe_server_ip(host: &str) -> String {
    if let Ok(ip) = host.parse::<IpAddr>() {
        if ip.is_ipv4() {
            return ip.to_string();
        }
    }
    if let Ok(addrs) = format!("{host}:0").to_socket_addrs() {
        for addr in addrs {
            if let SocketAddr::V4(a) = addr {
                return a.ip().to_string();
            }
        }
    }
    "0.0.0.0/32".to_string()
}

/// Правила устанавливает помощник в пределах авторизованной сессии.
pub(super) fn rules(server: &vrox_core::subscription::Server) -> String {
    if let Some(policy) = crate::config_gen::routing_policy(server) {
        let (ipv4, ipv6) = policy.routes(true);
        let ipv4 = ipv4.join(", ");
        let ipv6 = ipv6.join(", ");
        return format!(
            "table inet {KILLSWITCH_TABLE} {{
    chain output {{
        type filter hook output priority 0; policy accept;
        oifname \"lo\" accept
        oifname != \"{TUN_IFACE}\" ip daddr {{ {ipv4} }} drop
        oifname != \"{TUN_IFACE}\" ip6 daddr {{ {ipv6} }} drop
    }}
}}
"
        );
    }
    let ip = safe_server_ip(&server.host);
    format!(
        "table inet {KILLSWITCH_TABLE} {{
    chain output {{
        type filter hook output priority 0; policy drop;
        oifname \"lo\" accept
        oifname \"{TUN_IFACE}\" accept
        ip daddr {ip} accept
        ip daddr 192.168.0.0/16 accept
        ip daddr 10.0.0.0/8 accept
        ip daddr 172.16.0.0/12 accept
    }}
}}
"
    )
}
