use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::gpui::prelude::*;
use crate::gpui::{Context, IntoElement, Render, Task, Window, div, px};

use crate::app_services::AppServices;
use crate::audio::{AudioCommand, AudioEvent, spawn_audio_service};
use crate::lyrics::parse_lrc;
use crate::playback::PlaybackPersistence;
use crate::qqmusic::{
    Album, AlbumDetail, Artist, QrPoll, Quality, SingerDetail, Track, TrackPage, album_cover_url,
};
use crate::session::AccountProfile;
use crate::track_audio::ResolvedAudio;
use crate::user_history::UserHistoryPersistence;

mod components;
mod controller;
mod events;
mod login;
mod pages;
mod panel;
mod player;
mod sidebar;
mod state;
mod theme;
mod titlebar;

use events::*;
use state::{
    AlbumViewState, ArtistViewState, CacheUiState, LibraryState, LyricsUiState, NavigationState,
    PagedState, PlaybackUiState, PlaylistViewState, RequestState, Route, SearchState,
    SessionUiState, WindowUiState,
};
pub(crate) use theme::configure_theme;
use theme::*;

pub(crate) struct QqMusicApp {
    services: Arc<AppServices>,
    events_tx: async_channel::Sender<AppEvent>,
    audio: crate::audio::AudioHandle,
    window: WindowUiState,
    navigation: NavigationState,
    detail_generation: u64,
    album_views: HashMap<String, AlbumViewState>,
    artist_views: HashMap<String, ArtistViewState>,
    search: SearchState,
    library: LibraryState,
    playback: PlaybackUiState,
    cache: CacheUiState,
    lyrics: LyricsUiState,
    session: SessionUiState,
    playback_persistence: Arc<PlaybackPersistence>,
    user_history_persistence: Arc<UserHistoryPersistence>,
    error_message: Option<String>,
    _event_task: Task<()>,
    _audio_forward_task: Task<()>,
}

impl Render for QqMusicApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let main_content = match self.navigation.route() {
            Route::Search => self.render_search_page(cx),
            Route::Daily => self.render_daily_page(cx),
            Route::Library => self.render_library_page(cx),
            Route::Cache => self.render_cache_page(cx),
            Route::Album(album_mid) => match self.album_views.get(album_mid) {
                Some(state) => self.render_album_page(state, cx),
                None => div().into_any_element(),
            },
            Route::Artist(singer_mid) => match self.artist_views.get(singer_mid) {
                Some(state) => self.render_artist_page(state, cx),
                None => div().into_any_element(),
            },
        };
        let player_bar = self.render_player_bar(window, cx);
        let right_panel = self
            .window
            .right_panel_open
            .then(|| self.render_right_panel(window, cx));
        let login_overlay = self
            .session
            .login_visible
            .then(|| self.render_login_overlay(cx));

        div()
            .size_full()
            .bg(BG)
            .text_color(TEXT)
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(self.render_titlebar(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.))
                            .flex()
                            .overflow_hidden()
                            .child(self.render_sidebar(cx))
                            .child(main_content)
                            .when_some(right_panel, |this, panel| this.child(panel)),
                    )
                    .child(player_bar)
                    .when_some(login_overlay, |this, overlay| this.child(overlay)),
            )
    }
}
