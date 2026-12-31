//! Persisted playback snapshot and coalesced background writes.
//!
//! `playback.json` is the single recovery point for the player bar and queue:
//! mode, volume, queue contents, current queue index, last played track and
//! playback position. Audio paths are intentionally excluded because they can
//! change between processes; the next play resolves the source again.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::runtime::Runtime;

use crate::persistence::{PersistenceError, read_json, write_json_atomic};
use crate::playback::PlaybackMode;
use crate::qqmusic::Track;

pub(crate) const DEFAULT_VOLUME: f32 = 0.8;

/// Recoverable player state written to `playback.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct PlaybackSnapshot {
    pub(crate) mode: PlaybackMode,
    pub(crate) volume: f32,
    pub(crate) queue: Vec<Track>,
    pub(crate) current_index: usize,
    pub(crate) current_track: Option<Track>,
    pub(crate) position_ms: u64,
}

impl Default for PlaybackSnapshot {
    fn default() -> Self {
        Self {
            mode: PlaybackMode::default(),
            volume: DEFAULT_VOLUME,
            queue: Vec::new(),
            current_index: 0,
            current_track: None,
            position_ms: 0,
        }
    }
}

impl PlaybackSnapshot {
    fn normalized(mut self) -> Self {
        self.volume = normalize_volume(self.volume);
        if self.queue.is_empty() {
            self.current_index = 0;
        } else {
            self.current_index = self.current_index.min(self.queue.len() - 1);
        }
        if self.current_track.is_none() {
            self.position_ms = 0;
        } else if let Some(duration_ms) = self
            .current_track
            .as_ref()
            .map(|track| track.duration_secs as u64 * 1000)
            .filter(|duration_ms| *duration_ms > 0)
        {
            self.position_ms = self.position_ms.min(duration_ms);
        }
        self
    }
}

pub(crate) fn normalize_volume(volume: f32) -> f32 {
    if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        DEFAULT_VOLUME
    }
}

#[derive(Debug, Error)]
pub(crate) enum PlaybackStoreError {
    #[error("failed to access playback state: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to decode or encode playback state: {0}")]
    Json(#[from] serde_json::Error),
    #[error("playback state directory is unavailable")]
    NoConfigDirectory,
}

impl From<PersistenceError> for PlaybackStoreError {
    fn from(error: PersistenceError) -> Self {
        match error {
            PersistenceError::Io(error) => Self::Io(error),
            PersistenceError::Json(error) => Self::Json(error),
            PersistenceError::NoParentDirectory => Self::NoConfigDirectory,
        }
    }
}

/// Reads and atomically replaces `playback.json`.
#[derive(Debug, Clone)]
pub(crate) struct PlaybackStore {
    path: PathBuf,
}

impl PlaybackStore {
    pub(crate) fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub(crate) fn default_location() -> Result<Self, PlaybackStoreError> {
        let base = dirs::config_dir().ok_or(PlaybackStoreError::NoConfigDirectory)?;
        Ok(Self::new(base.join("qqmusic-rs").join("playback.json")))
    }

    pub(crate) fn load(&self) -> Result<Option<PlaybackSnapshot>, PlaybackStoreError> {
        Ok(read_json::<PlaybackSnapshot>(&self.path)?.map(PlaybackSnapshot::normalized))
    }

    pub(crate) fn save(&self, snapshot: &PlaybackSnapshot) -> Result<(), PlaybackStoreError> {
        write_json_atomic(&self.path, &snapshot.clone().normalized())?;
        Ok(())
    }
}

#[derive(Debug, Default)]
struct WriteState {
    saving: bool,
    dirty: bool,
}

/// Serializes background playback writes and coalesces rapid updates.
pub(crate) struct PlaybackPersistence {
    store: Option<PlaybackStore>,
    latest: Mutex<PlaybackSnapshot>,
    writes: Mutex<WriteState>,
}

impl PlaybackPersistence {
    pub(crate) fn new(store: Option<PlaybackStore>, initial: PlaybackSnapshot) -> Arc<Self> {
        Arc::new(Self {
            store,
            latest: Mutex::new(initial.normalized()),
            writes: Mutex::new(WriteState::default()),
        })
    }

    pub(crate) fn current(&self) -> PlaybackSnapshot {
        lock_unpoisoned(&self.latest).clone()
    }

    pub(crate) fn set_mode(&self, mode: PlaybackMode) {
        lock_unpoisoned(&self.latest).mode = mode;
    }

    pub(crate) fn set_volume(&self, volume: f32) {
        lock_unpoisoned(&self.latest).volume = normalize_volume(volume);
    }

    pub(crate) fn set_position(&self, position_ms: u64) {
        lock_unpoisoned(&self.latest).position_ms = position_ms;
    }

    pub(crate) fn set_snapshot(&self, snapshot: PlaybackSnapshot) {
        *lock_unpoisoned(&self.latest) = snapshot.normalized();
    }

    /// Schedules a write of the newest snapshot, at most one extra write behind
    /// the active one so slider drags do not queue a disk write per event.
    pub(crate) fn save_latest(self: &Arc<Self>, runtime: &Runtime) {
        let Some(store) = self.store.clone() else {
            return;
        };

        {
            let mut writes = lock_unpoisoned(&self.writes);
            if writes.saving {
                writes.dirty = true;
                return;
            }
            writes.saving = true;
            writes.dirty = false;
        }

        let persistence = Arc::clone(self);
        runtime.spawn_blocking(move || {
            loop {
                let snapshot = persistence.current();
                if let Err(error) = store.save(&snapshot) {
                    tracing::warn!(error = %error, "failed to save playback state");
                }

                let mut writes = lock_unpoisoned(&persistence.writes);
                if writes.dirty {
                    writes.dirty = false;
                    continue;
                }
                writes.saving = false;
                break;
            }
        });
    }
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(mid: &str) -> Track {
        Track {
            mid: mid.into(),
            title: mid.into(),
            ..Track::default()
        }
    }

    #[test]
    fn round_trips_full_playback_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let store = PlaybackStore::new(temp.path().join("qqmusic-rs/playback.json"));
        assert_eq!(store.load().unwrap(), None);

        let snapshot = PlaybackSnapshot {
            mode: PlaybackMode::Shuffle,
            volume: 0.42,
            queue: vec![track("a"), track("b"), track("c")],
            current_index: 1,
            current_track: Some(track("b")),
            position_ms: 42_500,
        };
        store.save(&snapshot).unwrap();
        assert_eq!(store.load().unwrap(), Some(snapshot));
    }

    #[test]
    fn legacy_mode_only_file_uses_default_volume_and_empty_queue() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("playback.json");
        std::fs::write(&path, br#"{"mode":"shuffle"}"#).unwrap();
        let loaded = PlaybackStore::new(path).load().unwrap().unwrap();
        assert_eq!(loaded.mode, PlaybackMode::Shuffle);
        assert_eq!(loaded.volume, DEFAULT_VOLUME);
        assert!(loaded.queue.is_empty());
        assert_eq!(loaded.current_index, 0);
        assert_eq!(loaded.current_track, None);
        assert_eq!(loaded.position_ms, 0);
    }

    #[test]
    fn normalizes_volume_and_current_index() {
        let mut current = track("b");
        current.duration_secs = 120;
        let snapshot = PlaybackSnapshot {
            volume: 3.0,
            queue: vec![track("a"), current.clone()],
            current_index: 99,
            current_track: Some(current),
            position_ms: 500_000,
            ..PlaybackSnapshot::default()
        }
        .normalized();
        assert_eq!(snapshot.volume, 1.0);
        assert_eq!(snapshot.current_index, 1);
        assert_eq!(snapshot.position_ms, 120_000);

        let empty = PlaybackSnapshot {
            volume: f32::NAN,
            queue: Vec::new(),
            current_index: 7,
            position_ms: 10_000,
            ..PlaybackSnapshot::default()
        }
        .normalized();
        assert_eq!(empty.volume, DEFAULT_VOLUME);
        assert_eq!(empty.current_index, 0);
        assert_eq!(empty.position_ms, 0);
    }

    #[test]
    fn background_writer_flushes_latest_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let store = PlaybackStore::new(temp.path().join("qqmusic-rs/playback.json"));
        let persistence =
            PlaybackPersistence::new(Some(store.clone()), PlaybackSnapshot::default());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        persistence.set_mode(PlaybackMode::RepeatOne);
        persistence.set_volume(0.35);
        let mut snapshot = persistence.current();
        snapshot.queue = vec![track("a"), track("b")];
        snapshot.current_index = 1;
        snapshot.current_track = Some(track("b"));
        snapshot.position_ms = 12_000;
        persistence.set_snapshot(snapshot);
        persistence.save_latest(&runtime);

        persistence.set_volume(0.65);
        persistence.save_latest(&runtime);
        drop(runtime);

        let loaded = store.load().unwrap().unwrap();
        assert_eq!(loaded.mode, PlaybackMode::RepeatOne);
        assert_eq!(loaded.volume, 0.65);
        assert_eq!(loaded.queue.len(), 2);
        assert_eq!(loaded.current_index, 1);
        assert_eq!(loaded.current_track.unwrap().mid, "b");
        assert_eq!(loaded.position_ms, 12_000);
    }
}
