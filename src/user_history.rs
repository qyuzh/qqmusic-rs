//! Persisted recent-playback and search-history preferences.
//!
//! Only local UI history is stored; credentials and queue ordering remain with
//! their existing owners.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::runtime::Runtime;

use crate::qqmusic::Track;

pub(crate) const RECENT_TRACK_LIMIT: usize = 50;
pub(crate) const SEARCH_HISTORY_LIMIT: usize = 12;

/// Bounded user history rendered by the sidebar and search page.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct UserHistory {
    pub(crate) recent_tracks: Vec<Track>,
    pub(crate) search_history: Vec<String>,
}

impl UserHistory {
    fn normalized(self) -> Self {
        let mut seen = HashSet::new();
        let recent_tracks = self
            .recent_tracks
            .into_iter()
            .filter(|track| !track.mid.is_empty() && seen.insert(track.mid.clone()))
            .take(RECENT_TRACK_LIMIT)
            .collect();

        let mut seen_searches = HashSet::new();
        let search_history = self
            .search_history
            .into_iter()
            .map(|query| query.trim().to_string())
            .filter(|query| !query.is_empty() && seen_searches.insert(query.clone()))
            .take(SEARCH_HISTORY_LIMIT)
            .collect();

        Self {
            recent_tracks,
            search_history,
        }
    }
}

/// Persistence boundary for local playback and search history.
#[derive(Debug, Error)]
pub(crate) enum UserHistoryStoreError {
    #[error("failed to access user history: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to decode or encode user history: {0}")]
    Json(#[from] serde_json::Error),
    #[error("user history directory is unavailable")]
    NoConfigDirectory,
}

/// Reads and atomically replaces `history.json`.
#[derive(Debug, Clone)]
pub(crate) struct UserHistoryStore {
    path: PathBuf,
}

impl UserHistoryStore {
    pub(crate) fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub(crate) fn default_location() -> Result<Self, UserHistoryStoreError> {
        let base = dirs::config_dir().ok_or(UserHistoryStoreError::NoConfigDirectory)?;
        Ok(Self::new(base.join("qqmusic-rs").join("history.json")))
    }

    pub(crate) fn load(&self) -> Result<Option<UserHistory>, UserHistoryStoreError> {
        if !self.path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&self.path)?;
        let history: UserHistory = serde_json::from_slice(&bytes)?;
        Ok(Some(history.normalized()))
    }

    pub(crate) fn save(&self, history: &UserHistory) -> Result<(), UserHistoryStoreError> {
        let parent = self
            .path
            .parent()
            .ok_or(UserHistoryStoreError::NoConfigDirectory)?;
        fs::create_dir_all(parent)?;

        let bytes = serde_json::to_vec_pretty(&history.clone().normalized())?;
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

/// Serializes background history writes and flushes the latest snapshot.
pub(crate) struct UserHistoryPersistence {
    store: Option<UserHistoryStore>,
    latest: Mutex<UserHistory>,
    write_lock: Mutex<()>,
}

impl UserHistoryPersistence {
    pub(crate) fn new(store: Option<UserHistoryStore>, initial: UserHistory) -> Arc<Self> {
        Arc::new(Self {
            store,
            latest: Mutex::new(initial.normalized()),
            write_lock: Mutex::new(()),
        })
    }

    pub(crate) fn current(&self) -> UserHistory {
        lock_unpoisoned(&self.latest).clone()
    }

    pub(crate) fn set(&self, history: UserHistory) {
        *lock_unpoisoned(&self.latest) = history.normalized();
    }

    pub(crate) fn save_latest(self: &Arc<Self>, runtime: &Runtime) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let persistence = Arc::clone(self);
        runtime.spawn_blocking(move || {
            let _write_guard = lock_unpoisoned(&persistence.write_lock);
            // Snapshot before disk I/O so UI updates never wait on the writer.
            let history = lock_unpoisoned(&persistence.latest).clone();
            if let Err(error) = store.save(&history) {
                tracing::warn!(error = %error, "failed to save user history");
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
    use crate::qqmusic::Track;

    fn track(mid: &str, title: &str) -> Track {
        Track {
            mid: mid.into(),
            title: title.into(),
            ..Track::default()
        }
    }

    #[test]
    fn normalizes_and_bounds_history() {
        let mut recent = vec![track("", "invalid")];
        for index in 0..60 {
            recent.push(track(&format!("mid-{index}"), "song"));
        }
        recent.push(track("mid-1", "duplicate"));
        let searches = (0..20)
            .map(|index| format!(" query {index} "))
            .chain(["".into(), "query 1".into()])
            .collect();

        let history = UserHistory {
            recent_tracks: recent,
            search_history: searches,
        }
        .normalized();

        assert_eq!(history.recent_tracks.len(), RECENT_TRACK_LIMIT);
        assert_eq!(history.recent_tracks[0].mid, "mid-0");
        assert_eq!(history.search_history.len(), SEARCH_HISTORY_LIMIT);
        assert_eq!(history.search_history[0], "query 0");
        assert_eq!(history.search_history[1], "query 1");
    }

    #[test]
    fn round_trips_and_replaces_history_file() {
        let temp = tempfile::tempdir().unwrap();
        let store = UserHistoryStore::new(temp.path().join("qqmusic-rs/history.json"));
        assert_eq!(store.load().unwrap(), None);

        let history = UserHistory {
            recent_tracks: vec![track("a", "A"), track("b", "B")],
            search_history: vec!["周杰伦".into(), "晴天".into()],
        };
        store.save(&history).unwrap();
        assert_eq!(store.load().unwrap(), Some(history));

        let updated = UserHistory {
            recent_tracks: vec![track("c", "C")],
            search_history: vec!["晴天".into()],
        };
        store.save(&updated).unwrap();
        assert_eq!(store.load().unwrap(), Some(updated));
    }

    #[test]
    fn partial_history_file_uses_empty_defaults() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("history.json");
        fs::write(&path, b"{}").unwrap();
        assert_eq!(
            UserHistoryStore::new(path).load().unwrap(),
            Some(UserHistory::default())
        );
    }
}
