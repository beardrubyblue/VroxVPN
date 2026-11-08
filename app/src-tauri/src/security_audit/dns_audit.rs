use super::types::DnsAuditResult;
use std::time::Duration;

pub async fn check_dns_resolver(
    client: &reqwest::Client,
    expected_country: Option<&str>,
) -> DnsAuditResult {
    let url = "https://edns.ip-api.com/json";
    let res = client
        .get(url)
        .timeout(Duration::from_millis(3000))
        .header("User-Agent", "vrox.vpn/4.1")
        .send()
        .await;

    if let Ok(resp) = res {
        if let Ok(json) = resp.json::<serde_json::Value>().await {
            if let Some(dns) = json.get("dns") {
                let dns_ip = dns.get("ip").and_then(|v| v.as_str()).map(String::from);
                let geo = dns.get("geo").and_then(|v| v.as_str()).map(String::from);

                let mut country_code = None;
                let mut matches_exit = true;

                if let Some(ref g) = geo {
                    let g_lower = g.to_lowercase();
                    if let Some(exp) = expected_country {
                        let exp_lower = exp.to_lowercase();
                        let is_match = match exp_lower.as_str() {
                            "de" => g_lower.contains("germany") || g_lower.contains("deutschland"),
                            "nl" => g_lower.contains("netherlands") || g_lower.contains("amsterdam"),
                            "us" => g_lower.contains("united states") || g_lower.contains("usa"),
                            "fi" => g_lower.contains("finland"),
                            "se" => g_lower.contains("sweden"),
                            "fr" => g_lower.contains("france"),
                            "gb" | "uk" => g_lower.contains("united kingdom") || g_lower.contains("great britain"),
                            "ru" => g_lower.contains("russia") || g_lower.contains("russian"),
                            _ => g_lower.contains(&exp_lower),
                        };
                        matches_exit = is_match;
                        country_code = if is_match { Some(exp.to_string()) } else { None };
                    }
                }

                return DnsAuditResult {
                    dns_ip,
                    geo,
                    country_code,
                    matches_exit,
                };
            }
        }
    }

    DnsAuditResult {
        dns_ip: None,
        geo: None,
        country_code: None,
        matches_exit: true,
    }
}
