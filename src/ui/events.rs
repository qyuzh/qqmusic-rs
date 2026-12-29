use std::path::PathBuf;

use crate::audio::AudioEvent;
use crate::qqmusic::{Lyrics, PlaylistSummary, QqMusicError, Quality, SearchResult, Track};
use crate::session::{AccountProfile, Session};
use crate::session_supervisor::SessionEvent;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Search,
    Library,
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
pub(super) struct ResolvedAudio {
    pub(super) path: PathBuf,
    pub(super) preview: bool,
    pub(super) quality: Quality,
}

pub(super) enum AppEvent {
    SearchFinished(Result<SearchResult, UiError>),
    PlayReady {
        track: Track,
        result: Result<ResolvedAudio, UiError>,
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
    Audio(AudioEvent),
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
