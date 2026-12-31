//! UI state containers grouped by feature.

mod cache;
mod catalog;
mod library;
mod lyrics;
mod navigation;
mod paging;
mod playback;
mod search;
mod session;
mod window;

pub(super) use cache::CacheUiState;
pub(super) use catalog::{AlbumViewState, ArtistViewState};
pub(super) use library::{LibraryState, PlaylistViewState};
pub(super) use lyrics::LyricsUiState;
pub(super) use navigation::{NavigationState, Route};
pub(super) use paging::{PagedState, RequestState, append_unique_tracks};
pub(super) use playback::PlaybackUiState;
pub(super) use search::SearchState;
pub(super) use session::SessionUiState;
pub(super) use window::WindowUiState;
