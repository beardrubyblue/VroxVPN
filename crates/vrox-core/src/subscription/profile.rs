//! Структуры профилей для протоколов VLESS Reality, TUIC v5 и MASQUE.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct VlessProfile {
    pub uuid: String,
    #[serde(default)]
    pub flow: String, // e.g. "xtls-rprx-vision"
    #[serde(default)]
    pub encryption: String, // "none"
    #[serde(default)]
    pub security: String, // "reality"
    #[serde(default)]
    pub sni: String,
    #[serde(default)]
    pub pbk: String, // reality public key
    #[serde(default)]
    pub sid: String, // reality short ID
    #[serde(default)]
    pub fp: String, // reality fingerprint, e.g. "chrome"
    #[serde(default)]
    pub spx: String, // spiderX
    #[serde(default)]
    pub transport: String, // "tcp", "grpc", "ws"
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub host_header: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct TuicProfile {
    pub uuid: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub congestion_control: String, // e.g. "bbr", "cubic"
    #[serde(default)]
    pub udp_relay_mode: String, // "native", "quic"
    #[serde(default)]
    pub alpn: Vec<String>, // ["h3"]
    #[serde(default)]
    pub sni: String,
    #[serde(default)]
    pub disable_sni: bool,
    #[serde(default)]
    pub zero_rtt_handshake: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct MasqueProfile {
    #[serde(default)]
    pub uri_template: String,
    #[serde(default)]
    pub auth_token: String,
    #[serde(default)]
    pub alpn: Vec<String>,
    #[serde(default)]
    pub sni: String,
}
