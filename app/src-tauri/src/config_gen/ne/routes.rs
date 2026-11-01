//! Маршруты мимо тоннеля для NE/VpnService: что исключить и как вернуть
//! в тоннель отдельные подсети из исключённых частных диапазонов.

use tauri::AppHandle;
use vrox_core::bypass::load_ru_cidrs;
use vrox_core::config_gen::base_excluded_routes;
use vrox_core::subscription::Server;

use crate::bypass;

/// CIDR-диапазоны, которые НЕ должны идти в тоннель — аналог
/// `route.ipv4Exclude`/`ipv6Exclude` из YAML Linux-пути, но для NE
/// (macOS/iOS): там это не настройка sing-tun внутри hysteria2-клиента, а
/// `NEPacketTunnelNetworkSettings.excludedRoutes` на стороне Swift, до
/// того как тоннель поднят — поэтому отдельная функция, а не общий код с
/// `generate_config`.
///
/// ⚠ Сюда сознательно НЕ включены домены из `geosite::get_ru_domains`
/// (~1736 штук) — первая версия плана (см. git-историю ARCHITECTURE.md)
/// предполагала резолвить их все в IP заранее, при генерации конфига.
/// Проверка на месте показала: это плохая идея — 1736 блокирующих DNS-
/// резолвов на каждый connect означало бы реальные секунды/десятки
/// секунд задержки и кучу таймаутов на доменах, которые объект не
/// резолвит напрямую (некоторые записи geosite — суффиксы, не сами
/// резолвящиеся имена). Live-сниффинг (как на Linux, `dnssniff_linux.go`)
/// под NE, скорее всего, переезжает не сюда, а в `relayHandler.
/// NewPacketConnection` самого `netunnel` — там UDP-трафик к порту 53 и
/// так проходит через наш relay (NE не вырезает DNS из тоннеля так, как
/// это делает sing-tun AutoRoute на Linux), значит дозвон до резолвера
/// и ответ уже виден нашему коду без отдельного AF_PACKET-сниффера. Но
/// чтобы реально исключить разрешённый IP из тоннеля ПОСЛЕ старта, нужен
/// способ сообщить об этом обратно в Swift (повторный вызов
/// `setTunnelNetworkSettings` с обновлённым `excludedRoutes`) — это Go↔
/// Swift callback, который не спроектирован и не проверен: гадать про
/// него с одной стороны (Go, без реального NE) смысла нет. Поэтому здесь
/// — только статическая часть (сервер + приватные диапазоны + RU-geoip),
/// которая не имеет этой проблемы.
///
/// Используется только `engine::macos` / `engine::android::spawn_client` — на Linux этот код
/// не компилируется (`#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android"))]`, не `#[allow
/// (dead_code)]`: это не временно неподключённый код, а архитектурно
/// платформо-специфичная концепция, у Linux-пути своего эквивалента нет).
pub struct ExcludedRoutes {
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
}

pub fn generate_excluded_routes(
    app: &AppHandle,
    server: &Server,
    ru_bypass: bool,
) -> Result<ExcludedRoutes, String> {
    let (mut ipv4, mut ipv6) = base_excluded_routes(server);

    if ru_bypass {
        let (ru_ipv4, ru_ipv6) = load_ru_cidrs(&bypass::dirs(app)?);
        ipv4.extend(ru_ipv4);
        ipv6.extend(ru_ipv6);
    }

    Ok(ExcludedRoutes { ipv4, ipv6 })
}

/// Вернуть в тоннель адреса из исключённых частных диапазонов — общая
/// логика в `vrox_core::config_gen::keep_in_tunnel`.
pub fn keep_in_tunnel(excluded: &mut ExcludedRoutes, addresses: &[impl AsRef<str>]) {
    vrox_core::config_gen::keep_in_tunnel(&mut excluded.ipv4, addresses);
}
