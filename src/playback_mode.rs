//! Persisted playback-mode preference and queue ordering helpers.
//!
//! Only the user's selected mode is stored. Queue contents remain ephemeral,
//! so restarting the app never restores stale playback history.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::runtime::Runtime;

/// How automatic track advancement treats the current playback queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PlaybackMode {
    /// Play the queue in order, stopping after its last track.
    #[default]
    Sequential,
    /// Pick a different queue entry at random.
    Shuffle,
    /// Replay the current track when it ends.
    RepeatOne,
}

impl PlaybackMode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Sequential => "顺序播放",
            Self::Shuffle => "随机播放",
            Self::RepeatOne => "单曲循环",
        }
    }

    pub(crate) fn next(self) -> Self {
        match self {
            Self::Sequential => Self::Shuffle,
            Self::Shuffle => Self::RepeatOne,
            Self::RepeatOne => Self::Sequential,
        }
    }
}

/// JSON payload stored in `playback.json`; kept as an object for forward compatibility.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
struct PlaybackPreferences {
    mode: PlaybackMode,
}

/// Persistence boundary for the last selected playback mode.
#[derive(Debug, Error)]
pub(crate) enum PlaybackModeStoreError {
    #[error("failed to access playback mode: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to decode or encode playback mode: {0}")]
    Json(#[from] serde_json::Error),
    #[error("playback mode directory is unavailable")]
    NoConfigDirectory,
}

/// Reads and atomically replaces the playback-mode preference file.
#[derive(Debug, Clone)]
pub(crate) struct PlaybackModeStore {
    path: PathBuf,
}

impl PlaybackModeStore {
    pub(crate) fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub(crate) fn default_location() -> Result<Self, PlaybackModeStoreError> {
        let base = dirs::config_dir().ok_or(PlaybackModeStoreError::NoConfigDirectory)?;
        Ok(Self::new(base.join("qqmusic-rs").join("playback.json")))
    }

    pub(crate) fn load(&self) -> Result<Option<PlaybackMode>, PlaybackModeStoreError> {
        if !self.path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&self.path)?;
        let preferences: PlaybackPreferences = serde_json::from_slice(&bytes)?;
        Ok(Some(preferences.mode))
    }

    pub(crate) fn save(&self, mode: PlaybackMode) -> Result<(), PlaybackModeStoreError> {
        let parent = self
            .path
            .parent()
            .ok_or(PlaybackModeStoreError::NoConfigDirectory)?;
        fs::create_dir_all(parent)?;

        let bytes = serde_json::to_vec_pretty(&PlaybackPreferences { mode })?;
        let temp_path = self.path.with_extension("json.tmp");
        fs::write(&temp_path, bytes)?;

        match fs::rename(&temp_path, &self.path) {
            Ok(()) => {}
            Err(first_error) => {
                // Windows refuses to replace an existing destination with rename.
                if self.path.exists() {
                    fs::remove_file(&self.path)?;
                    fs::rename(&temp_path, &self.path)?;
                } else {
                    return Err(first_error.into());
                }
            }
        }
        Ok(())
    }
}

/// Serializes background mode writes and always flushes the latest selection.
pub(crate) struct PlaybackModePersistence {
    store: Option<PlaybackModeStore>,
    latest: Mutex<PlaybackMode>,
    write_lock: Mutex<()>,
}

impl PlaybackModePersistence {
    pub(crate) fn new(store: Option<PlaybackModeStore>, initial: PlaybackMode) -> Arc<Self> {
        Arc::new(Self {
            store,
            latest: Mutex::new(initial),
            write_lock: Mutex::new(()),
        })
    }

    pub(crate) fn current(&self) -> PlaybackMode {
        *lock_unpoisoned(&self.latest)
    }

    pub(crate) fn set(&self, mode: PlaybackMode) {
        *lock_unpoisoned(&self.latest) = mode;
    }

    pub(crate) fn save_latest(self: &Arc<Self>, runtime: &Runtime) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let persistence = Arc::clone(self);
        runtime.spawn_blocking(move || {
            let _write_guard = lock_unpoisoned(&persistence.write_lock);
            let mode = lock_unpoisoned(&persistence.latest);
            if let Err(error) = store.save(*mode) {
                tracing::warn!(error = %error, "failed to save playback mode");
            }
        });
    }
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// Returns a fresh non-deterministic value for random queue selection.
pub(crate) fn shuffle_random() -> u64 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};

    let mut hasher = RandomState::new().build_hasher();
    hasher.write_usize(std::process::id() as usize);
    hasher.finish()
}

/// Picks an index different from `current` whenever the queue has multiple entries.
pub(crate) fn shuffled_next_index(current: usize, len: usize, random: u64) -> Option<usize> {
    match len {
        0 => None,
        1 => Some(0),
        _ => {
            let offset = 1 + (random as usize % (len - 1));
            Some((current % len + offset) % len)
        }
    }
}

/// Returns the automatic next index for the selected playback mode.
pub(crate) fn automatic_next_index(
    mode: PlaybackMode,
    current: usize,
    len: usize,
    random: u64,
) -> Option<usize> {
    match mode {
        PlaybackMode::Sequential => {
            let next = current.saturating_add(1);
            (next < len).then_some(next)
        }
        PlaybackMode::Shuffle => shuffled_next_index(current, len, random),
        PlaybackMode::RepeatOne => (len > 0).then_some(current.min(len - 1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_mode_is_sequential_and_cycles_through_all_modes() {
        let mode = PlaybackMode::default();
        assert_eq!(mode, PlaybackMode::Sequential);
        assert_eq!(mode.label(), "顺序播放");
        assert_eq!(mode.next(), PlaybackMode::Shuffle);
        assert_eq!(mode.next().label(), "随机播放");
        assert_eq!(mode.next().next(), PlaybackMode::RepeatOne);
        assert_eq!(mode.next().next().label(), "单曲循环");
        assert_eq!(mode.next().next().next(), PlaybackMode::Sequential);
    }

    #[test]
    fn shuffle_never_selects_the_current_index_unless_only_one_exists() {
        assert_eq!(shuffled_next_index(0, 0, 0), None);
        assert_eq!(shuffled_next_index(0, 1, 42), Some(0));
        for random in [0, 1, 2, 7, u64::MAX] {
            let next = shuffled_next_index(2, 5, random).unwrap();
            assert!(next < 5);
            assert_ne!(next, 2);
        }
    }

    #[test]
    fn automatic_advance_respects_sequential_shuffle_and_repeat_one() {
        assert_eq!(
            automatic_next_index(PlaybackMode::Sequential, 2, 5, 0),
            Some(3)
        );
        assert_eq!(
            automatic_next_index(PlaybackMode::Sequential, 4, 5, 0),
            None
        );
        assert_eq!(
            automatic_next_index(PlaybackMode::Shuffle, 2, 5, 0),
            Some(3)
        );
        assert_eq!(
            automatic_next_index(PlaybackMode::RepeatOne, 2, 5, 0),
            Some(2)
        );
    }

    #[test]
    fn stores_and_replaces_playback_mode() {
        let temp = tempfile::tempdir().unwrap();
        let store = PlaybackModeStore::new(temp.path().join("qqmusic-rs/playback.json"));
        assert_eq!(store.load().unwrap(), None);

        store.save(PlaybackMode::Shuffle).unwrap();
        assert_eq!(store.load().unwrap(), Some(PlaybackMode::Shuffle));
        store.save(PlaybackMode::RepeatOne).unwrap();
        assert_eq!(store.load().unwrap(), Some(PlaybackMode::RepeatOne));
    }

    #[test]
    fn partial_preferences_fall_back_to_sequential() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("playback.json");
        fs::write(&path, b"{}").unwrap();
        let store = PlaybackModeStore::new(path);
        assert_eq!(store.load().unwrap(), Some(PlaybackMode::Sequential));
    }
}
