use thiserror::Error;

#[derive(Debug, Error)]
pub enum QqMusicError {
    #[error("network request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("QQ Music returned invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("file operation failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("QQ Music API {module}/{method} failed: code {code}, subcode {subcode:?}{detail}")]
    Api {
        module: String,
        method: String,
        code: i64,
        subcode: Option<i64>,
        code_text: String,
        detail: String,
    },
    #[error("please sign in with WeChat first")]
    AuthRequired,
    #[error("QQ Music session expired; please sign in again")]
    SessionExpired,
    #[error("the QR code has expired")]
    QrExpired,
    #[error("login was cancelled on the phone")]
    QrCancelled,
    #[error("QQ Music returned an unexpected response: {0}")]
    InvalidResponse(String),
    #[error("track is unavailable for this account or region: {0}")]
    Unavailable(String),
    #[error("unsafe redirect or media URL: {0}")]
    UnsafeUrl(String),
}

impl QqMusicError {
    pub fn api_code(&self) -> Option<i64> {
        match self {
            Self::Api { code, .. } => Some(*code),
            _ => None,
        }
    }

    pub fn is_auth_failure(&self) -> bool {
        matches!(self, Self::AuthRequired | Self::SessionExpired)
    }
}
