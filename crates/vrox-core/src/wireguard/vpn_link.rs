//! Ссылка `vpn://` — так 3x-ui (inbound amneziawg) отдаёт клиентский
//! конфиг AmneziaWG: и в панели, и, судя по всему, в подписке. Внутри —
//! base64 от обычного .conf. Раньше такие ссылки не узнавались нигде:
//! ручной импорт отвечал «Paste a hysteria2:// link…», а подписка
//! пропускала все строки, кроме hysteria2://.
//!
//! У самого AmneziaVPN есть другой `vpn://` — сжатый (qCompress) JSON.
//! Его не поддерживаем: после base64 там нет `[Interface]`, и ошибка
//! говорит об этом прямо.

use base64::{engine::general_purpose::STANDARD_NO_PAD, Engine as _};

use super::parse_conf;
use crate::subscription::Server;

pub const VPN_LINK_PREFIX: &str = "vpn://";
pub const VPN_LINK_PREFIXES: &[&str] = &["vpn://", "awg://", "amneziawg://", "wg://", "wireguard://"];

/// Проверяет, начинается ли строка с одного из поддерживаемых VPN-префиксов
pub fn is_vpn_link(link: &str) -> bool {
    let trimmed = link.trim();
    VPN_LINK_PREFIXES.iter().any(|prefix| trimmed.starts_with(prefix))
}

/// Текст .conf из ссылки `vpn://`, `awg://` и т.д. (base64 обычный или URL-safe, с
/// паддингом или без).
pub fn conf_from_vpn_link(link: &str) -> Result<String, String> {
    let trimmed = link.trim();
    let payload = VPN_LINK_PREFIXES
        .iter()
        .find_map(|prefix| trimmed.strip_prefix(prefix))
        .ok_or("Not a supported VPN link")?;
    let normalized: String = payload
        .chars()
        .filter(|char| !char.is_whitespace() && *char != '=')
        .map(|char| match char {
            '-' => '+',
            '_' => '/',
            other => other,
        })
        .collect();
    let bytes = STANDARD_NO_PAD.decode(normalized).map_err(|_| "Could not decode the VPN link")?;
    let conf = String::from_utf8(bytes).map_err(|_| "Could not decode the VPN link")?;
    if !conf.contains("[Interface]") {
        return Err("This VPN link format is not supported (only WireGuard / AmneziaWG configs)".into());
    }
    Ok(conf)
}

/// Узел из .conf: имя — первый комментарий конфига (3x-ui пишет туда имя
/// клиента, `# BRB-Iphone`), иначе пустое — вызывающий подставит своё.
pub fn server_from_conf(conf: &str) -> Result<Server, String> {
    let profile = parse_conf(conf)?;
    let (host, port) = profile.endpoint_host_port()?;
    let is_amnezia = !profile.obfuscation.is_empty();
    let protocol = if is_amnezia { "amneziawg" } else { "wireguard" };
    Ok(Server {
        name: conf_title(conf).unwrap_or_default(),
        host,
        port,
        protocol: protocol.to_string(),
        wireguard: Some(profile),
        ..Server::default()
    })
}

fn conf_title(conf: &str) -> Option<String> {
    conf.lines()
        .filter_map(|line| line.trim().strip_prefix('#'))
        .map(str::trim)
        .find(|title| !title.is_empty())
        .map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONF: &str = "[Interface]\nPrivateKey = cHJpdg==\nAddress = 10.8.1.2/32\nJc = 5\n\
        HeaderProtectionKey = a2V5\nRandomTrailers = on\n\n# BRB-Iphone\n[Peer]\nPublicKey = cHVi\n\
        AllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = speed.example.com:16327";

    #[test]
    fn decodes_3x_ui_link_into_amneziawg_server() {
        let link = format!("{VPN_LINK_PREFIX}{}", base64::engine::general_purpose::STANDARD.encode(CONF));
        let server = server_from_conf(&conf_from_vpn_link(&link).unwrap()).unwrap();
        assert_eq!(server.name, "BRB-Iphone");
        assert_eq!(server.protocol, "amneziawg");
        assert_eq!((server.host.as_str(), server.port), ("speed.example.com", 16327));
        let obfuscation = &server.wireguard.unwrap().obfuscation;
        assert_eq!(obfuscation.get("headerprotectionkey").map(String::as_str), Some("a2V5"));
        assert_eq!(obfuscation.get("randomtrailers").map(String::as_str), Some("on"));
    }

    #[test]
    fn decodes_plain_wireguard_link_into_wireguard_server() {
        let plain = "[Interface]\nPrivateKey = cHJpdg==\nAddress = 10.8.1.2/32\n\n# Standard-WG\n[Peer]\nPublicKey = cHVi\nAllowedIPs = 0.0.0.0/0\nEndpoint = wg.example.com:51820";
        let link = format!("wg://{}", base64::engine::general_purpose::STANDARD.encode(plain));
        let server = server_from_conf(&conf_from_vpn_link(&link).unwrap()).unwrap();
        assert_eq!(server.name, "Standard-WG");
        assert_eq!(server.protocol, "wireguard");
        assert_eq!((server.host.as_str(), server.port), ("wg.example.com", 51820));
        assert!(server.wireguard.unwrap().obfuscation.is_empty());
    }

    #[test]
    fn rejects_link_without_conf() {
        let link = format!("{VPN_LINK_PREFIX}{}", base64::engine::general_purpose::URL_SAFE.encode("{\"containers\":[]}"));
        assert!(conf_from_vpn_link(&link).is_err());
        assert!(conf_from_vpn_link("vpn://!!!").is_err());
    }
}
