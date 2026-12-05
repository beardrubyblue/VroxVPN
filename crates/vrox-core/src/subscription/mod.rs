//! Загрузка и парсинг подписки (hysteria2, vless, tuic, masque, AmneziaWG, WireGuard).

pub mod profile;
mod uri;

use std::collections::HashMap;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

pub use profile::{MasqueProfile, TuicProfile, VlessProfile};
pub use uri::{parse_hysteria2_uri, parse_masque_uri, parse_tuic_uri, parse_vless_uri};

use crate::wireguard::{conf_from_vpn_link, is_vpn_link, server_from_conf};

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
    /// Протокол: "hysteria2", "wireguard", "amneziawg", "vless", "tuic", "masque".
    #[serde(default)]
    pub protocol: String,
    /// Есть — WireGuard/AmneziaWG-узел (импортированный .conf, см. wireguard/).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wireguard: Option<crate::wireguard::WireGuardProfile>,
    /// Есть — VLESS Reality профиль.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vless: Option<VlessProfile>,
    /// Есть — TUIC профиль.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuic: Option<TuicProfile>,
    /// Есть — MASQUE профиль.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub masque: Option<MasqueProfile>,
    /// Есть — узел добавлен вручную (manual/), это id записи; нет — из подписки.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_id: Option<String>,
}

impl Server {
    /// Возвращает канонический протокол с защитой от пустых строк
    pub fn resolved_protocol(&self) -> &str {
        if !self.protocol.is_empty() {
            return &self.protocol;
        }
        if let Some(wg) = &self.wireguard {
            if !wg.obfuscation.is_empty() {
                "amneziawg"
            } else {
                "wireguard"
            }
        } else if self.vless.is_some() {
            "vless"
        } else if self.tuic.is_some() {
            "tuic"
        } else if self.masque.is_some() {
            "masque"
        } else {
            "hysteria2"
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct UserInfo {
    pub fields: HashMap<String, i64>,
}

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
    let resp = client.get(url).send().await.map_err(|e| e.without_url().to_string())?;
    let resp = resp.error_for_status().map_err(|e| e.without_url().to_string())?;

    let userinfo = resp
        .headers()
        .get("Subscription-Userinfo")
        .and_then(|v| v.to_str().ok())
        .map(parse_userinfo)
        .unwrap_or_default();

    let mut text = resp.text().await.map_err(|e| e.without_url().to_string())?;
    text = text.trim().to_string();

    let is_plain = text.starts_with("hysteria2://")
        || text.starts_with("vless://")
        || text.starts_with("tuic://")
        || text.starts_with("masque://")
        || is_vpn_link(&text);
    if !is_plain {
        text = try_base64_decode(&text);
    }

    let servers = text.lines().map(str::trim).filter_map(parse_line).collect();
    Ok((servers, userinfo))
}

/// Строка подписки → узел поддерживаемого протокола.
pub fn parse_line(line: &str) -> Option<Server> {
    if line.starts_with("hysteria2://") {
        return parse_hysteria2_uri(line).ok();
    }
    if line.starts_with("vless://") {
        return parse_vless_uri(line).ok();
    }
    if line.starts_with("tuic://") {
        return parse_tuic_uri(line).ok();
    }
    if line.starts_with("masque://") {
        return parse_masque_uri(line).ok();
    }
    if is_vpn_link(line) {
        let is_explicit_awg = line.starts_with("awg://") || line.starts_with("amneziawg://");
        let mut server = conf_from_vpn_link(line).and_then(|conf| server_from_conf(&conf)).ok()?;
        if is_explicit_awg {
            server.protocol = "amneziawg".to_string();
        }
        if server.name.is_empty() {
            server.name = server.host.clone();
        }
        server.raw_uri = line.to_string();
        return Some(server);
    }
    None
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
    fn parses_vpn_link_lines_and_protocols() {
        let conf = "[Interface]\nPrivateKey = cHJpdg==\nAddress = 10.8.1.2/32\n\
                    [Peer]\nPublicKey = cHVi\nAllowedIPs = 0.0.0.0/0\nEndpoint = 192.0.2.1:16327";
        let line = format!("vpn://{}", base64::engine::general_purpose::STANDARD.encode(conf));
        let server = parse_line(&line).unwrap();
        assert!(server.wireguard.is_some());
        assert_eq!(server.protocol, "wireguard");
        assert_eq!(server.name, "192.0.2.1");
        assert_eq!(server.raw_uri, line);

        let vless_line = "vless://b831381d-6324-4d53-ad4f-8cda48b30811@198.51.100.1:443?security=reality&sni=dl.google.com#VLESS-Node";
        let vless_server = parse_line(vless_line).unwrap();
        assert_eq!(vless_server.protocol, "vless");
        assert_eq!(vless_server.name, "VLESS-Node");

        let tuic_line = "tuic://0d54020a-81a2-4a0b-810d-ec7ba69c8a81:pass@198.51.100.1:8443#TUIC-Node";
        let tuic_server = parse_line(tuic_line).unwrap();
        assert_eq!(tuic_server.protocol, "tuic");
        assert_eq!(tuic_server.name, "TUIC-Node");

        let masque_line = "masque://token@198.51.100.1:443#MASQUE-Node";
        let masque_server = parse_line(masque_line).unwrap();
        assert_eq!(masque_server.protocol, "masque");
        assert_eq!(masque_server.name, "MASQUE-Node");
    }
}
