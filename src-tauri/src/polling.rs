//! 轮询调度：常驻 tokio 任务，不依赖前端页面是否显示。

use std::time::Duration;
use tokio::time::Instant;

use tauri::{AppHandle, Manager};
use tokio::sync::mpsc;

use crate::runner::{emit, execute_round};
use crate::state::{AppState, PollCmd, PollView};

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 启动调度任务，返回命令发送端。
pub fn spawn_poller(app: AppHandle) -> mpsc::Sender<PollCmd> {
    let (tx, rx) = mpsc::channel(16);
    tauri::async_runtime::spawn(poller_loop(app, rx));
    tx
}

async fn poller_loop(app: AppHandle, mut rx: mpsc::Receiver<PollCmd>) {
    let state = app.state::<AppState>();
    let interval = state.settings.lock().unwrap().poll_interval_min.max(1);
    let mut schedule = Schedule {
        running: false,
        interval_min: interval,
        next: None,
    };

    loop {
        let tick = async {
            match schedule.next {
                Some(t) => tokio::time::sleep_until(t).await,
                None => std::future::pending().await,
            }
        };

        tokio::select! {
            cmd = rx.recv() => match cmd {
                Some(PollCmd::Start(min)) => {
                    schedule.running = true;
                    schedule.interval_min = min.max(1);
                    schedule.next = Some(Instant::now() + Duration::from_secs(schedule.interval_min * 60));
                    publish(&app, &state, &schedule);
                }
                Some(PollCmd::Stop) => {
                    schedule.running = false;
                    schedule.next = None;
                    publish(&app, &state, &schedule);
                }
                Some(PollCmd::RunNow) => {
                    execute_round(app.clone()).await;
                    if schedule.running {
                        schedule.next = Some(Instant::now() + Duration::from_secs(schedule.interval_min * 60));
                    }
                    publish(&app, &state, &schedule);
                }
                None => break,
            },
            _ = tick => {
                execute_round(app.clone()).await;
                if schedule.running {
                    schedule.next = Some(Instant::now() + Duration::from_secs(schedule.interval_min * 60));
                }
                publish(&app, &state, &schedule);
            }
        }
    }
}

struct Schedule {
    running: bool,
    interval_min: u64,
    next: Option<Instant>,
}

/// 把轮询状态写入 AppState 并广播给前端。
fn publish(app: &AppHandle, state: &tauri::State<'_, AppState>, schedule: &Schedule) {
    let view = PollView {
        running: schedule.running,
        interval_min: schedule.interval_min,
        next_run_at: schedule.next.map(|t| {
            let ms = t.saturating_duration_since(Instant::now()).as_millis() as u64;
            now_ms() + ms
        }),
    };
    *state.poll.lock().unwrap() = view.clone();
    emit(app, "poll:state", &view);
    crate::tray::refresh(app);
}
