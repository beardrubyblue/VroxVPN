//! Загрузка и парсинг подписки (hysteria2 и AmneziaWG `vpn://` из
//! 3x-ui) — порт core/subscription.py (ветка main) на Rust.

mod uri;

use std::collections::HashMap;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

pub use uri::parse_hysteria2_uri;

use crate::wireguard::{conf_from_vpn_link, server_from_conf, VPN_LINK_PREFIX};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Server {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub password: String,
    pub sni: String,
    pub insecure: bool,
    pub obfs: String,
    pub obfs_password: String,
    pub pin_sha256: String,
    pub quic: HashMap<String, JsonValue>,
    pub raw_uri: String,
    /// Есть — WireGuard/AmneziaWG-узел (импортированный .conf, см.
    /// wireguard/), нет — hysteria2 из подписки. Остальные поля у
    /// WireGuard-узла пустые, кроме name/host/port/raw_uri.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wireguard: Option<crate::wireguard::WireGuardProfile>,
    /// Есть — узел добавлен вручную (manual/: ссылка hysteria2:// или
    /// .conf WireGuard), это id записи для переименования/удаления; нет —
    /// узел из подписки.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct UserInfo {
    pub fields: HashMap<String, i64>,
}

/// Ответ `fetch_subscription` фронтенду: серверы + `Subscription-Userinfo`
/// (upload/download/total/expire). Раньше userinfo парсился и
/// выбрасывался — теперь он нужен для строки трафика/срока в заголовке
/// группы подписки на экране Nodes.
#[derive(Serialize, Clone, Debug)]
pub struct SubscriptionData {
    pub servers: Vec<Server>,
    pub userinfo: UserInfo,
}

pub async fn fetch_subscription(url: &str, timeout_secs: u64) -> Result<(Vec<Server>, UserInfo), String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client.get(url).send().await.map_err(|e| e.to_string())?;
    let resp = resp.error_for_status().map_err(|e| e.to_string())?;

    let userinfo = resp
        .headers()
        .get("Subscription-Userinfo")
        .and_then(|v| v.to_str().ok())
        .map(parse_userinfo)
        .unwrap_or_default();

    let mut text = resp.text().await.map_err(|e| e.to_string())?;
    text = text.trim().to_string();

    if !text.starts_with("hysteria2://") && !text.starts_with(VPN_LINK_PREFIX) {
        text = try_base64_decode(&text);
    }

    let servers = text.lines().map(str::trim).filter_map(parse_line).collect();
    Ok((servers, userinfo))
}

/// Строка подписки → узел: `hysteria2://` или `vpn://` (AmneziaWG из
/// 3x-ui, см. wireguard/vpn_link.rs). Остальные протоколы 3x-ui (vless,
/// vmess…) не поддерживаем — пропускаем молча, как раньше.
fn parse_line(line: &str) -> Option<Server> {
    if line.starts_with("hysteria2://") {
        return parse_hysteria2_uri(line).ok();
    }
    if !line.starts_with(VPN_LINK_PREFIX) {
        return None;
    }
    let mut server = conf_from_vpn_link(line).and_then(|conf| server_from_conf(&conf)).ok()?;
    if server.name.is_empty() {
        server.name = server.host.clone();
    }
    // raw_uri уникален — по нему строится ключ строки в UI
    server.raw_uri = line.to_string();
    Some(server)
}

fn parse_userinfo(header_value: &str) -> UserInfo {
    let mut fields = HashMap::new();
    for part in header_value.split(';') {
        let part = part.trim();
        if let Some((key, value)) = part.split_once('=') {
            if let Ok(n) = value.trim().parse::<i64>() {
                fields.insert(key.trim().to_string(), n);
            }
        }
    }
    UserInfo { fields }
}

fn try_base64_decode(text: &str) -> String {
    let mut padded = text.to_string();
    while !padded.len().is_multiple_of(4) {
        padded.push('=');
    }
    match STANDARD.decode(&padded) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).to_string(),
        Err(_) => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_line;
    use base64::Engine as _;

    #[test]
    fn parses_vpn_link_lines_and_skips_unknown() {
        let conf = "[Interface]\nPrivateKey = cHJpdg==\nAddress = 10.8.1.2/32\n\
                    [Peer]\nPublicKey = cHVi\nAllowedIPs = 0.0.0.0/0\nEndpoint = 192.0.2.1:16327";
        let line = format!("vpn://{}", base64::engine::general_purpose::STANDARD.encode(conf));
        let server = parse_line(&line).unwrap();
        assert!(server.wireguard.is_some());
        assert_eq!(server.name, "192.0.2.1"); // без комментария в .conf — хост
        assert_eq!(server.raw_uri, line);
        assert!(parse_line("vless://uuid@host:443").is_none());
    }
}
