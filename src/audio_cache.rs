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

impl AudioCache {
    /// Create a cache rooted at explicit audio and index paths.
    pub fn new(audio_dir: impl Into<PathBuf>, index_path: impl Into<PathBuf>) -> Self {
        Self {
            inner: Arc::new(AudioCacheInner {
                audio_dir: audio_dir.into(),
                index_path: index_path.into(),
                state: Mutex::new(AudioCacheState {
                    entries: Vec::new(),
                    limit_bytes: default_cache_limit(),
                    loaded: false,
                }),
                io_lock: AsyncMutex::new(()),
            }),
        }
    }

    /// Use the standard cache and config locations for the current platform.
    pub fn default_location() -> Result<Self, AudioCacheError> {
        let audio_dir = dirs::cache_dir()
            .ok_or(AudioCacheError::NoCacheDirectory)?
            .join("qqmusic-rs")
            .join("audio");
        let index_path = dirs::config_dir()
            .ok_or(AudioCacheError::NoCacheDirectory)?
            .join("qqmusic-rs")
            .join("cache.json");
        Ok(Self::new(audio_dir, index_path))
    }

    /// Last loaded in-memory snapshot without touching disk.
    pub fn snapshot(&self) -> AudioCacheSnapshot {
        let state = lock_unpoisoned(&self.inner.state);
        snapshot_from_parts(state.entries.clone(), state.limit_bytes)
    }

    /// Reconcile metadata with audio files, enforce the limit and persist the index.
    pub async fn refresh(&self) -> Result<AudioCacheSnapshot, AudioCacheError> {
        let _io_guard = self.inner.io_lock.lock().await;
        let mut index = self.read_index().await?;
        self.reconcile_disk(&mut index).await?;
        let evicted = enforce_limit(&mut index);
        self.delete_entries(&evicted).await?;
        self.write_index(&index).await?;
        self.install(index);
        Ok(self.snapshot())
    }

    /// Find an exact cached quality and update its LRU timestamp.
    pub async fn lookup_exact(
        &self,
        track: &Track,
        quality: Quality,
    ) -> Result<Option<CachedAudio>, AudioCacheError> {
        validate_track_mid(&track.mid)?;
        let track_mid = track.mid.as_str();
        let _io_guard = self.inner.io_lock.lock().await;
        let mut index = self.current_index_locked().await?;
        let Some(position) = index
            .entries
            .iter()
            .position(|entry| entry.track.mid == track_mid && entry.quality == quality)
        else {
            return Ok(None);
        };

        let path = self.audio_path(track_mid, quality);
        match tokio::fs::metadata(&path).await {
            Ok(metadata) if metadata.len() >= MIN_CACHED_AUDIO_BYTES => {
                index.entries[position].size_bytes = metadata.len();
                index.entries[position].last_accessed_secs = now_secs();
                if !track.title.is_empty() {
                    index.entries[position].track = track.clone();
                }
                let cached = cached_audio_from_entry(&index.entries[position], &path);
                self.write_index(&index).await?;
                self.install(index);
                Ok(Some(cached))
            }
            Ok(_) => {
                let _ = tokio::fs::remove_file(&path).await;
                index.entries.remove(position);
                self.write_index(&index).await?;
                self.install(index);
                Ok(None)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                index.entries.remove(position);
                self.write_index(&index).await?;
                self.install(index);
                Ok(None)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Find the best available cached quality for offline fallback.
    pub async fn lookup_any(&self, track: &Track) -> Result<Option<CachedAudio>, AudioCacheError> {
        validate_track_mid(&track.mid)?;
        let track_mid = track.mid.as_str();
        let _io_guard = self.inner.io_lock.lock().await;
        let mut index = self.current_index_locked().await?;
        let mut candidates = index
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.track.mid == track_mid)
            .collect::<Vec<_>>();
        candidates.sort_by(|(_, left), (_, right)| {
            quality_rank(right.quality)
                .cmp(&quality_rank(left.quality))
                .then_with(|| right.last_accessed_secs.cmp(&left.last_accessed_secs))
        });

        let mut obsolete = HashSet::new();
        let mut selected_entry = None;
        for (position, entry) in candidates {
            let path = self.audio_path(&entry.track.mid, entry.quality);
            match tokio::fs::metadata(&path).await {
                Ok(metadata) if metadata.len() >= MIN_CACHED_AUDIO_BYTES => {
                    index.entries[position].size_bytes = metadata.len();
                    index.entries[position].last_accessed_secs = now_secs();
                    if !track.title.is_empty() {
                        index.entries[position].track = track.clone();
                    }
                    selected_entry = Some(index.entries[position].clone());
                    break;
                }
                Ok(_) => {
                    let _ = tokio::fs::remove_file(&path).await;
                    obsolete.insert(position);
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    obsolete.insert(position);
                }
                Err(error) => return Err(error.into()),
            }
        }

        if !obsolete.is_empty() {
            index.entries = index
                .entries
                .into_iter()
                .enumerate()
                .filter_map(|(position, entry)| (!obsolete.contains(&position)).then_some(entry))
                .collect();
        }
        let cached = selected_entry.map(|entry| {
            let path = self.audio_path(&entry.track.mid, entry.quality);
            cached_audio_from_entry(&entry, &path)
        });
        if cached.is_some() || !obsolete.is_empty() {
            self.write_index(&index).await?;
            self.install(index);
        }
        Ok(cached)
    }

    /// Record a completed download and apply capacity eviction.
    pub async fn record_download(
        &self,
        track: &Track,
        quality: Quality,
        preview: bool,
        pinned: bool,
    ) -> Result<AudioCacheSnapshot, AudioCacheError> {
        validate_track_mid(&track.mid)?;
        let _io_guard = self.inner.io_lock.lock().await;
        let mut index = self.current_index_locked().await?;
        let path = self.audio_path(&track.mid, quality);
        let metadata = tokio::fs::metadata(&path).await?;
        if metadata.len() < MIN_CACHED_AUDIO_BYTES {
            return Err(AudioCacheError::InvalidAudioFile);
        }

        let size_bytes = metadata.len();
        let accessed = now_secs();
        if let Some(entry) = index
            .entries
            .iter_mut()
            .find(|entry| entry.track.mid == track.mid && entry.quality == quality)
        {
            entry.track = track.clone();
            entry.preview = preview;
            entry.size_bytes = size_bytes;
            entry.last_accessed_secs = accessed;
            entry.pinned |= pinned;
        } else {
            index.entries.push(AudioCacheEntry {
                track: track.clone(),
                quality,
                preview,
                size_bytes,
                last_accessed_secs: accessed,
                pinned,
            });
        }

        let evicted = enforce_limit(&mut index);
        self.delete_entries(&evicted).await?;
        self.write_index(&index).await?;
        self.install(index);
        Ok(self.snapshot())
    }

    /// Pin or unpin one cached quality so automatic LRU cleanup keeps it.
    pub async fn set_pinned(
        &self,
        track_mid: &str,
        quality: Quality,
        pinned: bool,
    ) -> Result<AudioCacheSnapshot, AudioCacheError> {
        validate_track_mid(track_mid)?;
        let _io_guard = self.inner.io_lock.lock().await;
        let mut index = self.current_index_locked().await?;
        let entry = index
            .entries
            .iter_mut()
            .find(|entry| entry.track.mid == track_mid && entry.quality == quality)
            .ok_or(AudioCacheError::NotFound)?;
        entry.pinned = pinned;
        let evicted = enforce_limit(&mut index);
        self.delete_entries(&evicted).await?;
        self.write_index(&index).await?;
        self.install(index);
        Ok(self.snapshot())
    }

    /// Delete one cached audio quality.
    pub async fn remove(
        &self,
        track_mid: &str,
        quality: Quality,
    ) -> Result<AudioCacheSnapshot, AudioCacheError> {
        validate_track_mid(track_mid)?;
        let _io_guard = self.inner.io_lock.lock().await;
        let mut index = self.current_index_locked().await?;
        let position = index
            .entries
            .iter()
            .position(|entry| entry.track.mid == track_mid && entry.quality == quality)
            .ok_or(AudioCacheError::NotFound)?;
        let entry = index.entries.remove(position);
        self.delete_entry_file(&entry).await?;
        self.write_index(&index).await?;
        self.install(index);
        Ok(self.snapshot())
    }

    /// Remove all unpinned entries while preserving pinned downloads.
    pub async fn clear_unpinned(&self) -> Result<AudioCacheSnapshot, AudioCacheError> {
        let _io_guard = self.inner.io_lock.lock().await;
        let mut index = self.current_index_locked().await?;
        let (pinned, unpinned): (Vec<_>, Vec<_>) =
            index.entries.into_iter().partition(|entry| entry.pinned);
        self.delete_entries(&unpinned).await?;
        index.entries = pinned;
        self.write_index(&index).await?;
        self.install(index);
        Ok(self.snapshot())
    }

    /// Update the capacity limit and immediately evict oldest unpinned files.
    pub async fn set_limit(
        &self,
        limit_bytes: Option<u64>,
    ) -> Result<AudioCacheSnapshot, AudioCacheError> {
        let _io_guard = self.inner.io_lock.lock().await;
        let mut index = self.current_index_locked().await?;
        index.limit_bytes = limit_bytes;
        let evicted = enforce_limit(&mut index);
        self.delete_entries(&evicted).await?;
        self.write_index(&index).await?;
        self.install(index);
        Ok(self.snapshot())
    }

    async fn current_index_locked(&self) -> Result<CacheIndex, AudioCacheError> {
        {
            let state = lock_unpoisoned(&self.inner.state);
            if state.loaded {
                return Ok(CacheIndex {
                    limit_bytes: state.limit_bytes,
                    entries: state.entries.clone(),
                });
            }
        }
        let mut index = self.read_index().await?;
        self.reconcile_disk(&mut index).await?;
        self.install(index.clone());
        Ok(index)
    }

    async fn read_index(&self) -> Result<CacheIndex, AudioCacheError> {
        match tokio::fs::read(&self.inner.index_path).await {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(CacheIndex::default()),
            Err(error) => Err(error.into()),
        }
    }

    async fn write_index(&self, index: &CacheIndex) -> Result<(), AudioCacheError> {
        let Some(parent) = self.inner.index_path.parent() else {
            return Err(AudioCacheError::NoCacheDirectory);
        };
        tokio::fs::create_dir_all(parent).await?;
        let bytes = serde_json::to_vec_pretty(index)?;
        let temp_path = self.inner.index_path.with_extension("json.tmp");
        tokio::fs::write(&temp_path, bytes).await?;
        match tokio::fs::rename(&temp_path, &self.inner.index_path).await {
            Ok(()) => Ok(()),
            Err(first_error) => {
                if self.inner.index_path.exists() {
                    tokio::fs::remove_file(&self.inner.index_path).await?;
                    tokio::fs::rename(&temp_path, &self.inner.index_path).await?;
                    Ok(())
                } else {
                    Err(first_error.into())
                }
            }
        }
    }

    fn install(&self, index: CacheIndex) {
        let mut state = lock_unpoisoned(&self.inner.state);
        state.entries = index.entries;
        state.limit_bytes = index.limit_bytes;
        state.loaded = true;
    }

    async fn reconcile_disk(&self, index: &mut CacheIndex) -> Result<(), AudioCacheError> {
        let mut files = scan_audio_files(&self.inner.audio_dir).await?;
        let mut entries = Vec::with_capacity(index.entries.len());
        for mut entry in std::mem::take(&mut index.entries) {
            if validate_track_mid(&entry.track.mid).is_err() {
                continue;
            }
            let key = cache_key(&entry.track.mid, entry.quality);
            if let Some(file) = files.remove(&key) {
                entry.size_bytes = file.size_bytes;
                entries.push(entry);
            }
        }
        for file in files.into_values() {
            entries.push(AudioCacheEntry {
                track: Track {
                    mid: file.mid.clone(),
                    title: file.mid,
                    ..Track::default()
                },
                quality: file.quality,
                preview: file.quality == Quality::Preview,
                size_bytes: file.size_bytes,
                last_accessed_secs: file.modified_secs,
                pinned: false,
            });
        }
        index.entries = entries;
        Ok(())
    }

    async fn delete_entries(&self, entries: &[AudioCacheEntry]) -> Result<(), AudioCacheError> {
        for entry in entries {
            self.delete_entry_file(entry).await?;
        }
        Ok(())
    }

    async fn delete_entry_file(&self, entry: &AudioCacheEntry) -> Result<(), AudioCacheError> {
        let path = self.audio_path(&entry.track.mid, entry.quality);
        match tokio::fs::remove_file(path).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn audio_path(&self, track_mid: &str, quality: Quality) -> PathBuf {
        self.inner.audio_dir.join(quality.cache_filename(track_mid))
    }
}

fn snapshot_from_parts(
    mut entries: Vec<AudioCacheEntry>,
    limit_bytes: Option<u64>,
) -> AudioCacheSnapshot {
    entries.sort_by(|left, right| {
        right
            .pinned
            .cmp(&left.pinned)
            .then_with(|| right.last_accessed_secs.cmp(&left.last_accessed_secs))
            .then_with(|| left.track.title.cmp(&right.track.title))
            .then_with(|| left.track.mid.cmp(&right.track.mid))
            .then_with(|| quality_rank(right.quality).cmp(&quality_rank(left.quality)))
    });
    let total_bytes = entries.iter().map(|entry| entry.size_bytes).sum();
    AudioCacheSnapshot {
        entries,
        total_bytes,
        limit_bytes,
    }
}

fn cached_audio_from_entry(entry: &AudioCacheEntry, path: &Path) -> CachedAudio {
    CachedAudio {
        track: entry.track.clone(),
        path: path.to_path_buf(),
        quality: entry.quality,
        preview: entry.preview,
        pinned: entry.pinned,
    }
}

fn enforce_limit(index: &mut CacheIndex) -> Vec<AudioCacheEntry> {
    let Some(limit) = index.limit_bytes else {
        return Vec::new();
    };
    let mut total = index
        .entries
        .iter()
        .map(|entry| entry.size_bytes)
        .sum::<u64>();
    if total <= limit {
        return Vec::new();
    }
    let mut candidates = index
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| !entry.pinned)
        .map(|(position, entry)| (position, entry.last_accessed_secs))
        .collect::<Vec<_>>();
    candidates.sort_by_key(|(_, last_accessed)| *last_accessed);

    let mut remove = HashSet::new();
    for (position, _) in candidates {
        if total <= limit {
            break;
        }
        total = total.saturating_sub(index.entries[position].size_bytes);
        remove.insert(position);
    }

    let mut kept = Vec::with_capacity(index.entries.len().saturating_sub(remove.len()));
    let mut evicted = Vec::with_capacity(remove.len());
    for (position, entry) in std::mem::take(&mut index.entries).into_iter().enumerate() {
        if remove.contains(&position) {
            evicted.push(entry);
        } else {
            kept.push(entry);
        }
    }
    index.entries = kept;
    evicted
}

async fn scan_audio_files(
    audio_dir: &Path,
) -> Result<HashMap<String, AudioFileInfo>, AudioCacheError> {
    let mut files = HashMap::new();
    let mut directory = match tokio::fs::read_dir(audio_dir).await {
        Ok(directory) => directory,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(files),
        Err(error) => return Err(error.into()),
    };
    while let Some(entry) = directory.next_entry().await? {
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some((mid, quality)) = parse_cache_filename(file_name) else {
            continue;
        };
        let metadata = match tokio::fs::metadata(&path).await {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        if !metadata.is_file() || metadata.len() < MIN_CACHED_AUDIO_BYTES {
            continue;
        }
        let modified_secs = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |duration| duration.as_secs());
        files
            .entry(cache_key(&mid, quality))
            .or_insert(AudioFileInfo {
                mid,
                quality,
                size_bytes: metadata.len(),
                modified_secs,
            });
    }
    Ok(files)
}

fn parse_cache_filename(file_name: &str) -> Option<(String, Quality)> {
    let path = Path::new(file_name);
    let extension = path.extension()?.to_str()?;
    let stem = path.file_stem()?.to_str()?;
    let (mid, quality_key) = stem.rsplit_once('-')?;
    if validate_track_mid(mid).is_err() {
        return None;
    }
    let quality = match quality_key {
        "standard" => Quality::Standard,
        "high" => Quality::High,
        "lossless" => Quality::Lossless,
        "preview" => Quality::Preview,
        _ => return None,
    };
    (quality.extension() == extension).then_some((mid.to_string(), quality))
}

fn validate_track_mid(track_mid: &str) -> Result<(), AudioCacheError> {
    if track_mid.is_empty() || track_mid.chars().any(|ch| !ch.is_ascii_alphanumeric()) {
        Err(AudioCacheError::InvalidTrackMid)
    } else {
        Ok(())
    }
}

fn cache_key(track_mid: &str, quality: Quality) -> String {
    format!("{track_mid}-{}", quality.cache_key())
}

fn quality_rank(quality: Quality) -> u8 {
    match quality {
        Quality::Lossless => 4,
        Quality::High => 3,
        Quality::Standard => 2,
        Quality::Preview => 1,
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(mid: &str, title: &str) -> Track {
        Track {
            mid: mid.into(),
            title: title.into(),
            ..Track::default()
        }
    }

    async fn create_audio_file(cache: &AudioCache, mid: &str, quality: Quality, bytes: usize) {
        tokio::fs::create_dir_all(&cache.inner.audio_dir)
            .await
            .unwrap();
        tokio::fs::write(cache.audio_path(mid, quality), vec![1u8; bytes])
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn records_downloads_and_reuses_exact_cache() {
        let temp = tempfile::tempdir().unwrap();
        let cache = AudioCache::new(
            temp.path().join("audio"),
            temp.path().join("config/cache.json"),
        );
        create_audio_file(&cache, "mid1", Quality::High, 4096).await;

        let snapshot = cache
            .record_download(&track("mid1", "Song One"), Quality::High, false, false)
            .await
            .unwrap();
        assert_eq!(snapshot.total_bytes, 4096);
        assert_eq!(snapshot.entries[0].track.title, "Song One");

        let cached = cache
            .lookup_exact(&track("mid1", "Song One"), Quality::High)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cached.track.title, "Song One");
        assert_eq!(cached.quality, Quality::High);
        assert_eq!(cached.path, cache.audio_path("mid1", Quality::High));
    }

    #[tokio::test]
    async fn refresh_discovers_existing_audio_files() {
        let temp = tempfile::tempdir().unwrap();
        let cache = AudioCache::new(
            temp.path().join("audio"),
            temp.path().join("config/cache.json"),
        );
        create_audio_file(&cache, "legacyMid", Quality::Standard, 3000).await;

        let snapshot = cache.refresh().await.unwrap();
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.entries[0].track.mid, "legacyMid");
        assert_eq!(snapshot.entries[0].quality, Quality::Standard);
        assert!(!snapshot.entries[0].pinned);

        let cached = cache
            .lookup_exact(&track("legacyMid", "Recovered Title"), Quality::Standard)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cached.track.title, "Recovered Title");
        assert_eq!(cache.snapshot().entries[0].track.title, "Recovered Title");
    }

    #[tokio::test]
    async fn capacity_evicts_oldest_unpinned_and_preserves_pinned() {
        let temp = tempfile::tempdir().unwrap();
        let cache = AudioCache::new(
            temp.path().join("audio"),
            temp.path().join("config/cache.json"),
        );
        create_audio_file(&cache, "pinnedMid", Quality::Standard, 4000).await;
        create_audio_file(&cache, "oldMid", Quality::Standard, 4000).await;
        create_audio_file(&cache, "newMid", Quality::Standard, 4000).await;

        let index = CacheIndex {
            limit_bytes: Some(8000),
            entries: vec![
                AudioCacheEntry {
                    track: track("pinnedMid", "Pinned"),
                    quality: Quality::Standard,
                    size_bytes: 4000,
                    last_accessed_secs: 30,
                    pinned: true,
                    ..AudioCacheEntry::default()
                },
                AudioCacheEntry {
                    track: track("oldMid", "Old"),
                    quality: Quality::Standard,
                    size_bytes: 4000,
                    last_accessed_secs: 10,
                    pinned: false,
                    ..AudioCacheEntry::default()
                },
                AudioCacheEntry {
                    track: track("newMid", "New"),
                    quality: Quality::Standard,
                    size_bytes: 4000,
                    last_accessed_secs: 20,
                    pinned: false,
                    ..AudioCacheEntry::default()
                },
            ],
        };
        std::fs::create_dir_all(cache.inner.index_path.parent().unwrap()).unwrap();
        std::fs::write(
            &cache.inner.index_path,
            serde_json::to_vec_pretty(&index).unwrap(),
        )
        .unwrap();

        let snapshot = cache.refresh().await.unwrap();
        let mids = snapshot
            .entries
            .iter()
            .map(|entry| entry.track.mid.as_str())
            .collect::<HashSet<_>>();
        assert!(mids.contains("pinnedMid"));
        assert!(mids.contains("newMid"));
        assert!(!mids.contains("oldMid"));
        assert!(!cache.audio_path("oldMid", Quality::Standard).exists());

        let snapshot = cache.clear_unpinned().await.unwrap();
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.entries[0].track.mid, "pinnedMid");
    }

    #[tokio::test]
    async fn lookup_any_falls_back_to_another_cached_quality() {
        let temp = tempfile::tempdir().unwrap();
        let cache = AudioCache::new(
            temp.path().join("audio"),
            temp.path().join("config/cache.json"),
        );
        create_audio_file(&cache, "mid2", Quality::Standard, 4096).await;
        cache
            .record_download(&track("mid2", "Song Two"), Quality::Standard, false, false)
            .await
            .unwrap();

        assert!(
            cache
                .lookup_exact(&track("mid2", "Song Two"), Quality::High)
                .await
                .unwrap()
                .is_none()
        );
        let cached = cache
            .lookup_any(&track("mid2", "Song Two"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cached.quality, Quality::Standard);
    }

    #[tokio::test]
    async fn lookup_any_prefers_higher_cached_quality() {
        let temp = tempfile::tempdir().unwrap();
        let cache = AudioCache::new(
            temp.path().join("audio"),
            temp.path().join("config/cache.json"),
        );
        create_audio_file(&cache, "mid4", Quality::Standard, 4096).await;
        create_audio_file(&cache, "mid4", Quality::High, 4096).await;
        cache
            .record_download(&track("mid4", "Song Four"), Quality::Standard, false, false)
            .await
            .unwrap();
        cache
            .record_download(&track("mid4", "Song Four"), Quality::High, false, false)
            .await
            .unwrap();

        let cached = cache
            .lookup_any(&track("mid4", "Song Four"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cached.quality, Quality::High);
    }

    #[tokio::test]
    async fn unlimited_setting_round_trips_and_pin_is_persisted() {
        let temp = tempfile::tempdir().unwrap();
        let audio_dir = temp.path().join("audio");
        let index_path = temp.path().join("config/cache.json");
        let cache = AudioCache::new(&audio_dir, &index_path);
        create_audio_file(&cache, "mid3", Quality::High, 4096).await;
        cache
            .record_download(&track("mid3", "Song Three"), Quality::High, false, false)
            .await
            .unwrap();

        let snapshot = cache.set_limit(None).await.unwrap();
        assert_eq!(snapshot.limit_bytes, None);
        let snapshot = cache.set_pinned("mid3", Quality::High, true).await.unwrap();
        assert!(snapshot.entries[0].pinned);

        let restored = AudioCache::new(audio_dir, index_path)
            .refresh()
            .await
            .unwrap();
        assert_eq!(restored.limit_bytes, None);
        assert!(restored.entries[0].pinned);
    }
}
