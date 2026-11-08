use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::process::Command;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};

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
    pub apps: Vec<ProtectedAppItem>,
    pub frozen_pids: HashMap<String, Vec<u32>>,
}

impl ProtectorManager {
    pub fn new() -> Self {
        let default_apps = vec![
            ProtectedAppItem {
                id: "chatgpt".into(),
                name: "ChatGPT".into(),
                category: "ai".into(),
                process_patterns: vec!["ChatGPT".into()],
                enabled: true,
                is_running: false,
                is_frozen: false,
            },
            ProtectedAppItem {
                id: "claude".into(),
                name: "Claude".into(),
                category: "ai".into(),
                process_patterns: vec!["Claude".into(), "claude".into()],
                enabled: true,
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

        Self {
            global_enabled: false,
            apps: default_apps,
            frozen_pids: HashMap::new(),
        }
    }
}

pub fn get_apps_status() -> Vec<ProtectedAppItem> {
    let mut lock = PROTECTOR_STATE.lock().unwrap();
    let mgr = lock.get_or_insert_with(ProtectorManager::new);

    for app in &mut mgr.apps {
        let mut running = false;
        for pat in &app.process_patterns {
            if let Ok(output) = Command::new("pgrep").arg("-i").arg(pat).output() {
                if output.status.success() && !output.stdout.is_empty() {
                    running = true;
                    break;
                }
            }
        }
        app.is_running = running;
        app.is_frozen = mgr.frozen_pids.contains_key(&app.id);
    }

    mgr.apps.clone()
}

pub fn toggle_app_protection(app_id: &str, enabled: bool) -> Vec<ProtectedAppItem> {
    let mut lock = PROTECTOR_STATE.lock().unwrap();
    let mgr = lock.get_or_insert_with(ProtectorManager::new);
    if let Some(app) = mgr.apps.iter_mut().find(|a| a.id == app_id) {
        app.enabled = enabled;
    }
    drop(lock);
    get_apps_status()
}

pub fn set_global_protection(enabled: bool) {
    let mut lock = PROTECTOR_STATE.lock().unwrap();
    let mgr = lock.get_or_insert_with(ProtectorManager::new);
    mgr.global_enabled = enabled;
}

pub fn freeze_protected_apps(app_handle: &AppHandle) {
    let mut lock = PROTECTOR_STATE.lock().unwrap();
    let mgr = lock.get_or_insert_with(ProtectorManager::new);
    if !mgr.global_enabled {
        return;
    }

    for app in &mgr.apps {
        if !app.enabled {
            continue;
        }
        for pat in &app.process_patterns {
            let _ = Command::new("pkill").arg("-STOP").arg("-i").arg(pat).output();
        }
        mgr.frozen_pids.insert(app.id.clone(), vec![1]);
    }

    let _ = app_handle.emit("apps-protection-frozen", true);
}

pub fn unfreeze_protected_apps(app_handle: &AppHandle) {
    let mut lock = PROTECTOR_STATE.lock().unwrap();
    let mgr = lock.get_or_insert_with(ProtectorManager::new);

    for app in &mgr.apps {
        for pat in &app.process_patterns {
            let _ = Command::new("pkill").arg("-CONT").arg("-i").arg(pat).output();
        }
    }
    mgr.frozen_pids.clear();
    let _ = app_handle.emit("apps-protection-frozen", false);
}

#[tauri::command]
pub fn list_protected_apps() -> Vec<ProtectedAppItem> {
    get_apps_status()
}

#[tauri::command]
pub fn update_app_protection(app_id: String, enabled: bool) -> Vec<ProtectedAppItem> {
    toggle_app_protection(&app_id, enabled)
}

#[tauri::command]
pub fn set_apps_protection_enabled(enabled: bool) -> bool {
    set_global_protection(enabled);
    enabled
}
