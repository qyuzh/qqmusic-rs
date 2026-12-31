//! Player, queue, source-resolution and progress UI state.

use std::path::PathBuf;

use crate::playback::{PlaybackMode, PlaybackQueue};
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
    pub(in crate::ui) seeking_progress: bool,
    pub(in crate::ui) audio_unavailable: Option<String>,
}

impl PlaybackUiState {
    pub(in crate::ui) fn new(mode: PlaybackMode) -> Self {
        Self {
            queue: PlaybackQueue::new(mode),
            recent_tracks: Vec::new(),
            current_track: None,
            loading_mid: None,
            playback_generation: 0,
            is_playing: false,
            is_preview: false,
            playing_from_cache: false,
            current_audio_path: None,
            volume: 0.8,
            volume_before_mute: 0.8,
            quality: Quality::Standard,
            position_ms: 0,
            duration_ms: 0,
            seeking_progress: false,
            audio_unavailable: None,
        }
    }
}
