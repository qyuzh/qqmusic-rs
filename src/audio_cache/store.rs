use uuid::Uuid;

use super::policy::*;
use super::*;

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

    /// Reserve unique temporary and destination paths for one audio download.
    pub async fn prepare_download(
        &self,
        track_mid: &str,
        quality: Quality,
    ) -> Result<PendingAudioDownload, AudioCacheError> {
        validate_track_mid(track_mid)?;
        tokio::fs::create_dir_all(&self.inner.audio_dir).await?;
        let final_path = self.audio_path(track_mid, quality);
        let temp_path = self.inner.audio_dir.join(format!(
            "{}-{}.{}.{}.part",
            track_mid,
            quality.cache_key(),
            quality.extension(),
            Uuid::new_v4().simple()
        ));
        Ok(PendingAudioDownload::new(
            track_mid.to_string(),
            quality,
            temp_path,
            final_path,
        ))
    }

    /// Atomically install a downloaded file, update its metadata and enforce the cache limit.
    pub async fn commit_download(
        &self,
        download: PendingAudioDownload,
        track: &Track,
        preview: bool,
        pinned: bool,
    ) -> Result<AudioCacheSnapshot, AudioCacheError> {
        validate_track_mid(&track.mid)?;
        if download.track_mid != track.mid
            || download.final_path != self.audio_path(&track.mid, download.quality)
        {
            return Err(AudioCacheError::DownloadMismatch);
        }

        let temp_path = download.temp_path.clone();
        let metadata = match tokio::fs::metadata(&temp_path).await {
            Ok(metadata) if metadata.is_file() && metadata.len() >= MIN_CACHED_AUDIO_BYTES => {
                metadata
            }
            Ok(_) => {
                if let Err(error) = tokio::fs::remove_file(&temp_path).await
                    && error.kind() != std::io::ErrorKind::NotFound
                {
                    tracing::warn!(error = %error, "failed to remove invalid partial audio file");
                }
                return Err(AudioCacheError::InvalidAudioFile);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(AudioCacheError::InvalidAudioFile);
            }
            Err(error) => return Err(error.into()),
        };

        let _io_guard = self.inner.io_lock.lock().await;
        let mut index = self.current_index_locked().await?;
        replace_file_async(&temp_path, &download.final_path).await?;

        let size_bytes = metadata.len();
        let accessed = now_secs();
        if let Some(entry) = index
            .entries
            .iter_mut()
            .find(|entry| entry.track.mid == track.mid && entry.quality == download.quality)
        {
            entry.track = track.clone();
            entry.preview = preview;
            entry.size_bytes = size_bytes;
            entry.last_accessed_secs = accessed;
            entry.pinned |= pinned;
        } else {
            index.entries.push(AudioCacheEntry {
                track: track.clone(),
                quality: download.quality,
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

    /// Remove a temporary download without changing the committed cache.
    pub async fn discard_download(
        &self,
        download: PendingAudioDownload,
    ) -> Result<(), AudioCacheError> {
        match tokio::fs::remove_file(download.temp_path).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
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
        Ok(read_json_async::<CacheIndex>(&self.inner.index_path)
            .await?
            .unwrap_or_default())
    }

    async fn write_index(&self, index: &CacheIndex) -> Result<(), AudioCacheError> {
        write_json_atomic_async(&self.inner.index_path, index).await?;
        Ok(())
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
        self.inner
            .audio_dir
            .join(audio_file_name(track_mid, quality))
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

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

async fn replace_file_async(temp_path: &Path, path: &Path) -> Result<(), AudioCacheError> {
    match tokio::fs::rename(temp_path, path).await {
        Ok(()) => Ok(()),
        Err(first_error) => {
            if tokio::fs::metadata(path).await.is_ok() {
                tokio::fs::remove_file(path).await?;
                tokio::fs::rename(temp_path, path).await?;
                Ok(())
            } else {
                Err(first_error.into())
            }
        }
    }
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

    async fn commit_audio_file(
        cache: &AudioCache,
        track: &Track,
        quality: Quality,
        bytes: usize,
        preview: bool,
        pinned: bool,
    ) -> AudioCacheSnapshot {
        let download = cache.prepare_download(&track.mid, quality).await.unwrap();
        tokio::fs::write(download.temp_path(), vec![1u8; bytes])
            .await
            .unwrap();
        cache
            .commit_download(download, track, preview, pinned)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn records_downloads_and_reuses_exact_cache() {
        let temp = tempfile::tempdir().unwrap();
        let cache = AudioCache::new(
            temp.path().join("audio"),
            temp.path().join("config/cache.json"),
        );
        let song = track("mid1", "Song One");
        let snapshot = commit_audio_file(&cache, &song, Quality::High, 4096, false, false).await;
        assert_eq!(snapshot.total_bytes, 4096);
        assert_eq!(snapshot.entries[0].track.title, "Song One");

        let cached = cache
            .lookup_exact(&song, Quality::High)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cached.track.title, "Song One");
        assert_eq!(cached.quality, Quality::High);
        assert_eq!(cached.path, cache.audio_path("mid1", Quality::High));
    }

    #[tokio::test]
    async fn prepare_and_commit_own_temporary_file_lifecycle() {
        let temp = tempfile::tempdir().unwrap();
        let cache = AudioCache::new(
            temp.path().join("audio"),
            temp.path().join("config/cache.json"),
        );
        let song = track("mid5", "Song Five");
        let download = cache.prepare_download("mid5", Quality::High).await.unwrap();
        let concurrent = cache.prepare_download("mid5", Quality::High).await.unwrap();
        assert_ne!(download.temp_path(), concurrent.temp_path());
        assert_ne!(download.temp_path(), download.final_path());
        assert_eq!(download.quality(), Quality::High);

        let temp_path = download.temp_path().to_path_buf();
        let final_path = download.final_path().to_path_buf();
        tokio::fs::write(&temp_path, vec![1u8; 4096]).await.unwrap();
        cache
            .commit_download(download, &song, false, false)
            .await
            .unwrap();
        cache.discard_download(concurrent).await.unwrap();

        assert!(!temp_path.exists());
        assert_eq!(std::fs::metadata(&final_path).unwrap().len(), 4096);
        assert_eq!(cache.snapshot().entries[0].track.title, "Song Five");
    }

    #[tokio::test]
    async fn commit_rejects_partial_download_and_removes_temp_file() {
        let temp = tempfile::tempdir().unwrap();
        let cache = AudioCache::new(
            temp.path().join("audio"),
            temp.path().join("config/cache.json"),
        );
        let song = track("mid6", "Song Six");
        let download = cache.prepare_download("mid6", Quality::High).await.unwrap();
        let temp_path = download.temp_path().to_path_buf();
        let final_path = download.final_path().to_path_buf();
        tokio::fs::write(&temp_path, vec![0u8; 100]).await.unwrap();

        let error = cache
            .commit_download(download, &song, false, false)
            .await
            .unwrap_err();
        assert!(matches!(error, AudioCacheError::InvalidAudioFile));
        assert!(!temp_path.exists());
        assert!(!final_path.exists());
    }

    #[tokio::test]
    async fn commit_rejects_download_reserved_for_another_track() {
        let temp = tempfile::tempdir().unwrap();
        let cache = AudioCache::new(
            temp.path().join("audio"),
            temp.path().join("config/cache.json"),
        );
        let download = cache
            .prepare_download("mid7", Quality::Standard)
            .await
            .unwrap();
        let error = cache
            .commit_download(download, &track("mid8", "Other"), false, false)
            .await
            .unwrap_err();
        assert!(matches!(error, AudioCacheError::DownloadMismatch));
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
        commit_audio_file(
            &cache,
            &track("mid2", "Song Two"),
            Quality::Standard,
            4096,
            false,
            false,
        )
        .await;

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
        let song = track("mid4", "Song Four");
        commit_audio_file(&cache, &song, Quality::Standard, 4096, false, false).await;
        commit_audio_file(&cache, &song, Quality::High, 4096, false, false).await;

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
        commit_audio_file(
            &cache,
            &track("mid3", "Song Three"),
            Quality::High,
            4096,
            false,
            false,
        )
        .await;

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
