//! Account-independent library pages: playlists and daily recommendations.

use crate::qqmusic::{PlaylistSummary, Track};
use crate::ui::state::PagedState;

#[derive(Debug, Clone, Default)]
pub(in crate::ui) struct PlaylistViewState {
    pub(in crate::ui) name: String,
    pub(in crate::ui) cover_url: Option<String>,
    pub(in crate::ui) tracks: PagedState<Track>,
}

#[derive(Debug, Clone, Default)]
pub(in crate::ui) struct DailyState {
    pub(in crate::ui) loaded_day: Option<u64>,
    pub(in crate::ui) tracks: PagedState<Track>,
}

#[derive(Debug, Clone, Default)]
pub(in crate::ui) struct LibraryState {
    pub(in crate::ui) playlists: Vec<PlaylistSummary>,
    pub(in crate::ui) selected_playlist: Option<PlaylistViewState>,
    pub(in crate::ui) daily: DailyState,
}
