use std::path::PathBuf;

use crate::audio_cache::{AudioCacheError, AudioCacheSnapshot};
use crate::qqmusic::{
    AlbumDetail, Lyrics, PlaylistSummary, QqMusicError, SearchResult, SingerDetail, Track,
    TrackPage,
};
use crate::session::{AccountProfile, Session};
use crate::session_supervisor::SessionEvent;
use crate::track_audio::{ResolvedAudio, TrackAudioError};
use crate::wechat_login::WechatLoginError;

#[derive(Debug, Clone)]
pub(super) struct UiError {
    pub(super) message: String,
    pub(super) needs_login: bool,
}

impl From<QqMusicError> for UiError {
    fn from(error: QqMusicError) -> Self {
        let needs_login = error.is_auth_failure();
        let message = match &error {
            QqMusicError::AuthRequired => "当前内容需要登录 QQ 音乐，请使用微信扫码登录。".into(),
            QqMusicError::SessionExpired => "登录状态已过期，请重新扫码登录。".into(),
            QqMusicError::Api { code, detail, .. } if *code == 2001 => {
                "搜索接口暂时触发限流，请稍后再试。".into()
            }
            QqMusicError::Api { code, detail, .. } if !detail.is_empty() => {
                format!("QQ 音乐接口错误（{code}）：{detail}")
            }
            QqMusicError::Unavailable(detail) if !detail.is_empty() => {
                format!("暂时无法播放：{detail}")
            }
            _ => error.to_string(),
        };
        Self {
            message,
            needs_login,
        }
    }
}

impl From<AudioCacheError> for UiError {
    fn from(error: AudioCacheError) -> Self {
        Self {
            message: format!("缓存操作失败：{error}"),
            needs_login: false,
        }
    }
}

impl From<TrackAudioError> for UiError {
    fn from(error: TrackAudioError) -> Self {
        match error {
            TrackAudioError::QqMusic(error) => error.into(),
            TrackAudioError::Cache(error) => error.into(),
        }
    }
}

impl From<WechatLoginError> for UiError {
    fn from(error: WechatLoginError) -> Self {
        match error {
            WechatLoginError::QqMusic(error) => error.into(),
            WechatLoginError::CreateQrDirectory(_) => Self {
                message: "无法创建二维码缓存目录。".into(),
                needs_login: false,
            },
            WechatLoginError::SaveQrImage(error) => Self {
                message: format!("保存二维码失败：{error}"),
                needs_login: false,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RightPanelTab {
    Lyrics,
    Queue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TitlebarAction {
    Minimize,
    Maximize,
    Close,
}

#[derive(Debug, Clone)]
pub(super) enum LoginState {
    Idle,
    Preparing,
    Waiting,
    Scanned,
    Exchanging,
    Expired,
    Cancelled,
    Failed(String),
}

#[derive(Debug, Clone)]
pub(super) enum QrSignal {
    Scanned,
    Exchanging,
    Expired,
    Cancelled,
    Failed(UiError),
}

#[derive(Debug, Clone)]
pub(super) struct CacheUpdate {
    pub(super) snapshot: AudioCacheSnapshot,
    pub(super) notice: Option<String>,
}

pub(super) enum AppEvent {
    SearchFinished {
        generation: u64,
        page: usize,
        result: Result<SearchResult, UiError>,
    },
    PlayReady {
        generation: u64,
        track: Track,
        start_position_ms: u64,
        result: Result<ResolvedAudio, UiError>,
    },
    DailyLoaded {
        generation: u64,
        day: u64,
        result: Result<Vec<Track>, UiError>,
    },
    AlbumLoaded {
        generation: u64,
        result: Result<(AlbumDetail, Vec<Track>), UiError>,
    },
    ArtistLoaded {
        generation: u64,
        result: Result<(SingerDetail, TrackPage), UiError>,
    },
    ArtistSongsLoaded {
        generation: u64,
        play_after: bool,
        result: Result<TrackPage, UiError>,
    },
    CacheLoaded {
        generation: u64,
        result: Result<AudioCacheSnapshot, UiError>,
    },
    CacheDownloadFinished {
        mid: String,
        result: Result<CacheUpdate, UiError>,
    },
    CacheChanged {
        result: Result<CacheUpdate, UiError>,
    },
    LyricsLoaded {
        mid: String,
        result: Result<Lyrics, UiError>,
    },
    QrReady {
        generation: u64,
        path: PathBuf,
    },
    QrSignal {
        generation: u64,
        signal: QrSignal,
    },
    QrConfirmed {
        generation: u64,
        session: Session,
    },
    AccountLoaded {
        profile: Result<AccountProfile, UiError>,
        playlists: Result<Vec<PlaylistSummary>, UiError>,
    },
    PlaylistLoaded {
        name: String,
        result: Result<Vec<Track>, UiError>,
    },
    CoverCached {
        url: String,
        path: Option<PathBuf>,
    },
    SessionReady,
    SessionRefreshed {
        session: Session,
    },
    SessionRefreshFailed {
        error: UiError,
    },
}

impl From<SessionEvent> for AppEvent {
    fn from(event: SessionEvent) -> Self {
        match event {
            SessionEvent::Ready => Self::SessionReady,
            SessionEvent::Refreshed { session } => Self::SessionRefreshed { session: *session },
            SessionEvent::RefreshFailed {
                message,
                needs_login,
            } => Self::SessionRefreshFailed {
                error: UiError {
                    message,
                    needs_login,
                },
            },
        }
    }
}
