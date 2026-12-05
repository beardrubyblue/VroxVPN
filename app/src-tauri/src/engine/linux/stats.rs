//! Непривилегированные счётчики Linux: /proc/net/dev и RSS известного процесса.

use tauri::AppHandle;

use super::TUN_IFACE;

pub async fn get_traffic_totals(
    _app: &AppHandle,
    tunnel_pid: Option<u32>,
) -> Result<(u64, u64, u64, Option<crate::engine::MemoryDebug>), String> {
    let (upload_bytes, download_bytes) = read_interface_bytes(TUN_IFACE)?;
    let memory_bytes = tunnel_pid.and_then(read_rss).unwrap_or(0);
    Ok((upload_bytes, download_bytes, memory_bytes, None))
}

fn read_rss(pid: u32) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    status.lines().find_map(|line| {
        let kib = line
            .strip_prefix("VmRSS:")?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()?;
        Some(kib.saturating_mul(1024))
    })
}

fn read_interface_bytes(interface: &str) -> Result<(u64, u64), String> {
    let content = std::fs::read_to_string("/proc/net/dev").map_err(|e| e.to_string())?;
    for line in content.lines().skip(2) {
        let Some((name, data)) = line.split_once(':') else {
            continue;
        };
        if name.trim() != interface {
            continue;
        }
        let fields: Vec<&str> = data.split_whitespace().collect();
        let rx_bytes: u64 = fields.first().and_then(|s| s.parse().ok()).unwrap_or(0);
        let tx_bytes: u64 = fields.get(8).and_then(|s| s.parse().ok()).unwrap_or(0);
        return Ok((tx_bytes, rx_bytes));
    }
    Err(format!(
        "интерфейс {interface} не найден в /proc/net/dev (тоннель не активен?)"
    ))
}
