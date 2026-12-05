//! Android-реализация — VpnService.
//!
//! Тоннель тот же Go `netunnel` (hysteria2 / WireGuard), что у iOS, только
//! собран в `.aar` (android/build-go-aar.sh) и живёт прямо в процессе
//! приложения: `VroxVpnService` (Kotlin, gen/android/app/src/main/java/
//! com/vroxory/vpn/tunnel/) получает TUN-fd от ОС и отдаёт его в
//! `netunnel.StartFD` — пакеты качает Go, без JNI на каждый пакет.
//!
//! Rust разговаривает с Kotlin через мобильный плагин Tauri (`plugin`):
//! команды start / stop / stats. Конфиг тоннеля и исключённые маршруты
//! (сервер, локальные сети, RU-обход) считаются здесь теми же функциями,
//! что у iOS (`config_gen`, `wireguard::provider`) — Kotlin только
//! передаёт их в `VpnService.Builder`.

use tauri::AppHandle;

mod connect;
mod plugin;
mod stats;

pub use connect::{kill_client, spawn_client};
pub use plugin::init as vpn_plugin;
pub use stats::get_traffic_totals;

pub async fn get_logs(_app: &AppHandle) -> Result<Vec<crate::log_buffer::LogEntry>, String> {
    Ok(crate::log_buffer::get_app_logs())
}

pub async fn clear_logs(_app: &AppHandle) -> Result<(), String> {
    crate::log_buffer::clear_app_logs();
    Ok(())
}
