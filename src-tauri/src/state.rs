//! 应用状态：配置、设置、轮询与最近一轮结果。

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Mutex, OnceLock};

use tauri::tray::TrayIcon;
use tokio::sync::{mpsc, watch};

use ghdns_core::config::{AppConfig, app_data_dir};
use ghdns_core::hosts::default_hosts_path;
use ghdns_core::model::{BestIp, DnsServer, Domain, RoundOptions, RoundReport, Settings};

/// 发给轮询调度任务的控制命令。
#[derive(Debug, Clone)]
pub enum PollCmd {
    /// 以给定间隔（分钟）开始或重设轮询。
    Start(u64),
    Stop,
    /// 立即执行一轮（无论是否在轮询）。
    RunNow,
}

/// 轮询状态快照，用于界面与托盘提示。
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PollView {
    pub running: bool,
    pub interval_min: u64,
    /// Unix 时间戳（毫秒）
    pub next_run_at: Option<u64>,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub hosts_path: PathBuf,
    pub config: Mutex<AppConfig>,
    pub settings: Mutex<Settings>,
    /// 是否有一轮测试正在执行。
    pub busy: AtomicBool,
    pub round: AtomicU64,
    pub round_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub last_report: Mutex<Option<RoundReport>>,
    pub last_best: Mutex<Vec<BestIp>>,
    pub poll: Mutex<PollView>,
}

pub struct PollerHandle(pub mpsc::Sender<PollCmd>);

impl AppState {
    pub fn new() -> Self {
        Self {
            data_dir: app_data_dir(),
            hosts_path: default_hosts_path(),
            config: Mutex::new(AppConfig::default()),
            settings: Mutex::new(Settings::default()),
            busy: AtomicBool::new(false),
            round: AtomicU64::new(0),
            round_cancel: Mutex::new(None),
            last_report: Mutex::new(None),
            last_best: Mutex::new(Vec::new()),
            poll: Mutex::new(PollView::default()),
        }
    }

    /// 从磁盘读取配置与设置；读不到时沿用默认值并记录日志。
    pub fn load_from_disk(&self) {
        match ghdns_core::config::load_app_config(&self.data_dir) {
            Ok(c) => *self.config.lock().unwrap() = c,
            Err(e) => tracing::error!(error = %e, "读取 config.toml 失败，使用默认配置"),
        }
        match ghdns_core::config::load_settings(&self.data_dir) {
            Ok(s) => *self.settings.lock().unwrap() = s,
            Err(e) => tracing::error!(error = %e, "读取 settings.toml 失败，使用默认设置"),
        }
        self.poll.lock().unwrap().interval_min = self.settings.lock().unwrap().poll_interval_min;
    }

    /// 本轮参与测试的 DNS 服务器：配置里启用的，加上（可选）系统 DNS。
    pub fn active_servers(&self) -> Vec<DnsServer> {
        let config = self.config.lock().unwrap().clone();
        let include_system = self.settings.lock().unwrap().include_system_dns;
        let mut servers: Vec<DnsServer> =
            config.servers.into_iter().filter(|s| s.enabled).collect();
        if include_system {
            for (i, ip) in ghdns_core::sysdns::system_dns_servers()
                .into_iter()
                .enumerate()
            {
                if is_already_configured(&servers, ip) {
                    continue;
                }
                servers.push(DnsServer::system(i + 1, ip));
            }
        }
        servers
    }

    pub fn active_domains(&self) -> Vec<Domain> {
        self.config
            .lock()
            .unwrap()
            .domains
            .clone()
            .into_iter()
            .filter(|d| d.enabled)
            .collect()
    }

    pub fn round_options(&self) -> RoundOptions {
        RoundOptions::from_settings(&self.settings.lock().unwrap())
    }
}

fn is_already_configured(servers: &[DnsServer], ip: IpAddr) -> bool {
    servers.iter().any(|s| {
        s.protocol == ghdns_core::model::Protocol::Udp && s.address.trim() == ip.to_string()
    })
}

static TRAY_HANDLE: OnceLock<TrayIcon<tauri::Wry>> = OnceLock::new();

/// 保存托盘图标句柄，供状态更新时调用。
pub fn set_tray(tray: TrayIcon<tauri::Wry>) {
    let _ = TRAY_HANDLE.set(tray);
}

pub fn tray() -> Option<&'static TrayIcon<tauri::Wry>> {
    TRAY_HANDLE.get()
}
