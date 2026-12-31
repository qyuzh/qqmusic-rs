use std::time::{Duration, Instant};

use super::*;
use crate::playback::PlaybackSnapshot;
use crate::qqmusic::Lyrics;

const POSITION_PERSIST_INTERVAL: Duration = Duration::from_secs(5);

impl QqMusicApp {
    pub(in crate::ui) fn remember_recent(&mut self, track: Track) {
        self.playback
            .recent_tracks
            .retain(|item| item.mid != track.mid);
        self.playback.recent_tracks.insert(0, track);
        self.playback
            .recent_tracks
            .truncate(crate::user_history::RECENT_TRACK_LIMIT);
        self.persist_user_history();
    }

    pub(super) fn persist_user_history(&self) {
        self.user_history_persistence
            .set(crate::user_history::UserHistory {
                recent_tracks: self.playback.recent_tracks.clone(),
                search_history: self.search.history.clone(),
            });
        self.user_history_persistence
            .save_latest(&self.services.runtime);
    }

    pub(super) fn flush_playback_persistence(&self) {
        self.playback_persistence.set_snapshot(PlaybackSnapshot {
            mode: self.playback.queue.mode(),
            volume: self.playback.volume,
            queue: self.playback.queue.tracks().to_vec(),
            current_index: self.playback.queue.current_index(),
            current_track: self.playback.current_track.clone(),
            position_ms: self.playback.position_ms,
        });
        self.playback_persistence
            .save_latest(&self.services.runtime);
    }

    fn persist_playback_position(&mut self) {
        self.playback_persistence
            .set_position(self.playback.position_ms);
        self.playback_persistence
            .save_latest(&self.services.runtime);
        self.playback.last_position_persist = Instant::now();
    }

    pub(in crate::ui) fn play_recent_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.playback.recent_tracks.get(index).cloned() else {
            return;
        };
        self.playback
            .queue
            .replace(self.playback.recent_tracks.clone(), index);
        self.resolve_and_play(track, cx);
    }

    pub(in crate::ui) fn play_queue_index(&mut self, index: usize, cx: &mut Context<Self>) {
        self.play_queue_index_inner(index, true, cx);
    }

    pub(super) fn play_queue_index_inner(
        &mut self,
        index: usize,
        clear_shuffle_history: bool,
        cx: &mut Context<Self>,
    ) {
        let track = if clear_shuffle_history {
            self.playback.queue.select(index)
        } else {
            self.playback.queue.select_keeping_history(index)
        };
        let Some(track) = track else {
            return;
        };
        self.resolve_and_play(track, cx);
    }

    pub(in crate::ui) fn queue_play_next(&mut self, index: usize, cx: &mut Context<Self>) {
        let active = self.playback.current_track.is_some() || self.playback.loading_mid.is_some();
        if self.playback.queue.move_after_current(index, active) {
            self.flush_playback_persistence();
            cx.notify();
        }
    }

    pub(in crate::ui) fn reorder_queue(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if self.playback.queue.reorder(from, to) {
            self.flush_playback_persistence();
            cx.notify();
        }
    }

    pub(in crate::ui) fn remove_queue_track(&mut self, index: usize, cx: &mut Context<Self>) {
        let active = self.playback.current_track.is_some() || self.playback.loading_mid.is_some();
        match self.playback.queue.remove(index, active) {
            QueueRemoval::PlayCurrent => {
                let current = self.playback.queue.current_index();
                self.play_queue_index_inner(current, false, cx);
            }
            QueueRemoval::Stop => self.stop_playback(cx),
            QueueRemoval::NoPlaybackChange => cx.notify(),
        }
        self.flush_playback_persistence();
    }

    pub(in crate::ui) fn clear_queue(&mut self, cx: &mut Context<Self>) {
        self.playback.queue.clear();
        self.stop_playback(cx);
    }

    pub(super) fn stop_playback(&mut self, cx: &mut Context<Self>) {
        self.playback.playback_generation = self.playback.playback_generation.wrapping_add(1);
        self.playback.loading_mid = None;
        self.audio.send(AudioCommand::Stop);
        self.playback.current_track = None;
        self.playback.current_audio_path = None;
        self.playback.is_playing = false;
        self.playback.playing_from_cache = false;
        self.playback.position_ms = 0;
        self.playback.duration_ms = 0;
        self.playback.seeking_progress = false;
        self.lyrics.mid = None;
        self.lyrics.lines.clear();
        self.lyrics.error = None;
        self.lyrics.scroll = ScrollHandle::new();
        self.lyrics.centered_line = None;
        self.flush_playback_persistence();
        cx.notify();
    }

    pub(crate) fn play_next(&mut self, cx: &mut Context<Self>) {
        if let Some(track) = self.playback.queue.manual_next(shuffle_random()) {
            self.resolve_and_play(track, cx);
        }
    }

    pub(crate) fn play_previous(&mut self, cx: &mut Context<Self>) {
        if let Some(track) = self.playback.queue.manual_previous(shuffle_random()) {
            self.resolve_and_play(track, cx);
        }
    }

    pub(in crate::ui) fn cycle_playback_mode(&mut self, cx: &mut Context<Self>) {
        let next = self.playback.queue.cycle_mode();
        self.playback_persistence.set_mode(next);
        self.playback_persistence
            .save_latest(&self.services.runtime);
        cx.notify();
    }

    pub(in crate::ui) fn resolve_and_play(&mut self, track: Track, cx: &mut Context<Self>) {
        self.resolve_and_play_inner(track, None, 0, cx);
    }

    pub(super) fn resolve_and_play_inner(
        &mut self,
        track: Track,
        preferred_cached_quality: Option<Quality>,
        start_position_ms: u64,
        cx: &mut Context<Self>,
    ) {
        if self.playback.loading_mid.as_deref() == Some(track.mid.as_str()) {
            return;
        }
        self.playback.playback_generation = self.playback.playback_generation.wrapping_add(1);
        let generation = self.playback.playback_generation;
        self.playback.loading_mid = Some(track.mid.clone());
        self.flush_playback_persistence();
        self.error_message = None;
        let client = self.services.client.clone();
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        let track_for_cache = track.clone();
        self.services.runtime.spawn(async move {
            let result = async {
                let preferred_quality = if client.is_logged_in() {
                    Quality::High
                } else {
                    Quality::Standard
                };
                let cached_quality = preferred_cached_quality.unwrap_or(preferred_quality);
                if let Some(cached) = audio_cache
                    .lookup_exact(&track_for_cache, cached_quality)
                    .await?
                {
                    return Ok::<_, UiError>(ResolvedAudio {
                        path: cached.path,
                        preview: cached.preview,
                        quality: cached.quality,
                        from_cache: true,
                    });
                }

                let stream_result = async {
                    let stream = client
                        .stream_url(&track_for_cache, preferred_quality)
                        .await?;
                    let download = audio_cache
                        .prepare_download(&track_for_cache.mid, stream.quality)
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
                    let path = download.final_path().to_path_buf();
                    audio_cache
                        .commit_download(download, &track_for_cache, stream.preview, false)
                        .await?;
                    Ok::<_, UiError>(ResolvedAudio {
                        path,
                        preview: stream.preview,
                        quality: stream.quality,
                        from_cache: false,
                    })
                }
                .await;

                match stream_result {
                    Ok(resolved) => Ok(resolved),
                    Err(network_error) => match audio_cache.lookup_any(&track_for_cache).await {
                        Ok(Some(cached)) => Ok(ResolvedAudio {
                            path: cached.path,
                            preview: cached.preview,
                            quality: cached.quality,
                            from_cache: true,
                        }),
                        Ok(None) => Err(network_error),
                        Err(cache_error) => Err(cache_error.into()),
                    },
                }
            }
            .await;
            let _ = tx
                .send(AppEvent::PlayReady {
                    generation,
                    track,
                    start_position_ms,
                    result,
                })
                .await;
        });
        cx.notify();
    }

    pub(crate) fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        if self.playback.loading_mid.is_some() {
            return;
        }
        let Some(track) = self.playback.current_track.clone() else {
            return;
        };
        if self.playback.current_audio_path.is_none() {
            let start_position_ms = self.playback.position_ms;
            self.resolve_and_play_inner(track, None, start_position_ms, cx);
            return;
        }
        self.audio.send(AudioCommand::Toggle);
        cx.notify();
    }

    pub(in crate::ui) fn set_volume(
        &mut self,
        volume: f32,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.playback.volume = volume.clamp(0.0, 1.0);
        if self.playback.volume > 0.01 {
            self.playback.volume_before_mute = self.playback.volume;
        }
        self.audio
            .send(AudioCommand::SetVolume(self.playback.volume));
        self.playback_persistence.set_volume(self.playback.volume);
        self.playback_persistence
            .save_latest(&self.services.runtime);
        if let (Some(window), Some(volume_slider)) = (window, self.window.volume_slider.as_ref()) {
            volume_slider.update(cx, |slider, cx| {
                slider.set_value(self.playback.volume * 100.0, window, cx);
            });
        }
        cx.notify();
    }

    pub(in crate::ui) fn toggle_mute(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.playback.volume > 0.01 {
            self.playback.volume_before_mute = self.playback.volume;
            self.set_volume(0.0, Some(window), cx);
        } else {
            let restore = self.playback.volume_before_mute.max(0.25);
            self.set_volume(restore, Some(window), cx);
        }
    }

    pub(in crate::ui) fn adjust_volume(
        &mut self,
        delta: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = (self.playback.volume + delta).clamp(0.0, 1.0);
        self.set_volume(next, Some(window), cx);
    }

    pub(super) fn preview_progress_seek(&mut self, seconds: f32, cx: &mut Context<Self>) {
        if self.playback.current_track.is_none()
            || self.playback.current_audio_path.is_none()
            || self.playback.loading_mid.is_some()
            || self.playback.duration_ms == 0
        {
            return;
        }
        self.playback.seeking_progress = true;
        self.playback.position_ms = slider_seconds_to_ms(seconds, self.playback.duration_ms);
        cx.notify();
    }

    pub(super) fn commit_progress_seek(&mut self, seconds: f32, cx: &mut Context<Self>) {
        let target = slider_seconds_to_ms(seconds, self.playback.duration_ms);
        self.playback.seeking_progress = false;
        self.seek_to_ms(target, cx);
    }

    pub(in crate::ui) fn seek_to_lyric(&mut self, timestamp_ms: u64, cx: &mut Context<Self>) {
        self.seek_to_ms(timestamp_ms, cx);
    }

    pub(super) fn seek_to_ms(&mut self, requested_ms: u64, cx: &mut Context<Self>) {
        if self.playback.current_track.is_none()
            || self.playback.current_audio_path.is_none()
            || self.playback.loading_mid.is_some()
            || self.playback.duration_ms == 0
        {
            return;
        }
        let target = requested_ms.min(self.playback.duration_ms);
        self.playback.position_ms = target;
        self.playback.seeking_progress = false;
        self.lyrics.centered_line = None;
        self.audio.send(AudioCommand::SeekMs(target));
        self.persist_playback_position();
        cx.notify();
    }

    pub(in crate::ui) fn load_lyrics(&mut self, mid: &str) {
        self.lyrics.mid = Some(mid.to_string());
        self.lyrics.lines.clear();
        self.lyrics.error = None;
        self.lyrics.scroll = ScrollHandle::new();
        self.lyrics.centered_line = None;
        self.lyrics.scroll.set_offset(point(px(0.), px(0.)));
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        let mid = mid.to_string();
        self.services.runtime.spawn(async move {
            let result = client.lyrics(&mid).await.map_err(UiError::from);
            let _ = tx.send(AppEvent::LyricsLoaded { mid, result }).await;
        });
    }
}

impl QqMusicApp {
    pub(super) fn handle_play_ready(
        &mut self,
        generation: u64,
        track: Track,
        start_position_ms: u64,
        result: Result<super::ResolvedAudio, UiError>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.playback.playback_generation {
            return;
        }
        self.playback.loading_mid = None;
        match result {
            Ok(resolved) => {
                self.error_message = None;
                self.playback.current_track = Some(track.clone());
                self.playback.duration_ms = track.duration_secs as u64 * 1000;
                self.playback.position_ms = start_position_ms;
                self.playback.seeking_progress = false;
                self.playback.is_preview = resolved.preview;
                self.playback.quality = resolved.quality;
                self.playback.playing_from_cache = resolved.from_cache;
                self.playback.is_playing = true;
                self.remember_recent(track.clone());
                self.playback.current_audio_path = Some(resolved.path.clone());
                self.playback.last_position_persist = Instant::now();
                self.flush_playback_persistence();
                self.audio.send(AudioCommand::PlayFile {
                    path: resolved.path,
                    start_position_ms,
                });
                let cover = track.resolved_cover_url();
                if !cover.is_empty() {
                    self.prefetch_covers(vec![cover]);
                }
                self.load_lyrics(&track.mid);
            }
            Err(error) => {
                self.playback.is_playing = false;
                self.playback.playing_from_cache = false;
                let needs_login = error.needs_login;
                self.error_message = Some(error.message);
                if needs_login {
                    if self
                        .services
                        .client
                        .session()
                        .is_some_and(|session| session.can_refresh())
                    {
                        self.trigger_session_refresh();
                        self.error_message =
                            Some("登录凭证已过期，正在自动续期，请稍后重试。".into());
                    } else if !self.session.login_visible {
                        self.open_wechat_login(cx);
                    }
                }
            }
        }
    }

    pub(super) fn handle_audio_event(&mut self, event: AudioEvent, cx: &mut Context<Self>) {
        match event {
            AudioEvent::Started { duration_ms } => {
                self.playback.is_playing = true;
                if duration_ms > 0 {
                    self.playback.duration_ms = duration_ms;
                }
            }
            AudioEvent::Progress {
                position_ms,
                duration_ms,
            } => {
                if duration_ms > 0 {
                    self.playback.duration_ms = duration_ms;
                }
                if !self.playback.seeking_progress {
                    self.playback.position_ms = position_ms;
                    self.playback_persistence.set_position(position_ms);
                    if self.playback.last_position_persist.elapsed() >= POSITION_PERSIST_INTERVAL {
                        self.playback.last_position_persist = Instant::now();
                        self.playback_persistence
                            .save_latest(&self.services.runtime);
                    }
                }
            }
            AudioEvent::Paused => {
                self.playback.is_playing = false;
                self.persist_playback_position();
            }
            AudioEvent::Resumed => self.playback.is_playing = true,
            AudioEvent::Stopped => {
                self.playback.is_playing = false;
                self.playback.playing_from_cache = false;
                self.playback.seeking_progress = false;
                self.playback.current_audio_path = None;
                self.playback.position_ms = 0;
            }
            AudioEvent::Ended => {
                self.playback.is_playing = false;
                self.playback.seeking_progress = false;
                self.playback.position_ms = 0;
                self.persist_playback_position();
                match self.playback.queue.mode() {
                    PlaybackMode::RepeatOne => {
                        if let Some(path) = self.playback.current_audio_path.clone() {
                            self.playback.position_ms = 0;
                            self.playback.is_playing = true;
                            self.audio.send(AudioCommand::PlayFile {
                                path,
                                start_position_ms: 0,
                            });
                        }
                        if let Some(track) = self.playback.queue.replay_current() {
                            self.resolve_and_play(track, cx);
                        }
                    }
                    PlaybackMode::Shuffle => {
                        if let Some(track) = self.playback.queue.automatic_next(shuffle_random()) {
                            self.resolve_and_play(track, cx);
                        }
                    }
                    PlaybackMode::Sequential => {
                        if let Some(track) = self.playback.queue.automatic_next(0) {
                            self.resolve_and_play(track, cx);
                        }
                    }
                }
            }
            AudioEvent::Error(error) => {
                self.playback.is_playing = false;
                self.playback.seeking_progress = false;
                self.error_message = Some(error);
            }
            AudioEvent::Unavailable(error) => {
                self.playback.is_playing = false;
                self.playback.seeking_progress = false;
                self.playback.audio_unavailable = Some(error);
            }
        }
    }

    pub(super) fn handle_lyrics_loaded(&mut self, mid: String, result: Result<Lyrics, UiError>) {
        if self.lyrics.mid.as_deref() != Some(&mid) {
            return;
        }
        match result {
            Ok(lyrics) => {
                self.lyrics.lines = parse_lrc(&lyrics.lrc, &lyrics.translation);
                self.lyrics.error = None;
            }
            Err(error) => {
                self.lyrics.lines.clear();
                self.lyrics.error = Some(error.message);
            }
        }
    }
}
