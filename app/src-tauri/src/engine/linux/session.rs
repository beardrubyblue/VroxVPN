//! Подтверждение готовности и закрытие привилегированной сессии через stdin.

use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_shell::process::{CommandChild, CommandEvent};
use tokio::sync::watch;

use crate::engine::{EngineState, Slot};

#[derive(Clone, Copy)]
enum State {
    Starting,
    Ready(u32),
    Protected,
    Exited(Option<i32>),
}

pub struct ConnectionHandle {
    child: CommandChild,
    state: watch::Receiver<State>,
    tunnel_pid: u32,
}

impl ConnectionHandle {
    pub async fn stop(&mut self) -> Result<(), String> {
        if self.child.write(b"stop\n").is_err() && matches!(*self.state.borrow(), State::Exited(_))
        {
            return Ok(());
        }
        tokio::time::timeout(
            Duration::from_secs(10),
            self.state
                .wait_for(|state| matches!(state, State::Exited(_))),
        )
        .await
        .map_err(|_| "Не удалось дождаться остановки тоннеля".to_owned())?
        .map_err(|_| "Потерян канал управления тоннелем".to_owned())?;
        Ok(())
    }

    pub fn is_running(&self) -> bool {
        matches!(*self.state.borrow(), State::Ready(_))
    }

    pub fn is_protected(&self) -> bool {
        matches!(*self.state.borrow(), State::Protected)
    }

    pub fn tunnel_pid(&self) -> Option<u32> {
        (self.tunnel_pid != 0).then_some(self.tunnel_pid)
    }
}

pub(super) async fn wait_ready(
    app: AppHandle,
    mut events: tauri::async_runtime::Receiver<CommandEvent>,
    child: CommandChild,
) -> Result<ConnectionHandle, String> {
    let (state_tx, mut state) = watch::channel(State::Starting);
    tauri::async_runtime::spawn(async move {
        while let Some(event) = events.recv().await {
            match event {
                CommandEvent::Stdout(line) => {
                    let line = String::from_utf8_lossy(&line);
                    if line.trim() == "VROX_TUNNEL_PROTECTED" {
                        state_tx.send_replace(State::Protected);
                        let _ = app.emit("vpn-disconnected-unexpectedly", Option::<i32>::None);
                    } else if let Some(pid) = line
                        .trim()
                        .strip_prefix("VROX_TUNNEL_READY ")
                        .and_then(|pid| pid.parse().ok())
                    {
                        state_tx.send_replace(State::Ready(pid));
                    } else {
                        println!("[vroxcore] {line}");
                    }
                }
                CommandEvent::Stderr(line) => {
                    let message = String::from_utf8_lossy(&line);
                    crate::log_buffer::add_log("WARN", format!("[Linux] {message}"));
                }
                CommandEvent::Terminated(payload) => {
                    state_tx.send_replace(State::Exited(payload.code));
                    let state = app.state::<EngineState>();
                    let mut guard = state.0.lock().unwrap();
                    if matches!(&*guard, Slot::Connected(_)) {
                        *guard = Slot::Idle;
                        drop(guard);
                        let _ = app.emit("vpn-disconnected-unexpectedly", payload.code);
                    }
                }
                _ => {}
            }
        }
    });

    let ready = *tokio::time::timeout(
        Duration::from_secs(150),
        state.wait_for(|state| !matches!(state, State::Starting)),
    )
    .await
    .map_err(|_| "Истекло время ожидания подключения".to_owned())?
    .map_err(|_| "Потерян канал управления тоннелем".to_owned())?;
    match ready {
        State::Ready(tunnel_pid) => Ok(ConnectionHandle {
            child,
            state,
            tunnel_pid,
        }),
        State::Exited(Some(126)) => Err("Подключение отменено в диалоге авторизации".into()),
        State::Exited(Some(127)) => Err("Требуется авторизация администратора в Polkit".into()),
        _ => Err("Не удалось открыть тоннель. Подробности в журнале".into()),
    }
}
