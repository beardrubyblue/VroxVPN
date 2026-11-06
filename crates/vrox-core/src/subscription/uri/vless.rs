//! Разбор ссылки `vless://` (VLESS XTLS-Reality / TCP / gRPC) в `Server`.

use std::collections::HashMap;

use percent_encoding::percent_decode_str;
use url::Url;

use super::super::profile::VlessProfile;
use super::super::Server;

pub fn parse_vless_uri(uri: &str) -> Result<Server, String> {
    if !uri.starts_with("vless://") {
        return Err("Not a vless URI".into());
    }
    let parsed = Url::parse(uri).map_err(|e| e.to_string())?;

    let uuid = percent_decode_str(parsed.username())
        .decode_utf8_lossy()
        .to_string();
    let host = parsed
        .host_str()
        .ok_or("Missing host in vless URI")?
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
    let security = {
        let sec = first("security");
        if sec.is_empty() { "reality".to_string() } else { sec }
    };

    let vless = VlessProfile {
        uuid: uuid.clone(),
        flow: first("flow"),
        encryption: {
            let enc = first("encryption");
            if enc.is_empty() { "none".to_string() } else { enc }
        },
        security,
        sni: sni.clone(),
        pbk: first("pbk"),
        sid: first("sid"),
        fp: {
            let fp = first("fp");
            if fp.is_empty() { "chrome".to_string() } else { fp }
        },
        spx: first("spx"),
        transport: {
            let t = first("type");
            if t.is_empty() { "tcp".to_string() } else { t }
        },
        path: first("path"),
        host_header: first("host"),
    };

    Ok(Server {
        name,
        host,
        port,
        password: uuid,
        sni,
        protocol: "vless".to_string(),
        raw_uri: uri.to_string(),
        vless: Some(vless),
        ..Server::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vless_reality_uri() {
        let uri = "vless://b831381d-6324-4d53-ad4f-8cda48b30811@198.51.100.1:443?security=reality&sni=dl.google.com&fp=chrome&pbk=S_Z78m9qQ-d5K0a&sid=6ba85170&type=tcp&flow=xtls-rprx-vision&encryption=none#Netherlands-Reality";
        let server = parse_vless_uri(uri).unwrap();
        assert_eq!(server.name, "Netherlands-Reality");
        assert_eq!(server.host, "198.51.100.1");
        assert_eq!(server.port, 443);
        assert_eq!(server.protocol, "vless");
        assert_eq!(server.sni, "dl.google.com");
        let vless = server.vless.unwrap();
        assert_eq!(vless.uuid, "b831381d-6324-4d53-ad4f-8cda48b30811");
        assert_eq!(vless.flow, "xtls-rprx-vision");
        assert_eq!(vless.pbk, "S_Z78m9qQ-d5K0a");
        assert_eq!(vless.sid, "6ba85170");
        assert_eq!(vless.fp, "chrome");
    }
}
