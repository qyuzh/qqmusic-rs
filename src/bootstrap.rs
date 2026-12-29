use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use crate::app_services::AppServices;
use crate::gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, QuitMode, WindowBounds,
    WindowDecorations, WindowOptions, px, size,
};
use crate::qqmusic::{MusicClient, Quality};
use crate::session::SessionStore;
use crate::single_instance::{Claim, claim as claim_single_instance};
use crate::tray::{TrayCommand, spawn_tray_service};
use crate::ui::{QqMusicApp, configure_theme};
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
}

fn open_main_window(
    app: Entity<QqMusicApp>,
    window_state: Rc<RefCell<WindowState>>,
    window_icon: Arc<image::RgbaImage>,
    open_login: bool,
    cx: &mut App,
) {
    let bounds = Bounds::centered(None, size(px(1240.), px(780.)), cx);
    let app_for_window = app;
    let opening = gpui_kit::open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(960.), px(640.))),
            titlebar: None,
            app_owns_titlebar_drag: true,
            window_decorations: Some(WindowDecorations::Client),
            app_id: Some("qqmusic-rs".into()),
            icon: Some(window_icon),
            ..Default::default()
        },
        cx,
        move |window, cx| {
            app_for_window.update(cx, |app, cx| app.bind_window(window, cx));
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
    let _instance_guard = match claim_single_instance(tray_tx.clone()) {
        Ok(Claim::Primary(guard)) => Some(guard),
        Ok(Claim::Existing) => {
            tracing::info!("notified existing instance to show its main window");
            return;
        }
        Err(error) => {
            tracing::warn!(error = %error, "single-instance socket unavailable; continuing without it");
            None
        }
    };

    let services = Arc::new(AppServices::new());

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
            let app = cx.new(|cx| QqMusicApp::new(services.clone(), cx));
            let window_state = Rc::new(RefCell::new(WindowState { handle: None }));

            let closed_state = window_state.clone();
            cx.on_window_closed(move |_cx, window_id| {
                let mut state = closed_state.borrow_mut();
                if state
                    .handle
                    .is_some_and(|handle| handle.window_id() == window_id)
                {
                    state.handle = None;
                }
            })
            .detach();

            spawn_tray_service(tray_tx.clone());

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
                            cx.update(|cx| {
                                tray_app.update(cx, |app, _cx| app.prepare_for_quit());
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
