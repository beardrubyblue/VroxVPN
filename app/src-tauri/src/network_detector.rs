use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[cfg(target_os = "macos")]
use std::process::Command;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustedNetworkItem {
    pub mac: String,
    pub name: String,
    pub added_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurrentNetworkInfo {
    pub router_mac: Option<String>,
    pub router_ip: Option<String>,
    pub interface: Option<String>,
    pub is_trusted: bool,
    pub trusted_name: Option<String>,
}

static TRUSTED_NETWORKS: Mutex<Option<HashMap<String, TrustedNetworkItem>>> = Mutex::new(None);

pub fn detect_router() -> Option<(String, String, String)> {
    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = Command::new("arp").arg("-a").output() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines() {
                if let Some(caps) = parse_arp_line(line) {
                    return Some(caps);
                }
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(content) = std::fs::read_to_string("/proc/net/arp") {
            for line in content.lines().skip(1) {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 6 {
                    let ip = parts[0];
                    let flags = parts[2];
                    let mac = parts[3];
                    let dev = parts[5];
                    if flags == "0x2" && !mac.starts_with("00:00:00") {
                        return Some((ip.to_string(), mac.to_string(), dev.to_string()));
                    }
                }
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn parse_arp_line(line: &str) -> Option<(String, String, String)> {
    let open_paren = line.find('(')?;
    let close_paren = line.find(')')?;
    if close_paren <= open_paren {
        return None;
    }
    let ip = &line[open_paren + 1..close_paren];

    let at_idx = line.find(" at ")?;
    let rest = &line[at_idx + 4..];
    let mut parts = rest.split_whitespace();
    let mac = parts.next()?;
    let on_str = parts.next()?;
    let iface = parts.next()?;

    if on_str == "on" && !mac.contains("incomplete") && !mac.starts_with("ff:ff") {
        if ip.ends_with(".1") || iface.starts_with("en") {
            return Some((ip.to_string(), mac.to_string(), iface.to_string()));
        }
    }
    None
}

pub fn get_current_network_info() -> CurrentNetworkInfo {
    let router = detect_router();
    let lock = TRUSTED_NETWORKS.lock().unwrap();
    let trusted_map = lock.as_ref();

    let (router_ip, router_mac, interface) = match router {
        Some((ip, mac, iface)) => (Some(ip), Some(mac), Some(iface)),
        None => (None, None, None),
    };

    let mut is_trusted = false;
    let mut trusted_name = None;

    if let (Some(ref mac), Some(map)) = (&router_mac, trusted_map) {
        if let Some(item) = map.get(mac) {
            is_trusted = true;
            trusted_name = Some(item.name.clone());
        }
    }

    CurrentNetworkInfo {
        router_mac,
        router_ip,
        interface,
        is_trusted,
        trusted_name,
    }
}

pub fn add_trusted_network_impl(mac: String, name: String) -> CurrentNetworkInfo {
    let mut lock = TRUSTED_NETWORKS.lock().unwrap();
    let map = lock.get_or_insert_with(HashMap::new);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    map.insert(
        mac.clone(),
        TrustedNetworkItem {
            mac,
            name,
            added_at: now,
        },
    );
    drop(lock);
    get_current_network_info()
}

pub fn remove_trusted_network_impl(mac: &str) -> CurrentNetworkInfo {
    let mut lock = TRUSTED_NETWORKS.lock().unwrap();
    if let Some(map) = lock.as_mut() {
        map.remove(mac);
    }
    drop(lock);
    get_current_network_info()
}

#[tauri::command]
pub fn get_current_network() -> CurrentNetworkInfo {
    get_current_network_info()
}

#[tauri::command]
pub fn add_trusted_network(mac: String, name: String) -> CurrentNetworkInfo {
    add_trusted_network_impl(mac, name)
}

#[tauri::command]
pub fn remove_trusted_network(mac: String) -> CurrentNetworkInfo {
    remove_trusted_network_impl(&mac)
}

#[tauri::command]
pub fn list_trusted_networks() -> Vec<TrustedNetworkItem> {
    let lock = TRUSTED_NETWORKS.lock().unwrap();
    lock.as_ref()
        .map(|m| m.values().cloned().collect())
        .unwrap_or_default()
}
