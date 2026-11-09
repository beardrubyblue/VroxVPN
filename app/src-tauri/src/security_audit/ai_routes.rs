use super::ip_consensus::country_code_to_flag;
use super::types::AiRouteResult;
use std::time::Duration;

pub async fn check_ai_routes(client: &reqwest::Client) -> Vec<AiRouteResult> {
    let endpoints = [
        ("Anthropic", "https://api.anthropic.com/cdn-cgi/trace"),
        ("ChatGPT", "https://chatgpt.com/cdn-cgi/trace"),
        ("OpenAI", "https://api.openai.com/cdn-cgi/trace"),
        ("Perplexity", "https://www.perplexity.ai/cdn-cgi/trace"),
    ];

    let mut futures = Vec::new();
    for (service, url) in endpoints {
        let client_clone = client.clone();
        futures.push(async move {
            let res = client_clone
                .get(url)
                .timeout(Duration::from_millis(3000))
                .header("User-Agent", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)")
                .send()
                .await;

            match res {
                Ok(resp) => {
                    if let Ok(body) = resp.text().await {
                        let mut ip = None;
                        let mut loc = None;
                        for line in body.lines() {
                            if let Some(val) = line.strip_prefix("ip=") {
                                ip = Some(val.trim().to_string());
                            } else if let Some(val) = line.strip_prefix("loc=") {
                                loc = Some(val.trim().to_uppercase());
                            }
                        }

                        let flag = loc.as_deref().map(country_code_to_flag);

                        let status = match loc.as_deref() {
                            Some("RU") => "blocked",
                            Some(_) => "ok",
                            None => "error",
                        };

                        AiRouteResult {
                            service: service.to_string(),
                            url: url.to_string(),
                            ip,
                            loc,
                            flag,
                            status: status.to_string(),
                        }
                    } else {
                        AiRouteResult {
                            service: service.to_string(),
                            url: url.to_string(),
                            ip: None,
                            loc: None,
                            flag: None,
                            status: "error".to_string(),
                        }
                    }
                }
                Err(_) => AiRouteResult {
                    service: service.to_string(),
                    url: url.to_string(),
                    ip: None,
                    loc: None,
                    flag: None,
                    status: "error".to_string(),
                },
            }
        });
    }

    futures::future::join_all(futures).await
}
