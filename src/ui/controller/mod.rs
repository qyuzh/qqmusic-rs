use super::player::slider_seconds_to_ms;
use super::*;
use crate::audio_cache::AudioCacheEntry;
use crate::gpui::{Context, ScrollHandle, Window, point, px};
use crate::playback::{PlaybackMode, QueueRemoval, shuffle_random};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};
use std::collections::HashSet;

use crate::session::Session;
use crate::window_layout::WindowLayout;

const SEARCH_PAGE_SIZE: usize = 30;
const ARTIST_PAGE_SIZE: usize = 50;

fn window_layout_from_bounds(bounds: crate::gpui::WindowBounds) -> Option<WindowLayout> {
    let size = bounds.get_bounds().size;
    WindowLayout::from_window_size(size.width.as_f32(), size.height.as_f32())
}

mod cache;
mod catalog;
mod events;
mod playback;
mod search;
mod session;

use session::account_profile_from_session;

impl QqMusicApp {
    pub(crate) fn new(
        services: Arc<AppServices>,
        playback_persistence: Arc<PlaybackPersistence>,
        user_history_persistence: Arc<UserHistoryPersistence>,
        cx: &mut Context<Self>,
    ) -> Self {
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

        let search_state = SearchState {
            history: history.search_history,
            ..SearchState::default()
        };
        let mut playback_state = PlaybackUiState::new(playback_persistence.current());
        playback_state.recent_tracks = history.recent_tracks;
        audio.send(AudioCommand::SetVolume(playback_state.volume));

        Self {
            services,
            events_tx,
            audio,
            window: WindowUiState {
                search_input: None,
                volume_slider: None,
                playback_slider: None,
                layout: WindowLayout::default(),
                subscriptions: Vec::new(),
                right_panel_open: true,
                right_panel_tab: RightPanelTab::Lyrics,
            },
            navigation: NavigationState::default(),
            detail_generation: 0,
            album_views: HashMap::new(),
            artist_views: HashMap::new(),
            search: search_state,
            library: LibraryState::default(),
            playback: playback_state,
            cache: CacheUiState::default(),
            lyrics: LyricsUiState::default(),
            session: SessionUiState {
                account,
                ..SessionUiState::default()
            },
            playback_persistence,
            user_history_persistence,
            error_message: None,
            _event_task: event_task,
            _audio_forward_task: audio_forward_task,
        }
    }
    pub(crate) fn bind_window(
        &mut self,
        window: &mut Window,
        window_layout: WindowLayout,
        cx: &mut Context<Self>,
    ) {
        self.window.layout = window_layout;
        self.capture_window_layout(window);

        let search_input = cx.new(|cx| {
            let input = InputState::new(window, cx).placeholder("搜索歌曲、歌手或专辑");
            if self.search.query.is_empty() {
                input
            } else {
                input.default_value(self.search.query.clone())
            }
        });
        let search_subscription = cx.subscribe(
            &search_input,
            |this: &mut Self, input, event: &InputEvent, cx| {
                this.search.query = input.read(cx).value().to_string();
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
                .default_value(self.playback.volume.clamp(0.0, 1.0) * 100.0)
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
        self.window.search_input = Some(search_input);
        self.window.volume_slider = Some(volume_slider);
        self.window.playback_slider = Some(playback_slider);
        self.window.subscriptions = vec![
            search_subscription,
            volume_subscription,
            playback_subscription,
            window_bounds_subscription,
        ];
    }

    pub(crate) fn window_layout(&self) -> WindowLayout {
        self.window.layout
    }

    fn capture_window_layout(&mut self, window: &Window) {
        if window.is_fullscreen() || window.is_maximized() {
            // Keep the last normal size while maximized/fullscreen.
            return;
        }

        // Persist the same platform bounds that WindowOptions accepts when
        // recreating the window. Inner bounds exclude the Linux client shadow
        // and would shave another inset off the size on every reopen.
        if let Some(layout) = window_layout_from_bounds(window.window_bounds()) {
            self.window.layout = layout;
        }
    }

    pub(super) fn toggle_right_panel(&mut self, tab: RightPanelTab, cx: &mut Context<Self>) {
        if self.window.right_panel_open && self.window.right_panel_tab == tab {
            self.window.right_panel_open = false;
        } else {
            self.window.right_panel_open = true;
            self.window.right_panel_tab = tab;
        }
        cx.notify();
    }
    pub(super) fn open_right_panel(&mut self, tab: RightPanelTab, cx: &mut Context<Self>) {
        self.window.right_panel_open = true;
        self.window.right_panel_tab = tab;
        cx.notify();
    }
    pub(super) fn close_right_panel(&mut self, cx: &mut Context<Self>) {
        self.window.right_panel_open = false;
        cx.notify();
    }
    pub(crate) fn prepare_for_quit(&self) {
        self.flush_playback_persistence();
        self.user_history_persistence
            .save_latest(&self.services.runtime);
        self.audio.send(AudioCommand::Stop);
        self.services.session_supervisor.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpui::{Bounds, WindowBounds, point, px, size};

    #[test]
    fn restored_window_bounds_round_trip_without_shrinking() {
        let expected = WindowLayout::default();
        let mut layout = expected;

        for _ in 0..10 {
            let bounds = WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(layout.width as f32), px(layout.height as f32)),
            ));
            layout = window_layout_from_bounds(bounds).expect("valid window bounds");
            assert_eq!(layout, expected);
        }
    }
}
