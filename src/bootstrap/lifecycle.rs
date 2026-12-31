use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::gpui::{App, Entity};
use crate::single_instance::InstanceGuard;
use crate::tray::TrayCommand;
use crate::ui::QqMusicApp;

use super::window::WindowManager;

/// Coordinates tray commands, single-instance handoff and orderly process shutdown.
pub(super) struct Lifecycle {
    quitting: Arc<AtomicBool>,
    instance_guard: RefCell<Option<InstanceGuard>>,
    window_manager: Rc<WindowManager>,
}

impl Lifecycle {
    pub(super) fn new(
        quitting: Arc<AtomicBool>,
        instance_guard: Option<InstanceGuard>,
        window_manager: Rc<WindowManager>,
    ) -> Self {
        Self {
            quitting,
            instance_guard: RefCell::new(instance_guard),
            window_manager,
        }
    }

    pub(super) fn observe_window_closed(self: &Rc<Self>, app: Entity<QqMusicApp>, cx: &mut App) {
        self.window_manager.observe_window_closed(app, cx);
    }

    pub(super) fn handle_command(
        &self,
        app: Entity<QqMusicApp>,
        command: TrayCommand,
        cx: &mut App,
    ) {
        match command {
            TrayCommand::ShowWindow { acknowledged } => {
                self.window_manager.show(app, acknowledged, cx);
            }
            TrayCommand::TogglePlayback => {
                app.update(cx, |app, cx| app.toggle_playback(cx));
            }
            TrayCommand::PreviousTrack => {
                app.update(cx, |app, cx| app.play_previous(cx));
            }
            TrayCommand::NextTrack => {
                app.update(cx, |app, cx| app.play_next(cx));
            }
            TrayCommand::Quit => self.quit(&app, cx),
        }
    }

    fn quit(&self, app: &Entity<QqMusicApp>, cx: &mut App) {
        self.quitting.store(true, Ordering::SeqCst);
        if let Some(guard) = self.instance_guard.borrow_mut().as_mut() {
            guard.shutdown();
        }
        self.window_manager.save_current_layout(app, cx);
        app.update(cx, |app, _cx| app.prepare_for_quit());
        cx.quit();
    }
}
