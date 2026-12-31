//! Persistent local audio cache management.
//!
//! Audio files remain in the cache directory while metadata, pin state and the
//! capacity limit live in `cache.json`. This module is deliberately independent
//! of GPUI and only owns file/index reconciliation, LRU eviction and offline
//! lookup; network acquisition stays with `MusicClient`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::Mutex as AsyncMutex;

use crate::persistence::{PersistenceError, read_json_async, write_json_atomic_async};
use crate::qqmusic::{Quality, Track};

/// Default automatic cache budget for unpinned audio files (1 GiB).
pub const DEFAULT_AUDIO_CACHE_LIMIT_BYTES: u64 = 1024 * 1024 * 1024;
/// Files smaller than this are treated as partial or invalid audio downloads.
pub const MIN_CACHED_AUDIO_BYTES: u64 = 2048;

/// Metadata for one locally cached audio file.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AudioCacheEntry {
    pub track: Track,
    pub quality: Quality,
    pub preview: bool,
    pub size_bytes: u64,
    pub last_accessed_secs: u64,
    pub pinned: bool,
}

/// A snapshot rendered by the cache page and used for cache-status badges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioCacheSnapshot {
    pub entries: Vec<AudioCacheEntry>,
    pub total_bytes: u64,
    pub limit_bytes: Option<u64>,
}

impl Default for AudioCacheSnapshot {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            total_bytes: 0,
            limit_bytes: Some(DEFAULT_AUDIO_CACHE_LIMIT_BYTES),
        }
    }
}

/// Resolved local audio file that can be played without requesting a stream URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedAudio {
    pub track: Track,
    pub path: PathBuf,
    pub quality: Quality,
    pub preview: bool,
    pub pinned: bool,
}

/// Paths reserved by [`AudioCache`] for one in-flight audio download.
///
/// `MusicClient` writes only to [`Self::temp_path`]. Committing through
/// [`AudioCache::commit_download`] atomically installs the file at
/// [`Self::final_path`] and updates the cache index; discarding removes the
/// temporary file without touching any existing cached audio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingAudioDownload {
    track_mid: String,
    quality: Quality,
    temp_path: PathBuf,
    final_path: PathBuf,
}

impl PendingAudioDownload {
    pub(super) fn new(
        track_mid: String,
        quality: Quality,
        temp_path: PathBuf,
        final_path: PathBuf,
    ) -> Self {
        Self {
            track_mid,
            quality,
            temp_path,
            final_path,
        }
    }

    /// Unique partial file the downloader must write to.
    pub fn temp_path(&self) -> &Path {
        &self.temp_path
    }

    /// Final cache path used after a successful commit.
    pub fn final_path(&self) -> &Path {
        &self.final_path
    }

    /// Quality encoded by the reserved cache paths.
    pub fn quality(&self) -> Quality {
        self.quality
    }
}

/// Errors from local cache metadata, file management or capacity enforcement.
#[derive(Debug, Error)]
pub enum AudioCacheError {
    #[error("failed to access audio cache: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to decode or encode audio cache index: {0}")]
    Json(#[from] serde_json::Error),
    #[error("audio cache directory is unavailable")]
    NoCacheDirectory,
    #[error("invalid track MID for audio cache")]
    InvalidTrackMid,
    #[error("audio cache entry not found")]
    NotFound,
    #[error("cached audio file is missing or incomplete")]
    InvalidAudioFile,
    #[error("download reservation does not belong to this cache entry")]
    DownloadMismatch,
}

impl From<PersistenceError> for AudioCacheError {
    fn from(error: PersistenceError) -> Self {
        match error {
            PersistenceError::Io(error) => Self::Io(error),
            PersistenceError::Json(error) => Self::Json(error),
            PersistenceError::NoParentDirectory => Self::NoCacheDirectory,
        }
    }
}

/// Process-wide local audio cache shared by playback and the cache manager UI.
#[derive(Clone)]
pub struct AudioCache {
    inner: Arc<AudioCacheInner>,
}

struct AudioCacheInner {
    audio_dir: PathBuf,
    index_path: PathBuf,
    state: Mutex<AudioCacheState>,
    io_lock: AsyncMutex<()>,
}

struct AudioCacheState {
    entries: Vec<AudioCacheEntry>,
    limit_bytes: Option<u64>,
    loaded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct CacheIndex {
    #[serde(default = "default_cache_limit")]
    limit_bytes: Option<u64>,
    entries: Vec<AudioCacheEntry>,
}

impl Default for CacheIndex {
    fn default() -> Self {
        Self {
            limit_bytes: default_cache_limit(),
            entries: Vec::new(),
        }
    }
}

fn default_cache_limit() -> Option<u64> {
    Some(DEFAULT_AUDIO_CACHE_LIMIT_BYTES)
}

struct AudioFileInfo {
    mid: String,
    quality: Quality,
    size_bytes: u64,
    modified_secs: u64,
}

mod policy;
mod store;
