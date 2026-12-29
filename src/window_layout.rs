//! Persisted main-window geometry preferences.
//!
//! Only the normal logical dimensions are stored. The window is centered on
//! the current display when recreated, so a stale screen position cannot leave
//! it off-screen.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

const DEFAULT_WINDOW_WIDTH: u32 = 1240;
const DEFAULT_WINDOW_HEIGHT: u32 = 780;
pub(crate) const MIN_WINDOW_WIDTH: u32 = 960;
pub(crate) const MIN_WINDOW_HEIGHT: u32 = 640;
const MAX_WINDOW_DIMENSION: u32 = 16_384;

/// Last known normal main-window dimensions.
///
/// `width` and `height` exclude platform shadow/decorations (inner bounds), so
/// reopening a restored layout keeps the visible window size stable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct WindowLayout {
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl Default for WindowLayout {
    fn default() -> Self {
        Self {
            width: DEFAULT_WINDOW_WIDTH,
            height: DEFAULT_WINDOW_HEIGHT,
        }
    }
}

impl WindowLayout {
    /// Converts platform pixel dimensions into a bounded layout preference.
    pub(crate) fn from_window_size(width: f32, height: f32) -> Option<Self> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return None;
        }

        let width = width.round().clamp(1.0, MAX_WINDOW_DIMENSION as f32) as u32;
        let height = height.round().clamp(1.0, MAX_WINDOW_DIMENSION as f32) as u32;
        Some(Self { width, height }.normalized())
    }

    fn normalized(self) -> Self {
        Self {
            width: self.width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_DIMENSION),
            height: self.height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_DIMENSION),
        }
    }
}

/// Persistence boundary for the main-window layout preference.
#[derive(Debug, Error)]
pub(crate) enum WindowLayoutStoreError {
    #[error("failed to access window layout: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to decode or encode window layout: {0}")]
    Json(#[from] serde_json::Error),
    #[error("window layout directory is unavailable")]
    NoConfigDirectory,
}

/// Reads and atomically replaces the desktop window layout JSON file.
#[derive(Debug, Clone)]
pub(crate) struct WindowLayoutStore {
    path: PathBuf,
}

impl WindowLayoutStore {
    pub(crate) fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub(crate) fn default_location() -> Result<Self, WindowLayoutStoreError> {
        let base = dirs::config_dir().ok_or(WindowLayoutStoreError::NoConfigDirectory)?;
        Ok(Self::new(base.join("qqmusic-rs").join("window.json")))
    }

    pub(crate) fn load(&self) -> Result<Option<WindowLayout>, WindowLayoutStoreError> {
        if !self.path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&self.path)?;
        let layout: WindowLayout = serde_json::from_slice(&bytes)?;
        Ok(Some(layout.normalized()))
    }

    pub(crate) fn save(&self, layout: &WindowLayout) -> Result<(), WindowLayoutStoreError> {
        let parent = self
            .path
            .parent()
            .ok_or(WindowLayoutStoreError::NoConfigDirectory)?;
        fs::create_dir_all(parent)?;

        let bytes = serde_json::to_vec_pretty(&layout.normalized())?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_is_valid() {
        let layout = WindowLayout::default();
        assert_eq!((layout.width, layout.height), (1240, 780));
    }

    #[test]
    fn normalizes_invalid_or_out_of_range_sizes() {
        let clamped = WindowLayout {
            width: 10,
            height: 100_000,
        }
        .normalized();
        assert_eq!(clamped.width, MIN_WINDOW_WIDTH);
        assert_eq!(clamped.height, MAX_WINDOW_DIMENSION);

        assert_eq!(WindowLayout::from_window_size(f32::NAN, 800.0), None);
        assert_eq!(WindowLayout::from_window_size(0.0, 800.0), None);

        let viewport = WindowLayout::from_window_size(1280.4, 800.6).unwrap();
        assert_eq!((viewport.width, viewport.height), (1280, 801));
    }

    #[test]
    fn round_trips_layout_and_replaces_existing_file() {
        let temp = tempfile::tempdir().unwrap();
        let store = WindowLayoutStore::new(temp.path().join("window.json"));
        assert_eq!(store.load().unwrap(), None);

        let first = WindowLayout {
            width: 1280,
            height: 840,
        };
        store.save(&first).unwrap();
        assert_eq!(store.load().unwrap(), Some(first));

        let second = WindowLayout {
            width: 1600,
            height: 900,
        };
        store.save(&second).unwrap();
        assert_eq!(store.load().unwrap(), Some(second));
        assert!(!temp.path().join("window.json.tmp").exists());
    }

    #[test]
    fn accepts_partial_json_with_defaults() {
        let layout: WindowLayout = serde_json::from_str(r#"{"width": 1440}"#).unwrap();
        assert_eq!(layout.width, 1440);
        assert_eq!(layout.height, DEFAULT_WINDOW_HEIGHT);
    }
}
