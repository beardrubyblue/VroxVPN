//! Shared Hysteria2 routing policy for the apps and the Linux gateway.

use serde::{Deserialize, Serialize};

// sing-tun rewrites TCP destinations inside the TUN link subnet to loopback.
pub const ROUTING_DNS: &str = "100.100.100.105";
pub const ROUTING_DNS_V4: &str = "100.100.100.105/32";
pub const DOMAIN_ROUTE_V4: &str = "198.18.0.0/15";
pub const DOMAIN_ROUTE_V6: &str = "2001:db8:5652:4f58::/96";

/// A bare name includes its subdomains. A `full:` entry matches a single host.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RoutingPolicy {
    #[serde(alias = "proxy_domains")]
    pub proxy_domains: Vec<String>,
    #[serde(alias = "proxy_cidrs")]
    pub proxy_cidrs: Vec<String>,
}

impl Default for RoutingPolicy {
    fn default() -> Self {
        let proxy_domains = [
            "instagram.com",
            "cdninstagram.com",
            "instagr.am",
            "ig.me",
            "youtube.com",
            "youtu.be",
            "youtube-nocookie.com",
            "youtubekids.com",
            "googlevideo.com",
            "ytimg.com",
            "yt.be",
            "youtubeeducation.com",
            "full:youtubei.googleapis.com",
            "full:youtube.googleapis.com",
            "full:youtubeembeddedplayer.googleapis.com",
            "full:yt3.googleusercontent.com",
            "full:yt3.ggpht.com",
            "full:yt4.ggpht.com",
            "full:accounts.google.com",
            "full:oauth2.googleapis.com",
            "full:www.gstatic.com",
            "full:fonts.googleapis.com",
            "full:fonts.gstatic.com",
            "telegram.org",
            "t.me",
            "telegram.me",
            "telegram.dog",
            "telegram-cdn.org",
            "cdn-telegram.org",
            "tg.dev",
            "openai.com",
            "chatgpt.com",
            "oaistatic.com",
            "oaiusercontent.com",
            "full:gemini.google.com",
            "full:aistudio.google.com",
            "full:generativelanguage.googleapis.com",
            "full:geller-pa.googleapis.com",
            "full:alkalimakersuite-pa.clients6.google.com",
            "full:youtubei-att.googleapis.com",
            "full:www.facebook.com",
            "oaistatsig.com",
            "full:challenges.cloudflare.com",
            "full:cdn.openaimerge.com",
            "full:cdn.workos.com",
            "full:setup.workos.com",
            "full:forwarder.workos.com",
            "full:frontend-apps-multi-region.workos.com",
            "full:images.workoscdn.com",
            "full:workos.imgix.net",
            "full:jnn-pa.googleapis.com",
            "full:waa-pa.clients6.google.com",
            "full:ssl.gstatic.com",
            "full:apis.google.com",
            "full:ogs.google.com",
            "full:lh3.googleusercontent.com",
            "full:lh5.googleusercontent.com",
            "full:www.googleapis.com",
            "antigravity.google",
            "full:antigravity.google.com",
            "full:daily-cloudcode-pa.googleapis.com",
            "full:aicode.googleapis.com",
            "full:cloudcode-pa.googleapis.com",
            "full:businessaicode.googleapis.com",
        ];
        let proxy_cidrs = [
            "91.108.4.0/22",
            "91.108.8.0/22",
            "91.108.12.0/22",
            "91.108.16.0/22",
            "91.108.20.0/22",
            "91.108.56.0/22",
            "91.105.192.0/23",
            "149.154.160.0/20",
            "185.76.151.0/24",
            "2001:67c:4e8::/48",
            "2001:b28:f23c::/48",
            "2001:b28:f23d::/48",
            "2001:b28:f23f::/48",
            "2a0a:f280::/32",
        ];
        Self {
            proxy_domains: proxy_domains.map(String::from).to_vec(),
            proxy_cidrs: proxy_cidrs.map(String::from).to_vec(),
        }
    }
}

impl RoutingPolicy {
    pub fn engine_config(&self, ipv6: bool) -> serde_json::Value {
        serde_json::json!({
            "proxyDomains": self.proxy_domains,
            "proxyCidrs": self.proxy_cidrs,
            "dnsAddress": ROUTING_DNS,
            "domainRouteV4": DOMAIN_ROUTE_V4,
            "domainRouteV6": if ipv6 { DOMAIN_ROUTE_V6 } else { "" },
        })
    }

    pub fn routes(&self, ipv6: bool) -> (Vec<String>, Vec<String>) {
        let mut v4 = vec![ROUTING_DNS_V4.into(), DOMAIN_ROUTE_V4.into()];
        let mut v6 = if ipv6 {
            vec![DOMAIN_ROUTE_V6.into()]
        } else {
            Vec::new()
        };
        for cidr in &self.proxy_cidrs {
            if cidr.contains(':') {
                if ipv6 {
                    v6.push(cidr.clone());
                }
            } else {
                v4.push(cidr.clone());
            }
        }
        (v4, v6)
    }

    /// Xray allow rules for the same policy. Insert above the inbound's final deny.
    pub fn xray_rules(&self, inbound: &str) -> serde_json::Value {
        let domains: Vec<_> = self
            .proxy_domains
            .iter()
            .map(|name| {
                if name.starts_with("full:") {
                    name.clone()
                } else {
                    format!("domain:{name}")
                }
            })
            .collect();
        let mut rules = Vec::new();
        if !domains.is_empty() {
            rules.push(serde_json::json!({
                "type": "field", "inboundTag": [inbound], "outboundTag": "direct",
                "network": "tcp,udp", "port": "80,443", "domain": domains,
            }));
        }
        if !self.proxy_cidrs.is_empty() {
            rules.push(serde_json::json!({
                "type": "field", "inboundTag": [inbound], "outboundTag": "direct",
                "network": "tcp,udp", "ip": self.proxy_cidrs,
            }));
        }
        rules.push(serde_json::json!({
            "type": "field", "inboundTag": [inbound], "outboundTag": "direct",
            "network": "tcp", "port": "443", "domain": ["full:cloudflare-dns.com"],
        }));
        serde_json::Value::Array(rules)
    }
}
