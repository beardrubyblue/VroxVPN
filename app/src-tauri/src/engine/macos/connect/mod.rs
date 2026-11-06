//! Старт тоннеля: создание/сохранение `NETunnelProviderManager`,
//! `startVPNTunnelAndReturnError`, ожидание реального результата
//! (`wait_result`) и наблюдатель за неожиданным разрывом после удачного
//! коннекта (`disconnect_watcher`).

mod disconnect_watcher;
mod wait_result;

use objc2_foundation::NSString;
use objc2_network_extension::NETunnelProviderProtocol;
use tauri::AppHandle;

use disconnect_watcher::watch_for_unexpected_disconnect;
use wait_result::wait_for_connect_result_blocking;

use super::manager::{
    build_provider_configuration, load_from_preferences_blocking, load_or_create_manager_blocking,
    nserror_to_string, save_to_preferences_blocking, PROVIDER_BUNDLE_ID,
};
use crate::config_gen::{self, ExcludedRoutes};
use crate::engine::ConnectionHandle;
use vrox_core::subscription::Server;

/// Вся синхронная objc2-логика старта тоннеля — выполняется целиком на
/// одном blocking-потоке (см. doc-комментарий модуля `engine::macos`).
/// `app` нужен здесь только для `watch_for_unexpected_disconnect`
/// (excluded routes/provider config уже посчитаны заранее, до перехода
/// на blocking-поток — `config_gen`-функциям нужен `&AppHandle` для
/// geoip/geosite, а сам `AppHandle` передаём по значению, он `Send`).
fn spawn_client_blocking(
    app: AppHandle,
    server: &Server,
    config_json: &str,
    excluded: &ExcludedRoutes,
    inet4_addr: &str,
    mtu: u32,
) -> Result<(), String> {
    let manager = load_or_create_manager_blocking()?;

    let proto = unsafe { NETunnelProviderProtocol::new() };
    unsafe {
        proto.setProviderBundleIdentifier(Some(&NSString::from_str(PROVIDER_BUNDLE_ID)));
        proto.setServerAddress(Some(&NSString::from_str(&server.host)));
        // includeAllNetworks СОЗНАТЕЛЬНО НЕ включаем — подтверждено
        // вживую (две полные потери интернета, требующие перезагрузки
        // Mac, прежде чем поняли причину): этот флаг блокирует ВЕСЬ
        // исходящий трафик системы, включая собственное соединение
        // расширения к VPN-серверу, сразу при переходе в "Connecting" —
        // до того, как setTunnelNetworkSettings вызван или startTunnel
        // завершился успехом. netunnel сам устанавливает UDP-соединение
        // к hysteria2-серверу ВНУТРИ startTunnel — то есть собственный
        // трафик тоннеля тоже блокируется этим флагом, и тоннель никогда
        // не поднимается. Документированная проблема Apple (chicken-
        // and-egg), не баг этого кода — Apple Developer Forums thread
        // 677102, wireguard-apple mailing list. Killswitch без него
        // слабее (только includedRoutes=[default] в
        // NEPacketTunnelNetworkSettings ПОСЛЕ удачного коннекта) —
        // пересмотреть отдельно, когда relay подтверждён рабочим.
        let config_dict = build_provider_configuration(config_json, excluded, inet4_addr, mtu);
        proto.setProviderConfiguration(Some(&config_dict));
        // excludeLocalNetworks/excludeAPNs/excludeCellularServices —
        // свойства NEVPNProtocol (родителя NETunnelProviderProtocol),
        // настраиваются ОДИН РАЗ здесь при создании профиля, НЕ в
        // Swift::startTunnel на NEPacketTunnelNetworkSettings (там их
        // нет вообще — поймано вживую: "has no member", не gating по
        // версии). Прямой ответ на наблюдение "память сама растёт даже
        // без активного использования" — фоновый системный/APNs-
        // трафик других приложений при системном VPN иначе тоже
        // считается нашими relay-соединениями в Go-коде. Требуют iOS
        // 16.4/macOS 13.3 (см. project.yml::deploymentTarget) — ниже
        // этих версий вызов был бы "unrecognized selector" в рантайме.
        proto.setExcludeLocalNetworks(true);
        proto.setExcludeAPNs(true);
        proto.setExcludeCellularServices(true);
    }

    unsafe {
        manager.setProtocolConfiguration(Some(&proto));
        manager.setLocalizedDescription(Some(&NSString::from_str(&format!(
            "vrox.vpn — {}",
            server.name
        ))));
        manager.setEnabled(true);
    }

    save_to_preferences_blocking(&manager)?;
    load_from_preferences_blocking(&manager)?;

    let connection = unsafe { manager.connection() };
    unsafe { connection.startVPNTunnelAndReturnError() }.map_err(|e| nserror_to_string(&e))?;

    wait_for_connect_result_blocking(&connection)?;
    watch_for_unexpected_disconnect(app, connection);
    Ok(())
}

pub async fn spawn_client(
    app: &AppHandle,
    server: &Server,
    ru_bypass: bool,
) -> Result<(ConnectionHandle, String), String> {
    // config_gen-вызовам нужен &AppHandle (geoip/geosite) — считаем их
    // ДО перехода на blocking-поток, не внутри него.
    // На macOS/iOS для Hysteria2 RU-обход перенесён внутрь Go-движка (In-Tunnel Smart Routing),
    // чтобы обеспечить честный fail-closed kill switch и не перегружать системные
    // маршруты Apple тысячами записей. В excludedRoutes ядра передаём только base (сервер + LAN).
    // Для импортированных WireGuard-профилей (где нет netunnel TCP/UDP proxy) сохраняем excludedRoutes.
    let is_wg = server.wireguard.is_some();
    let mut excluded = config_gen::generate_excluded_routes(app, server, if is_wg { ru_bypass } else { false })?;
    if let Some(profile) = &server.wireguard {
        crate::wireguard::provider::keep_tunnel_subnet(&mut excluded, profile);
    }
    // протокол узла: WireGuard — импортированный .conf, иначе hysteria2
    let mut provider_config = match &server.wireguard {
        Some(profile) => crate::wireguard::provider::provider_config_json(profile)?,
        None => config_gen::generate_provider_config_json(server),
    };
    if ru_bypass {
        if let Ok(dirs) = crate::bypass::dirs(app) {
            let (ru_ipv4, _ru_ipv6) = vrox_core::bypass::load_ru_cidrs(&dirs);
            let ru_domains = vrox_core::bypass::load_ru_domains(&dirs);
            provider_config["ruCIDRs"] = serde_json::to_value(ru_ipv4).unwrap_or_default();
            provider_config["ruDomains"] = serde_json::to_value(ru_domains).unwrap_or_default();
        }
    }
    let settings = crate::settings::load(app);
    let dpi_desync = settings
        .get("dpi_desync_enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    provider_config["dpiDesync"] = serde_json::json!(dpi_desync);
    // корпоративная сеть Texstor — автоматически, только на узле Texstor
    // Corp (на других узлах её адресов нет, см. config_gen/corp.rs)
    if config_gen::corp::is_corp_node(server) {
        config_gen::corp::apply_corp_network(&mut excluded, &mut provider_config);
    }
    let config_json = serde_json::to_string(&provider_config).map_err(|e| e.to_string())?;
    let inet4_addr = provider_config["inet4Addr"]
        .as_str()
        .unwrap_or("100.100.100.101")
        .to_string();
    let mtu = provider_config["mtu"].as_u64().unwrap_or(1500) as u32;
    let server = server.clone();
    let app_for_blocking = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        spawn_client_blocking(app_for_blocking, &server, &config_json, &excluded, &inet4_addr, mtu)
    })
    .await
    .map_err(|e| e.to_string())??;

    // ConnectionHandle на macOS — `()` (см. engine.rs): нет процесса,
    // который мы сами породили, тоннель живёт в `.appex`, управляемом
    // ОС. Второй элемент кортежа (на Linux — путь к YAML-конфигу) здесь
    // не нужен — kill_client заново грузит manager из system
    // preferences по bundle ID, не по этой строке.
    Ok(((), String::new()))
}
