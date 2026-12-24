//! ghdns 桌面端入口：日志、单实例、托盘、轮询、提权与窗口行为。

mod commands;
mod hosts_ops;
mod polling;
mod runner;
mod state;
mod tray;

use std::path::PathBuf;

use tauri::Manager;

use crate::state::{AppState, PollerHandle};

/// 滚动日志到 `%LOCALAPPDATA%\ghdns\logs`，开发模式下同时输出到 stderr。
fn init_logging() {
    use tracing_subscriber::Layer;
    use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

    let dir = std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join("ghdns").join("logs"))
        .unwrap_or_else(std::env::temp_dir);
    let _ = std::fs::create_dir_all(&dir);

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let file = tracing_appender::rolling::daily(&dir, "ghdns.log");
    let file_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(file)
        .with_filter(filter.clone());
    let subscriber = tracing_subscriber::registry().with(file_layer);

    #[cfg(debug_assertions)]
    let subscriber = subscriber.with(
        tracing_subscriber::fmt::layer()
            .with_target(false)
            .with_writer(std::io::stderr)
            .with_filter(filter),
    );

    if let Err(e) = subscriber.try_init() {
        eprintln!("初始化日志失败：{e}");
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_logging();

    let state = AppState::new();
    state.load_from_disk();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "ghdns 启动");

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_window(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .manage(state)
        .setup(|app| {
            let handle = app.handle().clone();
            tray::setup(&handle)?;
            app.manage(PollerHandle(polling::spawn_poller(handle)));
            Ok(())
        })
        .on_window_event(|window, event| {
            // 关闭窗口默认隐藏到托盘，由设置控制
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let close_to_tray = window
                    .state::<AppState>()
                    .settings
                    .lock()
                    .unwrap()
                    .close_to_tray;
                if close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::get_report,
            commands::run_round,
            commands::cancel_round,
            commands::start_polling,
            commands::stop_polling,
            commands::run_now,
            commands::get_config,
            commands::get_system_servers,
            commands::save_config,
            commands::reset_config,
            commands::get_settings,
            commands::save_settings,
            commands::get_hosts,
            commands::write_hosts,
            commands::clear_hosts,
            commands::flush_dns,
            commands::get_history,
            commands::restore_history,
            commands::open_hosts_file,
            commands::open_config_dir,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
