//! NetworkExtension (iOS) и Android VpnService: конфиг не файлом, а JSON
//! в памяти + исключённые маршруты, которые выставляет нативная сторона.

mod routes;

use vrox_core::config_gen::resolve_server_addresses;
use vrox_core::subscription::Server;

pub use routes::{generate_excluded_routes, keep_in_tunnel, ExcludedRoutes};

/// JSON-вариант конфига для NE-пути — те же поля, что
/// `netunnel.Config` (packaging/hysteria2-patch/netunnel/netunnel.go)
/// ожидает в своём JSON, и то же подмножество, что строит `generate_config`
/// для YAML на Linux, БЕЗ `tun.route`/`directDomains` (это теперь
/// `generate_excluded_routes` в routes.rs, не часть конфига hysteria2-клиента)
/// и БЕЗ `quic` (в `netunnel.Config` его пока нет — см. doc-комментарий
/// в netunnel.go про time.Duration-поля, которые не парсятся так же
/// просто из JSON, как из YAML через mapstructure).
///
/// Не пишет на диск — под NE конфиг уходит в `NETunnelProviderProtocol.
/// providerConfiguration` в памяти, не файлом.
///
/// `#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android"))]` — см. комментарий у
/// `ExcludedRoutes` в routes.rs, та же причина.
pub fn generate_provider_config_json(server: &Server) -> serde_json::Value {
    let sni = if server.sni.is_empty() {
        server.host.clone()
    } else {
        server.sni.clone()
    };

    // Резолвим host в IP здесь, а не передаём hostname в netunnel —
    // подтверждено вживую: DNS-резолвинг ВНУТРИ песочницы расширения
    // (App Sandbox) виснет на ~30с и проваливается ("no such host"),
    // судя по всему из-за includeAllNetworks — система начинает
    // захватывать трафик расширения ещё до того, как сам тоннель
    // поднялся, и его собственный DNS-запрос не проходит. SNI остаётся
    // оригинальным hostname (нужен для TLS, не для самого socket-адреса).
    let (server_ipv4, _server_ipv6) = resolve_server_addresses(&server.host);
    let server_addr = server_ipv4
        .into_iter()
        .next()
        .unwrap_or_else(|| server.host.clone());

    let proto = server.resolved_protocol();
    if proto == "vless" {
        let vless = server.vless.as_ref().cloned().unwrap_or_default();
        return serde_json::json!({
            "protocol": "vless",
            "server": format!("{}:{}", server_addr, server.port),
            "uuid": vless.uuid,
            "flow": vless.flow,
            "security": vless.security,
            "sni": sni,
            "pbk": vless.pbk,
            "sid": vless.sid,
            "fp": vless.fp,
            "spx": vless.spx,
            "transport": vless.transport,
            "path": vless.path,
            "host": vless.host_header,
            "inet4Addr": "100.100.100.101/30",
            "inet6Addr": "2001::ffff:ffff:ffff:fff1/126",
            "mtu": 1500,
        });
    }
    if proto == "tuic" {
        let tuic = server.tuic.as_ref().cloned().unwrap_or_default();
        return serde_json::json!({
            "protocol": "tuic",
            "server": format!("{}:{}", server_addr, server.port),
            "uuid": tuic.uuid,
            "password": tuic.password,
            "congestionControl": tuic.congestion_control,
            "udpRelayMode": tuic.udp_relay_mode,
            "alpn": tuic.alpn,
            "sni": sni,
            "disableSni": tuic.disable_sni,
            "zeroRttHandshake": tuic.zero_rtt_handshake,
            "inet4Addr": "100.100.100.101/30",
            "inet6Addr": "2001::ffff:ffff:ffff:fff1/126",
            "mtu": 1500,
        });
    }
    if proto == "masque" {
        let masque = server.masque.as_ref().cloned().unwrap_or_default();
        return serde_json::json!({
            "protocol": "masque",
            "server": format!("{}:{}", server_addr, server.port),
            "uriTemplate": masque.uri_template,
            "authToken": masque.auth_token,
            "alpn": masque.alpn,
            "sni": sni,
            "inet4Addr": "100.100.100.101/30",
            "inet6Addr": "2001::ffff:ffff:ffff:fff1/126",
            "mtu": 1500,
        });
    }

    // bandwidth НЕ задаём (как и в YAML, см. vrox-core config_gen/yaml.rs):
    // заявленный Rx переводит сервер hysteria2 на Brutal с потолком ровно
    // в эту цифру — тут стояло 25 mbps на iOS и 100 на macOS, и скорость
    // упиралась в ~60-70 Мбит/с против 250-300 у Happ на той же подписке.
    // Исходно 25 mbps ставили против jetsam-килла расширения (~50МБ, см.
    // коммит 194efda), но память на приём ограничивают не bandwidth, а
    // QUIC receive windows (netunnel/quic_flow_control.go) — сервер не может
    // держать в полёте больше окна при любом congestion control.
    let mut config = serde_json::json!({
        "protocol": "hysteria2",
        "server": format!("{}:{}", server_addr, server.port),
        "auth": server.password,
        "sni": sni,
        "insecure": server.insecure,
        "pinSHA256": server.pin_sha256,
        "obfs": {
            "type": server.obfs,
            "salamander": { "password": server.obfs_password },
        },
        "inet4Addr": "100.100.100.101/30",
        "inet6Addr": "2001::ffff:ffff:ffff:fff1/126",
        "mtu": 1500,
    });
    if let Some(policy) = super::routing_policy(server) {
        let (ipv4, ipv6) = policy.routes(true);
        config["routing"] = policy.engine_config(true);
        config["ipv4Routes"] = serde_json::json!(ipv4);
        config["ipv6Routes"] = serde_json::json!(ipv6);
        config["dnsServers"] = serde_json::json!([vrox_core::config_gen::ROUTING_DNS]);
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_server() -> Server {
        Server {
            name: "test".into(),
            host: "vpn.example.com".into(),
            port: 443,
            password: "secret".into(),
            sni: String::new(),
            insecure: false,
            obfs: "salamander".into(),
            obfs_password: "obfspw".into(),
            pin_sha256: "AA:BB".into(),
            protocol: "hysteria2".into(),
            ..Server::default()
        }
    }

    /// Поля и их имена должны буква-в-букву совпадать с json-тегами
    /// `netunnel.Config` (packaging/hysteria2-patch/netunnel/netunnel.go)
    /// — несовпадение здесь не поймает ни одна из сторон по отдельности
    /// (Go и Rust компилируются и тестируются независимо).
    #[test]
    fn provider_config_json_matches_netunnel_config_shape() {
        let server = test_server();
        let json = generate_provider_config_json(&server);

        assert_eq!(json["server"], "vpn.example.com:443");
        assert_eq!(json["auth"], "secret");
        assert_eq!(json["sni"], "vpn.example.com"); // sni пуст -> fallback на host
        assert_eq!(json["insecure"], false);
        assert_eq!(json["pinSHA256"], "AA:BB");
        assert_eq!(json["obfs"]["type"], "salamander");
        assert_eq!(json["obfs"]["salamander"]["password"], "obfspw");
        assert!(json.get("bandwidth").is_none());
        assert!(json["inet4Addr"].is_string());
        assert!(json["mtu"].is_number());
    }
}
