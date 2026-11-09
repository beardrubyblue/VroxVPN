use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtectedAppItem {
    pub id: String,
    pub name: String,
    pub category: String, // "ai" | "messenger" | "browser"
    pub process_patterns: Vec<String>,
    pub enabled: bool,
    pub is_running: bool,
    pub is_frozen: bool,
}

static PROTECTOR_STATE: Mutex<Option<ProtectorManager>> = Mutex::new(None);

pub struct ProtectorManager {
    pub global_enabled: bool,
    #[allow(dead_code)]
    pub keep_paused: bool,
    pub apps: Vec<ProtectedAppItem>,
    pub frozen_pids: HashMap<String, Vec<u32>>,
}

fn config_file_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".config").join("vroxory-vpn").join("protected_apps.json"))
}

fn load_persisted_enabled() -> Option<HashSet<String>> {
    let path = config_file_path()?;
    let content = fs::read_to_string(path).ok()?;
    serde_json::from_str::<HashSet<String>>(&content).ok()
}

fn save_persisted_enabled(enabled_ids: &HashSet<String>) {
    if let Some(path) = config_file_path() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(enabled_ids) {
            let _ = fs::write(path, json);
        }
    }
}

impl ProtectorManager {
    pub fn new() -> Self {
        let saved_enabled = load_persisted_enabled();
        let is_first_run = saved_enabled.is_none();
        let enabled_set = saved_enabled.unwrap_or_default();

        let mut default_apps = vec![
            ProtectedAppItem {
                id: "chatgpt".into(),
                name: "ChatGPT".into(),
                category: "ai".into(),
                process_patterns: vec!["ChatGPT".into()],
                enabled: false,
                is_running: false,
                is_frozen: false,
            },
            ProtectedAppItem {
                id: "claude".into(),
                name: "Claude".into(),
                category: "ai".into(),
                process_patterns: vec!["Claude".into()],
                enabled: false,
                is_running: false,
                is_frozen: false,
            },
            ProtectedAppItem {
                id: "cursor".into(),
                name: "Cursor".into(),
                category: "ai".into(),
                process_patterns: vec!["Cursor".into()],
                enabled: false,
                is_running: false,
                is_frozen: false,
            },
            ProtectedAppItem {
                id: "windsurf".into(),
                name: "Windsurf".into(),
                category: "ai".into(),
                process_patterns: vec!["Windsurf".into()],
                enabled: false,
                is_running: false,
                is_frozen: false,
            },
            ProtectedAppItem {
                id: "telegram".into(),
                name: "Telegram".into(),
                category: "messenger".into(),
                process_patterns: vec!["Telegram".into()],
                enabled: false,
                is_running: false,
                is_frozen: false,
            },
        ];

        for app in &mut default_apps {
            if is_first_run {
                if app.id == "chatgpt" || app.id == "claude" || app.id == "telegram" {
                    app.enabled = true;
                }
            } else {
                app.enabled = enabled_set.contains(&app.id);
            }
        }

        Self {
            global_enabled: true,
            keep_paused: true,
            apps: default_apps,
            frozen_pids: HashMap::new(),
        }
    }
}

pub fn find_pids_for_app(patterns: &[String]) -> Vec<u32> {
    let mut pids = HashSet::new();
    let my_pid = std::process::id();

    #[cfg(target_os = "macos")]
    let my_uid = unsafe { libc::getuid() }.to_string();

    for pat in patterns {
        #[cfg(target_os = "macos")]
        let queries: Vec<Vec<String>> = vec![
            vec!["-u".into(), my_uid.clone(), "-x".into(), pat.clone()],
            vec!["-u".into(), my_uid.clone(), "-f".into(), format!("/{pat}.app/")],
        ];

        #[cfg(not(target_os = "macos"))]
        let queries: Vec<Vec<String>> = vec![
            vec!["-x".into(), pat.clone()],
            vec!["-f".into(), pat.clone()],
        ];

        for q in queries {
            if let Ok(output) = Command::new("pgrep").args(&q).output() {
                if output.status.success() {
                    let out_str = String::from_utf8_lossy(&output.stdout);
                    for line in out_str.lines() {
                        if let Ok(pid) = line.trim().parse::<u32>() {
                            if pid != my_pid && pid > 1 {
                                #[cfg(target_os = "macos")]
                                {
                                    // Исключаем системные сервисы из /System/ и /usr/ (например, системный CursorUIViewService)
                                    if let Ok(path_out) = Command::new("ps")
                                        .args(["-p", &pid.to_string(), "-o", "comm="])
                                        .output()
                                    {
                                        let path = String::from_utf8_lossy(&path_out.stdout);
                                        let trimmed = path.trim();
                                        if trimmed.starts_with("/System/")
                                            || trimmed.starts_with("/usr/libexec/")
                                            || trimmed.contains("CursorUIViewService")
                                        {
                                            continue;
                                        }
                                    }
                                }
                                pids.insert(pid);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut result: Vec<u32> = pids.into_iter().collect();
    result.sort_unstable();
    result
}

pub fn get_apps_status() -> Vec<ProtectedAppItem> {
    let mut lock = PROTECTOR_STATE.lock().unwrap();
    let mgr = lock.get_or_insert_with(ProtectorManager::new);

    for app in &mut mgr.apps {
        let pids = find_pids_for_app(&app.process_patterns);
        app.is_running = !pids.is_empty();
        app.is_frozen = app.enabled && mgr.frozen_pids.get(&app.id).map_or(false, |list| !list.is_empty());
    }

    mgr.apps.clone()
}

pub fn toggle_app_protection(app_handle: &AppHandle, app_id: &str, enabled: bool) -> Vec<ProtectedAppItem> {
    let mut lock = PROTECTOR_STATE.lock().unwrap();
    let mgr = lock.get_or_insert_with(ProtectorManager::new);

    let patterns = if let Some(app) = mgr.apps.iter_mut().find(|a| a.id == app_id) {
        app.enabled = enabled;
        app.process_patterns.clone()
    } else {
        vec![]
    };

    if !enabled {
        // Мгновенно размораживаем приложение (SIGCONT), если защиту выключили
        if let Some(pids) = mgr.frozen_pids.remove(app_id) {
            for pid in pids {
                #[cfg(unix)]
                unsafe {
                    libc::kill(pid as libc::pid_t, libc::SIGCONT);
                }
            }
        }
        // Также отправляем SIGCONT всем текущим PIDs приложения на случай, если они были на паузе
        let current_pids = find_pids_for_app(&patterns);
        for pid in current_pids {
            #[cfg(unix)]
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGCONT);
            }
        }
    } else {
        // Приложение включено пользователем. Если сеть сейчас недоверена и тоннель выключен,
        // сразу замораживаем его
        let is_trusted = crate::network_detector::get_current_network_info().is_trusted;
        let is_connected = {
            let state = app_handle.state::<crate::engine::EngineState>();
            let guard = state.0.lock().unwrap();
            matches!(&*guard, crate::engine::Slot::Connected(_))
        };
        if !is_trusted && !is_connected {
            let current_pids = find_pids_for_app(&patterns);
            for &pid in &current_pids {
                #[cfg(unix)]
                unsafe {
                    libc::kill(pid as libc::pid_t, libc::SIGSTOP);
                }
            }
            if !current_pids.is_empty() {
                mgr.frozen_pids.insert(app_id.to_string(), current_pids);
            }
        }
    }

    let is_any_frozen = !mgr.frozen_pids.is_empty();
    let _ = app_handle.emit("apps-protection-frozen", is_any_frozen);

    let enabled_ids: HashSet<String> = mgr
        .apps
        .iter()
        .filter(|a| a.enabled)
        .map(|a| a.id.clone())
        .collect();
    save_persisted_enabled(&enabled_ids);
    drop(lock);

    crate::network_watcher::trigger_immediate_check(app_handle);
    get_apps_status()
}

pub fn set_global_protection(app_handle: &AppHandle, enabled: bool) {
    let mut lock = PROTECTOR_STATE.lock().unwrap();
    let mgr = lock.get_or_insert_with(ProtectorManager::new);
    mgr.global_enabled = enabled;
    for app in &mut mgr.apps {
        app.enabled = enabled;
    }

    if !enabled {
        // Размораживаем абсолютно все приложения
        for (_, pids) in mgr.frozen_pids.drain() {
            for pid in pids {
                #[cfg(unix)]
                unsafe {
                    libc::kill(pid as libc::pid_t, libc::SIGCONT);
                }
            }
        }
        for app in &mgr.apps {
            let current_pids = find_pids_for_app(&app.process_patterns);
            for pid in current_pids {
                #[cfg(unix)]
                unsafe {
                    libc::kill(pid as libc::pid_t, libc::SIGCONT);
                }
            }
        }
        let _ = app_handle.emit("apps-protection-frozen", false);
    }

    let enabled_ids: HashSet<String> = mgr
        .apps
        .iter()
        .filter(|a| a.enabled)
        .map(|a| a.id.clone())
        .collect();
    save_persisted_enabled(&enabled_ids);
    drop(lock);

    crate::network_watcher::trigger_immediate_check(app_handle);
}

pub fn freeze_protected_apps(app_handle: &AppHandle) -> usize {
    let mut lock = PROTECTOR_STATE.lock().unwrap();
    let mgr = lock.get_or_insert_with(ProtectorManager::new);

    let mut total_frozen = 0;
    for app in &mgr.apps {
        if !app.enabled {
            continue;
        }
        let pids = find_pids_for_app(&app.process_patterns);
        for &pid in &pids {
            #[cfg(unix)]
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGSTOP);
            }
            total_frozen += 1;
        }
        if !pids.is_empty() {
            mgr.frozen_pids.insert(app.id.clone(), pids);
        }
    }

    let is_any_frozen = !mgr.frozen_pids.is_empty();
    let _ = app_handle.emit("apps-protection-frozen", is_any_frozen);
    total_frozen
}

pub fn unfreeze_protected_apps(app_handle: &AppHandle) -> usize {
    let mut lock = PROTECTOR_STATE.lock().unwrap();
    let mgr = lock.get_or_insert_with(ProtectorManager::new);

    let mut total_resumed = 0;
    for (_, pids) in mgr.frozen_pids.drain() {
        for pid in pids {
            #[cfg(unix)]
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGCONT);
            }
            total_resumed += 1;
        }
    }

    let _ = app_handle.emit("apps-protection-frozen", false);
    total_resumed
}

pub fn has_enabled_apps() -> bool {
    let mut lock = PROTECTOR_STATE.lock().unwrap();
    let mgr = lock.get_or_insert_with(ProtectorManager::new);
    mgr.apps.iter().any(|a| a.enabled)
}

#[allow(dead_code)]
pub fn is_frozen() -> bool {
    let mut lock = PROTECTOR_STATE.lock().unwrap();
    let mgr = lock.get_or_insert_with(ProtectorManager::new);
    !mgr.frozen_pids.is_empty()
}

#[tauri::command]
pub fn list_protected_apps() -> Vec<ProtectedAppItem> {
    get_apps_status()
}

#[tauri::command]
pub fn update_app_protection(app: AppHandle, app_id: String, enabled: bool) -> Vec<ProtectedAppItem> {
    toggle_app_protection(&app, &app_id, enabled)
}

#[tauri::command]
pub fn set_apps_protection_enabled(app: AppHandle, enabled: bool) -> bool {
    set_global_protection(&app, enabled);
    enabled
}
