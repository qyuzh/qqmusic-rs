//! Local audio cache projection rendered by the cache page.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::audio_cache::AudioCacheSnapshot;

pub(in crate::ui) struct CacheUiState {
    pub(in crate::ui) snapshot: AudioCacheSnapshot,
    pub(in crate::ui) loading: bool,
    pub(in crate::ui) generation: u64,
    pub(in crate::ui) downloading: HashSet<String>,
    pub(in crate::ui) notice: Option<String>,
    pub(in crate::ui) cover_paths: HashMap<String, PathBuf>,
}

impl Default for CacheUiState {
    fn default() -> Self {
        Self {
            snapshot: AudioCacheSnapshot::default(),
            loading: true,
            generation: 0,
            downloading: HashSet::new(),
            notice: None,
            cover_paths: HashMap::new(),
        }
    }
}
