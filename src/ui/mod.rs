use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::gpui::prelude::*;
use crate::gpui::{
    Context, Entity, IntoElement, Render, ScrollHandle, Subscription, Task, Window, div, px,
};
use gpui_kit::component::input::InputState;
use gpui_kit::component::slider::SliderState;

use crate::app_services::AppServices;
use crate::audio::{AudioCommand, AudioEvent, spawn_audio_service};
use crate::audio_cache::AudioCacheSnapshot;
use crate::lyrics::{LyricLine, parse_lrc};
use crate::playback_mode::{PlaybackMode, PlaybackModePersistence};
use crate::qqmusic::{
    Album, AlbumDetail, Artist, PlaylistSummary, QrPoll, Quality, SearchResult, SingerDetail,
    Track, TrackPage, album_cover_url,
};
use crate::session::AccountProfile;
use crate::user_history::UserHistoryPersistence;
use crate::window_layout::WindowLayout;

mod components;
mod controller;
mod events;
mod login;
mod player;
mod right_panel;
mod sidebar;
mod theme;
mod titlebar;
mod workspace;

use events::*;
pub(crate) use theme::configure_theme;
use theme::*;

pub(crate) struct QqMusicApp {
    services: Arc<AppServices>,
    events_tx: async_channel::Sender<AppEvent>,
    audio: crate::audio::AudioHandle,
    search_input: Option<Entity<InputState>>,
    volume_slider: Option<Entity<SliderState>>,
    playback_slider: Option<Entity<SliderState>>,
    window_layout: WindowLayout,
    search_query: String,
    active_search_query: String,
    search_generation: u64,
    searching_more: bool,
    _subscriptions: Vec<Subscription>,
    _event_task: Task<()>,
    _audio_forward_task: Task<()>,

    page: Page,
    nav_history: Vec<Page>,
    detail_generation: u64,
    right_panel_open: bool,
    right_panel_tab: RightPanelTab,
    recent_tracks: Vec<Track>,
    search_history: Vec<String>,
    user_history_persistence: Arc<UserHistoryPersistence>,
    searching: bool,
    has_searched: bool,
    search_result: SearchResult,
    error_message: Option<String>,

    account: Option<AccountProfile>,
    playlists: Vec<PlaylistSummary>,
    selected_playlist_name: Option<String>,
    selected_playlist_cover: Option<String>,
    playlist_tracks: Vec<Track>,
    loading_playlist: bool,
    daily_tracks: Vec<Track>,
    daily_loaded_day: Option<u64>,
    daily_generation: u64,
    loading_daily: bool,
    cache_snapshot: AudioCacheSnapshot,
    cache_loading: bool,
    cache_generation: u64,
    cache_downloading: HashSet<String>,
    cache_notice: Option<String>,

    queue: Vec<Track>,
    queue_index: usize,
    playback_mode: PlaybackMode,
    playback_mode_persistence: Arc<PlaybackModePersistence>,
    shuffle_history: Vec<usize>,
    current_track: Option<Track>,
    loading_mid: Option<String>,
    playback_generation: u64,
    is_playing: bool,
    is_preview: bool,
    playing_from_cache: bool,
    current_audio_path: Option<PathBuf>,
    volume: f32,
    volume_before_mute: f32,
    quality: Quality,
    position_ms: u64,
    duration_ms: u64,
    seeking_progress: bool,
    lyrics_mid: Option<String>,
    lyrics: Vec<LyricLine>,
    lyrics_error: Option<String>,
    lyrics_scroll: ScrollHandle,
    lyrics_scroll_padding: (f32, f32),
    lyrics_centered_line: Option<usize>,
    lyrics_center_retry_scheduled: bool,
    lyrics_window_height: f32,
    audio_unavailable: Option<String>,
    cover_paths: HashMap<String, PathBuf>,

    login_visible: bool,
    login_state: LoginState,
    qr_path: Option<PathBuf>,
    login_generation: Arc<AtomicU64>,
}

impl Render for QqMusicApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let main_content = match &self.page {
            Page::Search => self.render_search_page(cx),
            Page::Daily => self.render_daily_page(cx),
            Page::Library => self.render_library_page(cx),
            Page::Cache => self.render_cache_page(cx),
            Page::Album(state) => self.render_album_page(state, cx),
            Page::Artist(state) => self.render_artist_page(state, cx),
        };
        let player_bar = self.render_player_bar(window, cx);
        let right_panel = self
            .right_panel_open
            .then(|| self.render_right_panel(window, cx));
        let login_overlay = self.login_visible.then(|| self.render_login_overlay(cx));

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
