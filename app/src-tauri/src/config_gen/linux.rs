//! Linux: YAML-конфиг для sidecar `vroxcore` пишется файлом в
//! CONFIG_DIR (сам YAML — vrox_core::config_gen::generate_yaml, общий со
//! шлюзом vroxgw).

use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::PathBuf;

use tauri::AppHandle;
use vrox_core::config_gen::{generate_yaml, TunRouting};
use vrox_core::subscription::Server;

const CONFIG_DIR: &str = "/tmp/vroxory-vpn";

fn safe_filename(name: &str) -> String {
    let mut result = String::new();
    let mut last_was_underscore = false;
    for c in name.chars() {
        let mapped = if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            c
        } else {
            '_'
        };
        if mapped == '_' {
            if !last_was_underscore {
                result.push('_');
            }
            last_was_underscore = true;
        } else {
            result.push(mapped);
            last_was_underscore = false;
        }
    }
    let trimmed = result.trim_matches('_');
    if trimmed.is_empty() {
        "server".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Создаёт CONFIG_DIR с правами 0700 (только текущий пользователь) —
/// конфиг внутри содержит пароль сервера в открытом виде. Отдельно
/// проверяет, что путь не подменили симлинком (классическая TOCTOU-
/// атака на предсказуемое имя в общем `/tmp`): если по этому пути
/// уже лежит симлинк — отказываемся следовать ему.
fn ensure_private_config_dir() -> Result<(), String> {
    if let Ok(meta) = std::fs::symlink_metadata(CONFIG_DIR) {
        if meta.file_type().is_symlink() {
            return Err(format!("{CONFIG_DIR} — симлинк, отказ"));
        }
        std::fs::set_permissions(CONFIG_DIR, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(CONFIG_DIR)
        .map_err(|e| e.to_string())
}

/// Генерирует YAML конфиг для сервера и возвращает путь к файлу.
pub fn generate_config(
    server: &Server,
) -> Result<PathBuf, String> {
    ensure_private_config_dir()?;
    // корпоративная сеть Texstor: её подсети в тоннель (DNS — отдельно,
    // engine/linux/connect.rs через helper `corp-dns`)
    let keep: &[&str] = if super::corp::is_corp_node(server) { &super::corp::CORP_SUBNETS } else { &[] };
    let policy = super::routing_policy(server);
    let routing = policy.as_ref().map(|policy| TunRouting {
        policy, system_dns: true, ipv6: true, health_proxy: None,
    });
    let yaml_str = generate_yaml(server, routing, keep)?;

    // суффикс-хэш от host:port — без него два сервера, чьи имена совпадают
    // после санитизации (например "Server #1" и "Server_#1" оба дают
    // "Server_1"), перезаписывали бы конфиг друг друга
    let filename = format!(
        "{}_{:x}.yaml",
        safe_filename(&server.name),
        {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            (&server.host, server.port).hash(&mut hasher);
            hasher.finish() & 0xffff
        }
    );
    let path = PathBuf::from(CONFIG_DIR).join(filename);
    std::fs::write(&path, yaml_str).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;

    Ok(path)
}

/// Генерирует .conf конфиг WireGuard / AmneziaWG для Linux и возвращает путь к файлу.
pub fn generate_wireguard_config(
    _app: &AppHandle,
    server: &Server,
) -> Result<PathBuf, String> {
    let profile = server.wireguard.as_ref().ok_or("Server has no WireGuard profile")?;
    ensure_private_config_dir()?;

    let (host, port) = profile.endpoint_host_port()?;
    let (ipv4, ipv6) = vrox_core::config_gen::resolve_server_addresses(&host);
    let endpoint = match (ipv4.first(), ipv6.first()) {
        (Some(ip), _) => format!("{ip}:{port}"),
        (None, Some(ip)) => format!("[{ip}]:{port}"),
        (None, None) => return Err(format!("Не удалось найти адрес сервера {host}")),
    };

    let mut conf = String::new();
    conf.push_str("[Interface]\n");
    conf.push_str(&format!("PrivateKey = {}\n", profile.private_key));
    if !profile.addresses.is_empty() {
        conf.push_str(&format!("Address = {}\n", profile.addresses.join(", ")));
    }
    let mtu = profile.mtu.unwrap_or(1280);
    conf.push_str(&format!("MTU = {}\n", mtu));

    if super::corp::is_corp_node(server) {
        conf.push_str("DNS = 10.8.0.53\n");
    } else {
        conf.push_str("DNS = 1.1.1.1, 1.0.0.1\n");
    }

    for (k, v) in &profile.obfuscation {
        let normalized = k.to_ascii_lowercase();
        let key_capitalized = match normalized.as_str() {
            "jc" => "Jc",
            "jmin" => "Jmin",
            "jmax" => "Jmax",
            "s1" => "S1",
            "s2" => "S2",
            "s3" => "S3",
            "s4" => "S4",
            "h1" => "H1",
            "h2" => "H2",
            "h3" => "H3",
            "h4" => "H4",
            "i1" => "I1",
            "i2" => "I2",
            "i3" => "I3",
            "i4" => "I4",
            "i5" => "I5",
            other => other,
        };
        conf.push_str(&format!("{} = {}\n", key_capitalized, v));
    }

    conf.push_str("\n[Peer]\n");
    conf.push_str(&format!("PublicKey = {}\n", profile.peer.public_key));
    if !profile.peer.preshared_key.is_empty() {
        conf.push_str(&format!("PresharedKey = {}\n", profile.peer.preshared_key));
    }
    conf.push_str(&format!("Endpoint = {}\n", endpoint));

    let allowed_ips = if !profile.peer.allowed_ips.is_empty() {
        profile.peer.allowed_ips.join(", ")
    } else {
        "0.0.0.0/0, ::/0".to_string()
    };
    conf.push_str(&format!("AllowedIPs = {}\n", allowed_ips));

    let keepalive = if profile.peer.persistent_keepalive > 0 {
        profile.peer.persistent_keepalive
    } else {
        25
    };
    conf.push_str(&format!("PersistentKeepalive = {}\n", keepalive));

    let filename = format!(
        "{}_{:x}.conf",
        safe_filename(&server.name),
        {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            (&server.host, server.port).hash(&mut hasher);
            hasher.finish() & 0xffff
        }
    );
    let path = PathBuf::from(CONFIG_DIR).join(filename);
    std::fs::write(&path, conf).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;

    Ok(path)
}

