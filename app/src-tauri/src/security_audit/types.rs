use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpSourceDetail {
    pub name: String,
    pub ip: Option<String>,
    pub country_code: Option<String>,
    pub country_name: Option<String>,
    pub flag: Option<String>,
    pub matches_consensus: bool,
    pub status: String, // "ok" | "mismatch" | "error"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpConsensusResult {
    pub consensus_ip: Option<String>,
    pub country_code: Option<String>,
    pub country_name: Option<String>,
    pub city: Option<String>,
    pub flag: String,
    pub timezone: Option<String>,
    pub service_responses: HashMap<String, String>,
    pub sources: Vec<IpSourceDetail>,
    pub is_consistent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ipv6Result {
    pub ip: Option<String>,
    pub country_code: Option<String>,
    pub flag: Option<String>,
    pub status: String, // "ok" | "leaking" | "disabled"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DnsAuditResult {
    pub dns_ip: Option<String>,
    pub geo: Option<String>,
    pub country_code: Option<String>,
    pub matches_exit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimezoneResult {
    pub client_timezone: String,
    pub ip_timezone: Option<String>,
    pub matches: bool,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiRouteResult {
    pub service: String,
    pub url: String,
    pub ip: Option<String>,
    pub loc: Option<String>,
    pub flag: Option<String>,
    pub status: String, // "ok" | "error" | "blocked"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectAppsAuditResult {
    pub system_proxy_set: bool,
    pub details: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityAuditReport {
    pub ipv4: IpConsensusResult,
    pub ipv6: Ipv6Result,
    pub dns: DnsAuditResult,
    pub timezone: TimezoneResult,
    pub ai_routes: Vec<AiRouteResult>,
    pub direct_apps: DirectAppsAuditResult,
    pub overall_status: String, // "secure" | "warning" | "leak"
    pub checked_at: u64,
}
