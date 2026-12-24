//! 执行一轮测试：组装参数、转发进度事件、保存结果、自动写入 hosts 与通知。

use std::sync::atomic::Ordering;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::{mpsc, watch};

use ghdns_core::model::RoundReport;
use ghdns_core::round::{RoundEvent, RoundParams, run_round};

use crate::hosts_ops;
use crate::state::AppState;

/// 与 `hosts:updated` 事件对应的前端负载。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostsUpdated {
    pub block: String,
    pub entries: Vec<ghdns_core::model::HostsEntry>,
    pub updated_at: u64,
}

pub fn emit<T: Serialize + Clone>(app: &AppHandle, event: &str, payload: T) {
    if let Err(e) = app.emit(event, payload) {
        tracing::warn!(event, error = %e, "事件发送失败");
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 弹出系统通知；失败只记日志（提权进程可能不显示 toast）。
pub fn notify(app: &AppHandle, title: &str, body: &str) {
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        tracing::warn!(error = %e, "通知发送失败");
    }
}

pub fn emit_hosts_updated(app: &AppHandle) {
    let state = app.state::<AppState>();
    let payload = hosts_ops::read_hosts_state(&state.hosts_path).map(|s| HostsUpdated {
        block: s.block,
        entries: s.entries,
        updated_at: now_ms(),
    });
    match payload {
        Ok(p) => emit(app, "hosts:updated", p),
        Err(e) => tracing::warn!(error = %e, "读取 hosts 状态失败"),
    }
}

/// 同步执行一轮测试（已有测试在跑时返回 `None`）。调用方应放到后台任务里执行。
pub async fn execute_round(app: AppHandle) -> Option<RoundReport> {
    let state = app.state::<AppState>();
    if state
        .busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return None;
    }
    let round = state.round.fetch_add(1, Ordering::SeqCst) + 1;
    crate::tray::refresh(&app);

    let params = RoundParams {
        round,
        servers: state.active_servers(),
        domains: state.active_domains().into_iter().map(|d| d.name).collect(),
        options: state.round_options(),
    };

    if params.servers.is_empty() || params.domains.is_empty() {
        state.busy.store(false, Ordering::SeqCst);
        emit(
            &app,
            "round:failed",
            serde_json::json!({ "round": round, "message": "没有启用的 DNS 服务器或域名，请先在配置里添加" }),
        );
        crate::tray::refresh(&app);
        return None;
    }

    let previous = state.last_best.lock().unwrap().clone();
    let (cancel_tx, cancel_rx) = watch::channel(false);
    *state.round_cancel.lock().unwrap() = Some(cancel_tx);
    let (events_tx, mut events_rx) = mpsc::channel::<RoundEvent>(256);

    // 事件转发任务：core 发出什么就广播什么
    let forwarder_app = app.clone();
    let forwarder = tokio::spawn(async move {
        while let Some(event) = events_rx.recv().await {
            match &event {
                RoundEvent::Started { .. } => emit(&forwarder_app, "round:started", &event),
                RoundEvent::Progress { .. } => emit(&forwarder_app, "round:progress", &event),
                RoundEvent::Log { .. } => emit(&forwarder_app, "round:log", &event),
            }
        }
    });

    let report = run_round(&params, &previous, cancel_rx, events_tx).await;
    drop(forwarder.await);
    *state.round_cancel.lock().unwrap() = None;
    state.busy.store(false, Ordering::SeqCst);

    let Some(report) = report else {
        emit(
            &app,
            "round:cancelled",
            serde_json::json!({ "round": round }),
        );
        crate::tray::refresh(&app);
        return None;
    };

    {
        let mut last = state.last_report.lock().unwrap();
        *last = Some(report.clone());
    }
    {
        let mut best = state.last_best.lock().unwrap();
        *best = report.best.clone();
    }
    emit(
        &app,
        "round:finished",
        serde_json::json!({ "report": report }),
    );

    let settings = state.settings.lock().unwrap().clone();
    if !report.best.is_empty() {
        if settings.auto_write_hosts {
            match hosts_ops::write_best(&state.data_dir, &state.hosts_path, &report.best, false) {
                Ok(result) => {
                    if result.changed {
                        emit_hosts_updated(&app);
                        notify(&app, "ghdns", "hosts 已更新为最新最优 IP");
                    }
                    if !result.flushed {
                        emit(
                            &app,
                            "round:log",
                            serde_json::json!({ "level": "warn", "message": "hosts 已写入，但刷新 DNS 缓存失败" }),
                        );
                    }
                }
                Err(e) => {
                    tracing::error!(error = %e, "自动写入 hosts 失败");
                    emit(
                        &app,
                        "round:log",
                        serde_json::json!({ "level": "error", "message": format!("自动写入 hosts 失败：{e}") }),
                    );
                }
            }
        }
        if settings.notify_on_change && !report.changes.is_empty() {
            let summary: Vec<String> = report
                .changes
                .iter()
                .take(3)
                .map(|c| {
                    let new = c
                        .new_ip
                        .map(|i| i.to_string())
                        .unwrap_or_else(|| "无".to_string());
                    format!("{} → {new}", c.domain)
                })
                .collect();
            notify(
                &app,
                "ghdns",
                &format!(
                    "最优 IP 有变化（{} 项）：{}",
                    report.changes.len(),
                    summary.join("；")
                ),
            );
        }
    }
    crate::tray::refresh(&app);
    Some(report)
}

/// 请求取消当前测试；没有进行中的测试时返回 `false`。
pub fn cancel_round(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let guard = state.round_cancel.lock().unwrap();
    match guard.as_ref() {
        Some(tx) => tx.send(true).is_ok(),
        None => false,
    }
}

/// 后台启动一轮测试。
pub fn spawn_round(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    if state.busy.load(Ordering::SeqCst) {
        return Err("已有一轮测试正在进行".to_string());
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if execute_round(app).await.is_none() {
            tracing::debug!("本轮未执行（被占用或已取消）");
        }
    });
    Ok(())
}
