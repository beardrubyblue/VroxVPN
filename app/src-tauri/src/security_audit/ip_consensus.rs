use super::types::{IpConsensusResult, Ipv6Result};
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
        ("ipify", "https://api.ipify.org"),
        ("icanhazip", "https://ipv4.icanhazip.com"),
        ("ident.me", "https://v4.ident.me"),
        ("aws", "https://checkip.amazonaws.com"),
        ("ipinfo", "https://ipinfo.io/ip"),
    ];

    let mut futures = Vec::new();
    for (name, url) in services {
        let client_clone = client.clone();
        futures.push(async move {
            let res = client_clone
                .get(url)
                .timeout(Duration::from_millis(2500))
                .header("User-Agent", "vrox.vpn/4.1")
                .send()
                .await;
            match res {
                Ok(resp) => match resp.text().await {
                    Ok(text) => {
                        let ip = text.trim().to_string();
                        if !ip.is_empty() && ip.contains('.') {
                            Some((name.to_string(), ip))
                        } else {
                            None
                        }
                    }
                    Err(_) => None,
                },
                Err(_) => None,
            }
        });
    }

    let results = futures::future::join_all(futures).await;
    let mut responses: HashMap<String, String> = HashMap::new();
    let mut ip_counts: HashMap<String, usize> = HashMap::new();

    for item in results.into_iter().flatten() {
        *ip_counts.entry(item.1.clone()).or_insert(0) += 1;
        responses.insert(item.0, item.1);
    }

    let consensus_ip = ip_counts
        .into_iter()
        .max_by_key(|&(_, count)| count)
        .map(|(ip, _)| ip);

    let is_consistent = if let Some(ref primary) = consensus_ip {
        responses.values().all(|v| v == primary)
    } else {
        false
    };

    let mut country_code = None;
    let mut country_name = None;
    let mut city = None;
    let mut timezone = None;
    let mut flag = "🌐".to_string();

    if let Some(ref ip) = consensus_ip {
        if let Some(geo) = fetch_geo_with_cache(client, ip).await {
            flag = country_code_to_flag(&geo.country_code);
            country_code = Some(geo.country_code);
            country_name = geo.country_name;
            city = geo.city;
            timezone = geo.timezone;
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
