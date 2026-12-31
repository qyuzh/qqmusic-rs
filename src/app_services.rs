use std::sync::Arc;

use tokio::runtime::Runtime;

use crate::audio_cache::AudioCache;
use crate::qqmusic::MusicClient;
use crate::session::SessionStore;
use crate::session_supervisor::{SessionEvent, SessionSupervisor};

/// Application-wide services that outlive any GPUI window.
pub struct AppServices {
    pub runtime: Arc<Runtime>,
    pub client: MusicClient,
    pub audio_cache: AudioCache,
    pub session_store: SessionStore,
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
        let (session_supervisor, session_events) =
            SessionSupervisor::spawn(&runtime, client.clone(), session_store.clone());
        Self {
            runtime,
            client,
            audio_cache,
            session_store,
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
