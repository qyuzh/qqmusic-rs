use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::app_command::AppCommand;
use crate::gpui::{App, Entity};
use crate::session_supervisor::SessionSupervisor;
use crate::single_instance::PrimaryInstance;
use crate::ui::{QqMusicApp, UiRuntime};

use super::window::WindowManager;

/// Coordinates application commands, single-instance lifetime and orderly process shutdown.
pub(super) struct Lifecycle {
    quitting: Arc<AtomicBool>,
    primary: RefCell<Option<PrimaryInstance>>,
    window_manager: Rc<WindowManager>,
    quit_started: Arc<Mutex<Option<Instant>>>,
    ui_runtime: RefCell<Option<UiRuntime>>,
    session_supervisor: SessionSupervisor,
}

impl Lifecycle {
    pub(super) fn new(
        quitting: Arc<AtomicBool>,
        primary: Option<PrimaryInstance>,
        window_manager: Rc<WindowManager>,
        quit_started: Arc<Mutex<Option<Instant>>>,
        ui_runtime: UiRuntime,
        session_supervisor: SessionSupervisor,
    ) -> Self {
        Self {
            quitting,
            primary: RefCell::new(primary),
            window_manager,
            quit_started,
            ui_runtime: RefCell::new(Some(ui_runtime)),
            session_supervisor,
        }
    }

    pub(super) fn observe_window_closed(self: &Rc<Self>, app: Entity<QqMusicApp>, cx: &mut App) {
        self.window_manager.observe_window_closed(app, cx);
    }

    pub(super) fn handle_command(
        &self,
        app: Entity<QqMusicApp>,
        command: AppCommand,
        cx: &mut App,
    ) {
        match command {
            AppCommand::ShowWindow { acknowledged } => {
                self.window_manager.show(app, acknowledged, cx);
            }
            AppCommand::TogglePlayback => {
                app.update(cx, |app, cx| app.toggle_playback(cx));
            }
            AppCommand::PreviousTrack => {
                app.update(cx, |app, cx| app.play_previous(cx));
            }
            AppCommand::NextTrack => {
                app.update(cx, |app, cx| app.play_next(cx));
            }
            AppCommand::Quit => self.quit(&app, cx),
        }
    }

    fn quit(&self, app: &Entity<QqMusicApp>, cx: &mut App) {
        let started = Instant::now();
        if let Ok(mut slot) = self.quit_started.lock() {
            *slot = Some(started);
        }
        tracing::info!("quit requested; stopping single-instance listener");
        self.quitting.store(true, Ordering::SeqCst);
        if let Some(primary) = self.primary.borrow_mut().as_mut() {
            primary.shutdown();
        }
        tracing::info!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            "single-instance listener stopped"
        );
        self.window_manager.save_current_layout(app, cx);
        tracing::info!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            "window layout queued for persistence"
        );
        app.update(cx, |app, _cx| app.flush_state());
        tracing::info!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            "application state flushed for quit"
        );
        if let Some(mut runtime) = self.ui_runtime.borrow_mut().take() {
            runtime.shutdown();
        }
        self.session_supervisor.stop();
        tracing::info!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            "UI runtime and session supervisor stopped"
        );
        cx.quit();
        tracing::info!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            "GPUI quit requested"
        );
    }
}
