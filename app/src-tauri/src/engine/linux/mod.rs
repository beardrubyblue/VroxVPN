//! Linux: одна авторизованная сессия pkexec владеет тоннелем и очисткой.

mod connect;
mod helper;
mod killswitch;
mod session;
mod stats;
mod update;

pub use connect::spawn_client;
pub use session::ConnectionHandle;
pub use stats::get_traffic_totals;
pub use update::install_update;

pub async fn get_logs(_app: &tauri::AppHandle) -> Result<Vec<crate::log_buffer::LogEntry>, String> {
    Ok(crate::log_buffer::get_app_logs())
}

pub async fn clear_logs(_app: &tauri::AppHandle) -> Result<(), String> {
    crate::log_buffer::clear_app_logs();
    Ok(())
}

const TUN_IFACE: &str = "tun-vroxory";
