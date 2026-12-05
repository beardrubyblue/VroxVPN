//! Маршруты мимо тоннеля для NE/VpnService: что исключить и как вернуть
//! в тоннель отдельные подсети из исключённых частных диапазонов.

use vrox_core::config_gen::base_excluded_routes;
use vrox_core::subscription::Server;

pub struct ExcludedRoutes {
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
}

pub fn generate_excluded_routes(server: &Server) -> ExcludedRoutes {
    let (ipv4, ipv6) = base_excluded_routes(server);
    ExcludedRoutes { ipv4, ipv6 }
}

/// Вернуть в тоннель адреса из исключённых частных диапазонов — общая
/// логика в `vrox_core::config_gen::keep_in_tunnel`.
pub fn keep_in_tunnel(excluded: &mut ExcludedRoutes, addresses: &[impl AsRef<str>]) {
    vrox_core::config_gen::keep_in_tunnel(&mut excluded.ipv4, addresses);
}
