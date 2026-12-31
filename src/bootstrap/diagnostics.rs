use crate::audio_cache::AudioCache;
use crate::qqmusic::{MusicClient, Quality};
use crate::session::SessionStore;
use tokio::runtime::Runtime;

pub(super) fn run_smoke_test() -> anyhow::Result<()> {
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
                    let cache = AudioCache::default_location()?;
                    let cached = cache.lookup_exact(track, stream.quality).await?;
                    let downloaded = if cached.is_none() {
                        let download = cache.prepare_download(&track.mid, stream.quality).await?;
                        match client.download_to(&stream, download.temp_path()).await {
                            Ok(()) => {
                                let path = download.final_path().to_path_buf();
                                cache
                                    .commit_download(download, track, stream.preview, false)
                                    .await?;
                                Some(path)
                            }
                            Err(error) => {
                                if let Err(cleanup_error) = cache.discard_download(download).await {
                                    tracing::warn!(
                                        error = %cleanup_error,
                                        "failed to discard partial smoke-test download"
                                    );
                                }
                                println!("download_error={error}");
                                None
                            }
                        }
                    } else {
                        cached.map(|cached| cached.path)
                    };
                    if let Some(path) = downloaded {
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
                }
                Err(error) => println!("stream_unavailable={error}"),
            }
        }
        Ok::<_, anyhow::Error>(())
    })?;
    Ok(())
}

pub(super) fn refresh_saved_session() -> anyhow::Result<()> {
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
