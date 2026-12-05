//! macOS-реализация — управление VPN через NetworkExtension.
//!
//! ЗАМЕНА прежнего sidecar+osascript+pf-подхода (удалён целиком, не
//! оставлен "на всякий случай" рядом — см. git log этого файла, если
//! нужно вернуться к нему). Тот путь реально заработал на живом Mac, но
//! был архитектурно временным мостиком: NetworkExtension всё равно
//! обязателен для iOS (см. docs/ARCHITECTURE.md), и решает на macOS то,
//! что sidecar-путь решить не мог (TCC, повторные пароли на каждый
//! привилегированный вызов, неподтверждённый killswitch через pf).
//!
//! Control-bridge к NEVPNManager/NETunnelProviderManager — крейт
//! `objc2-network-extension` (готовый, генерируемый из заголовков
//! NetworkExtension.framework, не пришлось писать ручные
//! `extern_class!`/`msg_send!` биндинги, как предполагалось в
//! ARCHITECTURE.md на момент написания плана).
//!
//! Важная деталь реализации: `Retained<NETunnelProviderManager>` и
//! `block2::RcBlock` НЕ `Send` — а Tauri требует `Send`-future от async
//! команд (`#[tauri::command] async fn connect`, см. commands.rs).
//! Поэтому вся объективно-цишная логика здесь синхронна (блокирующие
//! `std::sync::mpsc`-каналы вместо `tokio::sync::oneshot`/`.await`) и
//! выполняется целиком на одном выделенном потоке через
//! `tauri::async_runtime::spawn_blocking` — снаружи у `spawn_client`/
//! `kill_client` остаётся обычная асинхронная сигнатура (для паритета с
//! Linux-реализацией), но внутри await пересекает только `JoinHandle`,
//! результат которого (`Result<(), String>` и т.п.) — `Send`. Completion-
//! блоки NE вызываются на главном потоке (run loop приложения), фоновый
//! поток просто блокируется на `recv()`, ожидая результата — главный
//! поток в это время свободен крутить свой run loop как обычно.
//!
//! Сам `.appex` (NEPacketTunnelProvider, хост для `netunnel` через
//! gomobile) — Swift, `ios/TunnelExtension/`, таргет VroxTunnelExtension в
//! `app/src-tauri/gen/apple/project.yml`. Модуль общий для iOS и macOS-
//! таргета Rust (последний — только для `cargo check` на Mac: отдельной
//! macOS-сборки больше нет, на Mac ставится iOS-сборка из TestFlight).
//!
//! Разбито на подмодули по фазе жизненного цикла соединения:
//! `manager` (NETunnelProviderManager — общая инфраструктура),
//! `connect` (старт тоннеля), `disconnect` (остановка), `stats`
//! (счётчики трафика/памяти).

mod connect;
mod disconnect;
mod logs;
mod manager;
mod stats;

pub use connect::spawn_client;
pub use disconnect::kill_client;
pub use logs::{clear_logs_blocking, get_logs_blocking};
use tauri::AppHandle;
pub use stats::get_traffic_totals;

pub async fn get_logs(_app: &AppHandle) -> Result<Vec<crate::log_buffer::LogEntry>, String> {
    let ext_logs = match tauri::async_runtime::spawn_blocking(get_logs_blocking).await {
        Ok(Ok(logs)) => logs,
        _ => Vec::new(),
    };
    let mut all = crate::log_buffer::get_app_logs();
    all.extend(ext_logs);
    Ok(all)
}

pub async fn clear_logs(_app: &AppHandle) -> Result<(), String> {
    crate::log_buffer::clear_app_logs();
    let _ = tauri::async_runtime::spawn_blocking(clear_logs_blocking).await;
    Ok(())
}
