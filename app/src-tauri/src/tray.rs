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
    use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
    use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WebviewWindowBuilder, Wry};

    const TOGGLE_ID: &str = "tray_toggle";
    const SHOW_ID: &str = "tray_show";
    const QUIT_ID: &str = "tray_quit";
    const SERVER_PREFIX: &str = "tray_server:";

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum StatusColor {
        Green,
        Yellow,
        Orange,
        Gray,
    }

    pub fn create_dot_icon(color: StatusColor) -> tauri::image::Image<'static> {
        let width = 24u32;
        let height = 36u32;
        let cx = 12.0f32;
        let cy = 18.0f32;
        let radius = 7.0f32;

        let (r_base, g_base, b_base) = match color {
            StatusColor::Green => (52, 199, 89),    // Apple System Green (#34C759)
            StatusColor::Yellow => (255, 204, 0),   // Apple System Yellow (#FFCC00)
            StatusColor::Orange => (255, 149, 0),   // Apple System Orange (#FF9500)
            StatusColor::Gray => (156, 163, 175),   // Apple System Gray (#9CA3AF)
        };

        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let dx = (x as f32 + 0.5) - cx;
                let dy = (y as f32 + 0.5) - cy;
                let dist = (dx * dx + dy * dy).sqrt();

                let alpha = if dist <= radius - 0.75 {
                    1.0f32
                } else if dist < radius + 0.75 {
                    (radius + 0.75 - dist) / 1.5
                } else {
                    0.0f32
                };

                let a = (255.0f32 * alpha).round() as u8;
                if a > 0 {
                    rgba.push(r_base);
                    rgba.push(g_base);
                    rgba.push(b_base);
                    rgba.push(a);
                } else {
                    rgba.push(0);
                    rgba.push(0);
                    rgba.push(0);
                    rgba.push(0);
                }
            }
        }

        tauri::image::Image::new_owned(rgba, width, height)
    }

    pub fn build_tray(app: &AppHandle) -> tauri::Result<TrayIcon> {
        let menu = build_menu(app, false, None, &[])?;
        let dot = create_dot_icon(StatusColor::Gray);
        let builder = TrayIconBuilder::with_id("main")
            .icon(dot)
            .icon_as_template(false)
            .title("...")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .tooltip("vrox.vpn")
            .on_menu_event(|app, event| handle_menu_event(app, event.id.as_ref()))
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    rect,
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    let app = tray.app_handle();
                    if let Ok(Some(popover)) = tray_popover(app) {
                        if let Ok(is_visible) = popover.is_visible() {
                            if is_visible {
                                let _ = popover.hide();
                            } else {
                                let scale = popover.scale_factor().unwrap_or(2.0);
                                let logical_pos = rect.position.to_logical::<f64>(scale);
                                let logical_size = rect.size.to_logical::<f64>(scale);
                                let mut target_x = (logical_pos.x + logical_size.width / 2.0) - 170.0;
                                if let Ok(Some(monitor)) = popover.current_monitor() {
                                    let monitor_size = monitor.size().to_logical::<f64>(scale);
                                    if target_x + 340.0 > monitor_size.width - 12.0 {
                                        target_x = monitor_size.width - 340.0 - 12.0;
                                    }
                                }
                                if target_x < 12.0 {
                                    target_x = 12.0;
                                }
                                let target_y = logical_pos.y + logical_size.height + 6.0;
                                let _ = popover.set_position(tauri::Position::Logical(tauri::LogicalPosition {
                                    x: target_x,
                                    y: target_y,
                                }));
                                let _ = popover.show();
                                let _ = popover.set_focus();
                            }
                        }
                    } else {
                        crate::show_main_window_helper(app);
                    }
                }
            });
        builder.build(app)
    }

    // The tray menu is available at launch. Its WebView is only needed on the first click.
    fn tray_popover(app: &AppHandle) -> tauri::Result<Option<WebviewWindow>> {
        const LABEL: &str = "tray_popover";
        if let Some(popover) = app.get_webview_window(LABEL) {
            return Ok(Some(popover));
        }
        let Some(config) = app.config().app.windows.iter().find(|window| window.label == LABEL) else {
            return Ok(None);
        };
        let popover = WebviewWindowBuilder::from_config(app, config)?.build()?;
        let window = popover.clone();
        popover.on_window_event(move |event| {
            if let tauri::WindowEvent::Focused(false) = event {
                let _ = window.hide();
            }
        });

        #[cfg(target_os = "macos")]
        if let Ok(ns_win_ptr) = popover.ns_window() {
            unsafe {
                let obj = ns_win_ptr as *mut objc2::runtime::AnyObject;
                let () = objc2::msg_send![obj, setOpaque: false];
                let clear_color: *mut objc2::runtime::AnyObject =
                    objc2::msg_send![objc2::class!(NSColor), clearColor];
                let () = objc2::msg_send![obj, setBackgroundColor: clear_color];
            }
        }
        Ok(Some(popover))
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
                crate::show_main_window_helper(app);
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

#[cfg(desktop)]
pub use desktop_impl::{create_dot_icon, StatusColor};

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
