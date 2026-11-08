use serde::{Deserialize, Serialize};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleProfile {
    pub name: String,
    pub allowed_countries: Vec<String>,
    pub allowed_ips: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AllowedRulesState {
    pub active_profile: String,
    pub profiles: Vec<RuleProfile>,
}

static RULES_STATE: Mutex<Option<AllowedRulesState>> = Mutex::new(None);

fn default_rules() -> AllowedRulesState {
    let default_profile = RuleProfile {
        name: "Основной".into(),
        allowed_countries: vec!["DE".into(), "NL".into()],
        allowed_ips: vec!["72.56.67.81".into(), "31.77.168.183".into()],
    };
    AllowedRulesState {
        active_profile: "Основной".into(),
        profiles: vec![default_profile],
    }
}

pub fn get_rules() -> AllowedRulesState {
    let mut lock = RULES_STATE.lock().unwrap();
    let state = lock.get_or_insert_with(default_rules);
    state.clone()
}

pub fn add_country(country: String) -> AllowedRulesState {
    let mut lock = RULES_STATE.lock().unwrap();
    let state = lock.get_or_insert_with(default_rules);
    let code = country.trim().to_uppercase();
    if let Some(p) = state.profiles.iter_mut().find(|p| p.name == state.active_profile) {
        if !p.allowed_countries.contains(&code) {
            p.allowed_countries.push(code);
        }
    }
    state.clone()
}

pub fn remove_country(country: &str) -> AllowedRulesState {
    let mut lock = RULES_STATE.lock().unwrap();
    let state = lock.get_or_insert_with(default_rules);
    let code = country.trim().to_uppercase();
    if let Some(p) = state.profiles.iter_mut().find(|p| p.name == state.active_profile) {
        p.allowed_countries.retain(|c| c != &code);
    }
    state.clone()
}

pub fn add_ip(ip: String) -> AllowedRulesState {
    let mut lock = RULES_STATE.lock().unwrap();
    let state = lock.get_or_insert_with(default_rules);
    let trimmed = ip.trim().to_string();
    if let Some(p) = state.profiles.iter_mut().find(|p| p.name == state.active_profile) {
        if !p.allowed_ips.contains(&trimmed) {
            p.allowed_ips.push(trimmed);
        }
    }
    state.clone()
}

pub fn remove_ip(ip: &str) -> AllowedRulesState {
    let mut lock = RULES_STATE.lock().unwrap();
    let state = lock.get_or_insert_with(default_rules);
    let trimmed = ip.trim();
    if let Some(p) = state.profiles.iter_mut().find(|p| p.name == state.active_profile) {
        p.allowed_ips.retain(|i| i != trimmed);
    }
    state.clone()
}

pub fn is_allowed(ip: &str, country: Option<&str>) -> bool {
    let state = get_rules();
    if let Some(profile) = state.profiles.iter().find(|p| p.name == state.active_profile) {
        if profile.allowed_ips.iter().any(|i| i == ip) {
            return true;
        }
        if let Some(c) = country {
            if profile.allowed_countries.iter().any(|ac| ac.eq_ignore_ascii_case(c)) {
                return true;
            }
        }
    }
    false
}

#[tauri::command]
pub fn get_allowed_rules() -> AllowedRulesState {
    get_rules()
}

#[tauri::command]
pub fn add_allowed_country(country: String) -> AllowedRulesState {
    add_country(country)
}

#[tauri::command]
pub fn remove_allowed_country(country: String) -> AllowedRulesState {
    remove_country(&country)
}

#[tauri::command]
pub fn add_allowed_ip(ip: String) -> AllowedRulesState {
    add_ip(ip)
}

#[tauri::command]
pub fn remove_allowed_ip(ip: String) -> AllowedRulesState {
    remove_ip(&ip)
}

#[tauri::command]
pub fn check_is_allowed(ip: String, country: Option<String>) -> bool {
    is_allowed(&ip, country.as_deref())
}
