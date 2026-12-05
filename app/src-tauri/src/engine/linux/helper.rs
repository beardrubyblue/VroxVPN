use std::process::Command;

use tauri::AppHandle;

pub(super) fn run_helper(app: &AppHandle, args: &[&str]) -> Result<(), String> {
    let helper = crate::resources::resolve(app, "resources/privileged_helper.sh")?;
    let status = Command::new("pkexec")
        .arg("--disable-internal-agent")
        .arg(helper)
        .args(args)
        .status()
        .map_err(|error| error.to_string())?;
    match status.code() {
        Some(0) => Ok(()),
        Some(126) => Err("Операция отменена в диалоге авторизации".into()),
        Some(127) => Err("Требуется авторизация администратора в Polkit".into()),
        code => Err(format!("Системная операция завершилась с кодом {code:?}")),
    }
}
