//! 系统托盘：左键显示窗口，菜单提供常用操作，图标三态反映运行状态。

use std::sync::OnceLock;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, image::Image};

use crate::hosts_ops;
use crate::runner::{notify, spawn_round};
use crate::state::PollCmd;
use crate::state::{self, AppState, PollerHandle};

const ICON_IDLE: &[u8] = include_bytes!("../icons/tray-idle.png");
const ICON_ACTIVE: &[u8] = include_bytes!("../icons/tray-active.png");
const ICON_ERROR: &[u8] = include_bytes!("../icons/tray-error.png");

static TOGGLE_ITEM: OnceLock<MenuItem<tauri::Wry>> = OnceLock::new();
static RUN_ITEM: OnceLock<MenuItem<tauri::Wry>> = OnceLock::new();

/// “立即测试”菜单项的文案：开启自动写入时如实说明会写 hosts（与状态栏按钮保持一致）。
pub fn run_round_label(auto_write_hosts: bool) -> &'static str {
    if auto_write_hosts { "测试并写入 hosts" } else { "立即测试" }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrayStatus {
    Idle,
    Running,
    Polling,
    Warning,
}

pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
    let run = MenuItem::with_id(app, "run", "立即测试", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle_poll", "开始轮询", true, None::<&str>)?;
    let write = MenuItem::with_id(app, "write", "写入 hosts", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &run, &toggle, &write, &quit])?;

    let tray = TrayIconBuilder::with_id("main")
        .icon(Image::from_bytes(ICON_IDLE)?)
        .tooltip("ghdns · 空闲")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_window(app),
            "run" => {
                if let Err(e) = spawn_round(app) {
                    notify(app, "ghdns", &e);
                }
            }
            "toggle_poll" => toggle_poll(app),
            "write" => {
                let state = app.state::<AppState>();
                let best = state.last_best.lock().unwrap().clone();
                match hosts_ops::write_best(&state.data_dir, &state.hosts_path, &best, true) {
                    Ok(result) => {
                        crate::runner::emit_hosts_updated(app);
                        if result.flushed {
                            notify(app, "ghdns", "hosts 已写入");
                        } else {
                            notify(app, "ghdns", "hosts 已写入，但刷新 DNS 缓存失败");
                        }
                    }
                    Err(e) => notify(app, "ghdns", &format!("写入 hosts 失败：{e}")),
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_window(tray.app_handle());
            }
        })
        .build(app)?;
    let _ = TOGGLE_ITEM.set(toggle);
    let _ = RUN_ITEM.set(run);
    state::set_tray(tray);
    refresh(app);
    Ok(())
}

fn toggle_poll(app: &AppHandle) {
    let running = app.state::<AppState>().poll.lock().unwrap().running;
    let cmd = if running {
        PollCmd::Stop
    } else {
        PollCmd::Start(0)
    };
    if let Some(Err(e)) = app.try_state::<PollerHandle>().map(|p| p.0.try_send(cmd)) {
        tracing::warn!(error = ?e, "轮询任务不可用");
        return;
    }
}

/// 根据当前状态刷新托盘图标、提示文字与菜单文案。
pub fn refresh(app: &AppHandle) {
    let Some(tray) = state::tray() else { return };
    let state = app.state::<AppState>();
    let polling = state.poll.lock().unwrap().clone();
    let (status, tooltip) = if state.busy.load(std::sync::atomic::Ordering::SeqCst) {
        (TrayStatus::Running, "测试中".to_string())
    } else if polling.running {
        (
            TrayStatus::Polling,
            format!("轮询中 · 下次 {}", format_local(polling.next_run_at)),
        )
    } else {
        let last_best_empty = state
            .last_report
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|r| r.best.is_empty());
        if last_best_empty {
            (TrayStatus::Warning, "上轮测试没有可达 IP".to_string())
        } else {
            (TrayStatus::Idle, "空闲".to_string())
        }
    };

    let icon = match status {
        TrayStatus::Idle => ICON_IDLE,
        TrayStatus::Running | TrayStatus::Polling => ICON_ACTIVE,
        TrayStatus::Warning => ICON_ERROR,
    };
    if let Ok(image) = Image::from_bytes(icon) {
        let _ = tray.set_icon(Some(image));
    }
    let _ = tray.set_tooltip(Some(format!("ghdns · {tooltip}")));
    if let Some(item) = TOGGLE_ITEM.get() {
        let _ = item.set_text(if polling.running {
            "停止轮询"
        } else {
            "开始轮询"
        });
    }
    let auto_write_hosts = state.settings.lock().unwrap().auto_write_hosts;
    if let Some(item) = RUN_ITEM.get() {
        let _ = item.set_text(run_round_label(auto_write_hosts));
    }
}

/// 把 Unix 毫秒时间戳格式化为本地时间 `HH:MM`；取不到本地时区时退回 UTC。
fn format_local(ms: Option<u64>) -> String {
    let Some(ms) = ms else {
        return "--:--".to_string();
    };
    let Ok(ts) = time::OffsetDateTime::from_unix_timestamp_nanos(ms as i128 * 1_000_000) else {
        return "--:--".to_string();
    };
    let offset = time::OffsetDateTime::now_local()
        .map(|now| now.offset())
        .unwrap_or_else(|_| time::UtcOffset::UTC);
    let format = time::format_description::parse_borrowed::<2>("[hour]:[minute]")
        .expect("内置时间格式必须合法");
    ts.to_offset(offset)
        .format(&format)
        .unwrap_or_else(|_| "--:--".to_string())
}
