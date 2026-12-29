use std::sync::Arc;

use crate::gpui::{
    AppContext as _, Bounds, QuitMode, TaskExt as _, WindowBounds, WindowDecorations,
    WindowOptions, px, size,
};
use crate::qqmusic::{MusicClient, Quality};
use crate::session::SessionStore;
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

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            configure_theme(cx);

            let bounds = Bounds::centered(None, size(px(1240.), px(780.)), cx);
            let window_icon = Arc::new(
                image::load_from_memory(include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/assets/icons/png/qqmusic-rs-128.png"
                )))
                .expect("decode application icon")
                .to_rgba8(),
            );

            gpui_kit::open_window(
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
                    let app = cx.new(|cx| QqMusicApp::new(window, cx));
                    if open_login_on_start {
                        app.update(cx, |app, cx| app.open_wechat_login(cx));
                    }
                    app
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
