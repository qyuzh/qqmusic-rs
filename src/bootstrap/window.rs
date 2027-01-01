use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use tokio::runtime::Runtime;

use crate::gpui::{
    AnyWindowHandle, App, Bounds, Entity, WindowBounds, WindowDecorations, WindowOptions, px, size,
};
use crate::ui::QqMusicApp;
use crate::window_layout::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, WindowLayout, WindowLayoutStore};

/// Window-bound state: a removable main-window handle and the last normal layout.
pub(super) struct WindowState {
    pub handle: Option<AnyWindowHandle>,
    pub layout: WindowLayout,
}

/// Serializes background layout writes and always flushes the latest observed size.
struct WindowLayoutPersistence {
    store: Option<WindowLayoutStore>,
    latest: Mutex<WindowLayout>,
    write_lock: Mutex<()>,
}

impl WindowLayoutPersistence {
    fn new(store: Option<WindowLayoutStore>, initial: WindowLayout) -> Self {
        Self {
            store,
            latest: Mutex::new(initial),
            write_lock: Mutex::new(()),
        }
    }

    fn update(&self, layout: WindowLayout) {
        *lock_unpoisoned(&self.latest) = layout;
    }

    fn save_latest(self: &Arc<Self>, runtime: &Runtime) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let persistence = Arc::clone(self);
        runtime.spawn_blocking(move || {
            let _write_guard = lock_unpoisoned(&persistence.write_lock);
            let layout = *lock_unpoisoned(&persistence.latest);
            if let Err(error) = store.save(&layout) {
                tracing::warn!(error = %error, "failed to save window layout");
            }
        });
    }
}

/// Owns the main window lifecycle, geometry persistence and activation acknowledgements.
pub(super) struct WindowManager {
    state: Rc<RefCell<WindowState>>,
    icon: Arc<image::RgbaImage>,
    layout_persistence: Arc<WindowLayoutPersistence>,
    runtime: Arc<Runtime>,
}

impl WindowManager {
    pub(super) fn new(
        initial_layout: WindowLayout,
        icon: Arc<image::RgbaImage>,
        store: Option<WindowLayoutStore>,
        runtime: Arc<Runtime>,
    ) -> Self {
        Self {
            state: Rc::new(RefCell::new(WindowState {
                handle: None,
                layout: initial_layout,
            })),
            icon,
            layout_persistence: Arc::new(WindowLayoutPersistence::new(store, initial_layout)),
            runtime,
        }
    }

    pub(super) fn observe_window_closed(self: &Rc<Self>, app: Entity<QqMusicApp>, cx: &mut App) {
        let manager = self.clone();
        cx.on_window_closed(move |cx, window_id| {
            let mut state = manager.state.borrow_mut();
            if state
                .handle
                .is_some_and(|handle| handle.window_id() == window_id)
            {
                state.handle = None;
                let layout = app.read(cx).window_layout();
                state.layout = layout;
                drop(state);
                manager.persist_layout(layout);
            }
        })
        .detach();
    }

    pub(super) fn open_initial(
        self: &Rc<Self>,
        app: Entity<QqMusicApp>,
        open_login: bool,
        cx: &mut App,
    ) {
        self.open(app, open_login, None, cx, true);
        cx.activate(true);
    }

    pub(super) fn show(
        self: &Rc<Self>,
        app: Entity<QqMusicApp>,
        acknowledged: Option<SyncSender<()>>,
        cx: &mut App,
    ) {
        let existing_window = self.state.borrow().handle.is_some();
        tracing::info!(existing_window, "show window requested");
        if let Some(handle) = self.state.borrow().handle {
            if handle
                .update(cx, |_view, window, _cx| window.activate_window())
                .is_ok()
            {
                cx.activate(true);
                send_acknowledgement(acknowledged);
                return;
            }
            self.state.borrow_mut().handle = None;
        }

        self.open(app, false, acknowledged, cx, true);
        cx.activate(true);
    }

    pub(super) fn save_current_layout(&self, app: &Entity<QqMusicApp>, cx: &mut App) {
        let layout = if self.state.borrow().handle.is_some() {
            let layout = app.read(cx).window_layout();
            self.state.borrow_mut().layout = layout;
            layout
        } else {
            self.state.borrow().layout
        };
        self.persist_layout(layout);
    }

    fn open(
        self: &Rc<Self>,
        app: Entity<QqMusicApp>,
        open_login: bool,
        acknowledged: Option<SyncSender<()>>,
        cx: &mut App,
        allow_x11_fallback: bool,
    ) {
        let layout = self.state.borrow().layout;
        let opening_started = Instant::now();
        tracing::info!("creating main window");
        let bounds = window_bounds_for_layout(layout, cx);
        let app_for_window = app.clone();
        let opening = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(bounds),
                window_min_size: Some(size(
                    px(MIN_WINDOW_WIDTH as f32),
                    px(MIN_WINDOW_HEIGHT as f32),
                )),
                titlebar: None,
                app_owns_titlebar_drag: true,
                window_decorations: Some(WindowDecorations::Client),
                app_id: Some("qqmusic-rs".into()),
                icon: Some(self.icon.clone()),
                ..Default::default()
            },
            cx,
            move |window, cx| {
                app_for_window.update(cx, |app, cx| app.bind_window(window, layout, cx));
                if open_login {
                    app_for_window.update(cx, |app, cx| app.open_wechat_login(cx));
                }
                app_for_window
            },
        );

        let state = self.state.clone();
        let manager = self.clone();
        cx.spawn(async move |cx| match opening.await {
            Ok((handle, _view)) => {
                state.borrow_mut().handle = Some(handle);
                // Do not request an xdg-activation token for a newly mapped
                // window here. Mutter creates a startup sequence for such a
                // token; if the app exits before it completes, ShellApp stays
                // in STARTING for the 15s timeout and blocks immediate
                // relaunch. A normal first-map window already takes focus when
                // no intervening user event occurred.
                tracing::info!(
                    elapsed_ms = opening_started.elapsed().as_millis() as u64,
                    "main window created"
                );
                send_acknowledgement(acknowledged);
            }
            Err(error) => {
                tracing::warn!(error = %error, "failed to open main window");
                if !allow_x11_fallback {
                    return;
                }
                let Some(request) = super::display::x11_fallback_request() else {
                    return;
                };
                tracing::info!("retrying main window with X11/XWayland display backend");
                let detach =
                    cx.update(|cx| cx.request_windowing(crate::gpui::WindowingRequest::Headless));
                if let Err(error) = detach.await {
                    tracing::warn!(error = %error, "failed to detach Wayland display backend");
                    return;
                }
                let switch = cx.update(|cx| cx.request_windowing(request));
                match switch.await {
                    Ok(()) => cx.update(|cx| {
                        manager.open(app, open_login, acknowledged, cx, false);
                    }),
                    Err(error) => {
                        tracing::warn!(error = %error, "failed to switch to X11 display backend");
                    }
                }
            }
        })
        .detach();
    }

    fn persist_layout(&self, layout: WindowLayout) {
        self.layout_persistence.update(layout);
        self.layout_persistence.save_latest(&self.runtime);
    }
}

pub(super) fn load_window_layout(store: Option<&WindowLayoutStore>) -> WindowLayout {
    let Some(store) = store else {
        return WindowLayout::default();
    };
    match store.load() {
        Ok(Some(layout)) => layout,
        Ok(None) => WindowLayout::default(),
        Err(error) => {
            tracing::warn!(error = %error, "failed to load window layout; using defaults");
            WindowLayout::default()
        }
    }
}

fn window_bounds_for_layout(layout: WindowLayout, cx: &App) -> WindowBounds {
    WindowBounds::Windowed(Bounds::centered(
        None,
        size(px(layout.width as f32), px(layout.height as f32)),
        cx,
    ))
}

fn send_acknowledgement(acknowledged: Option<SyncSender<()>>) {
    if let Some(acknowledged) = acknowledged {
        let _ = acknowledged.try_send(());
    }
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}
