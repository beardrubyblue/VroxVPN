pub mod ai_routes;
pub mod dns_audit;
pub mod ip_consensus;
pub mod system_checks;
pub mod types;

use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use types::SecurityAuditReport;

pub(crate) fn is_available() -> bool {
    #[cfg(target_os = "ios")]
    {
        crate::mac_window::is_ios_app_on_mac()
    }
    #[cfg(not(target_os = "ios"))]
    {
        true
    }
}

const UNAVAILABLE_ON_IOS: &str = "Security audit is unavailable on iPhone and iPad";

pub async fn run_full_security_audit(
    client: &reqwest::Client,
    expected_country: Option<&str>,
) -> SecurityAuditReport {
    let (ipv4, ai_routes, direct_apps) = futures::join!(
        ip_consensus::check_ipv4_consensus(client),
        ai_routes::check_ai_routes(client),
        async { system_checks::check_direct_apps() },
    );

    let exp_country = expected_country.or(ipv4.country_code.as_deref());

    let (ipv6, dns) = futures::join!(
        ip_consensus::check_ipv6(client, exp_country),
        dns_audit::check_dns_resolver(client, exp_country),
    );

    let timezone = system_checks::check_timezone(ipv4.timezone.as_deref());

    let has_leak = ipv6.status == "leaking"
        || (!dns.matches_exit && dns.dns_ip.is_some())
        || ai_routes.iter().any(|r| r.status == "blocked");

    let is_allowed = if let Some(ip) = ipv4.consensus_ip.as_deref() {
        crate::allowed_rules::is_allowed(ip, ipv4.country_code.as_deref())
    } else {
        true
    };

    let has_warning = !ipv4.is_consistent || !timezone.matches || !is_allowed;

    let overall_status = if has_leak {
        "leak".to_string()
    } else if has_warning {
        "warning".to_string()
    } else {
        "secure".to_string()
    };

    let checked_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    SecurityAuditReport {
        ipv4,
        ipv6,
        dns,
        timezone,
        ai_routes,
        direct_apps,
        overall_status,
        checked_at,
    }
}

pub async fn update_tray_indicator(
    app: &AppHandle,
    #[allow(unused)] connected: bool,
) -> types::IpConsensusResult {
    let client = reqwest::Client::new();
    let ipv4 = ip_consensus::check_ipv4_consensus(&client).await;

    let is_trusted_net = crate::network_detector::get_current_network_info().is_trusted;
    let is_allowed = if let Some(ip) = ipv4.consensus_ip.as_deref() {
        crate::allowed_rules::is_allowed(ip, ipv4.country_code.as_deref())
    } else {
        false
    };

    let is_safe = is_trusted_net || (connected && is_allowed);

    if is_safe {
        crate::app_protector::unfreeze_protected_apps(app);
    } else if crate::app_protector::has_enabled_apps() {
        crate::app_protector::freeze_protected_apps(app);
    }

    #[cfg(desktop)]
    {
        let flag = if ipv4.flag.is_empty() {
            "🌐"
        } else {
            &ipv4.flag
        };
        let ip_str = ipv4.consensus_ip.as_deref().unwrap_or("...");
        let is_frozen = crate::app_protector::is_frozen();

        let status_color = if is_frozen {
            crate::tray::StatusColor::Orange
        } else if !connected {
            if is_trusted_net {
                crate::tray::StatusColor::Green
            } else {
                crate::tray::StatusColor::Gray
            }
        } else if is_allowed {
            crate::tray::StatusColor::Green
        } else {
            crate::tray::StatusColor::Yellow
        };

        let formatted_title = format!("{flag} {ip_str}");
        if let Some(tray) = app.tray_by_id("main") {
            let dot_icon = crate::tray::create_dot_icon(status_color);
            let _ = tray.set_icon_with_as_template(Some(dot_icon), false);
            let _ = tray.set_title(Some(&formatted_title));
        }
    }

    let _ = app.emit("security-ip-updated", &ipv4);
    ipv4
}

#[tauri::command]
pub async fn get_security_audit_report(
    app: AppHandle,
    expected_country: Option<String>,
) -> Result<SecurityAuditReport, String> {
    if !is_available() {
        return Err(UNAVAILABLE_ON_IOS.into());
    }

    let client = reqwest::Client::new();
    let report = run_full_security_audit(&client, expected_country.as_deref()).await;
    let _ = app.emit("security-audit-report-updated", &report);
    Ok(report)
}

#[tauri::command]
pub async fn refresh_tray_ip(
    app: AppHandle,
    connected: bool,
) -> Result<types::IpConsensusResult, String> {
    if !is_available() {
        return Err(UNAVAILABLE_ON_IOS.into());
    }

    Ok(update_tray_indicator(&app, connected).await)
}
