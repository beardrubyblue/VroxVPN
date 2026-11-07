//! Запрос логов у .appex расширения через sendProviderMessage.

use std::sync::mpsc;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2_foundation::{NSData, NSError};
use objc2_network_extension::NETunnelProviderSession;

use super::manager::{load_or_create_manager_blocking, nserror_to_string};
use crate::log_buffer::LogEntry;

pub fn get_logs_blocking() -> Result<Vec<LogEntry>, String> {
    let manager = load_or_create_manager_blocking()?;
    let connection = unsafe { manager.connection() };
    let session = Retained::downcast::<NETunnelProviderSession>(connection)
        .map_err(|_| "тоннель не запущен".to_string())?;

    let (tx, rx) = mpsc::channel::<Option<Retained<NSData>>>();
    let response_handler = RcBlock::new(move |data: *mut NSData| {
        let owned = unsafe { Retained::retain(data) };
        let _ = tx.send(owned);
    });

    let message = NSData::with_bytes(b"getLogs");
    let mut error: Option<Retained<NSError>> = None;
    let sent = unsafe {
        session.sendProviderMessage_returnError_responseHandler(
            &message,
            Some(&mut error),
            Some(&response_handler),
        )
    };
    if !sent {
        let msg = error
            .as_deref()
            .map(nserror_to_string)
            .unwrap_or_else(|| "sendProviderMessage вернул NO".to_string());
        return Err(format!("sendProviderMessage: {msg}"));
    }

    let response = rx
        .recv_timeout(std::time::Duration::from_secs(3))
        .map_err(|_| "getLogs: таймаут ответа от .appex".to_string())?
        .ok_or_else(|| "getLogs: .appex вернул пустой ответ".to_string())?;

    let bytes = response.to_vec();
    let entries: Vec<LogEntry> = serde_json::from_slice(&bytes).unwrap_or_default();
    Ok(entries)
}

pub fn clear_logs_blocking() -> Result<(), String> {
    let manager = load_or_create_manager_blocking()?;
    let connection = unsafe { manager.connection() };
    if let Ok(session) = Retained::downcast::<NETunnelProviderSession>(connection) {
        let (tx, rx) = mpsc::channel::<Option<Retained<NSData>>>();
        let response_handler = RcBlock::new(move |data: *mut NSData| {
            let owned = unsafe { Retained::retain(data) };
            let _ = tx.send(owned);
        });

        let message = NSData::with_bytes(b"clearLogs");
        let mut error: Option<Retained<NSError>> = None;
        let sent = unsafe {
            session.sendProviderMessage_returnError_responseHandler(
                &message,
                Some(&mut error),
                Some(&response_handler),
            )
        };
        if sent {
            let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
        }
    }
    Ok(())
}
