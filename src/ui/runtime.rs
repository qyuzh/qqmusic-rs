use std::sync::Arc;

use crate::app_services::AppServices;
use crate::audio::{AudioCommand, AudioEvent, AudioHandle, spawn_audio_service};
use crate::gpui::{App, AppContext as _, Entity, Task};
use crate::playback::PlaybackPersistence;
use crate::user_history::UserHistoryPersistence;
use futures_util::FutureExt as _;
use futures_util::select;

use super::{AppEvent, QqMusicApp, UiError};

/// Owns the audio handle and GPUI event task that connect the app to background work.
pub(crate) struct UiRuntime {
    audio: AudioHandle,
    event_task: Option<Task<()>>,
}

impl UiRuntime {
    /// Creates the UI entity and starts the event, audio and session bridges it needs.
    pub(crate) fn start(
        services: Arc<AppServices>,
        playback_persistence: Arc<PlaybackPersistence>,
        user_history_persistence: Arc<UserHistoryPersistence>,
        cx: &mut App,
    ) -> (Entity<QqMusicApp>, Self) {
        let (events_tx, events_rx) = async_channel::unbounded::<AppEvent>();
        let (audio_tx, audio_rx) = async_channel::unbounded::<AudioEvent>();
        let audio = spawn_audio_service(audio_tx);
        let app = cx.new(|_| {
            QqMusicApp::new(
                services.clone(),
                playback_persistence,
                user_history_persistence,
                events_tx.clone(),
                audio.clone(),
            )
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

        let event_app = app.clone();
        let event_task = cx.spawn(async move |cx| {
            let mut events_open = true;
            let mut audio_open = true;
            while events_open || audio_open {
                if !audio_open {
                    let Ok(event) = events_rx.recv().await else {
                        break;
                    };
                    cx.update(|cx| {
                        event_app.update(cx, |app, cx| app.handle_event(event, cx));
                    });
                    continue;
                }
                if !events_open {
                    let Ok(event) = audio_rx.recv().await else {
                        break;
                    };
                    cx.update(|cx| {
                        event_app.update(cx, |app, cx| app.handle_audio_event(event, cx));
                    });
                    continue;
                }

                select! {
                    event = events_rx.recv().fuse() => match event {
                        Ok(event) => cx.update(|cx| {
                            event_app.update(cx, |app, cx| app.handle_event(event, cx));
                        }),
                        Err(_) => events_open = false,
                    },
                    audio = audio_rx.recv().fuse() => match audio {
                        Ok(event) => cx.update(|cx| {
                            event_app.update(cx, |app, cx| app.handle_audio_event(event, cx));
                        }),
                        Err(_) => audio_open = false,
                    },
                }
            }
        });

        let audio_cache = services.audio_cache.clone();
        let cache_tx = events_tx.clone();
        services.runtime.spawn(async move {
            let result = audio_cache.refresh().await.map_err(UiError::from);
            let _ = cache_tx
                .send(AppEvent::CacheLoaded {
                    generation: 0,
                    result,
                })
                .await;
        });

        audio.send(AudioCommand::SetVolume(app.read(cx).playback.volume));

        (
            app,
            Self {
                audio,
                event_task: Some(event_task),
            },
        )
    }

    /// Stops audio playback and cancels the foreground event pump.
    pub(crate) fn shutdown(&mut self) {
        self.audio.send(AudioCommand::Stop);
        self.event_task.take();
    }
}
