//! Конфиг hysteria2 под платформу. Общая часть (YAML, исключения из
//! тоннеля) — в vrox-core; здесь то, что зависит от способа запуска:
//! файл для sidecar на Linux (`linux`), JSON и excludedRoutes для NE /
//! VpnService (`ne`), корпоративная сеть Texstor на всех платформах (`corp`).

pub mod corp;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android"))]
mod ne;

#[cfg(target_os = "linux")]
pub use linux::{generate_config, generate_wireguard_config};
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android"))]
pub use ne::{
    generate_excluded_routes, generate_provider_config_json, keep_in_tunnel, ExcludedRoutes,
};
/// Ordinary Hysteria2 profiles use our shared selective routes. Corporate and
/// manually imported protocols keep their own routing policy.
pub fn routing_policy(server: &vrox_core::subscription::Server) -> Option<vrox_core::config_gen::RoutingPolicy> {
    (server.resolved_protocol() == "hysteria2" && !corp::is_corp_node(server))
        .then(vrox_core::config_gen::RoutingPolicy::default)
}
