//! Current-track lyrics and scroll state.

use crate::gpui::ScrollHandle;
use crate::lyrics::LyricLine;

pub(in crate::ui) struct LyricsUiState {
    pub(in crate::ui) mid: Option<String>,
    pub(in crate::ui) lines: Vec<LyricLine>,
    pub(in crate::ui) error: Option<String>,
    pub(in crate::ui) scroll: ScrollHandle,
    pub(in crate::ui) scroll_padding: (f32, f32),
    pub(in crate::ui) centered_line: Option<usize>,
    pub(in crate::ui) center_retry_scheduled: bool,
    pub(in crate::ui) window_height: f32,
}

impl Default for LyricsUiState {
    fn default() -> Self {
        Self {
            mid: None,
            lines: Vec::new(),
            error: None,
            scroll: ScrollHandle::new(),
            scroll_padding: (8., 8.),
            centered_line: None,
            center_retry_scheduled: false,
            window_height: 0.,
        }
    }
}
