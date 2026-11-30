//! FG-Scaler Assistant desktop application: a Tauri 2 shell around the in-process backend.
//!
//! * [`run`] builds the app: single instance, window-state persistence, the backend opened
//!   through [`fgsa_backend::Backend::open`] with the real system environment, the event bridge
//!   ([`bridge`]), the runtime poll supervisor ([`poll`]) and the commands ([`commands`]).
//! * [`overlay`] decides when the game-start overlay appears (a pure state machine);
//!   [`overlay_window`] creates, places and closes its window; [`platform`] says whether the
//!   platform can do that and restarts the process under XWayland when it helps.
//! * [`scope`] derives the asset-protocol scope for cover images from backend results.
//!
//! If the backend cannot be opened the app still starts: every `rpc` call rejects with the typed
//! error and `app_status` carries it for the page to display.

#![allow(clippy::result_large_err)] // `RpcError` is the error type of every command

pub mod bridge;
pub mod commands;
pub mod overlay;
pub mod overlay_window;
pub mod platform;
pub mod poll;
pub mod scope;
pub mod state;

use std::collections::BTreeSet;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use fgsa_backend::Backend;
use fgsa_service::ServiceEnv;
use tauri::{Manager, WindowEvent};
use tauri_plugin_window_state::StateFlags;

use crate::bridge::EventBridge;
use crate::overlay_window::OverlayHost;
use crate::poll::{PollSupervisor, WindowSnapshot};
use crate::state::{AppState, Services};

/// Logs to standard error; the level comes from `FGSA_LOG` (`error`, `warn`, `info`, `debug`).
struct StderrLogger(log::LevelFilter);

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= self.0
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            eprintln!(
                "[{}] {}: {}",
                record.level(),
                record.target(),
                record.args()
            );
        }
    }

    fn flush(&self) {}
}

fn init_logging() {
    let level = match std::env::var("FGSA_LOG").as_deref() {
        Ok("error") => log::LevelFilter::Error,
        Ok("info") => log::LevelFilter::Info,
        Ok("debug") => log::LevelFilter::Debug,
        _ => log::LevelFilter::Warn,
    };
    let logger: &'static StderrLogger = Box::leak(Box::new(StderrLogger(level)));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(level);
    }
}

/// Runs the application until its window is closed.
pub fn run() {
    init_logging();
    // On a Wayland session this may replace the process with a copy running under XWayland.
    platform::reexec_if_needed();
    let support = platform::overlay_support(&platform::system_env);
    log::info!("overlay support: {support:?}");

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            commands::focus_main(app);
        }))
        // Only for the `pick_folder` command (a directory picker opened from Rust, through the
        // desktop portal); no window is granted any of the plugin's own `dialog:*` permissions.
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_denylist(&[overlay_window::LABEL])
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            commands::rpc,
            commands::app_status,
            commands::open_path,
            commands::pick_folder,
            commands::system_theme,
            commands::overlay_test,
            commands::overlay_payload,
            commands::overlay_ready,
            commands::overlay_close,
        ])
        .setup(move |app| {
            let (to_coordinator, messages) = mpsc::channel();
            let sink = Arc::new(EventBridge::new(app.handle().clone(), to_coordinator));
            let env = ServiceEnv::from_system();
            let gpu = platform::detect_gpu(&env.sys_root);
            let (backend, fatal) = match Backend::open(env, sink) {
                Ok(backend) => (Some(Arc::new(backend)), None),
                Err(error) => {
                    log::error!("cannot open the backend: {error}");
                    (None, Some(error))
                }
            };
            let overlay = Arc::new(OverlayHost::new(support));
            let overlay_enabled = Arc::new(AtomicBool::new(true));
            let mut poll = None;
            if let Some(backend) = &backend {
                bridge::spawn_coordinator(
                    app.handle().clone(),
                    backend.clone(),
                    messages,
                    overlay.clone(),
                    overlay_enabled.clone(),
                );
                let handle = app.handle().clone();
                poll = Some(PollSupervisor::spawn(
                    backend.clone(),
                    overlay_enabled.clone(),
                    move || {
                        let window = handle.get_webview_window("main")?;
                        Some(WindowSnapshot {
                            visible: window.is_visible().ok()?,
                            minimized: window.is_minimized().ok()?,
                            focused: window.is_focused().ok()?,
                        })
                    },
                ));
            }
            app.manage(AppState {
                backend,
                fatal,
                support,
                gpu,
                overlay,
                overlay_enabled,
                scope: Mutex::new(BTreeSet::new()),
            });
            app.manage(Services { _poll: poll });
            Ok(())
        })
        .on_window_event(|window, event| {
            // The overlay never outlives the main window.
            if window.label() == "main"
                && matches!(event, WindowEvent::CloseRequested { .. })
                && let Some(overlay) = window
                    .app_handle()
                    .get_webview_window(overlay_window::LABEL)
            {
                let _ = overlay.close();
            }
        })
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("the application stopped with an error: {error}");
        std::process::exit(1);
    }
}
