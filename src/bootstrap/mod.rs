//! Desktop process bootstrap.
//!
//! Keeps CLI dispatch, service construction, single-instance ownership,
//! application-command handling and window/quit lifecycles separated from the UI
//! implementation while preserving one process-wide [`AppServices`] instance.

mod cli;
mod diagnostics;
mod display;
mod lifecycle;
mod window;

use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use crate::app_command::AppCommand;
use crate::app_services::{AppServices, StorageLocations};
use crate::gpui::{App, Entity, QuitMode};
use crate::playback::{PlaybackPersistence, PlaybackSnapshot, PlaybackStore};
use crate::single_instance::{
    InstanceAccess, PrimaryInstance, connect_or_create as connect_or_create_instance,
};
use crate::tray::spawn_tray_service;
use crate::ui::{QqMusicApp, UiRuntime, configure_theme};
use crate::user_history::{UserHistory, UserHistoryPersistence, UserHistoryStore};
use crate::window_layout::{WindowLayout, WindowLayoutStore};

use cli::{CliAction, RunOptions};
use lifecycle::Lifecycle;
use window::{WindowManager, load_window_layout};

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,qqmusic_rs=info")),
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
    let launch_environment = LaunchEnvironment::detect();
    let startup = loop {
        match connect_or_create_instance() {
            Ok(InstanceAccess::Primary(mut primary)) => {
                let (command_tx, command_rx) = async_channel::unbounded::<AppCommand>();
                let quitting = Arc::new(AtomicBool::new(false));
                if let Err(error) = primary.start_listener(command_tx.clone(), quitting.clone()) {
                    tracing::warn!(
                        error = %error,
                        "failed to start single-instance listener; continuing without it"
                    );
                    primary.shutdown();
                    break DesktopStartup {
                        primary: None,
                        quitting,
                        command_tx,
                        command_rx,
                    };
                }
                tracing::info!(
                    xdg_activation_token = launch_environment.xdg_activation_token,
                    desktop_startup_id = launch_environment.desktop_startup_id,
                    "desktop primary instance ready"
                );
                break DesktopStartup {
                    primary: Some(primary),
                    quitting,
                    command_tx,
                    command_rx,
                };
            }
            Ok(InstanceAccess::Existing(instance)) => match instance.show_window() {
                Ok(()) => {
                    tracing::info!(
                        xdg_activation_token = launch_environment.xdg_activation_token,
                        desktop_startup_id = launch_environment.desktop_startup_id,
                        "single-instance activation forwarded to existing instance"
                    );
                    return;
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    // The instance changed between discovery and control; resolve again.
                }
                Err(error) => {
                    tracing::warn!(
                        error = %error,
                        "failed to activate existing desktop instance"
                    );
                    return;
                }
            },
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
                let (command_tx, command_rx) = async_channel::unbounded::<AppCommand>();
                break DesktopStartup {
                    primary: None,
                    quitting: Arc::new(AtomicBool::new(false)),
                    command_tx,
                    command_rx,
                };
            }
        }
    };
    let Some(dependencies) = DesktopDependencies::load() else {
        return;
    };
    let application = DesktopApplication::new(options, startup, dependencies);
    application.run();
}

/// Presence of desktop launch-notification variables before GPUI consumes them.
#[derive(Debug, Clone, Copy)]
struct LaunchEnvironment {
    xdg_activation_token: bool,
    desktop_startup_id: bool,
}

impl LaunchEnvironment {
    fn detect() -> Self {
        Self {
            xdg_activation_token: std::env::var_os("XDG_ACTIVATION_TOKEN").is_some(),
            desktop_startup_id: std::env::var_os("DESKTOP_STARTUP_ID").is_some(),
        }
    }
}

/// Single-instance ownership and command channels wired into one desktop process.
struct DesktopStartup {
    primary: Option<PrimaryInstance>,
    quitting: Arc<AtomicBool>,
    command_tx: async_channel::Sender<AppCommand>,
    command_rx: async_channel::Receiver<AppCommand>,
}

/// Process-wide services and persisted preferences loaded before GPUI starts.
struct DesktopDependencies {
    services: Arc<AppServices>,
    window_store: Option<WindowLayoutStore>,
    initial_window_layout: WindowLayout,
    playback_persistence: Arc<PlaybackPersistence>,
    user_history_persistence: Arc<UserHistoryPersistence>,
    window_icon: Arc<image::RgbaImage>,
}

impl DesktopDependencies {
    fn load() -> Option<Self> {
        let storage = match StorageLocations::resolve() {
            Ok(storage) => storage,
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    "standard storage locations unavailable; using temporary locations"
                );
                StorageLocations::temporary()
            }
        };
        let services = match AppServices::start(storage) {
            Ok(services) => Arc::new(services),
            Err(error) => {
                tracing::error!(error = %error, "failed to start application services");
                return None;
            }
        };
        let (window_store, initial_window_layout) = load_window_preferences();
        let playback_persistence = load_playback_persistence();
        let user_history_persistence = load_user_history_persistence();
        Some(Self {
            services,
            window_store,
            initial_window_layout,
            playback_persistence,
            user_history_persistence,
            window_icon: load_window_icon(),
        })
    }
}

/// Primary desktop process ready to enter the GPUI event loop.
struct DesktopApplication {
    options: RunOptions,
    startup: DesktopStartup,
    dependencies: DesktopDependencies,
    quit_started: Arc<Mutex<Option<Instant>>>,
}

impl DesktopApplication {
    fn new(
        options: RunOptions,
        startup: DesktopStartup,
        dependencies: DesktopDependencies,
    ) -> Self {
        Self {
            options,
            startup,
            dependencies,
            quit_started: Arc::new(Mutex::new(None)),
        }
    }

    fn run(self) {
        let quit_started = self.quit_started.clone();
        let application = gpui_kit::application()
            .with_assets(gpui_kit::assets::Assets)
            .with_quit_mode(QuitMode::Explicit);
        let application = match display::preferred_windowing_request() {
            Some(request) => application.with_windowing(request),
            None => application,
        };
        application.run(move |cx| self.start(cx));
        if let Some(elapsed_ms) = quit_started
            .lock()
            .ok()
            .and_then(|started| *started)
            .map(|started| started.elapsed().as_millis() as u64)
        {
            tracing::info!(elapsed_ms, "GPUI event loop exited after quit request");
        } else {
            tracing::info!("GPUI event loop exited");
        }
    }

    fn start(self, cx: &mut App) {
        gpui_kit::init(cx);
        configure_theme(cx);

        let DesktopApplication {
            options,
            startup,
            dependencies,
            quit_started,
        } = self;
        let DesktopStartup {
            primary,
            quitting,
            command_tx,
            command_rx,
        } = startup;
        let runtime = dependencies.services.runtime.clone();
        let session_supervisor = dependencies.services.session_supervisor.clone();
        let (app, ui_runtime) = UiRuntime::start(
            dependencies.services,
            dependencies.playback_persistence,
            dependencies.user_history_persistence,
            cx,
        );
        let window_manager = Rc::new(WindowManager::new(
            dependencies.initial_window_layout,
            dependencies.window_icon,
            dependencies.window_store,
            runtime,
        ));
        let lifecycle = Rc::new(Lifecycle::new(
            quitting.clone(),
            primary,
            window_manager.clone(),
            quit_started,
            ui_runtime,
            session_supervisor,
        ));

        lifecycle.observe_window_closed(app.clone(), cx);
        spawn_tray_service(command_tx, quitting);
        if !options.start_hidden {
            window_manager.open_initial(app.clone(), options.open_login_on_start, cx);
        }
        spawn_command_loop(command_rx, app, lifecycle, cx);
    }
}

fn spawn_command_loop(
    command_rx: async_channel::Receiver<AppCommand>,
    app: Entity<QqMusicApp>,
    lifecycle: Rc<Lifecycle>,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        while let Ok(command) = command_rx.recv().await {
            let quit_requested = matches!(&command, AppCommand::Quit);
            cx.update(|cx| lifecycle.handle_command(app.clone(), command, cx));
            if quit_requested {
                break;
            }
        }
    })
    .detach();
}

fn load_window_preferences() -> (Option<WindowLayoutStore>, WindowLayout) {
    let store = match WindowLayoutStore::default_location() {
        Ok(store) => Some(store),
        Err(error) => {
            tracing::warn!(error = %error, "window layout persistence unavailable");
            None
        }
    };
    let layout = load_window_layout(store.as_ref());
    (store, layout)
}

fn load_playback_persistence() -> Arc<PlaybackPersistence> {
    let store = match PlaybackStore::default_location() {
        Ok(store) => Some(store),
        Err(error) => {
            tracing::warn!(error = %error, "playback persistence unavailable");
            None
        }
    };
    let initial = load_playback_snapshot(store.as_ref());
    PlaybackPersistence::new(store, initial)
}

fn load_user_history_persistence() -> Arc<UserHistoryPersistence> {
    let store = match UserHistoryStore::default_location() {
        Ok(store) => Some(store),
        Err(error) => {
            tracing::warn!(error = %error, "user history persistence unavailable");
            None
        }
    };
    let initial = load_user_history(store.as_ref());
    UserHistoryPersistence::new(store, initial)
}

fn load_window_icon() -> Arc<image::RgbaImage> {
    Arc::new(
        image::load_from_memory(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/icons/png/qqmusic-rs-128.png"
        )))
        .expect("decode application icon")
        .to_rgba8(),
    )
}

fn load_playback_snapshot(store: Option<&PlaybackStore>) -> PlaybackSnapshot {
    let Some(store) = store else {
        return PlaybackSnapshot::default();
    };
    match store.load() {
        Ok(Some(snapshot)) => snapshot,
        Ok(None) => PlaybackSnapshot::default(),
        Err(error) => {
            tracing::warn!(error = %error, "failed to load playback state; using defaults");
            PlaybackSnapshot::default()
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

#[cfg(test)]
mod tests {
    #[test]
    fn desktop_entry_disables_startup_notification_and_invalidates_shell_cache() {
        let desktop = include_str!("../../packaging/qqmusic-rs.desktop");
        assert!(
            desktop
                .lines()
                .any(|line| line.trim() == "StartupNotify=false"),
            "single-instance forwarding must not leave GNOME waiting for startup completion"
        );
        // GNOME Shell's ShellApp cache invalidation ignores StartupNotify, so
        // changing Exec forces existing sessions to reload the desktop entry.
        assert!(
            desktop
                .lines()
                .any(|line| line.trim() == "Exec=/usr/bin/qqmusic-rs"),
            "an Exec change is required to invalidate GNOME Shell's cached app info"
        );
    }
}
