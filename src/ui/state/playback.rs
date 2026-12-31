//! Player, queue, source-resolution and progress UI state.

use std::path::PathBuf;
use std::time::Instant;

use crate::playback::{DEFAULT_VOLUME, PlaybackQueue, PlaybackSnapshot, normalize_volume};
use crate::qqmusic::{Quality, Track};

pub(in crate::ui) struct PlaybackUiState {
    pub(in crate::ui) queue: PlaybackQueue,
    pub(in crate::ui) recent_tracks: Vec<Track>,
    pub(in crate::ui) current_track: Option<Track>,
    pub(in crate::ui) loading_mid: Option<String>,
    pub(in crate::ui) playback_generation: u64,
    pub(in crate::ui) is_playing: bool,
    pub(in crate::ui) is_preview: bool,
    pub(in crate::ui) playing_from_cache: bool,
    pub(in crate::ui) current_audio_path: Option<PathBuf>,
    pub(in crate::ui) volume: f32,
    pub(in crate::ui) volume_before_mute: f32,
    pub(in crate::ui) quality: Quality,
    pub(in crate::ui) position_ms: u64,
    pub(in crate::ui) duration_ms: u64,
    pub(in crate::ui) last_position_persist: Instant,
    pub(in crate::ui) seeking_progress: bool,
    pub(in crate::ui) audio_unavailable: Option<String>,
}

impl PlaybackUiState {
    pub(in crate::ui) fn new(snapshot: PlaybackSnapshot) -> Self {
        let PlaybackSnapshot {
            mode,
            volume,
            queue: tracks,
            current_index,
            current_track,
            position_ms,
        } = snapshot;
        let mut queue = PlaybackQueue::new(mode);
        queue.replace(tracks, current_index);
        let volume = normalize_volume(volume);
        let duration_ms = current_track
            .as_ref()
            .map(|track| track.duration_secs as u64 * 1000)
            .unwrap_or(0);

        Self {
            queue,
            recent_tracks: Vec::new(),
            current_track,
            loading_mid: None,
            playback_generation: 0,
            is_playing: false,
            is_preview: false,
            playing_from_cache: false,
            current_audio_path: None,
            volume,
            volume_before_mute: if volume > 0.01 {
                volume
            } else {
                DEFAULT_VOLUME
            },
            quality: Quality::Standard,
            position_ms,
            duration_ms,
            last_position_persist: Instant::now(),
            seeking_progress: false,
            audio_unavailable: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::{PlaybackMode, PlaybackSnapshot};
    use crate::qqmusic::Track;

    fn track(mid: &str, duration_secs: u32) -> Track {
        Track {
            mid: mid.into(),
            title: mid.into(),
            duration_secs,
            ..Track::default()
        }
    }

    #[test]
    fn restores_queue_current_track_and_volume_without_autoplay() {
        let state = PlaybackUiState::new(PlaybackSnapshot {
            mode: PlaybackMode::Shuffle,
            volume: 0.35,
            queue: vec![track("a", 120), track("b", 180)],
            current_index: 1,
            current_track: Some(track("b", 180)),
            position_ms: 42_000,
        });

        assert_eq!(state.queue.mode(), PlaybackMode::Shuffle);
        assert_eq!(state.queue.len(), 2);
        assert_eq!(state.queue.current_index(), 1);
        assert_eq!(state.current_track.unwrap().mid, "b");
        assert_eq!(state.volume, 0.35);
        assert_eq!(state.duration_ms, 180_000);
        assert_eq!(state.position_ms, 42_000);
        assert!(!state.is_playing);
        assert!(state.current_audio_path.is_none());
    }
}
