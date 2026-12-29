use super::*;
use crate::gpui::{Context, Window};
use gpui_kit::component::input::InputState;
use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};

use crate::qqmusic::MusicClient;
use crate::session::SessionStore;

impl QqMusicApp {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .thread_name("qqmusic-worker")
                .build()
                .expect("create Tokio runtime"),
        );
        let session_store = SessionStore::default_location().unwrap_or_else(|_| {
            SessionStore::new(std::env::temp_dir().join("qqmusic-rs-session.json"))
        });
        let stored_session = session_store.load().ok().flatten();
        let client = MusicClient::new(stored_session.clone())
            .unwrap_or_else(|error| panic!("create QQ Music HTTP client: {error}"));
        let account = stored_session.as_ref().map(|session| AccountProfile {
            musicid: session.musicid.clone(),
            nickname: if session.nickname.is_empty() {
                "QQ 音乐用户".into()
            } else {
                session.nickname.clone()
            },
            avatar_url: session.avatar_url.clone(),
        });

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

        let event_task = cx.spawn(async move |this, cx| {
            while let Ok(event) = events_rx.recv().await {
                let result = this.update(cx, |app, cx| app.handle_event(event, cx));
                if result.is_err() {
                    break;
                }
            }
        });

        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("搜索歌曲、歌手或专辑")
                .default_value("周杰伦")
        });
        let search_subscription = cx.subscribe(
            &search_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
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
                .default_value(80.0)
        });
        let volume_subscription = cx.subscribe(
            &volume_slider,
            |this: &mut Self, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(SliderValue::Single(value)) = event {
                    this.set_volume(*value / 100.0, None, cx);
                }
            },
        );

        if let Some(session) = stored_session {
            let client = client.clone();
            let tx = events_tx.clone();
            let store = session_store.clone();
            runtime.spawn(async move {
                let mut active_session = Some(session);
                if let Some(session) = active_session.as_ref()
                    && session.can_refresh()
                    && session.is_expiring_within(3600)
                    && let Ok(Some(refreshed)) = client.refresh_session(session).await
                {
                    let _ = store.save(&refreshed);
                    client.set_session(Some(refreshed.clone()));
                    active_session = Some(refreshed);
                }
                let _ = active_session;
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

        {
            let client = client.clone();
            let store = session_store.clone();
            let tx = events_tx.clone();
            runtime.spawn(run_session_keeper(client, store, tx));
        }

        // Populate the first screen with a small public search so the app is
        // useful immediately after launch. This does not require credentials.
        {
            let client = client.clone();
            let tx = events_tx.clone();
            runtime.spawn(async move {
                let result = client.search("周杰伦", 1, 24).await.map_err(UiError::from);
                let _ = tx.send(AppEvent::SearchFinished(result)).await;
            });
        }

        Self {
            client,
            session_store,
            runtime,
            events_tx,
            audio,
            search_input,
            volume_slider,
            _subscriptions: vec![search_subscription, volume_subscription],
            _event_task: event_task,
            _audio_forward_task: audio_forward_task,
            page: Page::Search,
            right_panel_open: true,
            right_panel_tab: RightPanelTab::Lyrics,
            recent_tracks: Vec::new(),
            searching: true,
            has_searched: true,
            search_result: SearchResult::default(),
            error_message: None,
            account,
            playlists: Vec::new(),
            selected_playlist_name: None,
            selected_playlist_cover: None,
            playlist_tracks: Vec::new(),
            loading_playlist: false,
            queue: Vec::new(),
            queue_index: 0,
            current_track: None,
            loading_mid: None,
            is_playing: false,
            is_preview: false,
            volume: 0.8,
            volume_before_mute: 0.8,
            quality: Quality::Standard,
            position_ms: 0,
            duration_ms: 0,
            lyrics_mid: None,
            lyrics: Vec::new(),
            lyrics_error: None,
            audio_unavailable: None,
            cover_paths: HashMap::new(),
            login_visible: false,
            login_state: LoginState::Idle,
            qr_path: None,
            login_generation: Arc::new(AtomicU64::new(0)),
        }
    }
    pub(super) fn handle_event(&mut self, event: AppEvent, cx: &mut Context<Self>) {
        match event {
            AppEvent::SearchFinished(result) => {
                self.searching = false;
                self.has_searched = true;
                match result {
                    Ok(result) => {
                        self.search_result = result;
                        self.error_message = None;
                        let covers = self
                            .search_result
                            .tracks
                            .iter()
                            .map(Track::resolved_cover_url)
                            .filter(|url| !url.is_empty())
                            .collect::<Vec<_>>();
                        self.prefetch_covers(covers);
                    }
                    Err(error) => {
                        self.search_result = SearchResult::default();
                        self.error_message = Some(error.message);
                    }
                }
            }
            AppEvent::PlayReady { track, result } => {
                self.loading_mid = None;
                match result {
                    Ok(resolved) => {
                        self.error_message = None;
                        self.current_track = Some(track.clone());
                        self.duration_ms = track.duration_secs as u64 * 1000;
                        self.position_ms = 0;
                        self.is_preview = resolved.preview;
                        self.quality = resolved.quality;
                        self.is_playing = true;
                        self.remember_recent(track.clone());
                        self.audio.send(AudioCommand::PlayFile(resolved.path));
                        let cover = track.resolved_cover_url();
                        if !cover.is_empty() {
                            self.prefetch_covers(vec![cover]);
                        }
                        self.load_lyrics(&track.mid);
                    }
                    Err(error) => {
                        self.is_playing = false;
                        let needs_login = error.needs_login;
                        self.error_message = Some(error.message);
                        if needs_login {
                            if self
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
                let _ = self.session_store.save(&session);
                self.client.set_session(Some(session.clone()));
                self.account = Some(AccountProfile {
                    musicid: session.musicid.clone(),
                    nickname: if session.nickname.is_empty() {
                        "QQ 音乐用户".into()
                    } else {
                        session.nickname.clone()
                    },
                    avatar_url: session.avatar_url.clone(),
                });
                self.login_visible = false;
                self.login_state = LoginState::Idle;
                self.qr_path = None;
                self.error_message = None;
                self.load_account_data();
            }
            AppEvent::AccountLoaded { profile, playlists } => {
                match profile {
                    Ok(profile) => {
                        if let Some(session) = self.client.session() {
                            let mut updated = session;
                            if !profile.nickname.is_empty() {
                                updated.nickname = profile.nickname.clone();
                            }
                            if !profile.avatar_url.is_empty() {
                                updated.avatar_url = profile.avatar_url.clone();
                            }
                            self.client.set_session(Some(updated.clone()));
                            let _ = self.session_store.save(&updated);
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
            AppEvent::SessionRefreshed { session } => {
                if let Some(current) = self.client.session()
                    && current.musicid != session.musicid
                {
                    return;
                }
                self.client.set_session(Some(session.clone()));
                let _ = self.session_store.save(&session);
                if let Some(account) = self.account.as_mut() {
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
                    self.position_ms = position_ms;
                    if duration_ms > 0 {
                        self.duration_ms = duration_ms;
                    }
                }
                AudioEvent::Paused => self.is_playing = false,
                AudioEvent::Resumed => self.is_playing = true,
                AudioEvent::Stopped => {
                    self.is_playing = false;
                    self.position_ms = 0;
                }
                AudioEvent::Ended => {
                    self.is_playing = false;
                    if self.queue_index + 1 < self.queue.len() {
                        self.play_queue_index(self.queue_index + 1, cx);
                        return;
                    }
                }
                AudioEvent::Error(error) => {
                    self.is_playing = false;
                    self.error_message = Some(error);
                }
                AudioEvent::Unavailable(error) => {
                    self.is_playing = false;
                    self.audio_unavailable = Some(error);
                }
            },
        }
        cx.notify();
    }
    pub(super) fn start_search(&mut self, cx: &mut Context<Self>) {
        if self.searching {
            return;
        }
        let query = self.search_input.read(cx).value().trim().to_string();
        if query.is_empty() {
            self.error_message = Some("请输入要搜索的歌曲、歌手或专辑。".into());
            cx.notify();
            return;
        }
        self.page = Page::Search;
        self.searching = true;
        self.has_searched = true;
        self.error_message = None;
        let client = self.client.clone();
        let tx = self.events_tx.clone();
        self.runtime.spawn(async move {
            let result = client.search(&query, 1, 30).await.map_err(UiError::from);
            let _ = tx.send(AppEvent::SearchFinished(result)).await;
        });
        cx.notify();
    }
    pub(super) fn search_example(
        &mut self,
        query: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_input.update(cx, |input, cx| {
            input.set_value(query, window, cx);
        });
        self.searching = false;
        self.start_search(cx);
    }
    pub(super) fn remember_recent(&mut self, track: Track) {
        self.recent_tracks.retain(|item| item.mid != track.mid);
        self.recent_tracks.insert(0, track);
        self.recent_tracks.truncate(6);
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
        self.resolve_and_play(track, cx);
    }
    pub(super) fn play_search_all(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.search_result.tracks.first().cloned() else {
            return;
        };
        self.queue = self.search_result.tracks.clone();
        self.queue_index = 0;
        self.resolve_and_play(first, cx);
    }
    pub(super) fn play_playlist_all(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.playlist_tracks.first().cloned() else {
            return;
        };
        self.queue = self.playlist_tracks.clone();
        self.queue_index = 0;
        self.resolve_and_play(first, cx);
    }
    pub(super) fn play_search_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.search_result.tracks.get(index).cloned() else {
            return;
        };
        self.queue = self.search_result.tracks.clone();
        self.queue_index = index;
        self.resolve_and_play(track, cx);
    }
    pub(super) fn play_playlist_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.playlist_tracks.get(index).cloned() else {
            return;
        };
        self.queue = self.playlist_tracks.clone();
        self.queue_index = index;
        self.resolve_and_play(track, cx);
    }
    pub(super) fn play_queue_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.queue.get(index).cloned() else {
            return;
        };
        self.queue_index = index;
        self.resolve_and_play(track, cx);
    }
    pub(super) fn play_next(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        let next = (self.queue_index + 1) % self.queue.len();
        self.play_queue_index(next, cx);
    }
    pub(super) fn play_previous(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        let previous = if self.queue_index == 0 {
            self.queue.len() - 1
        } else {
            self.queue_index - 1
        };
        self.play_queue_index(previous, cx);
    }
    pub(super) fn resolve_and_play(&mut self, track: Track, cx: &mut Context<Self>) {
        if self.loading_mid.as_deref() == Some(track.mid.as_str()) {
            return;
        }
        self.loading_mid = Some(track.mid.clone());
        self.error_message = None;
        let client = self.client.clone();
        let tx = self.events_tx.clone();
        self.runtime.spawn(async move {
            let result = async {
                let preferred_quality = if client.is_logged_in() {
                    Quality::High
                } else {
                    Quality::Standard
                };
                let stream = client.stream_url(&track, preferred_quality).await?;
                let preview = stream.preview;
                let quality = stream.quality;
                let path = client.download_stream(&track.mid, &stream).await?;
                Ok::<ResolvedAudio, QqMusicError>(ResolvedAudio {
                    path,
                    preview,
                    quality,
                })
            }
            .await
            .map_err(UiError::from);
            let _ = tx.send(AppEvent::PlayReady { track, result }).await;
        });
        cx.notify();
    }
    pub(super) fn toggle_playback(&mut self, cx: &mut Context<Self>) {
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
        if let Some(window) = window {
            self.volume_slider.update(cx, |slider, cx| {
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
    pub(super) fn load_lyrics(&mut self, mid: &str) {
        self.lyrics_mid = Some(mid.to_string());
        self.lyrics.clear();
        self.lyrics_error = None;
        let client = self.client.clone();
        let tx = self.events_tx.clone();
        let mid = mid.to_string();
        self.runtime.spawn(async move {
            let result = client.lyrics(&mid).await.map_err(UiError::from);
            let _ = tx.send(AppEvent::LyricsLoaded { mid, result }).await;
        });
    }
    pub(super) fn trigger_session_refresh(&self) {
        let Some(session) = self.client.session() else {
            return;
        };
        if !session.can_refresh() {
            return;
        }
        let client = self.client.clone();
        let store = self.session_store.clone();
        let tx = self.events_tx.clone();
        self.runtime.spawn(async move {
            match client.refresh_session(&session).await {
                Ok(Some(next)) => {
                    let still_same = client.session().is_some_and(|current| {
                        current.musicid == session.musicid && current.musickey == session.musickey
                    });
                    if !still_same {
                        return;
                    }
                    client.set_session(Some(next.clone()));
                    let _ = store.save(&next);
                    let _ = tx.send(AppEvent::SessionRefreshed { session: next }).await;
                }
                Ok(None) => {
                    let _ = tx
                        .send(AppEvent::SessionRefreshFailed {
                            error: UiError {
                                message: "当前会话没有可用的刷新凭证，请重新扫码登录。".into(),
                                needs_login: true,
                            },
                        })
                        .await;
                }
                Err(error) => {
                    let _ = tx
                        .send(AppEvent::SessionRefreshFailed {
                            error: UiError::from(error),
                        })
                        .await;
                }
            }
        });
    }

    pub(super) fn load_account_data(&self) {
        let client = self.client.clone();
        let tx = self.events_tx.clone();
        self.runtime.spawn(async move {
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

        let client = self.client.clone();
        let tx = self.events_tx.clone();
        self.runtime.spawn(async move {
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
        self.client.set_session(None);
        let _ = self.session_store.clear();
        self.account = None;
        self.playlists.clear();
        self.selected_playlist_name = None;
        self.selected_playlist_cover = None;
        self.playlist_tracks.clear();
        self.page = Page::Search;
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
        let client = self.client.clone();
        let tx = self.events_tx.clone();
        self.runtime.spawn(async move {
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
        let client = self.client.clone();
        let tx = self.events_tx.clone();
        self.runtime.spawn(async move {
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

async fn run_session_keeper(
    client: MusicClient,
    store: SessionStore,
    events_tx: async_channel::Sender<AppEvent>,
) {
    let mut interval = tokio::time::interval(Duration::from_secs(300));
    let mut retry_after = tokio::time::Instant::now();
    let mut last_checked = tokio::time::Instant::now();

    loop {
        interval.tick().await;
        let now = tokio::time::Instant::now();
        if now < retry_after {
            continue;
        }
        let Some(session) = client.session() else {
            last_checked = now;
            continue;
        };
        if !session.can_refresh() {
            continue;
        }
        let due = match session.expires_at_ms {
            Some(_) => session.is_expiring_within(3600),
            None => last_checked.elapsed() >= Duration::from_secs(6 * 60 * 60),
        };
        if !due {
            continue;
        }

        last_checked = now;
        match client.refresh_session(&session).await {
            Ok(Some(next)) => {
                let still_same = client.session().is_some_and(|current| {
                    current.musicid == session.musicid && current.musickey == session.musickey
                });
                if !still_same {
                    continue;
                }
                client.set_session(Some(next.clone()));
                if let Err(error) = store.save(&next) {
                    tracing::warn!(error = %error, "failed to persist refreshed QQ Music session");
                }
                let _ = events_tx
                    .send(AppEvent::SessionRefreshed { session: next })
                    .await;
            }
            Ok(None) => {
                retry_after = now + Duration::from_secs(6 * 60 * 60);
            }
            Err(error) => {
                tracing::warn!(error = %error, "automatic QQ Music session refresh failed");
                retry_after = now + Duration::from_secs(30 * 60);
            }
        }
    }
}
