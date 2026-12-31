use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::app_services::AppServices;
use crate::gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, QuitMode, WindowBounds,
    WindowDecorations, WindowOptions, px, size,
};
use crate::playback_mode::{PlaybackMode, PlaybackModePersistence, PlaybackModeStore};
use crate::qqmusic::{MusicClient, Quality};
use crate::session::SessionStore;
use crate::single_instance::{Claim, claim as claim_single_instance};
use crate::tray::{TrayCommand, spawn_tray_service};
use crate::ui::{QqMusicApp, configure_theme};
use crate::user_history::{UserHistory, UserHistoryPersistence, UserHistoryStore};
use crate::window_layout::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, WindowLayout, WindowLayoutStore};
use tokio::runtime::Runtime;

fn run_smoke_test() -> anyhow::Result<()> {
    let runtime = Runtime::new()?;
    runtime.block_on(async {
        let client = MusicClient::new(None)?;
        let results = client.search("周杰伦", 1, 5).await?;
        println!(
            "search_total={} tracks={}",
            results.total,
            results.tracks.len()
        );
        if let Some(track) = results.tracks.first() {
            println!("first_track={} mid={}", track.title, track.mid);
            let lyrics = client.lyrics(&track.mid).await?;
            println!("lyrics_chars={}", lyrics.lrc.chars().count());
            match client.stream_url(track, Quality::Standard).await {
                Ok(stream) => {
                    println!(
                        "stream_ready quality={} preview={} url_host={}",
                        stream.quality.label(),
                        stream.preview,
                        url::Url::parse(&stream.url)
                            .ok()
                            .and_then(|url| url.host_str().map(str::to_string))
                            .unwrap_or_default()
                    );
                    match client.download_stream(&track.mid, &stream).await {
                        Ok(path) => {
                            let bytes = tokio::fs::metadata(&path).await?.len();
                            println!("cached_audio_bytes={bytes}");
                            use rodio::Source as _;
                            match std::fs::File::open(&path) {
                                Ok(file) => match rodio::Decoder::try_from(file) {
                                    Ok(decoder) => println!(
                                        "decoded_duration_ms={}",
                                        decoder
                                            .total_duration()
                                            .map(|duration| duration.as_millis())
                                            .unwrap_or_default()
                                    ),
                                    Err(error) => println!("decode_error={error}"),
                                },
                                Err(error) => println!("open_error={error}"),
                            }
                        }
                        Err(error) => println!("download_error={error}"),
                    }
                }
                Err(error) => println!("stream_unavailable={error}"),
            }
        }
        Ok::<_, anyhow::Error>(())
    })?;
    Ok(())
}

fn refresh_saved_session() -> anyhow::Result<()> {
    let store = SessionStore::default_location()?;
    let Some(session) = store.load()? else {
        println!("no_saved_session");
        return Ok(());
    };
    let client = MusicClient::new(Some(session.clone()))?;
    let runtime = Runtime::new()?;
    match runtime.block_on(client.refresh_session(&session))? {
        Some(next) => {
            client.set_session(Some(next.clone()));
            store.save(&next)?;
            println!("session_refreshed expires_at_ms={:?}", next.expires_at_ms);
        }
        None => println!("session_not_refreshable"),
    }
    Ok(())
}

struct WindowState {
    handle: Option<AnyWindowHandle>,
    layout: WindowLayout,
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

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

fn load_window_layout(store: Option<&WindowLayoutStore>) -> WindowLayout {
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

fn window_bounds_for_layout(layout: WindowLayout, cx: &App) -> WindowBounds {
    WindowBounds::Windowed(Bounds::centered(
        None,
        size(px(layout.width as f32), px(layout.height as f32)),
        cx,
    ))
}

fn open_main_window(
    app: Entity<QqMusicApp>,
    window_state: Rc<RefCell<WindowState>>,
    window_icon: Arc<image::RgbaImage>,
    open_login: bool,
    cx: &mut App,
) {
    let layout = window_state.borrow().layout;
    let bounds = window_bounds_for_layout(layout, cx);
    let app_for_window = app;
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
            icon: Some(window_icon),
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

    cx.spawn(async move |_cx| {
        if let Ok((handle, _view)) = opening.await {
            window_state.borrow_mut().handle = Some(handle);
        }
    })
    .detach();
}

fn show_main_window(
    app: Entity<QqMusicApp>,
    window_state: Rc<RefCell<WindowState>>,
    window_icon: Arc<image::RgbaImage>,
    cx: &mut App,
) {
    if let Some(handle) = window_state.borrow().handle {
        if handle
            .update(cx, |_view, window, _cx| window.activate_window())
            .is_ok()
        {
            return;
        }
        window_state.borrow_mut().handle = None;
    }
    open_main_window(app, window_state, window_icon, false, cx);
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    if std::env::args().any(|argument| argument == "--refresh-session") {
        if let Err(error) = refresh_saved_session() {
            eprintln!("session refresh failed: {error}");
            std::process::exit(1);
        }
        return;
    }

    if std::env::args().any(|argument| argument == "--smoke-test") {
        if let Err(error) = run_smoke_test() {
            eprintln!("smoke test failed: {error}");
            std::process::exit(1);
        }
        return;
    }

    let open_login_on_start = std::env::args().any(|argument| argument == "--open-login");
    let start_hidden = std::env::args().any(|argument| argument == "--hidden");

    let (tray_tx, tray_rx) = async_channel::unbounded::<TrayCommand>();
    let quitting = Arc::new(AtomicBool::new(false));
    let instance_guard = Arc::new(Mutex::new(
        match claim_single_instance(tray_tx.clone(), quitting.clone()) {
            Ok(Claim::Primary(guard)) => Some(guard),
            Ok(Claim::Existing) => {
                tracing::info!("notified existing instance to show its main window");
                return;
            }
            Err(error) => {
                tracing::warn!(error = %error, "single-instance socket unavailable; continuing without it");
                None
            }
        },
    ));

    let services = Arc::new(AppServices::new());
    let window_layout_store = match WindowLayoutStore::default_location() {
        Ok(store) => Some(store),
        Err(error) => {
            tracing::warn!(error = %error, "window layout persistence unavailable");
            None
        }
    };
    let initial_window_layout = load_window_layout(window_layout_store.as_ref());
    let window_layout_persistence = Arc::new(WindowLayoutPersistence::new(
        window_layout_store,
        initial_window_layout,
    ));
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

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            gpui_kit::init(cx);
            configure_theme(cx);

            let window_icon = Arc::new(
                image::load_from_memory(include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/assets/icons/png/qqmusic-rs-128.png"
                )))
                .expect("decode application icon")
                .to_rgba8(),
            );
            let app = cx.new(|cx| {
                QqMusicApp::new(
                    services.clone(),
                    playback_mode_persistence.clone(),
                    user_history_persistence.clone(),
                    cx,
                )
            });
            let window_state = Rc::new(RefCell::new(WindowState {
                handle: None,
                layout: initial_window_layout,
            }));

            let closed_state = window_state.clone();
            let closed_app = app.clone();
            let closed_persistence = window_layout_persistence.clone();
            let closed_runtime = services.runtime.clone();
            cx.on_window_closed(move |cx, window_id| {
                let mut state = closed_state.borrow_mut();
                if state
                    .handle
                    .is_some_and(|handle| handle.window_id() == window_id)
                {
                    state.handle = None;
                    let layout = closed_app.read(cx).window_layout();
                    state.layout = layout;
                    closed_persistence.update(layout);
                    drop(state);
                    closed_persistence.save_latest(&closed_runtime);
                }
            })
            .detach();

            spawn_tray_service(tray_tx.clone(), quitting.clone());

            if !start_hidden {
                open_main_window(
                    app.clone(),
                    window_state.clone(),
                    window_icon.clone(),
                    open_login_on_start,
                    cx,
                );
                cx.activate(true);
            }

            let tray_app = app.clone();
            let tray_window_state = window_state.clone();
            let tray_icon = window_icon.clone();
            let tray_persistence = window_layout_persistence.clone();
            let tray_instance_guard = instance_guard.clone();
            let tray_quitting = quitting.clone();
            let tray_runtime = services.runtime.clone();
            cx.spawn(async move |cx| {
                while let Ok(command) = tray_rx.recv().await {
                    match command {
                        TrayCommand::ShowWindow => {
                            let app = tray_app.clone();
                            let state = tray_window_state.clone();
                            let icon = tray_icon.clone();
                            cx.update(|cx| show_main_window(app, state, icon, cx));
                        }
                        TrayCommand::TogglePlayback => {
                            cx.update(|cx| {
                                tray_app.update(cx, |app, cx| app.toggle_playback(cx));
                            });
                        }
                        TrayCommand::PreviousTrack => {
                            cx.update(|cx| {
                                tray_app.update(cx, |app, cx| app.play_previous(cx));
                            });
                        }
                        TrayCommand::NextTrack => {
                            cx.update(|cx| {
                                tray_app.update(cx, |app, cx| app.play_next(cx));
                            });
                        }
                        TrayCommand::Quit => {
                            let app = tray_app.clone();
                            let state = tray_window_state.clone();
                            let persistence = tray_persistence.clone();
                            let runtime = tray_runtime.clone();
                            let instance_guard = tray_instance_guard.clone();
                            let quitting = tray_quitting.clone();
                            cx.update(|cx| {
                                quitting.store(true, Ordering::SeqCst);
                                if let Some(guard) = lock_unpoisoned(&instance_guard).as_mut() {
                                    guard.shutdown();
                                }
                                let handle_open = state.borrow().handle.is_some();
                                let layout = if handle_open {
                                    app.read(cx).window_layout()
                                } else {
                                    state.borrow().layout
                                };
                                if handle_open {
                                    state.borrow_mut().layout = layout;
                                }
                                persistence.update(layout);
                                persistence.save_latest(&runtime);
                                app.update(cx, |app, _cx| app.prepare_for_quit());
                                cx.quit();
                            });
                            break;
                        }
                    }
                }
            })
            .detach();
        });
}
