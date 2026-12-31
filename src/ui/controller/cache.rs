use super::*;
use std::path::PathBuf;

impl QqMusicApp {
    pub(in crate::ui) fn refresh_audio_cache(&mut self, cx: &mut Context<Self>) {
        if self.cache.loading {
            return;
        }
        self.cache.generation = self.cache.generation.wrapping_add(1);
        let generation = self.cache.generation;
        self.cache.loading = true;
        self.error_message = None;
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = audio_cache.refresh().await.map_err(UiError::from);
            let _ = tx.send(AppEvent::CacheLoaded { generation, result }).await;
        });
        cx.notify();
    }

    pub(in crate::ui) fn cache_track(&mut self, track: Track, cx: &mut Context<Self>) {
        if track.mid.is_empty() || self.cache.downloading.contains(&track.mid) {
            return;
        }
        self.cache.downloading.insert(track.mid.clone());
        self.error_message = None;
        self.cache.notice = None;
        let mid = track.mid.clone();
        let client = self.services.client.clone();
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = async {
                let preferred_quality = if client.is_logged_in() {
                    Quality::High
                } else {
                    Quality::Standard
                };
                if let Some(cached) = audio_cache.lookup_exact(&track, preferred_quality).await? {
                    let snapshot = audio_cache
                        .set_pinned(&track.mid, cached.quality, true)
                        .await?;
                    return Ok::<_, UiError>(CacheUpdate {
                        snapshot,
                        notice: Some("已固定到本地缓存".into()),
                    });
                }

                let stream = client.stream_url(&track, preferred_quality).await?;
                let download = audio_cache
                    .prepare_download(&track.mid, stream.quality)
                    .await?;
                if let Err(error) = client.download_to(&stream, download.temp_path()).await {
                    if let Err(cleanup_error) = audio_cache.discard_download(download).await {
                        tracing::warn!(
                            error = %cleanup_error,
                            "failed to discard partial audio download"
                        );
                    }
                    return Err(error.into());
                }
                let snapshot = audio_cache
                    .commit_download(download, &track, stream.preview, true)
                    .await?;
                let notice = if stream.preview {
                    "已缓存试听片段".into()
                } else {
                    format!("已缓存：{}", track.title)
                };
                Ok(CacheUpdate {
                    snapshot,
                    notice: Some(notice),
                })
            }
            .await;
            let _ = tx
                .send(AppEvent::CacheDownloadFinished { mid, result })
                .await;
        });
        cx.notify();
    }

    pub(in crate::ui) fn set_cache_limit(&mut self, limit: Option<u64>, cx: &mut Context<Self>) {
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = audio_cache
                .set_limit(limit)
                .await
                .map(|snapshot| CacheUpdate {
                    snapshot,
                    notice: Some(match limit {
                        Some(bytes) => format!("缓存上限已设为 {} MB", bytes / (1024 * 1024)),
                        None => "缓存上限已设为不限制".into(),
                    }),
                })
                .map_err(UiError::from);
            let _ = tx.send(AppEvent::CacheChanged { result }).await;
        });
        cx.notify();
    }

    pub(in crate::ui) fn toggle_cache_pin(
        &mut self,
        mid: String,
        quality: Quality,
        pinned: bool,
        cx: &mut Context<Self>,
    ) {
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = audio_cache
                .set_pinned(&mid, quality, pinned)
                .await
                .map(|snapshot| CacheUpdate {
                    snapshot,
                    notice: Some(if pinned {
                        "已固定，不会被自动清理".into()
                    } else {
                        "已取消固定".into()
                    }),
                })
                .map_err(UiError::from);
            let _ = tx.send(AppEvent::CacheChanged { result }).await;
        });
        cx.notify();
    }

    pub(in crate::ui) fn remove_cache_entry(
        &mut self,
        mid: String,
        quality: Quality,
        cx: &mut Context<Self>,
    ) {
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = audio_cache
                .remove(&mid, quality)
                .await
                .map(|snapshot| CacheUpdate {
                    snapshot,
                    notice: Some("已删除缓存文件".into()),
                })
                .map_err(UiError::from);
            let _ = tx.send(AppEvent::CacheChanged { result }).await;
        });
        cx.notify();
    }

    pub(in crate::ui) fn clear_unpinned_cache(&mut self, cx: &mut Context<Self>) {
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = audio_cache
                .clear_unpinned()
                .await
                .map(|snapshot| CacheUpdate {
                    snapshot,
                    notice: Some("已清理未固定的缓存".into()),
                })
                .map_err(UiError::from);
            let _ = tx.send(AppEvent::CacheChanged { result }).await;
        });
        cx.notify();
    }

    pub(in crate::ui) fn play_cache_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.cache.snapshot.entries.get(index).cloned() else {
            return;
        };
        let tracks = unique_cache_tracks(&self.cache.snapshot.entries);
        let queue_index = tracks
            .iter()
            .position(|track| track.mid == entry.track.mid)
            .unwrap_or(0);
        self.playback.queue.replace(tracks, queue_index);
        let quality = entry.quality;
        self.resolve_and_play_inner(entry.track, Some(quality), 0, cx);
    }

    pub(in crate::ui) fn play_cache_all(&mut self, cx: &mut Context<Self>) {
        let Some(first_entry) = self.cache.snapshot.entries.first().cloned() else {
            return;
        };
        let tracks = unique_cache_tracks(&self.cache.snapshot.entries);
        self.playback.queue.replace(tracks, 0);
        self.resolve_and_play_inner(first_entry.track, Some(first_entry.quality), 0, cx);
    }

    pub(in crate::ui) fn prefetch_covers(&self, urls: Vec<String>) {
        let mut seen = HashSet::new();
        let urls = urls
            .into_iter()
            .filter(|url| !url.is_empty() && seen.insert(url.clone()))
            .collect::<Vec<_>>();
        if urls.is_empty() {
            return;
        }
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            for url in urls {
                if let Ok(path) = client.cache_image(&url).await {
                    let _ = tx
                        .send(AppEvent::CoverCached {
                            url,
                            path: Some(path),
                        })
                        .await;
                }
            }
        });
    }
}

impl QqMusicApp {
    pub(super) fn handle_cache_loaded(
        &mut self,
        generation: u64,
        result: Result<crate::audio_cache::AudioCacheSnapshot, UiError>,
    ) {
        if generation != self.cache.generation {
            return;
        }
        self.cache.loading = false;
        match result {
            Ok(snapshot) => {
                self.cache.snapshot = snapshot;
                self.error_message = None;
            }
            Err(error) => {
                self.error_message = Some(error.message);
            }
        }
    }

    pub(super) fn handle_cache_download_finished(
        &mut self,
        mid: String,
        result: Result<super::CacheUpdate, UiError>,
    ) {
        self.cache.downloading.remove(&mid);
        match result {
            Ok(update) => {
                self.cache.generation = self.cache.generation.wrapping_add(1);
                self.cache.loading = false;
                self.cache.snapshot = update.snapshot;
                self.cache.notice = update.notice;
                self.error_message = None;
            }
            Err(error) => {
                self.error_message = Some(error.message);
            }
        }
    }

    pub(super) fn handle_cache_changed(&mut self, result: Result<super::CacheUpdate, UiError>) {
        match result {
            Ok(update) => {
                self.cache.generation = self.cache.generation.wrapping_add(1);
                self.cache.loading = false;
                self.cache.snapshot = update.snapshot;
                self.cache.notice = update.notice;
                self.error_message = None;
            }
            Err(error) => {
                self.error_message = Some(error.message);
            }
        }
    }

    pub(super) fn handle_cover_cached(&mut self, url: String, path: Option<PathBuf>) {
        if let Some(path) = path {
            self.cache.cover_paths.insert(url, path);
        }
    }
}

fn unique_cache_tracks(entries: &[AudioCacheEntry]) -> Vec<Track> {
    let mut seen = HashSet::new();
    entries
        .iter()
        .filter(|entry| seen.insert(entry.track.mid.clone()))
        .map(|entry| entry.track.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_cache::AudioCacheEntry;
    use crate::qqmusic::Quality;

    fn track(mid: &str) -> Track {
        Track {
            mid: mid.into(),
            title: mid.into(),
            ..Track::default()
        }
    }

    #[test]
    fn cache_play_all_deduplicates_qualities_by_mid() {
        let entries = vec![
            AudioCacheEntry {
                track: track("same"),
                quality: Quality::High,
                ..AudioCacheEntry::default()
            },
            AudioCacheEntry {
                track: track("same"),
                quality: Quality::Standard,
                ..AudioCacheEntry::default()
            },
            AudioCacheEntry {
                track: track("other"),
                quality: Quality::Standard,
                ..AudioCacheEntry::default()
            },
        ];
        let tracks = unique_cache_tracks(&entries);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].mid, "same");
        assert_eq!(tracks[1].mid, "other");
    }
}
