use std::sync::Arc;

use tokio::runtime::Runtime;

use crate::audio_cache::AudioCache;
use crate::qqmusic::MusicClient;
use crate::session::SessionStore;
use crate::session_manager::SessionManager;
use crate::session_supervisor::{SessionEvent, SessionSupervisor};
use crate::track_audio::TrackAudioService;
use crate::wechat_login::WechatLoginService;

/// Application-wide services that outlive any GPUI window.
pub struct AppServices {
    pub runtime: Arc<Runtime>,
    pub client: MusicClient,
    pub audio_cache: AudioCache,
    pub track_audio: TrackAudioService,
    pub wechat_login: WechatLoginService,
    pub session_manager: SessionManager,
    pub session_supervisor: SessionSupervisor,
    pub session_events: async_channel::Receiver<SessionEvent>,
}

impl AppServices {
    pub fn new() -> Self {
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
        let client = MusicClient::new(stored_session)
            .unwrap_or_else(|error| panic!("create QQ Music HTTP client: {error}"));
        let audio_cache = AudioCache::default_location().unwrap_or_else(|_| {
            AudioCache::new(
                std::env::temp_dir().join("qqmusic-rs/audio"),
                std::env::temp_dir().join("qqmusic-rs-cache.json"),
            )
        });
        let track_audio = TrackAudioService::new(client.clone(), audio_cache.clone());
        let wechat_login = WechatLoginService::new(client.clone());
        let session_manager = SessionManager::new(client.clone(), session_store);
        let (session_supervisor, session_events) =
            SessionSupervisor::spawn(&runtime, session_manager.clone());
        Self {
            runtime,
            client,
            audio_cache,
            track_audio,
            wechat_login,
            session_manager,
            session_supervisor,
            session_events,
        }
    }
}

impl Default for AppServices {
    fn default() -> Self {
        Self::new()
    }
}
