//! Разбор ссылки `masque://` (HTTP/3 CONNECT-UDP) в `Server`.

use std::collections::HashMap;

use percent_encoding::percent_decode_str;
use url::Url;

use super::super::profile::MasqueProfile;
use super::super::Server;

pub fn parse_masque_uri(uri: &str) -> Result<Server, String> {
    if !uri.starts_with("masque://") {
        return Err("Not a masque URI".into());
    }
    let parsed = Url::parse(uri).map_err(|e| e.to_string())?;

    let auth_token = percent_decode_str(parsed.username())
        .decode_utf8_lossy()
        .to_string();
    let host = parsed
        .host_str()
        .ok_or("Missing host in masque URI")?
        .to_string();
    let port = parsed.port().unwrap_or(443);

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
    let path = {
        let p = first("path");
        if p.is_empty() { "/masque".to_string() } else { p }
    };
    let uri_template = format!("https://{host}:{port}{path}");

    let masque = MasqueProfile {
        uri_template,
        auth_token: auth_token.clone(),
        alpn: vec!["h3".to_string()],
        sni: sni.clone(),
    };

    Ok(Server {
        name,
        host,
        port,
        password: auth_token,
        sni,
        protocol: "masque".to_string(),
        raw_uri: uri.to_string(),
        masque: Some(masque),
        ..Server::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_masque_uri() {
        let uri = "masque://my-secret-token@masque.example.com:443?sni=apple.com&path=/relay#Apple-PrivateRelay-Masque";
        let server = parse_masque_uri(uri).unwrap();
        assert_eq!(server.name, "Apple-PrivateRelay-Masque");
        assert_eq!(server.host, "masque.example.com");
        assert_eq!(server.port, 443);
        assert_eq!(server.protocol, "masque");
        let masque = server.masque.unwrap();
        assert_eq!(masque.auth_token, "my-secret-token");
        assert_eq!(masque.uri_template, "https://masque.example.com:443/relay");
        assert_eq!(masque.sni, "apple.com");
    }
}
