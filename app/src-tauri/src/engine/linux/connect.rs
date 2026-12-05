//! Подготовка Linux-конфига и запуск помощника с системной аутентификацией.

use std::path::PathBuf;
use tauri::AppHandle;
use tauri_plugin_shell::ShellExt;
use vrox_core::subscription::Server;

use super::session::{self, ConnectionHandle};
use crate::{config_gen, resources};

fn sidecar_binary_path() -> Result<PathBuf, String> {
    let target = match std::env::consts::ARCH {
        "aarch64" => "vroxcore-aarch64-unknown-linux-gnu",
        _ => "vroxcore-x86_64-unknown-linux-gnu",
    };
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(ToOwned::to_owned))
    {
        for name in ["vroxcore", target] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    let dev_path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/binaries")).join(target);
    if dev_path.is_file() {
        return Ok(dev_path);
    }
    Err("Бинарник vroxcore не найден рядом с приложением или в src-tauri/binaries/".into())
}

pub async fn spawn_client(
    app: &AppHandle,
    server: &Server,
    kill_switch: bool,
) -> Result<(ConnectionHandle, String), String> {
    let (config_path, binary) = if server.wireguard.is_some() {
        (
            config_gen::generate_wireguard_config(app, server)?,
            PathBuf::new(),
        )
    } else {
        (config_gen::generate_config(server)?, sidecar_binary_path()?)
    };
    let corporate = if config_gen::corp::is_corp_node(server) {
        "yes"
    } else {
        "no"
    };
    let rules = if kill_switch {
        super::killswitch::rules(server)
    } else {
        String::new()
    };
    let helper = resources::resolve(app, "resources/privileged_helper.sh")?;
    let config_path = config_path.to_string_lossy().into_owned();
    let (events, child) = app
        .shell()
        .command("pkexec")
        .arg("--disable-internal-agent")
        .arg(helper)
        .args([
            "start",
            &config_path,
            &binary.to_string_lossy(),
            corporate,
            &rules,
        ])
        .spawn()
        .map_err(|error| error.to_string())?;

    let handle = session::wait_ready(app.clone(), events, child).await?;
    Ok((handle, config_path))
}
