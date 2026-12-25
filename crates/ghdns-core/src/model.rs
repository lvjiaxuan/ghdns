//! 与前端共享的数据模型。所有对外结构体序列化为 camelCase JSON。

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// DNS 传输协议。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    #[default]
    Udp,
    Dot,
    Doh,
    Doh3,
}

impl Protocol {
    /// 界面与 hosts 区块中显示的协议名。
    pub const fn label(self) -> &'static str {
        match self {
            Self::Udp => "UDP",
            Self::Dot => "DoT",
            Self::Doh => "DoH",
            Self::Doh3 => "DoH3",
        }
    }

    /// 该协议的默认端口。
    pub const fn default_port(self) -> u16 {
        match self {
            Self::Udp => 53,
            Self::Dot => 853,
            Self::Doh | Self::Doh3 => 443,
        }
    }

    /// 该协议下地址应写成的格式，用于编辑对话框的提示。
    pub const fn address_hint(self) -> &'static str {
        match self {
            Self::Udp => "IP 或主机名，可带端口，如 8.8.8.8 / dns.alidns.com:53",
            Self::Dot => "主机名，可带端口，如 dns.google:853",
            Self::Doh => "完整 URL，如 https://dns.alidns.com/dns-query",
            Self::Doh3 => "完整 URL，如 h3://dns.alidns.com/dns-query",
        }
    }
}

/// 一台 DNS 服务器。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsServer {
    pub name: String,
    pub address: String,
    #[serde(default)]
    pub protocol: Protocol,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 由系统 DNS 自动生成、不写入配置文件的服务器。
    /// 前端读 camelCase 的 `isSystem`；`alias` 兼容手改 config.toml 时写的 `is_system`。
    #[serde(default, rename = "isSystem", alias = "is_system", skip_serializing_if = "is_false")]
    pub is_system: bool,
}

impl DnsServer {
    pub fn new(name: impl Into<String>, address: impl Into<String>, protocol: Protocol) -> Self {
        Self {
            name: name.into(),
            address: address.into(),
            protocol,
            enabled: true,
            is_system: false,
        }
    }

    pub fn system(index: usize, address: IpAddr) -> Self {
        Self {
            name: format!("系统 DNS {index}"),
            address: address.to_string(),
            protocol: Protocol::Udp,
            enabled: true,
            is_system: true,
        }
    }
}

/// 一个待解析的域名。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Domain {
    pub name: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Domain {
    pub fn new(name: impl Into<String>, category: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            category: category.into(),
            enabled: true,
        }
    }
}

/// 界面主题。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

/// 应用设置，对应 `settings.toml`。缺失字段一律取默认值。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub poll_interval_min: u64,
    pub ports: Vec<u16>,
    pub queries_per_domain: u32,
    pub timeout_ms: u64,
    pub concurrency: u32,
    pub auto_write_hosts: bool,
    pub notify_on_change: bool,
    pub include_system_dns: bool,
    pub close_to_tray: bool,
    pub theme: Theme,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            poll_interval_min: 5,
            ports: vec![443],
            queries_per_domain: 3,
            timeout_ms: 2000,
            concurrency: 16,
            auto_write_hosts: false,
            notify_on_change: true,
            include_system_dns: true,
            close_to_tray: true,
            theme: Theme::Dark,
        }
    }
}

impl Settings {
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms.max(1))
    }

    /// 把越界取值拉回合法范围，避免 0 并发、0 超时等让一轮测试卡死。
    pub fn sanitized(&self) -> Self {
        let mut s = self.clone();
        s.poll_interval_min = s.poll_interval_min.max(1);
        s.ports.retain(|p| *p != 0);
        if s.ports.is_empty() {
            s.ports = vec![443];
        }
        s.queries_per_domain = s.queries_per_domain.clamp(1, 10);
        s.timeout_ms = s.timeout_ms.clamp(200, 30_000);
        s.concurrency = s.concurrency.clamp(1, 128);
        s
    }
}

/// 单轮测试使用的参数，由设置整理而来。
#[derive(Debug, Clone)]
pub struct RoundOptions {
    pub ports: Vec<u16>,
    pub queries_per_domain: u32,
    pub timeout: Duration,
    pub concurrency: usize,
    /// 连续失败多少次判定服务器不可达。
    pub failure_threshold: u32,
}

impl Default for RoundOptions {
    fn default() -> Self {
        Self::from_settings(&Settings::default())
    }
}

impl RoundOptions {
    pub fn from_settings(settings: &Settings) -> Self {
        let s = settings.sanitized();
        let timeout = s.timeout();
        Self {
            ports: s.ports,
            queries_per_domain: s.queries_per_domain,
            timeout,
            concurrency: s.concurrency as usize,
            failure_threshold: 5,
        }
    }
}

/// 一轮测试的完整结果。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundReport {
    pub round: u64,
    /// Unix 时间戳（毫秒）。
    pub started_at: u64,
    pub finished_at: u64,
    pub duration_ms: u64,
    pub servers: Vec<ServerReport>,
    pub domains: Vec<DomainReport>,
    pub ports: Vec<PortResult>,
    pub best: Vec<BestIp>,
    pub changes: Vec<BestChange>,
}

/// 单台服务器在本轮表现，用于服务器页的“最近成功率/平均延迟”。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerReport {
    pub name: String,
    pub address: String,
    pub protocol: Protocol,
    pub is_system: bool,
    /// 计入的查询次数（不含预热）。
    pub total: u32,
    pub success: u32,
    /// 成功率，0.0–1.0。
    pub success_rate: f64,
    /// 成功查询的平均延迟（毫秒）。
    pub avg_latency_ms: Option<f64>,
    /// `(1 / 平均秒延迟) * 成功率²`，与 dnspick 的排序口径一致。
    pub score: f64,
    pub unreachable: bool,
    pub last_error: Option<String>,
    /// 各域名解析出的 IP 去重后的总数。
    pub unique_ips: usize,
}

/// 某个域名在本轮解析到的全部 IP。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DomainReport {
    pub domain: String,
    pub entries: Vec<DomainIp>,
}

/// 域名解析出的一个 IP，以及返回过它的 DNS 服务器。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DomainIp {
    pub ip: IpAddr,
    pub sources: Vec<String>,
}

/// 一次 `IP × 端口` 的 TCP 连接测试。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortResult {
    pub ip: IpAddr,
    pub port: u16,
    pub ok: bool,
    pub latency_ms: Option<f64>,
}

/// 某个域名的最优 IP。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BestIp {
    pub domain: String,
    pub ip: IpAddr,
    pub latency_ms: f64,
    /// 选出该 IP 时所用的端口（延迟最低的端口）。
    pub port: u16,
    /// 该 IP 所有可达的端口。
    pub reachable_ports: Vec<u16>,
}

/// 与上一轮相比，最优 IP 的变化。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BestChange {
    pub domain: String,
    pub kind: ChangeKind,
    pub old_ip: Option<IpAddr>,
    pub new_ip: Option<IpAddr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    /// 上一轮没有可达 IP，本轮有了。
    Added,
    /// 本轮没有可达 IP，上一轮有。
    Removed,
    /// 两轮都有，但 IP 不同。
    Changed,
}

/// 写入 hosts 文件的条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostsEntry {
    pub domain: String,
    pub ip: IpAddr,
    pub latency_ms: u64,
}

/// `hosts` 文件中当前 ghdns 区块的状态。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostsState {
    pub path: String,
    /// 区块内的条目。
    pub entries: Vec<HostsEntry>,
    /// 区块原文（预览用）。
    pub block: String,
    /// 文件是否残留 dnspick 旧区块。
    pub has_legacy_block: bool,
}

/// 供前端表格使用的扁平化 IP 明细行。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IpRow {
    pub domain: String,
    pub ip: IpAddr,
    pub port: u16,
    pub ok: bool,
    pub latency_ms: Option<f64>,
    pub source: String,
    pub is_best: bool,
}

impl RoundReport {
    /// 把域名解析结果与端口测试结果拼成表格行：每个 `域名 × IP × 端口` 一行。
    pub fn ip_rows(&self) -> Vec<IpRow> {
        let mut ports: BTreeMap<(IpAddr, u16), &PortResult> = BTreeMap::new();
        for p in &self.ports {
            ports.entry((p.ip, p.port)).or_insert(p);
        }
        let mut port_list: Vec<u16> = self.ports.iter().map(|p| p.port).collect();
        port_list.sort_unstable();
        port_list.dedup();

        let mut rows = Vec::with_capacity(self.domains.len() * port_list.len());
        for d in &self.domains {
            for e in &d.entries {
                let source = e.sources.join(", ");
                for port in &port_list {
                    let pr = ports.get(&(e.ip, *port)).copied();
                    rows.push(IpRow {
                        domain: d.domain.clone(),
                        ip: e.ip,
                        port: *port,
                        ok: pr.is_some_and(|p| p.ok),
                        latency_ms: pr.and_then(|p| p.latency_ms),
                        source: source.clone(),
                        is_best: self
                            .best
                            .iter()
                            .any(|b| &b.domain == &d.domain && b.ip == e.ip),
                    });
                }
            }
        }
        rows
    }
}

fn default_true() -> bool {
    true
}

fn default_category() -> String {
    "custom".to_string()
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_missing_fields_fall_back_to_defaults() {
        let s: Settings = toml::from_str("poll_interval_min = 1\n").unwrap();
        assert_eq!(s.poll_interval_min, 1);
        assert_eq!(s.ports, vec![443]);
        assert!(s.close_to_tray);
    }

    #[test]
    fn settings_round_trip() {
        let s = Settings {
            ports: vec![443, 22],
            theme: Theme::Light,
            ..Settings::default()
        };
        let text = toml::to_string(&s).unwrap();
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn sanitized_clamps_bad_values() {
        let s = Settings {
            poll_interval_min: 0,
            ports: vec![0],
            queries_per_domain: 0,
            timeout_ms: 10,
            concurrency: 0,
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(s.poll_interval_min, 1);
        assert_eq!(s.ports, vec![443]);
        assert_eq!(s.queries_per_domain, 1);
        assert_eq!(s.timeout_ms, 200);
        assert_eq!(s.concurrency, 1);
    }

    #[test]
    fn protocol_serializes_lowercase() {
        #[derive(Deserialize)]
        struct Holder {
            protocol: Protocol,
        }
        let h: Holder = toml::from_str("protocol = \"dot\"").unwrap();
        assert_eq!(h.protocol, Protocol::Dot);
        let h: Holder = toml::from_str("protocol = \"doh3\"").unwrap();
        assert_eq!(h.protocol, Protocol::Doh3);
    }
}
