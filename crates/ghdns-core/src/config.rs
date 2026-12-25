//! 配置与设置的读写：`%APPDATA%\ghdns\config.toml` 与 `settings.toml`。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::model::{DnsServer, Domain, Settings};

/// 首次启动写入的默认配置：四台东亚 UDP 服务器 + 三台国内公共 DNS（DoH / DoH / UDP）+ GitHub 系域名。
/// 前三台与 dnspick fork 的默认值一致；三台公共 DNS 测于 2026-12：本网络下 DoT（853）不可达、海外 DoH 被墙，
/// 国内 DoH 可用且百度 UDP 返回的 IP 与阿里 / 腾讯不同，因此各取一台以增加候选 IP 来源。
pub const DEFAULT_CONFIG: &str = r#"# ghdns 配置。servers 为参与测试的 DNS 服务器，domains 为要解析的域名。
# protocol 可选：udp / dot / doh / doh3
# udp 地址可写 IP 或主机名（可带端口）；dot 写主机名；doh / doh3 写完整 URL。

[[servers]]
name = "东京"
address = "54.64.107.105"
protocol = "udp"

[[servers]]
name = "香港"
address = "23.56.160.9"
protocol = "udp"

[[servers]]
name = "澳门"
address = "202.86.149.20"
protocol = "udp"

[[servers]]
name = "台湾"
address = "203.67.77.58"
protocol = "udp"

[[servers]]
name = "阿里 DoH"
address = "https://dns.alidns.com/dns-query"
protocol = "doh"

[[servers]]
name = "腾讯 DoH"
address = "https://doh.pub/dns-query"
protocol = "doh"

[[servers]]
name = "百度 UDP"
address = "180.76.76.76"
protocol = "udp"

[[domains]]
name = "github.com"
category = "github"

[[domains]]
name = "github.githubassets.com"
category = "github"

[[domains]]
name = "raw.githubusercontent.com"
category = "github"

[[domains]]
name = "codeload.github.com"
category = "github"

[[domains]]
name = "objects.githubusercontent.com"
category = "github"

[[domains]]
name = "cloud.githubusercontent.com"
category = "github"

[[domains]]
name = "media.githubusercontent.com"
category = "github"

[[domains]]
name = "pipelines.actions.githubusercontent.com"
category = "github"
"#;

/// `config.toml` 的内容。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub servers: Vec<DnsServer>,
    #[serde(default)]
    pub domains: Vec<Domain>,
}

impl Default for AppConfig {
    fn default() -> Self {
        toml::from_str(DEFAULT_CONFIG).expect("内置默认配置必须能被解析")
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("读写配置文件失败：{0}")]
    Io(#[from] io::Error),
    #[error("配置文件格式有误：{0}")]
    Parse(#[from] toml::de::Error),
    #[error("序列化配置失败：{0}")]
    Serialize(#[from] toml::ser::Error),
    #[error("DNS 服务器「{name}」地址无效：{reason}")]
    InvalidServer { name: String, reason: String },
    #[error("域名「{domain}」格式无效：{reason}")]
    InvalidDomain { domain: String, reason: String },
}

/// 应用数据目录：`%APPDATA%\ghdns`（取不到时退回当前目录下的 `ghdns-data`）。
pub fn app_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|p| Path::new(&p).join("ghdns"))
        .unwrap_or_else(|| PathBuf::from("ghdns-data"))
}

pub fn config_path(dir: &Path) -> PathBuf {
    dir.join("config.toml")
}

pub fn settings_path(dir: &Path) -> PathBuf {
    dir.join("settings.toml")
}

fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let mut tmp = PathBuf::from(path.as_os_str());
    tmp.set_extension("toml.tmp");
    fs::write(&tmp, text)?;
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// 读取 `config.toml`；文件不存在时写入默认配置并返回。
pub fn load_app_config(dir: &Path) -> Result<AppConfig, ConfigError> {
    let path = config_path(dir);
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let default = AppConfig::default();
            save_app_config(dir, &default)?;
            return Ok(default);
        }
        Err(e) => return Err(e.into()),
    };
    let config = normalize(toml::from_str::<AppConfig>(&text)?);
    // 手改配置文件可能写入无效条目：加载时不丢弃，只提示，避免整个配置被默认值覆盖
    if let Err(e) = validate_app_config(&config) {
        tracing::warn!(error = %e, "config.toml 中存在无效配置，请在界面中修正");
    }
    Ok(config)
}

/// 校验、规范化后写入 `config.toml`，返回实际保存的配置（去重后的结果）。
pub fn save_app_config(dir: &Path, config: &AppConfig) -> Result<AppConfig, ConfigError> {
    let config = normalize(config.clone());
    validate_app_config(&config)?;
    fs::create_dir_all(dir)?;
    write_atomic(&config_path(dir), &toml::to_string_pretty(&config)?)?;
    Ok(config)
}

/// 恢复默认配置并返回。
pub fn reset_app_config(dir: &Path) -> Result<AppConfig, ConfigError> {
    save_app_config(dir, &AppConfig::default())
}

/// 保存前校验：服务器地址必须能按协议解析，域名必须是合法 DNS 名称。
pub fn validate_app_config(config: &AppConfig) -> Result<(), ConfigError> {
    for server in &config.servers {
        let name = server.name.trim();
        if name.is_empty() {
            return Err(ConfigError::InvalidServer {
                name: "未命名".to_string(),
                reason: "名称不能为空".to_string(),
            });
        }
        crate::dns::parse_address(server).map_err(|e| ConfigError::InvalidServer {
            name: name.to_string(),
            reason: e.to_string(),
        })?;
    }
    for domain in &config.domains {
        let name = domain.name.trim();
        if name.is_empty() {
            return Err(ConfigError::InvalidDomain {
                domain: "未命名".to_string(),
                reason: "域名不能为空".to_string(),
            });
        }
        crate::dns::domain_name(name).map_err(|e| ConfigError::InvalidDomain {
            domain: name.to_string(),
            reason: e.to_string(),
        })?;
    }
    Ok(())
}

/// 读取 `settings.toml`；文件不存在时返回默认设置（不落盘，首次保存时再写）。
pub fn load_settings(dir: &Path) -> Result<Settings, ConfigError> {
    let text = match fs::read_to_string(settings_path(dir)) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(e.into()),
    };
    Ok(toml::from_str::<Settings>(&text)?.sanitized())
}

pub fn save_settings(dir: &Path, settings: &Settings) -> Result<(), ConfigError> {
    fs::create_dir_all(dir)?;
    write_atomic(&settings_path(dir), &toml::to_string_pretty(settings)?)?;
    Ok(())
}

/// 去重用的键：地址能解析时按 `协议|主机|端口|路径` 比较，等价写法（如裸 IPv6 与
/// `udp://[...]`、DoH URL 省略默认路径）会合并；无法解析时退回原始文本比较。
fn server_key(server: &DnsServer) -> String {
    match crate::dns::parse_address(server) {
        Ok(e) => format!(
            "{}|{}|{}|{}",
            server.protocol.label(),
            e.host.to_ascii_lowercase(),
            e.port,
            e.path
        ),
        Err(_) => format!(
            "{}|{}",
            server.protocol.label(),
            server.address.trim().to_ascii_lowercase()
        ),
    }
}

/// 去掉空名字的条目并去重，避免配置手改出错后整轮测试跑空。
fn normalize(config: AppConfig) -> AppConfig {
    let mut servers: Vec<DnsServer> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for mut s in config.servers {
        s.name = s.name.trim().to_string();
        s.address = s.address.trim().to_string();
        if s.name.is_empty() || s.address.is_empty() {
            continue;
        }
        let key = server_key(&s);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        servers.push(s);
    }

    let mut domains: Vec<Domain> = Vec::new();
    for mut d in config.domains {
        d.name = d.name.trim().trim_end_matches('.').to_ascii_lowercase();
        d.category = d.category.trim().to_string();
        if d.name.is_empty() || domains.iter().any(|x| x.name == d.name) {
            continue;
        }
        domains.push(d);
    }

    AppConfig { servers, domains }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Protocol;

    #[test]
    fn default_config_parses() {
        let c = AppConfig::default();
        assert_eq!(c.servers.len(), 7);
        assert_eq!(c.servers[0].protocol, Protocol::Udp);
        assert!(c.servers.iter().all(|s| s.enabled && !s.is_system));
        assert_eq!(c.servers[0].name, "东京");
        assert_eq!(c.servers[0].address, "54.64.107.105");
        // 三台公共 DNS 预设：两台 DoH + 一台 UDP
        assert_eq!(c.servers[4].name, "阿里 DoH");
        assert_eq!(c.servers[4].protocol, Protocol::Doh);
        assert_eq!(c.servers[4].address, "https://dns.alidns.com/dns-query");
        assert_eq!(c.servers[5].name, "腾讯 DoH");
        assert_eq!(c.servers[5].protocol, Protocol::Doh);
        assert_eq!(c.servers[5].address, "https://doh.pub/dns-query");
        assert_eq!(c.servers[6].name, "百度 UDP");
        assert_eq!(c.servers[6].protocol, Protocol::Udp);
        assert_eq!(c.servers[6].address, "180.76.76.76");
        // 所有预设的地址都能按各自协议解析
        for s in &c.servers {
            assert!(
                crate::dns::parse_address(s).is_ok(),
                "{} 地址无法解析",
                s.name
            );
        }
        assert_eq!(c.domains.len(), 8);
        assert_eq!(c.domains[0].name, "github.com");
        assert_eq!(c.domains[0].category, "github");
    }

    #[test]
    fn default_config_round_trips() {
        let c = AppConfig::default();
        let text = toml::to_string_pretty(&c).unwrap();
        let back: AppConfig = toml::from_str(&text).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn empty_file_yields_empty_lists() {
        let c: AppConfig = toml::from_str("").unwrap();
        assert!(c.servers.is_empty() && c.domains.is_empty());
    }

    #[test]
    fn default_config_is_valid() {
        assert!(validate_app_config(&AppConfig::default()).is_ok());
    }

    #[test]
    fn normalize_merges_equivalent_address_forms() {
        let c: AppConfig = toml::from_str(
            r#"
[[servers]]
name = "v6-a"
address = "2606:4700:4700::1111"
protocol = "udp"
[[servers]]
name = "v6-b"
address = "udp://[2606:4700:4700::1111]:53"
protocol = "udp"
[[servers]]
name = "doh-a"
address = "https://dns.alidns.com"
protocol = "doh"
[[servers]]
name = "doh-b"
address = "https://DNS.ALIDNS.COM/dns-query"
protocol = "doh"
[[servers]]
name = "doh-port"
address = "https://dns.alidns.com:8443/dns-query"
protocol = "doh"
"#,
        )
        .unwrap();
        let c = normalize(c);
        let names: Vec<&str> = c.servers.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["v6-a", "doh-a", "doh-port"]);
    }

    #[test]
    fn validation_rejects_invalid_server_and_domain() {
        let mut config = AppConfig::default();
        config
            .servers
            .push(DnsServer::new("坏地址", "tcp://1.1.1.1", Protocol::Udp));
        let err = validate_app_config(&config).unwrap_err().to_string();
        assert!(err.contains("坏地址"), "{err}");

        let mut config = AppConfig::default();
        config.domains.push(Domain::new("a b", "github"));
        assert!(validate_app_config(&config).is_err());

        let mut config = AppConfig::default();
        config
            .servers
            .push(DnsServer::new("", "1.1.1.1", Protocol::Udp));
        assert!(validate_app_config(&config).is_err());
    }

    #[test]
    fn save_rejects_invalid_config_without_touching_disk() {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("ghdns-invalid-test-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();

        let mut config = AppConfig::default();
        config
            .servers
            .push(DnsServer::new("坏端口", "1.1.1.1:99999", Protocol::Udp));
        assert!(save_app_config(&dir, &config).is_err());
        assert!(!config_path(&dir).exists());

        // 等价写法保存时合并，并返回合并后的配置
        let mut config = AppConfig::default();
        config
            .servers
            .push(DnsServer::new("重复", "udp://127.0.0.1", Protocol::Udp));
        config
            .servers
            .push(DnsServer::new("重复2", "127.0.0.1", Protocol::Udp));
        let saved = save_app_config(&dir, &config).unwrap();
        assert_eq!(saved.servers.len(), config.servers.len() - 1);
        assert_eq!(load_app_config(&dir).unwrap(), saved);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn normalize_drops_bad_and_duplicate_entries() {
        let c: AppConfig = toml::from_str(
            r#"
[[servers]]
name = " a "
address = " 1.1.1.1 "
[[servers]]
name = "dup"
address = "1.1.1.1"
[[servers]]
name = ""
address = "9.9.9.9"
[[domains]]
name = "GitHub.COM."
[[domains]]
name = "github.com"
[[domains]]
name = ""
"#,
        )
        .unwrap();
        let c = normalize(c);
        assert_eq!(c.servers.len(), 1);
        assert_eq!(c.servers[0].name, "a");
        assert_eq!(c.servers[0].address, "1.1.1.1");
        assert_eq!(c.domains.len(), 1);
        assert_eq!(c.domains[0].name, "github.com");
    }

    #[test]
    fn load_creates_default_then_saves_and_reloads() {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("ghdns-config-test-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();

        let first = load_app_config(&dir).unwrap();
        assert_eq!(first, AppConfig::default());
        assert!(config_path(&dir).exists());

        let mut edited = first.clone();
        edited
            .servers
            .push(DnsServer::new("AliDNS", "223.5.5.5", Protocol::Doh));
        save_app_config(&dir, &edited).unwrap();
        let back = load_app_config(&dir).unwrap();
        assert_eq!(back, edited);

        assert!(settings_path(&dir).exists() == false);
        assert_eq!(load_settings(&dir).unwrap(), Settings::default());
        let settings = Settings {
            poll_interval_min: 1,
            ports: vec![443, 22],
            ..Settings::default()
        };
        save_settings(&dir, &settings).unwrap();
        assert_eq!(load_settings(&dir).unwrap(), settings);

        assert_eq!(reset_app_config(&dir).unwrap(), AppConfig::default());

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bad_settings_value_is_a_parse_error() {
        assert!(toml::from_str::<Settings>("poll_interval_min = \"x\"").is_err());
    }
}
