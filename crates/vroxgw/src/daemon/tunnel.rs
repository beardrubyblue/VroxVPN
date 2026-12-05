//! Процесс `vroxcore` (наш форк hysteria2) и проверка, что трафик
//! реально проходит через тоннель.

use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::time::Duration;

use tokio::process::{Child, Command};
use vrox_core::config_gen::{generate_yaml, RoutingPolicy, TunRouting};
use vrox_core::subscription::Server;

use crate::settings::paths::{RUN_CONFIG, RUN_DIR, VROXCORE_BIN};

const DEFAULT_PROBE_URL: &str = "https://www.gstatic.com/generate_204";
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
/// Сколько ждать первого успешного запроса через тоннель после запуска.
const READY_TIMEOUT: Duration = Duration::from_secs(20);
const READY_INTERVAL: Duration = Duration::from_secs(1);

pub struct Tunnel {
    child: Child,
    probe_client: reqwest::Client,
    probe_url: Option<String>,
}

const HEALTH_PROXY: &str = "127.0.0.1:17883";

fn health_password() -> Result<String, String> {
    let mut random = [0; 24];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut random))
        .map_err(|error| error.to_string())?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// YAML с паролем сервера — в /run (tmpfs), файл сразу 0600: write +
/// chmod оставляли бы окно, когда он читается всеми. Сам каталог 0755 —
/// в нём же state.json для `vroxgw status` без sudo.
fn write_config(server: &Server, policy: &RoutingPolicy, password: &str) -> Result<(), String> {
    let routing = TunRouting {
        policy, system_dns: false, ipv6: false, health_proxy: Some((HEALTH_PROXY, password)),
    };
    let yaml = generate_yaml(server, Some(routing), &[])?;
    std::fs::create_dir_all(RUN_DIR).map_err(|e| e.to_string())?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(RUN_CONFIG)
        .map_err(|e| format!("{RUN_CONFIG}: {e}"))?;
    file.write_all(yaml.as_bytes()).map_err(|e| e.to_string())
}

impl Tunnel {
    pub fn spawn(server: &Server, policy: &RoutingPolicy, probe_url: Option<&str>) -> Result<Self, String> {
        let password = health_password()?;
        write_config(server, policy, &password)?;
        let proxy = reqwest::Proxy::all(format!("http://{HEALTH_PROXY}"))
            .map_err(|error| error.to_string())?
            .basic_auth("vroxgw", &password);
        let probe_client = reqwest::Client::builder()
            .no_proxy()
            .proxy(proxy)
            .timeout(PROBE_TIMEOUT)
            .build()
            .map_err(|error| error.to_string())?;
        // stdout/stderr наследуются — лог vroxcore идёт в journald вместе
        // с логом демона (journalctl -u vroxgw).
        let child = Command::new(VROXCORE_BIN)
            .args(["client", "--config", RUN_CONFIG])
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("не удалось запустить {VROXCORE_BIN}: {e}"))?;
        Ok(Self { child, probe_client, probe_url: probe_url.map(str::to_owned) })
    }

    pub async fn probe(&self) -> bool {
        let url = self.probe_url.as_deref().unwrap_or(DEFAULT_PROBE_URL);
        match self.probe_client.get(url).send().await {
            Ok(response) if self.probe_url.is_some() => response.status().is_success(),
            Ok(response) => response.status() == reqwest::StatusCode::NO_CONTENT,
            Err(_) => false,
        }
    }

    /// Процесс жив и запрос через тоннель прошёл — иначе ошибка (QUIC-
    /// хендшейк не прошёл, неверный пароль, сервер недоступен).
    pub async fn wait_ready(&mut self) -> Result<(), String> {
        let deadline = tokio::time::Instant::now() + READY_TIMEOUT;
        while tokio::time::Instant::now() < deadline {
            if let Ok(Some(status)) = self.child.try_wait() {
                return Err(format!("vroxcore завершился сразу после запуска ({status})"));
            }
            if self.probe().await {
                return Ok(());
            }
            tokio::time::sleep(READY_INTERVAL).await;
        }
        Err("тоннель не пропустил трафик за отведённое время".into())
    }

    /// Ждёт, пока vroxcore не завершится сам.
    pub async fn exited(&mut self) -> String {
        match self.child.wait().await {
            Ok(status) => format!("vroxcore завершился ({status})"),
            Err(e) => format!("vroxcore: {e}"),
        }
    }

    pub async fn stop(mut self) {
        let _ = self.child.kill().await;
    }
}
