//! 前端可调用的 Tauri 命令。所有错误以中文字符串返回，前端直接展示。

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use ghdns_core::config::AppConfig;
use ghdns_core::hosts;
use ghdns_core::model::Settings;
use ghdns_core::model::{HostsState, RoundReport};

use crate::hosts_ops::{self, HistoryEntry, HostsWriteResult};
use crate::runner::{cancel_round as request_cancel, emit_hosts_updated, notify, spawn_round};
use crate::state::PollCmd;
use crate::state::{AppState, PollView, PollerHandle};

/// `get_state` 返回的快照。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub round: u64,
    pub busy: bool,
    pub poll: PollView,
    pub has_report: bool,
    pub last_report_at: Option<u64>,
}

#[tauri::command]
pub fn get_state(app: AppHandle) -> AppSnapshot {
    let state = app.state::<AppState>();
    let last_report_at = state
        .last_report
        .lock()
        .unwrap()
        .as_ref()
        .map(|r| r.finished_at);
    AppSnapshot {
        round: state.round.load(std::sync::atomic::Ordering::SeqCst),
        busy: state.busy.load(std::sync::atomic::Ordering::SeqCst),
        poll: state.poll.lock().unwrap().clone(),
        has_report: last_report_at.is_some(),
        last_report_at,
    }
}

#[tauri::command]
pub fn get_report(app: AppHandle) -> Option<RoundReport> {
    app.state::<AppState>().last_report.lock().unwrap().clone()
}

#[tauri::command]
pub fn run_round(app: AppHandle) -> Result<(), String> {
    spawn_round(&app)
}

#[tauri::command]
pub fn cancel_round(app: AppHandle) -> bool {
    request_cancel(&app)
}

#[tauri::command]
pub async fn start_polling(app: AppHandle, interval_min: Option<u64>) -> Result<(), String> {
    let state = app.state::<AppState>();
    let min = interval_min
        .unwrap_or_else(|| state.settings.lock().unwrap().poll_interval_min)
        .max(1);
    {
        let mut settings = state.settings.lock().unwrap();
        settings.poll_interval_min = min;
        ghdns_core::config::save_settings(&state.data_dir, &settings).map_err(|e| e.to_string())?;
    }
    send_poll_cmd(&app, PollCmd::Start(min)).await
}

#[tauri::command]
pub async fn stop_polling(app: AppHandle) -> Result<(), String> {
    send_poll_cmd(&app, PollCmd::Stop).await
}

#[tauri::command]
pub async fn run_now(app: AppHandle) -> Result<(), String> {
    send_poll_cmd(&app, PollCmd::RunNow).await
}

async fn send_poll_cmd(app: &AppHandle, cmd: PollCmd) -> Result<(), String> {
    app.state::<PollerHandle>()
        .0
        .send(cmd)
        .await
        .map_err(|_| "轮询任务已退出，请重启应用".to_string())
}

#[tauri::command]
pub fn get_config(app: AppHandle) -> AppConfig {
    app.state::<AppState>().config.lock().unwrap().clone()
}

#[tauri::command]
pub fn get_system_servers() -> Vec<ghdns_core::model::DnsServer> {
    ghdns_core::sysdns::system_dns_servers()
        .into_iter()
        .enumerate()
        .map(|(i, ip)| ghdns_core::model::DnsServer::system(i + 1, ip))
        .collect()
}

#[tauri::command]
pub fn save_config(app: AppHandle, mut config: AppConfig) -> Result<AppConfig, String> {
    // 系统 DNS 是运行时生成的，不落盘
    config.servers.retain(|s| !s.is_system);
    let state = app.state::<AppState>();
    let saved =
        ghdns_core::config::save_app_config(&state.data_dir, &config).map_err(|e| e.to_string())?;
    *state.config.lock().unwrap() = saved.clone();
    Ok(saved)
}

#[tauri::command]
pub fn reset_config(app: AppHandle) -> Result<AppConfig, String> {
    let state = app.state::<AppState>();
    let config =
        ghdns_core::config::reset_app_config(&state.data_dir).map_err(|e| e.to_string())?;
    *state.config.lock().unwrap() = config.clone();
    Ok(config)
}

#[tauri::command]
pub fn get_settings(app: AppHandle) -> Settings {
    app.state::<AppState>().settings.lock().unwrap().clone()
}

#[tauri::command]
pub fn save_settings(app: AppHandle, settings: Settings) -> Result<Settings, String> {
    let state = app.state::<AppState>();
    let settings = settings.sanitized();
    ghdns_core::config::save_settings(&state.data_dir, &settings).map_err(|e| e.to_string())?;
    *state.settings.lock().unwrap() = settings.clone();

    // 轮询进行中修改间隔：按新间隔重新计时
    let poll = state.poll.lock().unwrap().clone();
    if poll.running && poll.interval_min != settings.poll_interval_min {
        if let Some(poller) = app.try_state::<PollerHandle>() {
            let _ = poller
                .0
                .try_send(PollCmd::Start(settings.poll_interval_min.max(1)));
        }
    }
    Ok(settings)
}

#[tauri::command]
pub fn get_hosts(app: AppHandle) -> Result<HostsState, String> {
    let state = app.state::<AppState>();
    hosts_ops::read_hosts_state(&state.hosts_path)
}

#[tauri::command]
pub fn write_hosts(app: AppHandle) -> Result<HostsWriteResult, String> {
    let state = app.state::<AppState>();
    let best = state.last_best.lock().unwrap().clone();
    let result = hosts_ops::write_best(&state.data_dir, &state.hosts_path, &best, true)?;
    emit_hosts_updated(&app);
    if result.flushed {
        notify(&app, "ghdns", "hosts 已写入并刷新 DNS 缓存");
    } else {
        notify(&app, "ghdns", "hosts 已写入，但刷新 DNS 缓存失败");
    }
    Ok(result)
}

#[tauri::command]
pub fn clear_hosts(app: AppHandle) -> Result<HostsWriteResult, String> {
    let state = app.state::<AppState>();
    let result = hosts_ops::clear_blocks(&state.data_dir, &state.hosts_path)?;
    emit_hosts_updated(&app);
    Ok(result)
}

#[tauri::command]
pub fn flush_dns() -> Result<(), String> {
    hosts::flush_dns().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_history(app: AppHandle) -> Result<Vec<HistoryEntry>, String> {
    let state = app.state::<AppState>();
    hosts_ops::read_history(&state.data_dir)
}

#[tauri::command]
pub fn restore_history(app: AppHandle, id: String) -> Result<HostsWriteResult, String> {
    let state = app.state::<AppState>();
    let result = hosts_ops::restore_history(&state.data_dir, &state.hosts_path, &id)?;
    emit_hosts_updated(&app);
    Ok(result)
}

#[tauri::command]
pub fn open_hosts_file(app: AppHandle) -> Result<(), String> {
    let state: State<'_, AppState> = app.state();
    tauri_plugin_opener::open_path(state.hosts_path.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_config_dir(app: AppHandle) -> Result<(), String> {
    let state: State<'_, AppState> = app.state();
    tauri_plugin_opener::open_path(state.data_dir.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| e.to_string())
}
