use super::types::{IpConsensusResult, IpSourceDetail, Ipv6Result};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

static GEO_CACHE: Mutex<Option<HashMap<String, GeoData>>> = Mutex::new(None);

#[derive(Clone)]
struct GeoData {
    country_code: String,
    country_name: Option<String>,
    city: Option<String>,
    timezone: Option<String>,
}

pub fn country_code_to_flag(code: &str) -> String {
    let code = code.trim().to_uppercase();
    if code.len() != 2 {
        return "🌐".to_string();
    }
    let bytes = code.as_bytes();
    if bytes[0].is_ascii_uppercase() && bytes[1].is_ascii_uppercase() {
        let first = char::from_u32(0x1F1E6 + (bytes[0] - b'A') as u32);
        let second = char::from_u32(0x1F1E6 + (bytes[1] - b'A') as u32);
        if let (Some(f), Some(s)) = (first, second) {
            return format!("{f}{s}");
        }
    }
    "🌐".to_string()
}

pub async fn check_ipv4_consensus(client: &reqwest::Client) -> IpConsensusResult {
    let services = [
        ("icanhazip.com", "https://ipv4.icanhazip.com"),
        ("checkip.amazonaws.com", "https://checkip.amazonaws.com"),
        ("v4.ident.me", "https://v4.ident.me"),
        ("ipinfo.io", "https://ipinfo.io/ip"),
        ("api.ipify.org", "https://api.ipify.org"),
        ("cloudflare.com", "https://1.1.1.1/cdn-cgi/trace"),
    ];

    let mut futures = Vec::new();
    for (name, url) in services {
        let client_clone = client.clone();
        futures.push(async move {
            let res = client_clone
                .get(url)
                .timeout(Duration::from_millis(3000))
                .header("User-Agent", "vrox.vpn/4.1")
                .send()
                .await;
            match res {
                Ok(resp) => match resp.text().await {
                    Ok(text) => {
                        let ip = if url.contains("trace") {
                            text.lines()
                                .find(|l| l.starts_with("ip="))
                                .map(|l| l.trim_start_matches("ip=").trim().to_string())
                                .unwrap_or_default()
                        } else {
                            text.trim().to_string()
                        };
                        if !ip.is_empty() && ip.contains('.') {
                            (name.to_string(), Some(ip))
                        } else {
                            (name.to_string(), None)
                        }
                    }
                    Err(_) => (name.to_string(), None),
                },
                Err(_) => (name.to_string(), None),
            }
        });
    }

    let results = futures::future::join_all(futures).await;
    let mut responses: HashMap<String, String> = HashMap::new();
    let mut ip_counts: HashMap<String, usize> = HashMap::new();

    for (name, maybe_ip) in &results {
        if let Some(ref ip) = maybe_ip {
            *ip_counts.entry(ip.clone()).or_insert(0) += 1;
            responses.insert(name.clone(), ip.clone());
        }
    }

    let consensus_ip = ip_counts
        .into_iter()
        .max_by_key(|&(_, count)| count)
        .map(|(ip, _)| ip);

    let is_consistent = if let Some(ref primary) = consensus_ip {
        !responses.is_empty() && responses.values().all(|v| v == primary)
    } else {
        false
    };

    let mut country_code = None;
    let mut country_name = None;
    let mut city = None;
    let mut timezone = None;
    let mut flag = "🌐".to_string();

    let consensus_geo = if let Some(ref ip) = consensus_ip {
        let g = fetch_geo_with_cache(client, ip).await;
        if let Some(ref geo) = g {
            flag = country_code_to_flag(&geo.country_code);
            country_code = Some(geo.country_code.clone());
            country_name = geo.country_name.clone();
            city = geo.city.clone();
            timezone = geo.timezone.clone();
        }
        g
    } else {
        None
    };

    let mut sources = Vec::new();
    for (name, maybe_ip) in results {
        match maybe_ip {
            Some(ip) => {
                let matches_consensus = consensus_ip.as_deref() == Some(&ip);
                let (src_cc, src_cn, src_flag) = if matches_consensus {
                    if let Some(ref cg) = consensus_geo {
                        (
                            Some(cg.country_code.clone()),
                            cg.country_name.clone(),
                            Some(country_code_to_flag(&cg.country_code)),
                        )
                    } else {
                        (None, None, None)
                    }
                } else {
                    let other_geo = fetch_geo_with_cache(client, &ip).await;
                    if let Some(ref og) = other_geo {
                        (
                            Some(og.country_code.clone()),
                            og.country_name.clone(),
                            Some(country_code_to_flag(&og.country_code)),
                        )
                    } else {
                        (None, None, None)
                    }
                };

                sources.push(IpSourceDetail {
                    name,
                    ip: Some(ip),
                    country_code: src_cc,
                    country_name: src_cn,
                    flag: src_flag,
                    matches_consensus,
                    status: if matches_consensus { "ok".into() } else { "mismatch".into() },
                });
            }
            None => {
                sources.push(IpSourceDetail {
                    name,
                    ip: None,
                    country_code: None,
                    country_name: None,
                    flag: None,
                    matches_consensus: false,
                    status: "error".into(),
                });
            }
        }
    }

    IpConsensusResult {
        consensus_ip,
        country_code,
        country_name,
        city,
        flag,
        timezone,
        service_responses: responses,
        sources,
        is_consistent,
    }
}

pub async fn check_ipv6(client: &reqwest::Client, expected_country: Option<&str>) -> Ipv6Result {
    let endpoints = ["https://api6.ipify.org", "https://ipv6.icanhazip.com"];
    let mut found_ip: Option<String> = None;

    for url in endpoints {
        if let Ok(resp) = client
            .get(url)
            .timeout(Duration::from_millis(2000))
            .header("User-Agent", "vrox.vpn/4.1")
            .send()
            .await
        {
            if let Ok(text) = resp.text().await {
                let ip = text.trim().to_string();
                if ip.contains(':') {
                    found_ip = Some(ip);
                    break;
                }
            }
        }
    }

    if let Some(ip) = found_ip {
        let geo = fetch_geo_with_cache(client, &ip).await;
        let country_code = geo.as_ref().map(|g| g.country_code.clone());
        let flag = country_code.as_deref().map(country_code_to_flag);

        let status = match (expected_country, country_code.as_deref()) {
            (Some(exp), Some(act)) if !exp.eq_ignore_ascii_case(act) => "leaking",
            _ => "ok",
        };

        Ipv6Result {
            ip: Some(ip),
            country_code,
            flag,
            status: status.to_string(),
        }
    } else {
        Ipv6Result {
            ip: None,
            country_code: None,
            flag: None,
            status: "disabled".to_string(),
        }
    }
}

async fn fetch_geo_with_cache(client: &reqwest::Client, ip: &str) -> Option<GeoData> {
    {
        let mut lock = GEO_CACHE.lock().unwrap();
        let cache = lock.get_or_insert_with(HashMap::new);
        if let Some(existing) = cache.get(ip) {
            return Some(existing.clone());
        }
    }

    let url = format!("https://ipinfo.io/{ip}/json");
    if let Ok(resp) = client
        .get(&url)
        .timeout(Duration::from_millis(2500))
        .header("User-Agent", "vrox.vpn/4.1")
        .send()
        .await
    {
        if let Ok(json) = resp.json::<serde_json::Value>().await {
            if let Some(country) = json.get("country").and_then(|v| v.as_str()) {
                let data = GeoData {
                    country_code: country.to_uppercase(),
                    country_name: json.get("region").and_then(|v| v.as_str()).map(String::from),
                    city: json.get("city").and_then(|v| v.as_str()).map(String::from),
                    timezone: json.get("timezone").and_then(|v| v.as_str()).map(String::from),
                };
                let mut lock = GEO_CACHE.lock().unwrap();
                let cache = lock.get_or_insert_with(HashMap::new);
                cache.insert(ip.to_string(), data.clone());
                return Some(data);
            }
        }
    }

    let fallback_url = format!("https://api.country.is/{ip}");
    if let Ok(resp) = client
        .get(&fallback_url)
        .timeout(Duration::from_millis(2000))
        .send()
        .await
    {
        if let Ok(json) = resp.json::<serde_json::Value>().await {
            if let Some(country) = json.get("country").and_then(|v| v.as_str()) {
                let data = GeoData {
                    country_code: country.to_uppercase(),
                    country_name: None,
                    city: None,
                    timezone: None,
                };
                let mut lock = GEO_CACHE.lock().unwrap();
                let cache = lock.get_or_insert_with(HashMap::new);
                cache.insert(ip.to_string(), data.clone());
                return Some(data);
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_country_code_to_flag() {
        assert_eq!(country_code_to_flag("DE"), "🇩🇪");
        assert_eq!(country_code_to_flag("RU"), "🇷🇺");
        assert_eq!(country_code_to_flag("NL"), "🇳🇱");
        assert_eq!(country_code_to_flag("US"), "🇺🇸");
        assert_eq!(country_code_to_flag(""), "🌐");
        assert_eq!(country_code_to_flag("XYZ"), "🌐");
    }
}
