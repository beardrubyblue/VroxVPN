//! Системный трей: значок + меню (подключить/отключить, выбор сервера,
//! открыть окно, выйти полностью). Список серверов в Rust не хранится
//! постоянно — фронтенд пушит актуальный список через sync_tray() при
//! любом изменении подписок/выбора (единственный источник правды —
//! React-состояние, оно же settings.json).
//!
//! На mobile (iOS/Android) трея не существует в принципе — сам Tauri
//! гейтит `tauri::tray`/`tauri::menu` под `cfg(desktop)`. Чтобы
//! lib.rs не плодил cfg вокруг каждого вызова, здесь — no-op заглушки
//! с теми же сигнатурами под `cfg(not(desktop))`.

#[cfg(desktop)]
mod desktop_impl {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
    use tauri::tray::{TrayIcon, TrayIconBuilder, TrayIconEvent};
    use tauri::{AppHandle, Emitter, Manager, Wry};

    const TOGGLE_ID: &str = "tray_toggle";
    const SHOW_ID: &str = "tray_show";
    const QUIT_ID: &str = "tray_quit";
    const SERVER_PREFIX: &str = "tray_server:";

    pub fn build_tray(app: &AppHandle) -> tauri::Result<TrayIcon> {
        let menu = build_menu(app, false, None, &[])?;
        let mut builder = TrayIconBuilder::with_id("main")
            .title("⚪ ...")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .tooltip("vrox.vpn")
            .on_menu_event(|app, event| handle_menu_event(app, event.id.as_ref()))
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click { rect, .. } = event {
                    let app = tray.app_handle();
                    if let Some(popover) = app.get_webview_window("tray_popover") {
                        if let Ok(is_visible) = popover.is_visible() {
                            if is_visible {
                                let _ = popover.hide();
                            } else {
                                let (pos_x, pos_y) = match rect.position {
                                    tauri::Position::Physical(p) => (p.x as f64, p.y as f64),
                                    tauri::Position::Logical(l) => (l.x, l.y),
                                };
                                let height = match rect.size {
                                    tauri::Size::Physical(s) => s.height as f64,
                                    tauri::Size::Logical(s) => s.height,
                                };
                                let x = pos_x - 160.0;
                                let y = pos_y + height + 6.0;
                                let _ = popover.set_position(tauri::Position::Physical(tauri::PhysicalPosition {
                                    x: x as i32,
                                    y: y as i32,
                                }));
                                let _ = popover.show();
                                let _ = popover.set_focus();
                            }
                        }
                    } else if let Some(window) = app.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
            });
        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }
        builder.build(app)
    }

    fn build_menu(
        app: &AppHandle,
        connected: bool,
        current_server: Option<&str>,
        servers: &[String],
    ) -> tauri::Result<Menu<Wry>> {
        let show = MenuItem::with_id(app, SHOW_ID, "Открыть", true, None::<&str>)?;
        let toggle_label = if connected { "Отключиться" } else { "Подключиться" };
        let toggle = MenuItem::with_id(app, TOGGLE_ID, toggle_label, true, None::<&str>)?;

        let server_items: Vec<MenuItem<Wry>> = servers
            .iter()
            .map(|name| {
                let id = format!("{SERVER_PREFIX}{name}");
                let label = if Some(name.as_str()) == current_server {
                    format!("● {name}")
                } else {
                    name.clone()
                };
                MenuItem::with_id(app, id, label, true, None::<&str>)
            })
            .collect::<tauri::Result<_>>()?;
        let server_refs: Vec<&dyn tauri::menu::IsMenuItem<Wry>> = server_items
            .iter()
            .map(|i| i as &dyn tauri::menu::IsMenuItem<Wry>)
            .collect();
        let servers_submenu = Submenu::with_items(app, "Серверы", true, &server_refs)?;

        let sep = PredefinedMenuItem::separator(app)?;
        let quit = MenuItem::with_id(app, QUIT_ID, "Выйти полностью", true, None::<&str>)?;

        Menu::with_items(app, &[&show, &toggle, &servers_submenu, &sep, &quit])
    }

    fn handle_menu_event(app: &AppHandle, id: &str) {
        match id {
            SHOW_ID => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            TOGGLE_ID => {
                let _ = app.emit("tray-toggle-connection", ());
            }
            QUIT_ID => {
                app.exit(0);
            }
            other if other.starts_with(SERVER_PREFIX) => {
                let name = other.trim_start_matches(SERVER_PREFIX).to_string();
                let _ = app.emit("tray-select-server", name);
            }
            _ => {}
        }
    }

    pub fn sync_tray_impl(
        app: tauri::AppHandle,
        connected: bool,
        current_server: Option<String>,
        servers: Vec<String>,
    ) -> Result<(), String> {
        let menu =
            build_menu(&app, connected, current_server.as_deref(), &servers).map_err(|e| e.to_string())?;
        if let Some(tray) = app.tray_by_id("main") {
            tray.set_menu(Some(menu)).map_err(|e| e.to_string())?;
        }
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = crate::security_audit::update_tray_indicator(&app_handle, connected).await;
        });
        Ok(())
    }
}

#[cfg(desktop)]
pub fn build_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    desktop_impl::build_tray(app)?;
    Ok(())
}

#[cfg(not(desktop))]
pub fn build_tray(_app: &tauri::AppHandle) -> tauri::Result<()> {
    Ok(())
}

#[tauri::command]
pub fn sync_tray(
    app: tauri::AppHandle,
    connected: bool,
    current_server: Option<String>,
    servers: Vec<String>,
) -> Result<(), String> {
    #[cfg(desktop)]
    return desktop_impl::sync_tray_impl(app, connected, current_server, servers);
    #[cfg(not(desktop))]
    {
        let _ = (app, connected, current_server, servers);
        Ok(())
    }
}
