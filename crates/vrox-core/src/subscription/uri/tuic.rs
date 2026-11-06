//! Разбор ссылки `tuic://` (TUIC v5 / QUIC) в `Server`.

use std::collections::HashMap;

use percent_encoding::percent_decode_str;
use url::Url;

use super::super::profile::TuicProfile;
use super::super::Server;

pub fn parse_tuic_uri(uri: &str) -> Result<Server, String> {
    if !uri.starts_with("tuic://") {
        return Err("Not a tuic URI".into());
    }
    let parsed = Url::parse(uri).map_err(|e| e.to_string())?;

    let uuid = percent_decode_str(parsed.username())
        .decode_utf8_lossy()
        .to_string();
    let password = parsed
        .password()
        .map(|p| percent_decode_str(p).decode_utf8_lossy().to_string())
        .unwrap_or_default();
    let host = parsed
        .host_str()
        .ok_or("Missing host in tuic URI")?
        .to_string();
    let port = parsed.port().unwrap_or(8443);

    let name = if let Some(fragment) = parsed.fragment() {
        percent_decode_str(fragment).decode_utf8_lossy().to_string()
    } else {
        format!("{host}:{port}")
    };

    let query: HashMap<String, String> = parsed.query_pairs().into_owned().collect();
    let first = |key: &str| -> String { query.get(key).cloned().unwrap_or_default() };

    let sni = {
        let s = first("sni");
        if s.is_empty() { host.clone() } else { s }
    };
    let alpn_raw = first("alpn");
    let alpn = if alpn_raw.is_empty() {
        vec!["h3".to_string()]
    } else {
        alpn_raw.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
    };

    let tuic = TuicProfile {
        uuid: uuid.clone(),
        password: password.clone(),
        congestion_control: {
            let cc = first("congestion_control");
            if cc.is_empty() { "bbr".to_string() } else { cc }
        },
        udp_relay_mode: {
            let m = first("udp_relay_mode");
            if m.is_empty() { "native".to_string() } else { m }
        },
        alpn,
        sni: sni.clone(),
        disable_sni: matches!(first("disable_sni").to_lowercase().as_str(), "1" | "true"),
        zero_rtt_handshake: matches!(first("zero_rtt_handshake").to_lowercase().as_str(), "1" | "true"),
    };

    Ok(Server {
        name,
        host,
        port,
        password,
        sni,
        protocol: "tuic".to_string(),
        raw_uri: uri.to_string(),
        tuic: Some(tuic),
        ..Server::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tuic_uri() {
        let uri = "tuic://0d54020a-81a2-4a0b-810d-ec7ba69c8a81:mysecretpassword@198.51.100.1:8443?congestion_control=bbr&alpn=h3&sni=tuic.example.com#Germany-TUIC";
        let server = parse_tuic_uri(uri).unwrap();
        assert_eq!(server.name, "Germany-TUIC");
        assert_eq!(server.host, "198.51.100.1");
        assert_eq!(server.port, 8443);
        assert_eq!(server.protocol, "tuic");
        assert_eq!(server.sni, "tuic.example.com");
        let tuic = server.tuic.unwrap();
        assert_eq!(tuic.uuid, "0d54020a-81a2-4a0b-810d-ec7ba69c8a81");
        assert_eq!(tuic.password, "mysecretpassword");
        assert_eq!(tuic.congestion_control, "bbr");
        assert_eq!(tuic.alpn, vec!["h3".to_string()]);
    }
}
