//! Tauri-команды, вызываемые фронтендом через invoke().

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::app_update;
use crate::engine::{self, ActiveConnection, EngineState, Slot};
use crate::settings;
use vrox_core::ping;
use vrox_core::subscription::Server;

#[derive(Serialize, Clone)]
pub struct ConnectionStatus {
    pub connected: bool,
    pub server_name: Option<String>,
    pub kill_switch_active: bool,
}

#[tauri::command]
pub fn get_status(state: State<EngineState>) -> ConnectionStatus {
    let guard = state.0.lock().unwrap();
    match &*guard {
        Slot::Connected(conn) => ConnectionStatus {
            #[cfg(target_os = "linux")]
            connected: conn.handle.is_running(),
            #[cfg(not(target_os = "linux"))]
            connected: true,
            #[cfg(target_os = "linux")]
            kill_switch_active: conn.handle.is_protected(),
            #[cfg(not(target_os = "linux"))]
            kill_switch_active: false,
            server_name: Some(conn.server_name.clone()),
        },
        _ => ConnectionStatus {
            connected: false,
            kill_switch_active: false,
            server_name: None,
        },
    }
}

#[tauri::command]
pub async fn connect(
    app: AppHandle,
    state: State<'_, EngineState>,
    server: Server,
    kill_switch: bool,
) -> Result<(), String> {
    {
        let mut guard = state.0.lock().unwrap();
        match &*guard {
            Slot::Idle => *guard = Slot::Connecting,
            _ => return Err("уже подключено или подключение уже выполняется".into()),
        }
    }

    crate::log_buffer::add_log(
        "INFO",
        format!("[APP] Connecting to {} ({}:{})...", server.name, server.host, server.port),
    );

    #[cfg(target_os = "linux")]
    let result = engine::spawn_client(&app, &server, kill_switch).await;
    #[cfg(not(target_os = "linux"))]
    let result = {
        let _ = kill_switch;
        engine::spawn_client(&app, &server).await
    };

    let mut guard = state.0.lock().unwrap();
    match result {
        Ok((_handle, _config_path)) => {
            #[cfg(target_os = "linux")]
            if !_handle.is_running() {
                *guard = Slot::Idle;
                return Err("Тоннель завершился во время подключения".into());
            }
            *guard = Slot::Connected(ActiveConnection {
                #[cfg(target_os = "linux")]
                handle: _handle,
                #[cfg(not(target_os = "linux"))]
                config_path: _config_path,
                server_name: server.name.clone(),
            });
            drop(guard);
            crate::log_buffer::add_log("INFO", format!("[APP] Connected to {}", server.name));
            if let Some(policy) = crate::config_gen::routing_policy(&server) {
                crate::log_buffer::add_log(
                    "ROUTE",
                    format!("Selective tunnel: {} domain rules, {} IP prefixes", policy.proxy_domains.len(), policy.proxy_cidrs.len()),
                );
                crate::log_buffer::add_log("DNS", "DNS over HTTPS: protected domains use the tunnel");
            } else {
                crate::log_buffer::add_log("ROUTE", format!("{} profile routing", server.resolved_protocol()));
            }
            #[cfg(target_os = "linux")]
            crate::traffic_history::recorder::start(&app);
            crate::app_protector::unfreeze_protected_apps(&app);
            crate::network_watcher::trigger_immediate_check(&app);
            Ok(())
        }
        Err(e) => {
            *guard = Slot::Idle;
            crate::log_buffer::add_log("ERROR", format!("[APP] Connect error: {e}"));
            Err(e)
        }
    }
}

#[tauri::command]
pub async fn disconnect(app: AppHandle, state: State<'_, EngineState>) -> Result<(), String> {
    let conn = {
        let mut guard = state.0.lock().unwrap();
        match std::mem::replace(&mut *guard, Slot::Disconnecting) {
            Slot::Connected(conn) => conn,
            other => {
                *guard = other;
                return Err("не подключено".into());
            }
        }
    };

    // Linux: дописать хвост сессии в историю, пока tun-интерфейс жив
    // (на iOS это делает само расширение в Stop()).
    #[cfg(target_os = "linux")]
    crate::traffic_history::recorder::flush(&app).await;

    #[cfg(target_os = "linux")]
    let mut conn = conn;
    #[cfg(target_os = "linux")]
    let result = conn.handle.stop().await;
    #[cfg(not(target_os = "linux"))]
    let result = engine::kill_client(&app, &conn.config_path).await;

    match result {
        Ok(()) => {
            *state.0.lock().unwrap() = Slot::Idle;
            crate::app_protector::freeze_protected_apps(&app);
            crate::network_watcher::trigger_immediate_check(&app);
            Ok(())
        }
        Err(e) => {
            // kill не подтверждён — возвращаем состояние "подключено",
            // чтобы UI не показывал отключение, которое не произошло
            *state.0.lock().unwrap() = Slot::Connected(conn);
            Err(e)
        }
    }
}

/// Суммарные счётчики. Linux читает /proc, Apple запрашивает расширение.
/// Фронтенд опрашивает статистику, пока VPN подключён.
///
/// `memory_bytes` — для индикатора в UI относительно ~50МБ (известный
/// бюджет Apple для NE-расширений на iOS; на macOS жёсткого
/// задокументированного лимита нет, но держим тот же ориентир — см.
/// docs/ARCHITECTURE.md).
#[derive(Serialize, Clone)]
pub struct TrafficTotals {
    pub upload_bytes: u64,
    pub download_bytes: u64,
    pub memory_bytes: u64,
    /// Детальная разбивка памяти — только macOS/iOS (см.
    /// `engine::MemoryDebug`). `None` на Linux и до первого ответа от
    /// `.appex`; `#[serde(skip_serializing_if)]` чтобы не слать `null`
    /// в JS, когда разбивки нет.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub debug: Option<crate::engine::MemoryDebug>,
}

#[tauri::command]
pub async fn get_traffic_totals(
    app: AppHandle,
    state: State<'_, EngineState>,
) -> Result<TrafficTotals, String> {
    let tunnel = {
        let guard = state.0.lock().unwrap();
        match &*guard {
            #[cfg(target_os = "linux")]
            Slot::Connected(conn) => conn.handle.tunnel_pid(),
            #[cfg(not(target_os = "linux"))]
            Slot::Connected(conn) => Some(conn.config_path.clone()),
            _ => None,
        }
    };
    #[cfg(target_os = "linux")]
    let (upload_bytes, download_bytes, memory_bytes, debug) =
        engine::get_traffic_totals(&app, tunnel).await?;
    #[cfg(not(target_os = "linux"))]
    let (upload_bytes, download_bytes, memory_bytes, debug) =
        engine::get_traffic_totals(&app, tunnel.as_deref()).await?;
    Ok(TrafficTotals {
        upload_bytes,
        download_bytes,
        memory_bytes,
        debug,
    })
}

/// История трафика по дням за последний месяц (см. traffic_history).
#[tauri::command]
pub fn get_traffic_history(app: AppHandle) -> Vec<crate::traffic_history::DayTraffic> {
    crate::traffic_history::read(&app)
}

#[tauri::command]
pub fn get_settings(app: AppHandle) -> serde_json::Value {
    serde_json::Value::Object(settings::load(&app))
}

#[tauri::command]
pub fn set_setting(app: AppHandle, key: String, value: serde_json::Value) -> Result<(), String> {
    settings::set(&app, &key, value)
}

#[tauri::command]
pub async fn ping_servers(servers: Vec<Server>) -> Vec<ping::PingResult> {
    let pairs = servers.into_iter().map(|s| (s.name, s.host)).collect();
    ping::ping_all(pairs).await
}

#[tauri::command]
pub async fn check_app_update() -> Result<app_update::UpdateCheck, String> {
    app_update::check_update(5).await
}

/// Установка обновления на Linux — скачивание .deb + privileged dpkg -i
/// (см. `engine::linux::install_update`). На macOS реальная установка
/// идёт через штатный `tauri-plugin-updater` напрямую с фронтенда
/// (`check()`/`downloadAndInstall()` из `@tauri-apps/plugin-updater`,
/// см. App.tsx) — там этой команде нечего делать, она тут просто не
/// вызывается (UI сам решает, какой путь использовать, по платформе).
#[tauri::command]
pub async fn install_update_linux(
    app: AppHandle,
    download_url: String,
    sha256: String,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        engine::install_update(&app, &download_url, &sha256).await
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (app, download_url, sha256);
        Err("install_update_linux вызывается только на Linux — на macOS используется tauri-plugin-updater".to_string())
    }
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub async fn get_logs(app: AppHandle) -> Result<Vec<crate::log_buffer::LogEntry>, String> {
    engine::get_logs(&app).await
}

#[tauri::command]
pub async fn clear_logs(app: AppHandle) -> Result<(), String> {
    engine::clear_logs(&app).await
}

#[tauri::command]
pub fn show_main_window(app: AppHandle) {
    crate::show_main_window_helper(&app);
}

#[tauri::command]
pub fn hide_popover(app: AppHandle) {
    if let Some(popover) = app.get_webview_window("tray_popover") {
        let _ = popover.hide();
    }
}

