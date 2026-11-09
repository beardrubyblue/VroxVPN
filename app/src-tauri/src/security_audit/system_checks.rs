use super::types::{DirectAppsAuditResult, TimezoneResult};

pub fn check_direct_apps() -> DirectAppsAuditResult {
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        if let Ok(output) = Command::new("scutil").arg("--proxy").output() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let has_http = stdout.contains("HTTPEnable : 1");
            let has_https = stdout.contains("HTTPSEnable : 1");
            let has_socks = stdout.contains("SOCKSEnable : 1");
            if has_http || has_https || has_socks {
                return DirectAppsAuditResult {
                    system_proxy_set: true,
                    details: "Включён системный прокси. Программы без поддержки прокси могут идти в обход."
                        .to_string(),
                };
            }
        }
    }

    let has_env = std::env::var("http_proxy").is_ok()
        || std::env::var("https_proxy").is_ok()
        || std::env::var("ALL_PROXY").is_ok();

    if has_env {
        DirectAppsAuditResult {
            system_proxy_set: true,
            details: "Заданы переменные HTTP_PROXY. Консольные утилиты используют прокси."
                .to_string(),
        }
    } else {
        DirectAppsAuditResult {
            system_proxy_set: false,
            details: "Системный прокси не задан — весь трафик идёт через сетевой адаптер vrox.vpn."
                .to_string(),
        }
    }
}

pub fn check_timezone(ip_timezone: Option<&str>) -> TimezoneResult {
    let client_tz = detect_local_timezone();
    let mut matches = true;
    let mut warning = None;

    if let Some(ip_tz) = ip_timezone {
        if !client_tz.is_empty() && !ip_tz.is_empty() && !client_tz.eq_ignore_ascii_case(ip_tz) {
            matches = false;
            warning = Some(format!(
                "На компьютере {client_tz}, а в стране IP {ip_tz}. Сайты и биржи видят расхождение часового пояса."
            ));
        }
    }

    TimezoneResult {
        client_timezone: client_tz,
        ip_timezone: ip_timezone.map(String::from),
        matches,
        warning,
    }
}

fn detect_local_timezone() -> String {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        if let Ok(path) = std::fs::read_link("/etc/localtime") {
            let s = path.to_string_lossy().to_string();
            if let Some(pos) = s.find("zoneinfo/") {
                return s[pos + "zoneinfo/".len()..].to_string();
            }
        }
    }
    std::env::var("TZ").unwrap_or_else(|_| "Local".to_string())
}
