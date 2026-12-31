//! Desktop process bootstrap.
//!
//! Keeps CLI dispatch, service construction, single-instance ownership,
//! tray-command handling and window/quit lifecycles separated from the UI
//! implementation while preserving one process-wide [`AppServices`] instance.

mod cli;
mod diagnostics;
mod lifecycle;
mod window;

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::app_services::AppServices;
use crate::gpui::{AppContext as _, QuitMode};
use crate::playback::{PlaybackMode, PlaybackModePersistence, PlaybackModeStore};
use crate::single_instance::{Claim, claim as claim_single_instance};
use crate::tray::{TrayCommand, spawn_tray_service};
use crate::ui::{QqMusicApp, configure_theme};
use crate::user_history::{UserHistory, UserHistoryPersistence, UserHistoryStore};
use crate::window_layout::WindowLayoutStore;

use cli::{CliAction, RunOptions};
use lifecycle::Lifecycle;
use window::{WindowManager, load_window_layout};

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    match CliAction::parse(std::env::args_os().skip(1)) {
        CliAction::RefreshSession => {
            if let Err(error) = diagnostics::refresh_saved_session() {
                eprintln!("session refresh failed: {error}");
                std::process::exit(1);
            }
        }
        CliAction::SmokeTest => {
            if let Err(error) = diagnostics::run_smoke_test() {
                eprintln!("smoke test failed: {error}");
                std::process::exit(1);
            }
        }
        CliAction::Run(options) => run_desktop(options),
    }
}

fn run_desktop(options: RunOptions) {
    let (tray_tx, tray_rx) = async_channel::unbounded::<TrayCommand>();
    let quitting = Arc::new(AtomicBool::new(false));
    let instance_guard = match claim_single_instance(tray_tx.clone(), quitting.clone()) {
        Ok(Claim::Primary(guard)) => Some(guard),
        Ok(Claim::Existing) => {
            tracing::info!("notified existing instance to show its main window");
            return;
        }
        Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
            tracing::warn!(
                error = %error,
                "existing instance is still transitioning; skipping duplicate launch"
            );
            return;
        }
        Err(error) => {
            tracing::warn!(
                error = %error,
                "single-instance socket unavailable; continuing without it"
            );
            None
        }
    };

    let services = Arc::new(AppServices::new());
    let window_layout_store = match WindowLayoutStore::default_location() {
        Ok(store) => Some(store),
        Err(error) => {
            tracing::warn!(error = %error, "window layout persistence unavailable");
            None
        }
    };
    let initial_window_layout = load_window_layout(window_layout_store.as_ref());
    let playback_mode_store = match PlaybackModeStore::default_location() {
        Ok(store) => Some(store),
        Err(error) => {
            tracing::warn!(error = %error, "playback mode persistence unavailable");
            None
        }
    };
    let initial_playback_mode = load_playback_mode(playback_mode_store.as_ref());
    let playback_mode_persistence =
        PlaybackModePersistence::new(playback_mode_store, initial_playback_mode);
    let user_history_store = match UserHistoryStore::default_location() {
        Ok(store) => Some(store),
        Err(error) => {
            tracing::warn!(error = %error, "user history persistence unavailable");
            None
        }
    };
    let initial_user_history = load_user_history(user_history_store.as_ref());
    let user_history_persistence =
        UserHistoryPersistence::new(user_history_store, initial_user_history);

    let window_icon = Arc::new(
        image::load_from_memory(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/icons/png/qqmusic-rs-128.png"
        )))
        .expect("decode application icon")
        .to_rgba8(),
    );

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            gpui_kit::init(cx);
            configure_theme(cx);

            let runtime = services.runtime.clone();
            let app = cx.new(|cx| {
                QqMusicApp::new(
                    services.clone(),
                    playback_mode_persistence.clone(),
                    user_history_persistence.clone(),
                    cx,
                )
            });
            let window_manager = Rc::new(WindowManager::new(
                initial_window_layout,
                window_icon,
                window_layout_store,
                runtime,
            ));
            let lifecycle = Rc::new(Lifecycle::new(
                quitting.clone(),
                instance_guard,
                window_manager.clone(),
            ));
            lifecycle.observe_window_closed(app.clone(), cx);
            spawn_tray_service(tray_tx.clone(), quitting.clone());

            if !options.start_hidden {
                window_manager.open_initial(app.clone(), options.open_login_on_start, cx);
            }

            let command_lifecycle = lifecycle;
            let command_app = app;
            cx.spawn(async move |cx| {
                while let Ok(command) = tray_rx.recv().await {
                    let quit_requested = matches!(&command, TrayCommand::Quit);
                    cx.update(|cx| {
                        command_lifecycle.handle_command(command_app.clone(), command, cx);
                    });
                    if quit_requested {
                        break;
                    }
                }
            })
            .detach();
        });
}

fn load_playback_mode(store: Option<&PlaybackModeStore>) -> PlaybackMode {
    let Some(store) = store else {
        return PlaybackMode::default();
    };
    match store.load() {
        Ok(Some(mode)) => mode,
        Ok(None) => PlaybackMode::default(),
        Err(error) => {
            tracing::warn!(error = %error, "failed to load playback mode; using sequential");
            PlaybackMode::default()
        }
    }
}

fn load_user_history(store: Option<&UserHistoryStore>) -> UserHistory {
    let Some(store) = store else {
        return UserHistory::default();
    };
    match store.load() {
        Ok(Some(history)) => history,
        Ok(None) => UserHistory::default(),
        Err(error) => {
            tracing::warn!(error = %error, "failed to load user history; starting empty");
            UserHistory::default()
        }
    }
}
