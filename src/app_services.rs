use std::path::PathBuf;
use std::sync::Arc;

use thiserror::Error;
use tokio::runtime::Runtime;

use crate::audio_cache::AudioCache;
use crate::qqmusic::{MusicClient, QqMusicError};
use crate::session::SessionStore;
use crate::session_manager::SessionManager;
use crate::session_supervisor::{SessionEvent, SessionSupervisor};
use crate::track_audio::TrackAudioService;
use crate::wechat_login::WechatLoginService;

/// Explicit config and cache locations used to start process-wide services.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageLocations {
    pub session_file: PathBuf,
    pub audio_cache_dir: PathBuf,
    pub audio_cache_index: PathBuf,
}

impl StorageLocations {
    /// Builds standard paths under the supplied config and cache roots.
    pub fn new(config_root: impl Into<PathBuf>, cache_root: impl Into<PathBuf>) -> Self {
        let config_root = config_root.into();
        let cache_root = cache_root.into();
        let app_config = config_root.join("qqmusic-rs");
        let app_cache = cache_root.join("qqmusic-rs");
        Self {
            session_file: app_config.join("session.json"),
            audio_cache_dir: app_cache.join("audio"),
            audio_cache_index: app_config.join("cache.json"),
        }
    }

    /// Resolves the platform config and cache roots for the current user.
    pub fn resolve() -> Result<Self, StorageLocationError> {
        let config_root = dirs::config_dir().ok_or(StorageLocationError::NoConfigDirectory)?;
        let cache_root = dirs::cache_dir().ok_or(StorageLocationError::NoCacheDirectory)?;
        Ok(Self::new(config_root, cache_root))
    }

    /// Temporary fallback used only when standard user directories are unavailable.
    pub fn temporary() -> Self {
        let temp = std::env::temp_dir();
        Self {
            session_file: temp.join("qqmusic-rs-session.json"),
            audio_cache_dir: temp.join("qqmusic-rs/audio"),
            audio_cache_index: temp.join("qqmusic-rs-cache.json"),
        }
    }
}

/// Failure to resolve standard per-user storage roots.
#[derive(Debug, Error)]
pub enum StorageLocationError {
    #[error("config directory is unavailable")]
    NoConfigDirectory,
    #[error("cache directory is unavailable")]
    NoCacheDirectory,
}

/// Fatal failures while creating the process-wide service graph.
#[derive(Debug, Error)]
pub enum AppServicesError {
    #[error("failed to create application runtime: {0}")]
    Runtime(#[source] std::io::Error),
    #[error("failed to create QQ Music HTTP client: {0}")]
    Client(#[from] QqMusicError),
}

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
    /// Starts process services using explicit storage locations.
    ///
    /// A corrupt or unreadable saved session starts the application logged out
    /// but preserves the file so a later login can replace it deliberately.
    pub fn start(storage: StorageLocations) -> Result<Self, AppServicesError> {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .thread_name("qqmusic-worker")
                .build()
                .map_err(AppServicesError::Runtime)?,
        );
        let session_store = SessionStore::new(storage.session_file);
        let stored_session = match session_store.load() {
            Ok(session) => session,
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    "failed to load saved session; continuing logged out and preserving file"
                );
                None
            }
        };
        let client = MusicClient::new(stored_session)?;
        let audio_cache = AudioCache::new(storage.audio_cache_dir, storage.audio_cache_index);
        let track_audio = TrackAudioService::new(client.clone(), audio_cache.clone());
        let wechat_login = WechatLoginService::new(client.clone());
        let session_manager = SessionManager::new(client.clone(), session_store);
        let (session_supervisor, session_events) =
            SessionSupervisor::spawn(&runtime, session_manager.clone());
        Ok(Self {
            runtime,
            client,
            audio_cache,
            track_audio,
            wechat_login,
            session_manager,
            session_supervisor,
            session_events,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;

    fn session() -> Session {
        Session {
            musicid: "10001".into(),
            musickey: "W_X_storage_test".into(),
            login_type: 1,
            guid: "0123456789abcdef0123456789abcdef".into(),
            nickname: "Storage Test".into(),
            avatar_url: String::new(),
            openid: None,
            unionid: None,
            refresh_token: Some("refresh-token".into()),
            refresh_key: None,
            access_token: None,
            encrypt_uin: None,
            expires_at_ms: None,
        }
    }

    #[test]
    fn storage_locations_map_config_and_cache_roots() {
        let locations = StorageLocations::new("/config", "/cache");

        assert_eq!(
            locations.session_file,
            PathBuf::from("/config/qqmusic-rs/session.json")
        );
        assert_eq!(
            locations.audio_cache_dir,
            PathBuf::from("/cache/qqmusic-rs/audio")
        );
        assert_eq!(
            locations.audio_cache_index,
            PathBuf::from("/config/qqmusic-rs/cache.json")
        );
    }

    #[test]
    fn start_loads_session_from_explicit_storage() {
        let temp = tempfile::tempdir().unwrap();
        let storage = StorageLocations::new(temp.path().join("config"), temp.path().join("cache"));
        let session = session();
        SessionStore::new(storage.session_file.clone())
            .save(&session)
            .unwrap();

        let services = AppServices::start(storage).unwrap();

        assert_eq!(services.session_manager.session(), Some(session));
        services.session_supervisor.stop();
    }

    #[test]
    fn corrupt_session_is_reported_and_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let storage = StorageLocations::new(temp.path().join("config"), temp.path().join("cache"));
        std::fs::create_dir_all(storage.session_file.parent().unwrap()).unwrap();
        std::fs::write(&storage.session_file, b"not valid json").unwrap();

        let services = AppServices::start(storage.clone()).unwrap();

        assert_eq!(services.session_manager.session(), None);
        assert_eq!(
            std::fs::read(&storage.session_file).unwrap(),
            b"not valid json"
        );
        services.session_supervisor.stop();
    }
}
