//! Detail-page state for album and artist catalog views.

use crate::qqmusic::{AlbumDetail, SingerDetail};
use crate::ui::state::PagedState;

#[derive(Debug, Clone)]
pub(in crate::ui) struct AlbumViewState {
    pub(in crate::ui) album_mid: String,
    pub(in crate::ui) detail: AlbumDetail,
    pub(in crate::ui) tracks: PagedState<crate::qqmusic::Track>,
}

#[derive(Debug, Clone)]
pub(in crate::ui) struct ArtistViewState {
    pub(in crate::ui) singer_mid: String,
    pub(in crate::ui) detail: SingerDetail,
    pub(in crate::ui) tracks: PagedState<crate::qqmusic::Track>,
}
