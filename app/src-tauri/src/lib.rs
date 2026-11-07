mod app_update;
mod bypass;
mod commands;
mod config_gen;
mod engine;
mod manual;
mod log_buffer;
#[cfg(target_os = "ios")]
mod mac_window;
mod resources;
mod settings;
mod subscription_cache;
mod traffic_history;
mod tray;
mod wireguard;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // single-instance — desktop-only концепция (на mobile несколько
    // копий приложения и не может быть запущено одновременно ОС), сам
    // tauri-plugin-single-instance не экспортирует `init` под mobile.
    // Должен идти первым в цепочке — иначе плагин не успевает
    // перехватить повторный запуск до инициализации остального.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }));
    // импорт конфигов файлом и QR — iOS и Android (manual/)
    #[cfg(mobile)]
    let builder = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_barcode_scanner::init());
    // VpnService — Kotlin-плагин (engine/android/plugin.rs); fs — чтение
    // выбранного файла по content:// URI (manual/commands.rs)
    #[cfg(target_os = "android")]
    let builder = builder.plugin(engine::vpn_plugin()).plugin(tauri_plugin_fs::init());
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        // process — только для relaunch() после install_update_linux
        // (см. App.tsx::installUpdate). На macOS обновления идут через
        // TestFlight, этот плагин там не задействован.
        .plugin(tauri_plugin_process::init())
        .manage(engine::EngineState::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::connect,
            commands::disconnect,
            commands::get_traffic_totals,
            commands::get_traffic_history,
            manual::commands::list_manual_servers,
            manual::commands::import_manual_server,
            manual::commands::rename_manual_server,
            manual::commands::delete_manual_server,
            manual::commands::pick_config_file,
            subscription_cache::fetch_subscription,
            subscription_cache::get_cached_subscriptions,
            subscription_cache::forget_subscription,
            commands::update_geoip,
            commands::update_geosite,
            commands::get_settings,
            commands::set_setting,
            commands::ping_servers,
            commands::check_app_update,
            commands::install_update_linux,
            commands::quit_app,
            commands::get_logs,
            commands::clear_logs,
            tray::sync_tray,
        ])
        .setup(|app| {
            // iOS-сборка на Mac: окно можно сузить до ширины iPhone
            #[cfg(target_os = "ios")]
            mac_window::allow_narrow_window();
            // polkit-правило ставится при apt install (postinst.sh) — на
            // свежей установке это no-op без pkexec. Нужно ДО startup-
            // уборки ниже, иначе на апгрейде без переустановки она сама
            // спросит пароль раньше первого connect
            let _ = engine::ensure_polkit_rule(app.handle());
            // на случай, если предыдущий запуск приложения был убит/
            // крашнулся во время активного соединения или kill switch —
            // подчищаем осиротевший процесс vroxcore, TUN-интерфейс и
            // policy-drop nftables-таблицу, иначе пользователь рискует
            // остаться без сети до ручного вмешательства
            engine::cleanup_orphans(app.handle());
            engine::disable_killswitch(app.handle());
            tray::build_tray(app.handle())?;
            if let Some(window) = app.get_webview_window("main") {
                let window_clone = window.clone();
                window.on_window_event(move |event| {
                    // крестик окна сворачивает в трей вместо выхода —
                    // полный выход только через трей-меню или кнопку в
                    // настройках (commands::quit_app)
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = window_clone.hide();
                    }
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
