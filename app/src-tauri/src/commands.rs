//! Tauri-команды, вызываемые фронтендом через invoke().

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::app_update;
use crate::engine::{self, ActiveConnection, EngineState, Slot};
use crate::bypass;
use crate::settings;
use vrox_core::bypass::{update_ru_cidrs, update_ru_domains, UpdateResult};
use vrox_core::ping;
use vrox_core::subscription::Server;

#[derive(Serialize, Clone)]
pub struct ConnectionStatus {
    pub connected: bool,
    pub server_name: Option<String>,
}

#[tauri::command]
pub fn get_status(state: State<EngineState>) -> ConnectionStatus {
    let guard = state.0.lock().unwrap();
    match &*guard {
        Slot::Connected(conn) => ConnectionStatus {
            connected: true,
            server_name: Some(conn.server_name.clone()),
        },
        _ => ConnectionStatus {
            connected: false,
            server_name: None,
        },
    }
}

#[tauri::command]
pub async fn connect(
    app: AppHandle,
    state: State<'_, EngineState>,
    server: Server,
    ru_bypass: bool,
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

    let result = connect_inner(&app, &server, ru_bypass).await;

    let mut guard = state.0.lock().unwrap();
    match result {
        Ok((handle, config_path)) => {
            *guard = Slot::Connected(ActiveConnection {
                handle,
                config_path,
                server_name: server.name.clone(),
            });
            drop(guard);
            crate::log_buffer::add_log("INFO", format!("[APP] Connected to {}", server.name));
            #[cfg(target_os = "linux")]
            crate::traffic_history::recorder::start(&app);
            if kill_switch {
                // best-effort: неудача kill switch не должна рвать уже
                // установленное VPN-соединение, только лишает доп. защиты
                if let Err(e) = engine::enable_killswitch(&app, &server.host) {
                    eprintln!("[killswitch] не удалось включить: {e}");
                }
            }
            crate::app_protector::unfreeze_protected_apps(&app);
            Ok(())
        }
        Err(e) => {
            *guard = Slot::Idle;
            crate::log_buffer::add_log("ERROR", format!("[APP] Connect error: {e}"));
            Err(e)
        }
    }
}

async fn connect_inner(
    app: &AppHandle,
    server: &Server,
    ru_bypass: bool,
) -> Result<(engine::ConnectionHandle, String), String> {
    // Генерация конфига (YAML-файл на Linux, JSON в памяти на macOS)
    // теперь внутри engine::spawn_client — платформо-специфична, не
    // общий контракт (см. docs/ARCHITECTURE.md, было открытым вопросом
    // до появления control-bridge на macOS).
    engine::ensure_polkit_rule(app)?;
    engine::loosen_rp_filter(app)?;
    engine::cleanup_interface(app);
    engine::spawn_client(app, server, ru_bypass).await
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

    match engine::kill_client(&app, &conn.config_path).await {
        Ok(()) => {
            // на Linux это обёртка pkexec-процесса (реальный root-процесс
            // hysteria2 уже убит выше); на macOS — `()`, no-op. Тип
            // платформозависимый (ConnectionHandle, см. engine.rs) —
            // `let _ =` тут единственный вариант, который не ловит
            // clippy-предупреждение на ОДНОЙ из двух платформ
            // (`conn.handle;` ловит no_effect на macOS, `drop(...)` ловит
            // dropping_copy_types там же — на Linux всё было бы чисто).
            #[allow(clippy::let_unit_value)]
            let _ = conn.handle;
            *state.0.lock().unwrap() = Slot::Idle;
            // best-effort: если kill switch не был включён, это безвредный
            // no-op (см. disable_killswitch)
            engine::disable_killswitch(&app);
            crate::app_protector::freeze_protected_apps(&app);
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

/// Суммарный трафик + текущая память тоннельного процесса с начала
/// тоннеля (не дельта/скорость — это считает фронтенд между двумя
/// опросами, см. App.tsx). На Linux читается прямо с `tun-vroxory` через
/// `/proc/net/dev` + `/proc/<pid>/status` root-процесса `vroxcore` через
/// privileged helper, на macOS — через `sendProviderMessage` к `.appex`
/// (см. doc-комментарии `engine::linux::get_traffic_totals`/
/// `engine::macos::get_traffic_totals`). Возвращает ошибку, если тоннель
/// не активен — фронтенд должен сам не опрашивать в это время (см.
/// App.tsx, опрос только пока connected).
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
    let config_path = {
        let guard = state.0.lock().unwrap();
        match &*guard {
            Slot::Connected(conn) => Some(conn.config_path.clone()),
            _ => None,
        }
    };
    let (upload_bytes, download_bytes, memory_bytes, debug) =
        engine::get_traffic_totals(&app, config_path.as_deref()).await?;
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
pub async fn update_geoip(app: AppHandle) -> Result<UpdateResult, String> {
    update_ru_cidrs(&bypass::user_root(&app)).await
}

#[tauri::command]
pub async fn update_geosite(app: AppHandle) -> Result<UpdateResult, String> {
    update_ru_domains(&bypass::user_root(&app)).await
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
    if let Some(popover) = app.get_webview_window("tray_popover") {
        let _ = popover.hide();
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[tauri::command]
pub fn hide_popover(app: AppHandle) {
    if let Some(popover) = app.get_webview_window("tray_popover") {
        let _ = popover.hide();
    }
}

