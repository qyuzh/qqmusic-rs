use super::player::slider_seconds_to_ms;
use super::*;
use crate::audio_cache::AudioCacheEntry;
use crate::gpui::{Context, Window, point, px};
use crate::playback_mode::{automatic_next_index, shuffle_random, shuffled_next_index};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};

use crate::session::Session;
use crate::window_layout::WindowLayout;

const SEARCH_PAGE_SIZE: usize = 30;
const ARTIST_PAGE_SIZE: usize = 50;

impl QqMusicApp {
    pub(crate) fn new(
        services: Arc<AppServices>,
        playback_mode_persistence: Arc<PlaybackModePersistence>,
        user_history_persistence: Arc<UserHistoryPersistence>,
        cx: &mut Context<Self>,
    ) -> Self {
        let playback_mode = playback_mode_persistence.current();
        let history = user_history_persistence.current();
        let account = services
            .client
            .session()
            .as_ref()
            .map(account_profile_from_session);

        let (events_tx, events_rx) = async_channel::unbounded::<AppEvent>();
        let (audio_tx, audio_rx) = async_channel::unbounded::<AudioEvent>();
        let audio = spawn_audio_service(audio_tx);

        let forward_tx = events_tx.clone();
        let audio_forward_task = cx.spawn(async move |_, _| {
            while let Ok(event) = audio_rx.recv().await {
                if forward_tx.send(AppEvent::Audio(event)).await.is_err() {
                    break;
                }
            }
        });

        let session_events = services.session_events.clone();
        let session_forward_tx = events_tx.clone();
        services.runtime.spawn(async move {
            while let Ok(event) = session_events.recv().await {
                if session_forward_tx
                    .send(AppEvent::from(event))
                    .await
                    .is_err()
                {
                    break;
                }
            }
        });

        let event_task = cx.spawn(async move |this, cx| {
            while let Ok(event) = events_rx.recv().await {
                let result = this.update(cx, |app, cx| app.handle_event(event, cx));
                if result.is_err() {
                    break;
                }
            }
        });

        {
            let audio_cache = services.audio_cache.clone();
            let tx = events_tx.clone();
            services.runtime.spawn(async move {
                let result = audio_cache.refresh().await.map_err(UiError::from);
                let _ = tx
                    .send(AppEvent::CacheLoaded {
                        generation: 0,
                        result,
                    })
                    .await;
            });
        }

        let (search_query, searching, has_searched) = initial_search_state();
        Self {
            services,
            events_tx,
            audio,
            search_input: None,
            volume_slider: None,
            playback_slider: None,
            window_layout: WindowLayout::default(),
            search_query: search_query.clone(),
            active_search_query: String::new(),
            search_generation: 0,
            searching_more: false,
            _subscriptions: Vec::new(),
            _event_task: event_task,
            _audio_forward_task: audio_forward_task,
            page: Page::Search,
            nav_history: Vec::new(),
            detail_generation: 0,
            right_panel_open: true,
            right_panel_tab: RightPanelTab::Lyrics,
            recent_tracks: history.recent_tracks,
            search_history: history.search_history,
            user_history_persistence,
            searching,
            has_searched,
            search_result: SearchResult::default(),
            error_message: None,
            account,
            playlists: Vec::new(),
            selected_playlist_name: None,
            selected_playlist_cover: None,
            playlist_tracks: Vec::new(),
            loading_playlist: false,
            daily_tracks: Vec::new(),
            daily_loaded_day: None,
            daily_generation: 0,
            loading_daily: false,
            cache_snapshot: AudioCacheSnapshot::default(),
            cache_loading: true,
            cache_generation: 0,
            cache_downloading: HashSet::new(),
            cache_notice: None,
            queue: Vec::new(),
            queue_index: 0,
            playback_mode,
            playback_mode_persistence,
            shuffle_history: Vec::new(),
            current_track: None,
            loading_mid: None,
            playback_generation: 0,
            is_playing: false,
            is_preview: false,
            playing_from_cache: false,
            current_audio_path: None,
            volume: 0.8,
            volume_before_mute: 0.8,
            quality: Quality::Standard,
            position_ms: 0,
            duration_ms: 0,
            seeking_progress: false,
            lyrics_mid: None,
            lyrics: Vec::new(),
            lyrics_error: None,
            lyrics_scroll: ScrollHandle::new(),
            lyrics_scroll_padding: (8., 8.),
            lyrics_centered_line: None,
            lyrics_center_retry_scheduled: false,
            lyrics_window_height: 0.,
            audio_unavailable: None,
            cover_paths: HashMap::new(),
            login_visible: false,
            login_state: LoginState::Idle,
            qr_path: None,
            login_generation: Arc::new(AtomicU64::new(0)),
        }
    }
    pub(crate) fn bind_window(
        &mut self,
        window: &mut Window,
        window_layout: WindowLayout,
        cx: &mut Context<Self>,
    ) {
        self.window_layout = window_layout;
        self.capture_window_layout(window);

        let search_input = cx.new(|cx| {
            let input = InputState::new(window, cx).placeholder("搜索歌曲、歌手或专辑");
            if self.search_query.is_empty() {
                input
            } else {
                input.default_value(self.search_query.clone())
            }
        });
        let search_subscription = cx.subscribe(
            &search_input,
            |this: &mut Self, input, event: &InputEvent, cx| {
                this.search_query = input.read(cx).value().to_string();
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.start_search(cx);
                }
            },
        );
        let volume_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(100.0)
                .step(1.0)
                .default_value(self.volume.clamp(0.0, 1.0) * 100.0)
        });
        let volume_subscription = cx.subscribe(
            &volume_slider,
            |this: &mut Self, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(SliderValue::Single(value)) = event {
                    this.set_volume(*value / 100.0, None, cx);
                }
            },
        );
        let playback_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(1.0)
                .step(0.1)
                .default_value(0.0)
        });
        let playback_subscription = cx.subscribe(
            &playback_slider,
            |this: &mut Self, _, event: &SliderEvent, cx| match event {
                SliderEvent::Change(SliderValue::Single(seconds)) => {
                    this.preview_progress_seek(*seconds, cx);
                }
                SliderEvent::Release(SliderValue::Single(seconds)) => {
                    this.commit_progress_seek(*seconds, cx);
                }
                _ => {}
            },
        );
        let window_bounds_subscription = cx.observe_window_bounds(window, |this, window, _cx| {
            this.capture_window_layout(window);
        });
        self.search_input = Some(search_input);
        self.volume_slider = Some(volume_slider);
        self.playback_slider = Some(playback_slider);
        self._subscriptions = vec![
            search_subscription,
            volume_subscription,
            playback_subscription,
            window_bounds_subscription,
        ];
    }

    pub(crate) fn window_layout(&self) -> WindowLayout {
        self.window_layout
    }

    fn capture_window_layout(&mut self, window: &Window) {
        if window.is_fullscreen() || window.is_maximized() {
            // Keep the last normal size while maximized/fullscreen.
            return;
        }

        // Window bounds include Linux client-side shadow insets; persist the
        // inner bounds so reopening the window does not grow it every launch.
        let bounds = window.inner_window_bounds().get_bounds().size;
        if let Some(layout) =
            WindowLayout::from_window_size(bounds.width.as_f32(), bounds.height.as_f32())
        {
            self.window_layout = layout;
        }
    }

    pub(super) fn handle_event(&mut self, event: AppEvent, cx: &mut Context<Self>) {
        match event {
            AppEvent::SearchFinished {
                generation,
                page,
                result,
            } => {
                if generation != self.search_generation {
                    return;
                }
                self.searching = false;
                self.searching_more = false;
                self.has_searched = true;
                match result {
                    Ok(result) => {
                        if page > 1 {
                            let added = merge_search_page(&mut self.search_result, result, page);
                            let covers = added
                                .iter()
                                .map(Track::resolved_cover_url)
                                .filter(|url| !url.is_empty())
                                .collect::<Vec<_>>();
                            self.prefetch_covers(covers);
                        } else {
                            self.search_result = result;
                            let covers = self
                                .search_result
                                .tracks
                                .iter()
                                .map(Track::resolved_cover_url)
                                .filter(|url| !url.is_empty())
                                .collect::<Vec<_>>();
                            self.prefetch_covers(covers);
                        }
                        self.error_message = None;
                    }
                    Err(error) => {
                        if page <= 1 {
                            self.search_result = SearchResult::default();
                        }
                        self.error_message = Some(error.message);
                    }
                }
            }
            AppEvent::PlayReady {
                generation,
                track,
                result,
            } => {
                if generation != self.playback_generation {
                    return;
                }
                self.loading_mid = None;
                match result {
                    Ok(resolved) => {
                        self.error_message = None;
                        self.current_track = Some(track.clone());
                        self.duration_ms = track.duration_secs as u64 * 1000;
                        self.position_ms = 0;
                        self.seeking_progress = false;
                        self.is_preview = resolved.preview;
                        self.quality = resolved.quality;
                        self.playing_from_cache = resolved.from_cache;
                        self.is_playing = true;
                        self.remember_recent(track.clone());
                        self.current_audio_path = Some(resolved.path.clone());
                        self.audio.send(AudioCommand::PlayFile(resolved.path));
                        let cover = track.resolved_cover_url();
                        if !cover.is_empty() {
                            self.prefetch_covers(vec![cover]);
                        }
                        self.load_lyrics(&track.mid);
                    }
                    Err(error) => {
                        self.is_playing = false;
                        self.playing_from_cache = false;
                        let needs_login = error.needs_login;
                        self.error_message = Some(error.message);
                        if needs_login {
                            if self
                                .services
                                .client
                                .session()
                                .is_some_and(|session| session.can_refresh())
                            {
                                self.trigger_session_refresh();
                                self.error_message =
                                    Some("登录凭证已过期，正在自动续期，请稍后重试。".into());
                            } else if !self.login_visible {
                                self.open_wechat_login(cx);
                            }
                        }
                    }
                }
            }
            AppEvent::DailyLoaded {
                generation,
                day,
                result,
            } => {
                if generation != self.daily_generation {
                    return;
                }
                self.loading_daily = false;
                match result {
                    Ok(tracks) => {
                        let covers = tracks
                            .iter()
                            .map(Track::resolved_cover_url)
                            .filter(|url| !url.is_empty())
                            .collect::<Vec<_>>();
                        self.daily_tracks = tracks;
                        self.daily_loaded_day = Some(day);
                        self.error_message = None;
                        self.prefetch_covers(covers);
                    }
                    Err(error) => {
                        self.error_message = Some(error.message);
                    }
                }
            }
            AppEvent::AlbumLoaded { generation, result } => {
                if !matches!(
                    &self.page,
                    Page::Album(state) if state.generation == generation
                ) {
                    return;
                }
                match result {
                    Ok((detail, tracks)) => {
                        let mut covers = Vec::with_capacity(tracks.len() + 1);
                        if !detail.cover_url.is_empty() {
                            covers.push(detail.cover_url.clone());
                        }
                        covers.extend(
                            tracks
                                .iter()
                                .map(Track::resolved_cover_url)
                                .filter(|url| !url.is_empty()),
                        );
                        if let Page::Album(state) = &mut self.page {
                            state.total = detail.total_songs.max(tracks.len());
                            state.detail = detail;
                            state.tracks = tracks;
                            state.loading = false;
                        }
                        self.error_message = None;
                        self.prefetch_covers(covers);
                    }
                    Err(error) => {
                        if let Page::Album(state) = &mut self.page {
                            state.loading = false;
                        }
                        self.error_message = Some(error.message);
                    }
                }
            }
            AppEvent::ArtistLoaded { generation, result } => {
                if !matches!(
                    &self.page,
                    Page::Artist(state) if state.generation == generation
                ) {
                    return;
                }
                match result {
                    Ok((mut detail, page)) => {
                        detail.total_songs = page.total;
                        let mut covers = Vec::with_capacity(page.tracks.len() + 1);
                        if !detail.avatar_url.is_empty() {
                            covers.push(detail.avatar_url.clone());
                        }
                        covers.extend(
                            page.tracks
                                .iter()
                                .map(Track::resolved_cover_url)
                                .filter(|url| !url.is_empty()),
                        );
                        if let Page::Artist(state) = &mut self.page {
                            state.detail = detail;
                            state.tracks = page.tracks;
                            state.total = page.total;
                            state.page = page.page;
                            state.has_more = page.has_more;
                            state.loading = false;
                            state.loading_more = false;
                        }
                        self.error_message = None;
                        self.prefetch_covers(covers);
                    }
                    Err(error) => {
                        if let Page::Artist(state) = &mut self.page {
                            state.loading = false;
                            state.loading_more = false;
                        }
                        self.error_message = Some(error.message);
                    }
                }
            }
            AppEvent::ArtistSongsLoaded {
                generation,
                play_after,
                result,
            } => {
                if !matches!(
                    &self.page,
                    Page::Artist(state) if state.generation == generation
                ) {
                    return;
                }
                match result {
                    Ok(page) => {
                        let added = if let Page::Artist(state) = &mut self.page {
                            let added = merge_tracks(&mut state.tracks, page.tracks);
                            state.total = page.total.max(state.tracks.len());
                            state.page = page.page.max(state.page);
                            state.has_more = page.has_more;
                            state.loading_more = false;
                            added
                        } else {
                            Vec::new()
                        };
                        let covers = added
                            .iter()
                            .map(Track::resolved_cover_url)
                            .filter(|url| !url.is_empty())
                            .collect::<Vec<_>>();
                        self.error_message = None;
                        self.prefetch_covers(covers);
                        if play_after {
                            self.play_artist_all_loaded(cx);
                        }
                    }
                    Err(error) => {
                        if let Page::Artist(state) = &mut self.page {
                            state.loading_more = false;
                        }
                        self.error_message = Some(error.message);
                    }
                }
            }
            AppEvent::CacheLoaded { generation, result } => {
                if generation != self.cache_generation {
                    return;
                }
                self.cache_loading = false;
                match result {
                    Ok(snapshot) => {
                        self.cache_snapshot = snapshot;
                        self.error_message = None;
                    }
                    Err(error) => {
                        self.error_message = Some(error.message);
                    }
                }
            }
            AppEvent::CacheDownloadFinished { mid, result } => {
                self.cache_downloading.remove(&mid);
                match result {
                    Ok(update) => {
                        self.cache_generation = self.cache_generation.wrapping_add(1);
                        self.cache_loading = false;
                        self.cache_snapshot = update.snapshot;
                        self.cache_notice = update.notice;
                        self.error_message = None;
                    }
                    Err(error) => {
                        self.error_message = Some(error.message);
                    }
                }
            }
            AppEvent::CacheChanged { result } => match result {
                Ok(update) => {
                    self.cache_generation = self.cache_generation.wrapping_add(1);
                    self.cache_loading = false;
                    self.cache_snapshot = update.snapshot;
                    self.cache_notice = update.notice;
                    self.error_message = None;
                }
                Err(error) => {
                    self.error_message = Some(error.message);
                }
            },
            AppEvent::LyricsLoaded { mid, result } => {
                if self.lyrics_mid.as_deref() != Some(&mid) {
                    return;
                }
                match result {
                    Ok(lyrics) => {
                        self.lyrics = parse_lrc(&lyrics.lrc, &lyrics.translation);
                        self.lyrics_error = None;
                    }
                    Err(error) => {
                        self.lyrics.clear();
                        self.lyrics_error = Some(error.message);
                    }
                }
            }
            AppEvent::QrReady { generation, path } => {
                if generation != self.login_generation.load(Ordering::SeqCst) {
                    return;
                }
                self.qr_path = Some(path);
                self.login_state = LoginState::Waiting;
            }
            AppEvent::QrSignal { generation, signal } => {
                if generation != self.login_generation.load(Ordering::SeqCst) {
                    return;
                }
                self.login_state = match signal {
                    QrSignal::Scanned => LoginState::Scanned,
                    QrSignal::Exchanging => LoginState::Exchanging,
                    QrSignal::Expired => LoginState::Expired,
                    QrSignal::Cancelled => LoginState::Cancelled,
                    QrSignal::Failed(error) => LoginState::Failed(error.message),
                };
            }
            AppEvent::QrConfirmed {
                generation,
                session,
            } => {
                if generation != self.login_generation.load(Ordering::SeqCst) {
                    return;
                }
                let _ = self.services.session_store.save(&session);
                self.services.client.set_session(Some(session.clone()));
                self.account = Some(account_profile_from_session(&session));
                self.login_visible = false;
                self.login_state = LoginState::Idle;
                self.qr_path = None;
                self.error_message = None;
                self.load_account_data();
                if self.page == Page::Daily {
                    self.load_daily_recommendations(cx);
                }
            }
            AppEvent::AccountLoaded { profile, playlists } => {
                match profile {
                    Ok(profile) => {
                        if let Some(updated) = self.services.client.update_session(|session| {
                            if !profile.musicid.is_empty() && session.musicid != profile.musicid {
                                return;
                            }
                            if !profile.nickname.is_empty() {
                                session.nickname = profile.nickname.clone();
                            }
                            if !profile.avatar_url.is_empty() {
                                session.avatar_url = profile.avatar_url.clone();
                            }
                        }) {
                            let _ = self.services.session_store.save(&updated);
                        }
                        self.account = Some(profile);
                    }
                    Err(error) => {
                        if error.needs_login && self.account.is_some() {
                            self.error_message = Some(error.message);
                        }
                    }
                }
                match playlists {
                    Ok(playlists) => {
                        let covers = playlists
                            .iter()
                            .map(|playlist| playlist.cover_url.clone())
                            .filter(|url| !url.is_empty())
                            .collect::<Vec<_>>();
                        self.playlists = playlists;
                        self.prefetch_covers(covers);
                    }
                    Err(error) => {
                        if error.needs_login {
                            self.error_message = Some(error.message);
                        }
                    }
                }
            }
            AppEvent::PlaylistLoaded { name, result } => {
                if self.selected_playlist_name.as_deref() != Some(name.as_str()) {
                    return;
                }
                self.loading_playlist = false;
                match result {
                    Ok(tracks) => {
                        let covers = tracks
                            .iter()
                            .map(Track::resolved_cover_url)
                            .filter(|url| !url.is_empty())
                            .collect::<Vec<_>>();
                        self.playlist_tracks = tracks;
                        self.error_message = None;
                        self.prefetch_covers(covers);
                    }
                    Err(error) => {
                        self.playlist_tracks.clear();
                        self.error_message = Some(error.message);
                    }
                }
            }
            AppEvent::CoverCached { url, path } => {
                if let Some(path) = path {
                    self.cover_paths.insert(url, path);
                }
            }
            AppEvent::SessionReady => {
                if self.services.client.is_logged_in() {
                    self.load_account_data();
                }
            }
            AppEvent::SessionRefreshed { session } => {
                if let Some(account) = self.account.as_mut() {
                    if account.musicid != session.musicid {
                        return;
                    }
                    if !session.nickname.is_empty() {
                        account.nickname = session.nickname.clone();
                    }
                    if !session.avatar_url.is_empty() {
                        account.avatar_url = session.avatar_url.clone();
                    }
                }
                self.error_message = None;
                tracing::info!("QQ Music session renewed automatically");
            }
            AppEvent::SessionRefreshFailed { error } => {
                let UiError {
                    message,
                    needs_login,
                } = error;
                self.error_message = Some(message);
                if needs_login && !self.login_visible {
                    self.open_wechat_login(cx);
                }
            }
            AppEvent::Audio(event) => match event {
                AudioEvent::Started { duration_ms } => {
                    self.is_playing = true;
                    if duration_ms > 0 {
                        self.duration_ms = duration_ms;
                    }
                }
                AudioEvent::Progress {
                    position_ms,
                    duration_ms,
                } => {
                    if duration_ms > 0 {
                        self.duration_ms = duration_ms;
                    }
                    if !self.seeking_progress {
                        self.position_ms = position_ms;
                    }
                }
                AudioEvent::Paused => self.is_playing = false,
                AudioEvent::Resumed => self.is_playing = true,
                AudioEvent::Stopped => {
                    self.is_playing = false;
                    self.playing_from_cache = false;
                    self.seeking_progress = false;
                    self.current_audio_path = None;
                    self.position_ms = 0;
                }
                AudioEvent::Ended => {
                    self.is_playing = false;
                    self.seeking_progress = false;
                    match self.playback_mode {
                        PlaybackMode::RepeatOne => {
                            if let Some(path) = self.current_audio_path.clone() {
                                self.position_ms = 0;
                                self.is_playing = true;
                                self.audio.send(AudioCommand::PlayFile(path));
                                return;
                            }
                            if let Some(track) = self.queue.get(self.queue_index).cloned() {
                                self.resolve_and_play(track, cx);
                                return;
                            }
                        }
                        PlaybackMode::Shuffle => {
                            self.play_shuffled_next(cx);
                            return;
                        }
                        PlaybackMode::Sequential => {
                            if let Some(next) = automatic_next_index(
                                PlaybackMode::Sequential,
                                self.queue_index,
                                self.queue.len(),
                                0,
                            ) {
                                self.play_queue_index(next, cx);
                                return;
                            }
                        }
                    }
                }
                AudioEvent::Error(error) => {
                    self.is_playing = false;
                    self.seeking_progress = false;
                    self.error_message = Some(error);
                }
                AudioEvent::Unavailable(error) => {
                    self.is_playing = false;
                    self.seeking_progress = false;
                    self.audio_unavailable = Some(error);
                }
            },
        }
        cx.notify();
    }
    pub(super) fn start_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search_query.trim().to_string();
        if query.is_empty() {
            self.error_message = Some("请输入要搜索的歌曲、歌手或专辑。".into());
            cx.notify();
            return;
        }
        if self.searching && self.active_search_query == query {
            return;
        }
        self.record_search_history(&query);
        self.search_generation = self.search_generation.wrapping_add(1);
        let generation = self.search_generation;
        self.active_search_query = query.clone();
        self.page = Page::Search;
        self.searching = true;
        self.searching_more = false;
        self.has_searched = true;
        self.error_message = None;
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = client
                .search(&query, 1, SEARCH_PAGE_SIZE)
                .await
                .map_err(UiError::from);
            let _ = tx
                .send(AppEvent::SearchFinished {
                    generation,
                    page: 1,
                    result,
                })
                .await;
        });
        cx.notify();
    }
    pub(super) fn load_more_search(&mut self, cx: &mut Context<Self>) {
        if self.searching || self.searching_more || !self.search_result.has_more {
            return;
        }
        let query = self.active_search_query.clone();
        if query.is_empty() {
            return;
        }
        let page = self.search_result.page.saturating_add(1).max(1);
        let generation = self.search_generation;
        self.searching_more = true;
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = client
                .search(&query, page, SEARCH_PAGE_SIZE)
                .await
                .map_err(UiError::from);
            let _ = tx
                .send(AppEvent::SearchFinished {
                    generation,
                    page,
                    result,
                })
                .await;
        });
        cx.notify();
    }
    fn record_search_history(&mut self, query: &str) {
        if update_search_history(&mut self.search_history, query) {
            self.persist_user_history();
        }
    }
    pub(super) fn clear_search_history(&mut self, cx: &mut Context<Self>) {
        self.search_history.clear();
        self.persist_user_history();
        cx.notify();
    }
    pub(super) fn search_example(
        &mut self,
        query: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_for_query(query.to_string(), window, cx);
    }
    pub(super) fn search_from_history(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_for_query(query, window, cx);
    }
    fn search_for_query(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        self.search_query = query.clone();
        if let Some(search_input) = self.search_input.as_ref() {
            search_input.update(cx, |input, cx| {
                input.set_value(&query, window, cx);
            });
        }
        self.start_search(cx);
    }
    pub(super) fn remember_recent(&mut self, track: Track) {
        self.recent_tracks.retain(|item| item.mid != track.mid);
        self.recent_tracks.insert(0, track);
        self.recent_tracks
            .truncate(crate::user_history::RECENT_TRACK_LIMIT);
        self.persist_user_history();
    }
    fn persist_user_history(&self) {
        self.user_history_persistence
            .set(crate::user_history::UserHistory {
                recent_tracks: self.recent_tracks.clone(),
                search_history: self.search_history.clone(),
            });
        self.user_history_persistence
            .save_latest(&self.services.runtime);
    }
    pub(super) fn toggle_right_panel(&mut self, tab: RightPanelTab, cx: &mut Context<Self>) {
        if self.right_panel_open && self.right_panel_tab == tab {
            self.right_panel_open = false;
        } else {
            self.right_panel_open = true;
            self.right_panel_tab = tab;
        }
        cx.notify();
    }
    pub(super) fn open_right_panel(&mut self, tab: RightPanelTab, cx: &mut Context<Self>) {
        self.right_panel_open = true;
        self.right_panel_tab = tab;
        cx.notify();
    }
    pub(super) fn close_right_panel(&mut self, cx: &mut Context<Self>) {
        self.right_panel_open = false;
        cx.notify();
    }
    pub(super) fn play_recent_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.recent_tracks.get(index).cloned() else {
            return;
        };
        self.queue = self.recent_tracks.clone();
        self.queue_index = index;
        self.shuffle_history.clear();
        self.resolve_and_play(track, cx);
    }
    pub(super) fn play_search_all(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.search_result.tracks.first().cloned() else {
            return;
        };
        self.queue = self.search_result.tracks.clone();
        self.queue_index = 0;
        self.shuffle_history.clear();
        self.resolve_and_play(first, cx);
    }
    pub(super) fn play_playlist_all(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.playlist_tracks.first().cloned() else {
            return;
        };
        self.queue = self.playlist_tracks.clone();
        self.queue_index = 0;
        self.shuffle_history.clear();
        self.resolve_and_play(first, cx);
    }
    pub(super) fn play_search_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.search_result.tracks.get(index).cloned() else {
            return;
        };
        self.queue = self.search_result.tracks.clone();
        self.queue_index = index;
        self.shuffle_history.clear();
        self.resolve_and_play(track, cx);
    }
    pub(super) fn play_playlist_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.playlist_tracks.get(index).cloned() else {
            return;
        };
        self.queue = self.playlist_tracks.clone();
        self.queue_index = index;
        self.shuffle_history.clear();
        self.resolve_and_play(track, cx);
    }
    pub(super) fn play_daily_all(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.daily_tracks.first().cloned() else {
            return;
        };
        self.queue = self.daily_tracks.clone();
        self.queue_index = 0;
        self.shuffle_history.clear();
        self.resolve_and_play(first, cx);
    }
    pub(super) fn play_daily_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.daily_tracks.get(index).cloned() else {
            return;
        };
        self.queue = self.daily_tracks.clone();
        self.queue_index = index;
        self.shuffle_history.clear();
        self.resolve_and_play(track, cx);
    }
    pub(super) fn open_album(
        &mut self,
        album: Album,
        artists: Vec<Artist>,
        cx: &mut Context<Self>,
    ) {
        let album_mid = album.mid.trim().to_string();
        if album_mid.is_empty()
            || matches!(
                &self.page,
                Page::Album(state) if state.album_mid == album_mid
            )
        {
            return;
        }
        self.detail_generation = self.detail_generation.wrapping_add(1);
        let generation = self.detail_generation;
        let cover_url = if album.cover_url.is_empty() {
            album_cover_url(&album_mid)
        } else {
            album.cover_url.clone()
        };
        let detail = AlbumDetail {
            mid: album_mid.clone(),
            name: if album.name.is_empty() {
                "未知专辑".into()
            } else {
                album.name
            },
            artists,
            cover_url,
            ..AlbumDetail::default()
        };
        let state = AlbumViewState {
            album_mid: album_mid.clone(),
            detail,
            tracks: Vec::new(),
            total: 0,
            loading: true,
            generation,
        };
        let previous = std::mem::replace(&mut self.page, Page::Album(state));
        self.nav_history.push(previous);
        self.error_message = None;
        self.spawn_album_load(album_mid, generation);
        cx.notify();
    }
    pub(super) fn open_artist(&mut self, artist: Artist, cx: &mut Context<Self>) {
        let singer_mid = artist.mid.trim().to_string();
        if singer_mid.is_empty()
            || matches!(
                &self.page,
                Page::Artist(state) if state.singer_mid == singer_mid
            )
        {
            return;
        }
        self.detail_generation = self.detail_generation.wrapping_add(1);
        let generation = self.detail_generation;
        let detail = SingerDetail {
            mid: singer_mid.clone(),
            name: if artist.name.is_empty() {
                "未知歌手".into()
            } else {
                artist.name
            },
            ..SingerDetail::default()
        };
        let state = ArtistViewState {
            singer_mid: singer_mid.clone(),
            detail,
            tracks: Vec::new(),
            total: 0,
            page: 0,
            has_more: false,
            loading: true,
            loading_more: false,
            generation,
        };
        let previous = std::mem::replace(&mut self.page, Page::Artist(state));
        self.nav_history.push(previous);
        self.error_message = None;
        self.spawn_artist_load(singer_mid, generation);
        cx.notify();
    }
    fn spawn_album_load(&self, album_mid: String, generation: u64) {
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let (detail, tracks) = tokio::join!(
                client.album_detail(&album_mid),
                client.album_tracks(&album_mid),
            );
            let result = match (detail, tracks) {
                (Ok(detail), Ok(tracks)) => Ok((detail, tracks)),
                (Err(error), _) | (_, Err(error)) => Err(UiError::from(error)),
            };
            let _ = tx.send(AppEvent::AlbumLoaded { generation, result }).await;
        });
    }
    fn spawn_artist_load(&self, singer_mid: String, generation: u64) {
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let (detail, songs) = tokio::join!(
                client.singer_detail(&singer_mid),
                client.singer_songs(&singer_mid, 1, ARTIST_PAGE_SIZE),
            );
            let result = match (detail, songs) {
                (Ok(detail), Ok(songs)) => Ok((detail, songs)),
                (Err(error), _) | (_, Err(error)) => Err(UiError::from(error)),
            };
            let _ = tx.send(AppEvent::ArtistLoaded { generation, result }).await;
        });
    }
    pub(super) fn reload_current_detail(&mut self, cx: &mut Context<Self>) {
        self.detail_generation = self.detail_generation.wrapping_add(1);
        let generation = self.detail_generation;
        let load = match &mut self.page {
            Page::Album(state) => {
                state.generation = generation;
                state.loading = true;
                state.tracks.clear();
                state.total = 0;
                Some((true, state.album_mid.clone()))
            }
            Page::Artist(state) => {
                state.generation = generation;
                state.loading = true;
                state.loading_more = false;
                state.tracks.clear();
                state.total = 0;
                state.page = 0;
                state.has_more = false;
                state.detail.total_songs = 0;
                Some((false, state.singer_mid.clone()))
            }
            _ => None,
        };
        match load {
            Some((true, album_mid)) => self.spawn_album_load(album_mid, generation),
            Some((false, singer_mid)) => self.spawn_artist_load(singer_mid, generation),
            None => return,
        }
        self.error_message = None;
        cx.notify();
    }
    pub(super) fn go_back(&mut self, cx: &mut Context<Self>) {
        self.page = self.nav_history.pop().unwrap_or(Page::Search);
        self.error_message = None;
        cx.notify();
    }
    pub(super) fn play_album_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let (tracks, track) = match &self.page {
            Page::Album(state) => {
                let Some(track) = state.tracks.get(index).cloned() else {
                    return;
                };
                (state.tracks.clone(), track)
            }
            _ => return,
        };
        self.queue = tracks;
        self.queue_index = index;
        self.shuffle_history.clear();
        self.resolve_and_play(track, cx);
    }
    pub(super) fn play_album_all(&mut self, cx: &mut Context<Self>) {
        let (tracks, first) = match &self.page {
            Page::Album(state) => {
                let Some(first) = state.tracks.first().cloned() else {
                    return;
                };
                (state.tracks.clone(), first)
            }
            _ => return,
        };
        self.queue = tracks;
        self.queue_index = 0;
        self.shuffle_history.clear();
        self.resolve_and_play(first, cx);
    }
    pub(super) fn play_artist_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let (tracks, track) = match &self.page {
            Page::Artist(state) => {
                let Some(track) = state.tracks.get(index).cloned() else {
                    return;
                };
                (state.tracks.clone(), track)
            }
            _ => return,
        };
        self.queue = tracks;
        self.queue_index = index;
        self.shuffle_history.clear();
        self.resolve_and_play(track, cx);
    }
    pub(super) fn play_artist_all(&mut self, cx: &mut Context<Self>) {
        let needs_more = match &self.page {
            Page::Artist(state) if !state.loading_more && state.has_more => true,
            Page::Artist(state) if !state.loading_more => false,
            _ => return,
        };
        if needs_more {
            self.load_artist_songs(true, true, cx);
        } else {
            self.play_artist_all_loaded(cx);
        }
    }
    fn play_artist_all_loaded(&mut self, cx: &mut Context<Self>) {
        let (tracks, first) = match &self.page {
            Page::Artist(state) => {
                let Some(first) = state.tracks.first().cloned() else {
                    return;
                };
                (state.tracks.clone(), first)
            }
            _ => return,
        };
        self.queue = tracks;
        self.queue_index = 0;
        self.shuffle_history.clear();
        self.resolve_and_play(first, cx);
    }
    pub(super) fn load_more_artist(&mut self, cx: &mut Context<Self>) {
        self.load_artist_songs(false, false, cx);
    }
    pub(super) fn load_all_artist(&mut self, cx: &mut Context<Self>) {
        self.load_artist_songs(true, false, cx);
    }
    fn load_artist_songs(&mut self, load_all: bool, play_after: bool, cx: &mut Context<Self>) {
        let (generation, singer_mid, start_page) = match &mut self.page {
            Page::Artist(state) if !state.loading && !state.loading_more && state.has_more => {
                state.loading_more = true;
                (
                    state.generation,
                    state.singer_mid.clone(),
                    state.page.saturating_add(1).max(1),
                )
            }
            _ => return,
        };
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = async {
                if load_all {
                    let mut combined = TrackPage {
                        tracks: Vec::new(),
                        total: 0,
                        page: start_page.saturating_sub(1),
                        has_more: true,
                    };
                    let mut next_page = start_page;
                    loop {
                        let page = client
                            .singer_songs(&singer_mid, next_page, ARTIST_PAGE_SIZE)
                            .await?;
                        combined.total = page.total;
                        combined.page = page.page.max(next_page);
                        combined.has_more = page.has_more;
                        let page_empty = page.tracks.is_empty();
                        combined.tracks.extend(page.tracks);
                        if !page.has_more || page_empty {
                            break;
                        }
                        let following = combined.page.saturating_add(1);
                        if following <= next_page {
                            break;
                        }
                        next_page = following;
                    }
                    Ok::<_, UiError>(combined)
                } else {
                    client
                        .singer_songs(&singer_mid, start_page, ARTIST_PAGE_SIZE)
                        .await
                        .map_err(UiError::from)
                }
            }
            .await;
            let _ = tx
                .send(AppEvent::ArtistSongsLoaded {
                    generation,
                    play_after,
                    result,
                })
                .await;
        });
        cx.notify();
    }
    pub(super) fn refresh_audio_cache(&mut self, cx: &mut Context<Self>) {
        if self.cache_loading {
            return;
        }
        self.cache_generation = self.cache_generation.wrapping_add(1);
        let generation = self.cache_generation;
        self.cache_loading = true;
        self.error_message = None;
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = audio_cache.refresh().await.map_err(UiError::from);
            let _ = tx.send(AppEvent::CacheLoaded { generation, result }).await;
        });
        cx.notify();
    }
    pub(super) fn cache_track(&mut self, track: Track, cx: &mut Context<Self>) {
        if track.mid.is_empty() || self.cache_downloading.contains(&track.mid) {
            return;
        }
        self.cache_downloading.insert(track.mid.clone());
        self.error_message = None;
        self.cache_notice = None;
        let mid = track.mid.clone();
        let client = self.services.client.clone();
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = async {
                let preferred_quality = if client.is_logged_in() {
                    Quality::High
                } else {
                    Quality::Standard
                };
                if let Some(cached) = audio_cache.lookup_exact(&track, preferred_quality).await? {
                    let snapshot = audio_cache
                        .set_pinned(&track.mid, cached.quality, true)
                        .await?;
                    return Ok::<_, UiError>(CacheUpdate {
                        snapshot,
                        notice: Some("已固定到本地缓存".into()),
                    });
                }

                let stream = client.stream_url(&track, preferred_quality).await?;
                client.download_stream(&track.mid, &stream).await?;
                let snapshot = audio_cache
                    .record_download(&track, stream.quality, stream.preview, true)
                    .await?;
                let notice = if stream.preview {
                    "已缓存试听片段".into()
                } else {
                    format!("已缓存：{}", track.title)
                };
                Ok(CacheUpdate {
                    snapshot,
                    notice: Some(notice),
                })
            }
            .await;
            let _ = tx
                .send(AppEvent::CacheDownloadFinished { mid, result })
                .await;
        });
        cx.notify();
    }
    pub(super) fn set_cache_limit(&mut self, limit: Option<u64>, cx: &mut Context<Self>) {
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = audio_cache
                .set_limit(limit)
                .await
                .map(|snapshot| CacheUpdate {
                    snapshot,
                    notice: Some(match limit {
                        Some(bytes) => format!("缓存上限已设为 {} MB", bytes / (1024 * 1024)),
                        None => "缓存上限已设为不限制".into(),
                    }),
                })
                .map_err(UiError::from);
            let _ = tx.send(AppEvent::CacheChanged { result }).await;
        });
        cx.notify();
    }
    pub(super) fn toggle_cache_pin(
        &mut self,
        mid: String,
        quality: Quality,
        pinned: bool,
        cx: &mut Context<Self>,
    ) {
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = audio_cache
                .set_pinned(&mid, quality, pinned)
                .await
                .map(|snapshot| CacheUpdate {
                    snapshot,
                    notice: Some(if pinned {
                        "已固定，不会被自动清理".into()
                    } else {
                        "已取消固定".into()
                    }),
                })
                .map_err(UiError::from);
            let _ = tx.send(AppEvent::CacheChanged { result }).await;
        });
        cx.notify();
    }
    pub(super) fn remove_cache_entry(
        &mut self,
        mid: String,
        quality: Quality,
        cx: &mut Context<Self>,
    ) {
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = audio_cache
                .remove(&mid, quality)
                .await
                .map(|snapshot| CacheUpdate {
                    snapshot,
                    notice: Some("已删除缓存文件".into()),
                })
                .map_err(UiError::from);
            let _ = tx.send(AppEvent::CacheChanged { result }).await;
        });
        cx.notify();
    }
    pub(super) fn clear_unpinned_cache(&mut self, cx: &mut Context<Self>) {
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = audio_cache
                .clear_unpinned()
                .await
                .map(|snapshot| CacheUpdate {
                    snapshot,
                    notice: Some("已清理未固定的缓存".into()),
                })
                .map_err(UiError::from);
            let _ = tx.send(AppEvent::CacheChanged { result }).await;
        });
        cx.notify();
    }
    pub(super) fn play_cache_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.cache_snapshot.entries.get(index).cloned() else {
            return;
        };
        let tracks = unique_cache_tracks(&self.cache_snapshot.entries);
        let queue_index = tracks
            .iter()
            .position(|track| track.mid == entry.track.mid)
            .unwrap_or(0);
        self.queue = tracks;
        self.queue_index = queue_index;
        self.shuffle_history.clear();
        let quality = entry.quality;
        self.resolve_and_play_inner(entry.track, Some(quality), cx);
    }
    pub(super) fn play_cache_all(&mut self, cx: &mut Context<Self>) {
        let Some(first_entry) = self.cache_snapshot.entries.first().cloned() else {
            return;
        };
        let tracks = unique_cache_tracks(&self.cache_snapshot.entries);
        self.queue = tracks;
        self.queue_index = 0;
        self.shuffle_history.clear();
        self.resolve_and_play_inner(first_entry.track, Some(first_entry.quality), cx);
    }
    pub(super) fn load_daily_if_needed(&mut self, cx: &mut Context<Self>) {
        if !self.services.client.is_logged_in() || self.loading_daily {
            return;
        }
        let day = current_china_day();
        if self.daily_loaded_day != Some(day) {
            self.load_daily_recommendations(cx);
        }
    }
    pub(super) fn load_daily_recommendations(&mut self, cx: &mut Context<Self>) {
        if self.loading_daily || !self.services.client.is_logged_in() {
            return;
        }
        let day = current_china_day();
        self.daily_generation = self.daily_generation.wrapping_add(1);
        let generation = self.daily_generation;
        self.loading_daily = true;
        self.error_message = None;
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = client.daily_recommendations().await.map_err(UiError::from);
            let _ = tx
                .send(AppEvent::DailyLoaded {
                    generation,
                    day,
                    result,
                })
                .await;
        });
        cx.notify();
    }
    pub(super) fn play_queue_index(&mut self, index: usize, cx: &mut Context<Self>) {
        self.play_queue_index_inner(index, true, cx);
    }
    fn play_queue_index_inner(
        &mut self,
        index: usize,
        clear_shuffle_history: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(track) = self.queue.get(index).cloned() else {
            return;
        };
        if clear_shuffle_history {
            self.shuffle_history.clear();
        }
        self.queue_index = index;
        self.resolve_and_play(track, cx);
    }
    pub(super) fn queue_play_next(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.queue.len() {
            return;
        }
        if is_active_queue_slot(
            index,
            self.queue_index,
            self.current_track.is_some(),
            self.loading_mid.is_some(),
        ) {
            return;
        }
        let track = self.queue.remove(index);
        if self.current_track.is_some() && index < self.queue_index {
            self.queue_index = self.queue_index.saturating_sub(1);
        }
        let insert_at = if self.current_track.is_some() {
            (self.queue_index + 1).min(self.queue.len())
        } else {
            0
        };
        self.queue.insert(insert_at, track);
        self.shuffle_history.clear();
        cx.notify();
    }
    pub(super) fn reorder_queue(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if !move_queue_item(&mut self.queue, from, to) {
            return;
        }
        self.queue_index = index_after_reorder(self.queue_index, from, to);
        self.shuffle_history.clear();
        cx.notify();
    }
    pub(super) fn remove_queue_track(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.queue.len() {
            return;
        }
        let was_current = is_active_queue_slot(
            index,
            self.queue_index,
            self.current_track.is_some(),
            self.loading_mid.is_some(),
        );
        self.queue.remove(index);
        self.shuffle_history.clear();
        if was_current {
            if index < self.queue.len() {
                self.queue_index = index;
                self.play_queue_index_inner(index, false, cx);
            } else {
                self.queue_index = self.queue.len().saturating_sub(1);
                self.stop_playback(cx);
            }
        } else {
            self.queue_index = index_after_remove(self.queue_index, index);
            cx.notify();
        }
    }
    pub(super) fn clear_queue(&mut self, cx: &mut Context<Self>) {
        self.queue.clear();
        self.queue_index = 0;
        self.shuffle_history.clear();
        self.stop_playback(cx);
    }
    fn stop_playback(&mut self, cx: &mut Context<Self>) {
        self.playback_generation = self.playback_generation.wrapping_add(1);
        self.loading_mid = None;
        self.audio.send(AudioCommand::Stop);
        self.current_track = None;
        self.current_audio_path = None;
        self.is_playing = false;
        self.playing_from_cache = false;
        self.position_ms = 0;
        self.duration_ms = 0;
        self.seeking_progress = false;
        self.lyrics_mid = None;
        self.lyrics.clear();
        self.lyrics_error = None;
        self.lyrics_scroll = ScrollHandle::new();
        self.lyrics_centered_line = None;
        cx.notify();
    }
    fn play_shuffled_next(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        let current = self.queue_index;
        let Some(next) = shuffled_next_index(current, self.queue.len(), shuffle_random()) else {
            return;
        };
        if next != current {
            self.shuffle_history.push(current);
        }
        self.play_queue_index_inner(next, false, cx);
    }
    fn play_shuffled_previous(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        while let Some(previous) = self.shuffle_history.pop() {
            if previous < self.queue.len() && previous != self.queue_index {
                self.play_queue_index_inner(previous, false, cx);
                return;
            }
        }
        let Some(previous) =
            shuffled_next_index(self.queue_index, self.queue.len(), shuffle_random())
        else {
            return;
        };
        self.play_queue_index_inner(previous, false, cx);
    }
    pub(crate) fn play_next(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        match self.playback_mode {
            PlaybackMode::Shuffle => self.play_shuffled_next(cx),
            PlaybackMode::Sequential | PlaybackMode::RepeatOne => {
                let next = (self.queue_index + 1) % self.queue.len();
                self.play_queue_index(next, cx);
            }
        }
    }
    pub(crate) fn play_previous(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        match self.playback_mode {
            PlaybackMode::Shuffle => self.play_shuffled_previous(cx),
            PlaybackMode::Sequential | PlaybackMode::RepeatOne => {
                let previous = if self.queue_index == 0 {
                    self.queue.len() - 1
                } else {
                    self.queue_index - 1
                };
                self.play_queue_index(previous, cx);
            }
        }
    }
    pub(super) fn cycle_playback_mode(&mut self, cx: &mut Context<Self>) {
        let next = self.playback_mode.next();
        self.playback_mode = next;
        self.playback_mode_persistence.set(next);
        self.playback_mode_persistence
            .save_latest(&self.services.runtime);
        self.shuffle_history.clear();
        cx.notify();
    }
    pub(super) fn resolve_and_play(&mut self, track: Track, cx: &mut Context<Self>) {
        self.resolve_and_play_inner(track, None, cx);
    }
    fn resolve_and_play_inner(
        &mut self,
        track: Track,
        preferred_cached_quality: Option<Quality>,
        cx: &mut Context<Self>,
    ) {
        if self.loading_mid.as_deref() == Some(track.mid.as_str()) {
            return;
        }
        self.playback_generation = self.playback_generation.wrapping_add(1);
        let generation = self.playback_generation;
        self.loading_mid = Some(track.mid.clone());
        self.error_message = None;
        let client = self.services.client.clone();
        let audio_cache = self.services.audio_cache.clone();
        let tx = self.events_tx.clone();
        let track_for_cache = track.clone();
        self.services.runtime.spawn(async move {
            let result = async {
                let preferred_quality = if client.is_logged_in() {
                    Quality::High
                } else {
                    Quality::Standard
                };
                let cached_quality = preferred_cached_quality.unwrap_or(preferred_quality);
                if let Some(cached) = audio_cache
                    .lookup_exact(&track_for_cache, cached_quality)
                    .await?
                {
                    return Ok::<_, UiError>(ResolvedAudio {
                        path: cached.path,
                        preview: cached.preview,
                        quality: cached.quality,
                        from_cache: true,
                    });
                }

                let stream_result = async {
                    let stream = client
                        .stream_url(&track_for_cache, preferred_quality)
                        .await?;
                    let path = client
                        .download_stream(&track_for_cache.mid, &stream)
                        .await?;
                    audio_cache
                        .record_download(&track_for_cache, stream.quality, stream.preview, false)
                        .await?;
                    Ok::<_, UiError>(ResolvedAudio {
                        path,
                        preview: stream.preview,
                        quality: stream.quality,
                        from_cache: false,
                    })
                }
                .await;

                match stream_result {
                    Ok(resolved) => Ok(resolved),
                    Err(network_error) => match audio_cache.lookup_any(&track_for_cache).await {
                        Ok(Some(cached)) => Ok(ResolvedAudio {
                            path: cached.path,
                            preview: cached.preview,
                            quality: cached.quality,
                            from_cache: true,
                        }),
                        Ok(None) => Err(network_error),
                        Err(cache_error) => Err(cache_error.into()),
                    },
                }
            }
            .await;
            let _ = tx
                .send(AppEvent::PlayReady {
                    generation,
                    track,
                    result,
                })
                .await;
        });
        cx.notify();
    }
    pub(crate) fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        if self.current_track.is_none() || self.loading_mid.is_some() {
            return;
        }
        self.audio.send(AudioCommand::Toggle);
        cx.notify();
    }
    pub(super) fn set_volume(
        &mut self,
        volume: f32,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.volume = volume.clamp(0.0, 1.0);
        if self.volume > 0.01 {
            self.volume_before_mute = self.volume;
        }
        self.audio.send(AudioCommand::SetVolume(self.volume));
        if let (Some(window), Some(volume_slider)) = (window, self.volume_slider.as_ref()) {
            volume_slider.update(cx, |slider, cx| {
                slider.set_value(self.volume * 100.0, window, cx);
            });
        }
        cx.notify();
    }
    pub(super) fn toggle_mute(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.volume > 0.01 {
            self.volume_before_mute = self.volume;
            self.set_volume(0.0, Some(window), cx);
        } else {
            let restore = self.volume_before_mute.max(0.25);
            self.set_volume(restore, Some(window), cx);
        }
    }
    pub(super) fn adjust_volume(
        &mut self,
        delta: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = (self.volume + delta).clamp(0.0, 1.0);
        self.set_volume(next, Some(window), cx);
    }
    pub(crate) fn prepare_for_quit(&self) {
        self.playback_mode_persistence
            .save_latest(&self.services.runtime);
        self.user_history_persistence
            .save_latest(&self.services.runtime);
        self.audio.send(AudioCommand::Stop);
        self.services.session_supervisor.stop();
    }

    fn preview_progress_seek(&mut self, seconds: f32, cx: &mut Context<Self>) {
        if self.current_track.is_none() || self.loading_mid.is_some() || self.duration_ms == 0 {
            return;
        }
        self.seeking_progress = true;
        self.position_ms = slider_seconds_to_ms(seconds, self.duration_ms);
        cx.notify();
    }

    fn commit_progress_seek(&mut self, seconds: f32, cx: &mut Context<Self>) {
        let target = slider_seconds_to_ms(seconds, self.duration_ms);
        self.seeking_progress = false;
        self.seek_to_ms(target, cx);
    }

    pub(super) fn seek_to_lyric(&mut self, timestamp_ms: u64, cx: &mut Context<Self>) {
        self.seek_to_ms(timestamp_ms, cx);
    }

    fn seek_to_ms(&mut self, requested_ms: u64, cx: &mut Context<Self>) {
        if self.current_track.is_none() || self.loading_mid.is_some() || self.duration_ms == 0 {
            return;
        }
        let target = requested_ms.min(self.duration_ms);
        self.position_ms = target;
        self.seeking_progress = false;
        self.lyrics_centered_line = None;
        self.audio.send(AudioCommand::SeekMs(target));
        cx.notify();
    }

    pub(super) fn load_lyrics(&mut self, mid: &str) {
        self.lyrics_mid = Some(mid.to_string());
        self.lyrics.clear();
        self.lyrics_error = None;
        self.lyrics_scroll = ScrollHandle::new();
        self.lyrics_centered_line = None;
        self.lyrics_scroll.set_offset(point(px(0.), px(0.)));
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        let mid = mid.to_string();
        self.services.runtime.spawn(async move {
            let result = client.lyrics(&mid).await.map_err(UiError::from);
            let _ = tx.send(AppEvent::LyricsLoaded { mid, result }).await;
        });
    }
    pub(super) fn trigger_session_refresh(&self) {
        self.services.session_supervisor.refresh_now();
    }

    pub(super) fn load_account_data(&self) {
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let (profile, playlists) =
                tokio::join!(client.fetch_user_profile(), client.user_playlists());
            let _ = tx
                .send(AppEvent::AccountLoaded {
                    profile: profile.map_err(UiError::from),
                    playlists: playlists.map_err(UiError::from),
                })
                .await;
        });
    }
    pub(crate) fn open_wechat_login(&mut self, cx: &mut Context<Self>) {
        let generation = self.login_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let generation_flag = self.login_generation.clone();
        self.login_visible = true;
        self.login_state = LoginState::Preparing;
        self.qr_path = None;
        self.error_message = None;

        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let qr = match client.create_wechat_qr().await {
                Ok(qr) => qr,
                Err(error) => {
                    let _ = tx
                        .send(AppEvent::QrSignal {
                            generation,
                            signal: QrSignal::Failed(UiError::from(error)),
                        })
                        .await;
                    return;
                }
            };
            let qr_dir = dirs::cache_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("qqmusic-rs")
                .join("qr");
            if tokio::fs::create_dir_all(&qr_dir).await.is_err() {
                let _ = tx
                    .send(AppEvent::QrSignal {
                        generation,
                        signal: QrSignal::Failed(UiError {
                            message: "无法创建二维码缓存目录。".into(),
                            needs_login: false,
                        }),
                    })
                    .await;
                return;
            }
            let path = qr_dir.join(format!("wechat-{generation}.jpg"));
            if let Err(error) = tokio::fs::write(&path, &qr.bytes).await {
                let _ = tx
                    .send(AppEvent::QrSignal {
                        generation,
                        signal: QrSignal::Failed(UiError {
                            message: format!("保存二维码失败：{error}"),
                            needs_login: false,
                        }),
                    })
                    .await;
                return;
            }
            if tx
                .send(AppEvent::QrReady { generation, path })
                .await
                .is_err()
            {
                return;
            }

            let mut scanned_reported = false;
            let mut last_status = None;
            while generation_flag.load(Ordering::SeqCst) == generation {
                match client.poll_wechat_qr(&qr.uuid, last_status).await {
                    Ok(QrPoll::Waiting) => {
                        tokio::time::sleep(Duration::from_millis(450)).await;
                    }
                    Ok(QrPoll::Scanned) => {
                        // WeChat expects last=404 on follow-up polls so the
                        // authorization can advance to 405 after confirmation.
                        last_status = Some(404);
                        if !scanned_reported {
                            scanned_reported = true;
                            let _ = tx
                                .send(AppEvent::QrSignal {
                                    generation,
                                    signal: QrSignal::Scanned,
                                })
                                .await;
                        }
                    }
                    Ok(QrPoll::Authorized(code)) => {
                        let _ = tx
                            .send(AppEvent::QrSignal {
                                generation,
                                signal: QrSignal::Exchanging,
                            })
                            .await;
                        match client.exchange_wechat_code(&code).await {
                            Ok(session) => {
                                let _ = tx
                                    .send(AppEvent::QrConfirmed {
                                        generation,
                                        session,
                                    })
                                    .await;
                            }
                            Err(error) => {
                                let _ = tx
                                    .send(AppEvent::QrSignal {
                                        generation,
                                        signal: QrSignal::Failed(UiError::from(error)),
                                    })
                                    .await;
                            }
                        }
                        break;
                    }
                    Ok(QrPoll::Expired) => {
                        let _ = tx
                            .send(AppEvent::QrSignal {
                                generation,
                                signal: QrSignal::Expired,
                            })
                            .await;
                        break;
                    }
                    Ok(QrPoll::Cancelled) => {
                        let _ = tx
                            .send(AppEvent::QrSignal {
                                generation,
                                signal: QrSignal::Cancelled,
                            })
                            .await;
                        break;
                    }
                    Err(error) => {
                        let _ = tx
                            .send(AppEvent::QrSignal {
                                generation,
                                signal: QrSignal::Failed(UiError::from(error)),
                            })
                            .await;
                        break;
                    }
                }
            }
        });
        cx.notify();
    }
    pub(super) fn close_login(&mut self, cx: &mut Context<Self>) {
        self.login_generation.fetch_add(1, Ordering::SeqCst);
        self.login_visible = false;
        self.login_state = LoginState::Idle;
        self.qr_path = None;
        cx.notify();
    }
    pub(super) fn logout(&mut self, cx: &mut Context<Self>) {
        self.login_generation.fetch_add(1, Ordering::SeqCst);
        self.services.client.set_session(None);
        let _ = self.services.session_store.clear();
        self.account = None;
        self.playlists.clear();
        self.selected_playlist_name = None;
        self.selected_playlist_cover = None;
        self.playlist_tracks.clear();
        self.daily_tracks.clear();
        self.daily_loaded_day = None;
        self.daily_generation = self.daily_generation.wrapping_add(1);
        self.loading_daily = false;
        self.page = Page::Search;
        self.nav_history.clear();
        cx.notify();
    }
    pub(super) fn load_playlist(&mut self, id: String, name: String, cx: &mut Context<Self>) {
        self.selected_playlist_cover = self
            .playlists
            .iter()
            .find(|playlist| playlist.id == id)
            .map(|playlist| playlist.cover_url.clone());
        self.selected_playlist_name = Some(name.clone());
        self.playlist_tracks.clear();
        self.loading_playlist = true;
        self.error_message = None;
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = client.playlist_tracks(&id).await.map_err(UiError::from);
            let _ = tx.send(AppEvent::PlaylistLoaded { name, result }).await;
        });
        cx.notify();
    }
    pub(super) fn prefetch_covers(&self, urls: Vec<String>) {
        let mut seen = HashSet::new();
        let urls = urls
            .into_iter()
            .filter(|url| !url.is_empty() && seen.insert(url.clone()))
            .collect::<Vec<_>>();
        if urls.is_empty() {
            return;
        }
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            for url in urls {
                if let Ok(path) = client.cache_image(&url).await {
                    let _ = tx
                        .send(AppEvent::CoverCached {
                            url,
                            path: Some(path),
                        })
                        .await;
                }
            }
        });
    }
}

fn current_china_day() -> u64 {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    (seconds + 8 * 60 * 60) / (24 * 60 * 60)
}

fn initial_search_state() -> (String, bool, bool) {
    (String::new(), false, false)
}

fn merge_search_page(current: &mut SearchResult, next: SearchResult, page: usize) -> Vec<Track> {
    let mut seen = current
        .tracks
        .iter()
        .map(|track| track.mid.clone())
        .collect::<HashSet<_>>();
    let added = next
        .tracks
        .into_iter()
        .filter(|track| seen.insert(track.mid.clone()))
        .collect::<Vec<_>>();
    current.tracks.extend(added.iter().cloned());
    current.total = next.total.max(current.tracks.len());
    current.page = next.page.max(page);
    current.has_more = next.has_more;
    added
}

fn merge_tracks(existing: &mut Vec<Track>, incoming: Vec<Track>) -> Vec<Track> {
    let mut seen = existing
        .iter()
        .filter(|track| !track.mid.is_empty())
        .map(|track| track.mid.clone())
        .collect::<HashSet<_>>();
    let mut added = Vec::new();
    for track in incoming {
        if track.mid.is_empty() || seen.insert(track.mid.clone()) {
            added.push(track.clone());
            existing.push(track);
        }
    }
    added
}

fn update_search_history(history: &mut Vec<String>, query: &str) -> bool {
    let query = query.trim();
    if query.is_empty() {
        return false;
    }
    history.retain(|existing| existing != query);
    history.insert(0, query.to_string());
    history.truncate(crate::user_history::SEARCH_HISTORY_LIMIT);
    true
}

fn move_queue_item<T>(items: &mut Vec<T>, from: usize, to: usize) -> bool {
    if from >= items.len() || to >= items.len() || from == to {
        return false;
    }
    let item = items.remove(from);
    items.insert(to.min(items.len()), item);
    true
}

fn index_after_reorder(current: usize, from: usize, to: usize) -> usize {
    if from == current {
        to
    } else if from < current && to >= current {
        current.saturating_sub(1)
    } else if from > current && to <= current {
        current.saturating_add(1)
    } else {
        current
    }
}

fn index_after_remove(current: usize, removed: usize) -> usize {
    if removed < current {
        current.saturating_sub(1)
    } else {
        current
    }
}

fn is_active_queue_slot(
    index: usize,
    queue_index: usize,
    has_current_track: bool,
    has_pending_play: bool,
) -> bool {
    index == queue_index && (has_current_track || has_pending_play)
}

fn unique_cache_tracks(entries: &[AudioCacheEntry]) -> Vec<Track> {
    let mut seen = HashSet::new();
    entries
        .iter()
        .filter(|entry| seen.insert(entry.track.mid.clone()))
        .map(|entry| entry.track.clone())
        .collect()
}

fn account_profile_from_session(session: &Session) -> AccountProfile {
    AccountProfile {
        musicid: session.musicid.clone(),
        nickname: if session.nickname.is_empty() {
            "QQ 音乐用户".into()
        } else {
            session.nickname.clone()
        },
        avatar_url: session.avatar_url.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_history::SEARCH_HISTORY_LIMIT;

    fn track(mid: &str) -> Track {
        Track {
            mid: mid.into(),
            title: mid.into(),
            ..Track::default()
        }
    }

    #[test]
    fn search_pages_append_without_duplicates() {
        let mut current = SearchResult {
            tracks: vec![track("a"), track("b")],
            total: 4,
            page: 1,
            has_more: true,
        };
        let next = SearchResult {
            tracks: vec![track("b"), track("c")],
            total: 4,
            page: 2,
            has_more: false,
        };

        let added = merge_search_page(&mut current, next, 2);
        assert_eq!(
            added.iter().map(|t| t.mid.as_str()).collect::<Vec<_>>(),
            vec!["c"]
        );
        assert_eq!(current.tracks.len(), 3);
        assert_eq!(current.page, 2);
        assert!(!current.has_more);
    }

    #[test]
    fn search_history_moves_existing_query_to_front_and_bounds() {
        let mut history = (0..SEARCH_HISTORY_LIMIT)
            .map(|index| format!("q{index}"))
            .collect::<Vec<_>>();
        assert!(update_search_history(&mut history, " q3 "));
        assert_eq!(history[0], "q3");
        assert_eq!(history.len(), SEARCH_HISTORY_LIMIT);
        assert!(!update_search_history(&mut history, "  "));
    }

    #[test]
    fn queue_reorder_tracks_current_index() {
        let mut queue = vec!["a", "b", "c", "d"];
        assert!(move_queue_item(&mut queue, 0, 2));
        assert_eq!(queue, vec!["b", "c", "a", "d"]);
        assert_eq!(index_after_reorder(2, 0, 2), 1);
        assert_eq!(index_after_reorder(0, 3, 0), 1);
        assert_eq!(index_after_reorder(1, 1, 3), 3);
    }

    #[test]
    fn queue_remove_adjusts_index_for_non_current_items() {
        assert_eq!(index_after_remove(3, 1), 2);
        assert_eq!(index_after_remove(1, 3), 1);
        assert_eq!(index_after_remove(0, 0), 0);
    }

    #[test]
    fn queue_treats_pending_playback_as_current_until_resolved() {
        assert!(is_active_queue_slot(1, 1, false, true));
        assert!(is_active_queue_slot(1, 1, true, false));
        assert!(!is_active_queue_slot(0, 1, false, true));
    }

    #[test]
    fn cache_play_all_deduplicates_qualities_by_mid() {
        let entries = vec![
            AudioCacheEntry {
                track: track("same"),
                quality: Quality::High,
                ..AudioCacheEntry::default()
            },
            AudioCacheEntry {
                track: track("same"),
                quality: Quality::Standard,
                ..AudioCacheEntry::default()
            },
            AudioCacheEntry {
                track: track("other"),
                quality: Quality::Standard,
                ..AudioCacheEntry::default()
            },
        ];
        let tracks = unique_cache_tracks(&entries);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].mid, "same");
        assert_eq!(tracks[1].mid, "other");
    }

    #[test]
    fn artist_pages_append_without_duplicate_mids() {
        let mut tracks = vec![track("a"), track("")];
        let added = merge_tracks(&mut tracks, vec![track("a"), track("b"), track("")]);
        assert_eq!(
            added
                .iter()
                .map(|item| item.mid.as_str())
                .collect::<Vec<_>>(),
            vec!["b", ""]
        );
        assert_eq!(
            tracks
                .iter()
                .map(|item| item.mid.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "", "b", ""]
        );
    }

    #[test]
    fn search_starts_empty_without_prefilled_query() {
        let (query, searching, has_searched) = initial_search_state();
        assert!(query.is_empty());
        assert!(!searching);
        assert!(!has_searched);
    }
}
