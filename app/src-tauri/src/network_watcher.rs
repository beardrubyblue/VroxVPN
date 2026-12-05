use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

#[cfg(target_os = "macos")]
extern "C" {
    fn notify_register_check(
        name: *const std::ffi::c_char,
        out_token: *mut std::ffi::c_int,
    ) -> std::ffi::c_int;
    fn notify_check(token: std::ffi::c_int, check: *mut std::ffi::c_int) -> std::ffi::c_int;
    #[allow(dead_code)]
    fn notify_cancel(token: std::ffi::c_int) -> std::ffi::c_int;
}

fn is_engine_connected(app: &AppHandle) -> bool {
    let state = app.state::<crate::engine::EngineState>();
    let guard = state.0.lock().unwrap();
    #[cfg(target_os = "linux")]
    return match &*guard {
        crate::engine::Slot::Connected(connection) => connection.handle.is_running(),
        _ => false,
    };
    #[cfg(not(target_os = "linux"))]
    matches!(&*guard, crate::engine::Slot::Connected(_))
}

pub fn start_network_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        #[cfg(target_os = "macos")]
        let mut token: std::ffi::c_int = 0;
        #[cfg(target_os = "macos")]
        let darwin_ok = unsafe {
            let c_name = std::ffi::CString::new("com.apple.system.config.network_change").unwrap();
            notify_register_check(c_name.as_ptr(), &mut token) == 0
        };

        // Начальная проверка при старте
        let connected = is_engine_connected(&app);
        let _ = crate::security_audit::update_tray_indicator(&app, connected).await;

        let mut ticker = tokio::time::interval(Duration::from_millis(500));
        let mut last_full_check = Instant::now();

        loop {
            ticker.tick().await;

            #[allow(unused_mut)]
            let mut network_changed = false;

            #[cfg(target_os = "macos")]
            if darwin_ok {
                let mut check_val: std::ffi::c_int = 0;
                let res = unsafe { notify_check(token, &mut check_val) };
                if res == 0 && check_val != 0 {
                    network_changed = true;
                }
            }

            let periodic_needed = last_full_check.elapsed() >= Duration::from_secs(4);

            if network_changed {
                // Мгновенная реакция на смену сети (как в Kordon freeze_on_network_change)
                let connected = is_engine_connected(&app);
                if !connected && crate::app_protector::has_enabled_apps() {
                    let is_trusted = crate::network_detector::get_current_network_info().is_trusted;
                    if !is_trusted {
                        crate::app_protector::freeze_protected_apps(&app);
                    }
                }
                last_full_check = Instant::now();
                let _ = crate::security_audit::update_tray_indicator(&app, connected).await;
            } else if periodic_needed {
                last_full_check = Instant::now();
                let connected = is_engine_connected(&app);
                let _ = crate::security_audit::update_tray_indicator(&app, connected).await;
            }
        }
    });
}

pub fn trigger_immediate_check(app: &AppHandle) {
    if !crate::security_audit::is_available() {
        return;
    }

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let connected = is_engine_connected(&handle);
        let _ = crate::security_audit::update_tray_indicator(&handle, connected).await;
    });
}
