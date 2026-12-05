//! The LAN gateway manages IPv4 forwarding and restores the previous value.

const IP_FORWARD: &str = "/proc/sys/net/ipv4/ip_forward";

pub fn is_enabled() -> Result<bool, String> {
    std::fs::read_to_string(IP_FORWARD)
        .map(|value| value.trim() == "1")
        .map_err(|error| format!("не удалось прочитать {IP_FORWARD}: {error}"))
}

pub fn set_forwarding(is_enabled: bool) -> Result<(), String> {
    let value = if is_enabled { "1" } else { "0" };
    std::fs::write(IP_FORWARD, value).map_err(|e| format!("не удалось записать {IP_FORWARD}: {e}"))
}
