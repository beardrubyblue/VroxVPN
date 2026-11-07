//! Внутрипроцессный кольцевой буфер логов приложения.
//! Хранит последние MAX_LOGS сообщений для отображения в UI.

use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::SystemTime;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LogEntry {
    pub time: String,
    pub level: String,
    pub msg: String,
}

const MAX_LOGS: usize = 500;

static LOG_BUFFER: Mutex<Vec<LogEntry>> = Mutex::new(Vec::new());

pub fn add_log(level: &str, msg: impl Into<String>) {
    let now = SystemTime::now();
    let time_str = match now.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => {
            let total_secs = d.as_secs();
            let hours = (total_secs / 3600) % 24;
            let mins = (total_secs / 60) % 60;
            let secs = total_secs % 60;
            format!("{:02}:{:02}:{:02}", hours, mins, secs)
        }
        Err(_) => "00:00:00".to_string(),
    };

    let mut buf = LOG_BUFFER.lock().unwrap();
    if buf.len() >= MAX_LOGS {
        buf.remove(0);
    }
    buf.push(LogEntry {
        time: time_str,
        level: level.to_string(),
        msg: msg.into(),
    });
}

pub fn get_app_logs() -> Vec<LogEntry> {
    LOG_BUFFER.lock().unwrap().clone()
}

pub fn clear_app_logs() {
    LOG_BUFFER.lock().unwrap().clear();
}
