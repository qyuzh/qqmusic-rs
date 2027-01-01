//! Audio acquisition policy shared by playback and cache actions.
//!
//! This module coordinates remote stream resolution with local cache state. It
//! owns cache-first selection, download commit and offline fallback while
//! leaving protocol requests to `MusicClient` and file/index lifecycle to
//! `AudioCache`.

use std::path::PathBuf;

use thiserror::Error;

use crate::audio_cache::{AudioCache, AudioCacheError, AudioCacheSnapshot, CachedAudio};
use crate::qqmusic::{MusicClient, QqMusicError, Quality, Track};

/// Playable local audio selected for one track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAudio {
    pub path: PathBuf,
    pub preview: bool,
    pub quality: Quality,
    pub from_cache: bool,
}

/// Result of ensuring that a track is available in the local audio cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheAcquisition {
    /// An exact cached quality already existed and was pinned.
    AlreadyCached { snapshot: AudioCacheSnapshot },
    /// A new audio file was downloaded, committed and pinned.
    Downloaded {
        snapshot: AudioCacheSnapshot,
        preview: bool,
    },
}

/// Errors from selecting, downloading or storing playable audio.
#[derive(Debug, Error)]
pub enum TrackAudioError {
    #[error(transparent)]
    QqMusic(#[from] QqMusicError),
    #[error(transparent)]
    Cache(#[from] AudioCacheError),
}

/// Coordinates remote audio acquisition with local cache selection.
#[derive(Clone)]
pub struct TrackAudioService {
    client: MusicClient,
    cache: AudioCache,
}

impl TrackAudioService {
    pub fn new(client: MusicClient, cache: AudioCache) -> Self {
        Self { client, cache }
    }

    /// Prefers an exact cached quality, otherwise resolves and caches the
    /// stream, falling back to any cached quality when acquisition fails.
    pub async fn resolve_for_playback(
        &self,
        track: &Track,
        preferred_cached_quality: Option<Quality>,
    ) -> Result<ResolvedAudio, TrackAudioError> {
        let preferred_quality = self.preferred_quality();
        let cached_quality = preferred_cached_quality.unwrap_or(preferred_quality);
        if let Some(cached) = self.cache.lookup_exact(track, cached_quality).await? {
            return Ok(resolved_from_cache(cached));
        }

        match self
            .download_and_commit(track, preferred_quality, false)
            .await
        {
            Ok(downloaded) => Ok(ResolvedAudio {
                path: downloaded.path,
                preview: downloaded.preview,
                quality: downloaded.quality,
                from_cache: false,
            }),
            Err(download_error) => match self.cache.lookup_any(track).await {
                Ok(Some(cached)) => Ok(resolved_from_cache(cached)),
                Ok(None) => Err(download_error),
                Err(cache_error) => Err(cache_error.into()),
            },
        }
    }

    /// Makes a track available offline and pins the selected cache entry.
    pub async fn ensure_cached(&self, track: &Track) -> Result<CacheAcquisition, TrackAudioError> {
        let preferred_quality = self.preferred_quality();
        if let Some(cached) = self.cache.lookup_exact(track, preferred_quality).await? {
            let snapshot = self
                .cache
                .set_pinned(&track.mid, cached.quality, true)
                .await?;
            return Ok(CacheAcquisition::AlreadyCached { snapshot });
        }

        let downloaded = self
            .download_and_commit(track, preferred_quality, true)
            .await?;
        Ok(CacheAcquisition::Downloaded {
            snapshot: downloaded.snapshot,
            preview: downloaded.preview,
        })
    }

    fn preferred_quality(&self) -> Quality {
        if self.client.is_logged_in() {
            Quality::High
        } else {
            Quality::Standard
        }
    }

    async fn download_and_commit(
        &self,
        track: &Track,
        preferred_quality: Quality,
        pinned: bool,
    ) -> Result<DownloadedAudio, TrackAudioError> {
        let stream = self.client.stream_url(track, preferred_quality).await?;
        let download = self
            .cache
            .prepare_download(&track.mid, stream.quality)
            .await?;
        let path = download.final_path().to_path_buf();
        if let Err(error) = self.client.download_to(&stream, download.temp_path()).await {
            if let Err(cleanup_error) = self.cache.discard_download(download).await {
                tracing::warn!(
                    error = %cleanup_error,
                    "failed to discard partial audio download"
                );
            }
            return Err(error.into());
        }
        let snapshot = self
            .cache
            .commit_download(download, track, stream.preview, pinned)
            .await?;
        Ok(DownloadedAudio {
            path,
            snapshot,
            preview: stream.preview,
            quality: stream.quality,
        })
    }
}

struct DownloadedAudio {
    path: PathBuf,
    snapshot: AudioCacheSnapshot,
    preview: bool,
    quality: Quality,
}

fn resolved_from_cache(cached: CachedAudio) -> ResolvedAudio {
    ResolvedAudio {
        path: cached.path,
        preview: cached.preview,
        quality: cached.quality,
        from_cache: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Track {
        Track {
            mid: "trackmid".into(),
            title: "Track".into(),
            ..Track::default()
        }
    }

    async fn commit_cached_audio(cache: &AudioCache, track: &Track, quality: Quality) {
        let download = cache.prepare_download(&track.mid, quality).await.unwrap();
        tokio::fs::write(download.temp_path(), vec![1u8; 4096])
            .await
            .unwrap();
        cache
            .commit_download(download, track, false, false)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn playback_prefers_exact_cached_audio() {
        let temp = tempfile::tempdir().unwrap();
        let cache = AudioCache::new(
            temp.path().join("audio"),
            temp.path().join("config/cache.json"),
        );
        let song = track();
        commit_cached_audio(&cache, &song, Quality::Standard).await;
        let service = TrackAudioService::new(MusicClient::new(None).unwrap(), cache);

        let audio = service.resolve_for_playback(&song, None).await.unwrap();

        assert!(audio.from_cache);
        assert_eq!(audio.quality, Quality::Standard);
        assert!(!audio.preview);
        assert!(audio.path.exists());
    }

    #[tokio::test]
    async fn ensure_cached_pins_exact_cache_without_downloading() {
        let temp = tempfile::tempdir().unwrap();
        let cache = AudioCache::new(
            temp.path().join("audio"),
            temp.path().join("config/cache.json"),
        );
        let song = track();
        commit_cached_audio(&cache, &song, Quality::Standard).await;
        let service = TrackAudioService::new(MusicClient::new(None).unwrap(), cache);

        let acquisition = service.ensure_cached(&song).await.unwrap();

        let CacheAcquisition::AlreadyCached { snapshot } = acquisition else {
            panic!("existing exact cache should be reused");
        };
        assert_eq!(snapshot.entries.len(), 1);
        assert!(snapshot.entries[0].pinned);
    }
}
