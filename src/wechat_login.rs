//! WeChat QR login workflow across QR image storage and authorization polling.
//!
//! The service owns the protocol ordering, scanned-state cursor, polling delay
//! and temporary QR image path. It emits only meaningful state transitions so
//! the UI can map them to presentation state and generations without managing
//! login mechanics.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use thiserror::Error;

use crate::qqmusic::{MusicClient, QqMusicError, QrPoll};
use crate::session::Session;

const QR_POLL_INTERVAL: Duration = Duration::from_millis(450);
const SCANNED_CURSOR: u32 = 404;
static QR_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Meaningful state changes produced while waiting for WeChat confirmation.
pub enum QrLoginEvent {
    /// The user scanned the code; polling must continue with the scanned cursor.
    Scanned,
    /// The authorization code is being exchanged for a QQ Music session.
    Exchanging,
    /// Login completed and produced a new session.
    Confirmed(Box<Session>),
    /// The QR code expired before confirmation.
    Expired,
    /// The user cancelled authorization on the phone.
    Cancelled,
}

/// Errors from preparing the QR image or completing the authorization exchange.
#[derive(Debug, Error)]
pub enum WechatLoginError {
    #[error(transparent)]
    QqMusic(#[from] QqMusicError),
    #[error("failed to create QR cache directory: {0}")]
    CreateQrDirectory(#[source] std::io::Error),
    #[error("failed to save QR image: {0}")]
    SaveQrImage(#[source] std::io::Error),
}

/// Starts and advances WeChat QR login attempts.
#[derive(Clone)]
pub struct WechatLoginService {
    client: MusicClient,
}

impl WechatLoginService {
    pub fn new(client: MusicClient) -> Self {
        Self { client }
    }

    /// Creates a QR code image and writes it to a cache file ready for the UI.
    pub async fn start(&self) -> Result<QrLoginAttempt, WechatLoginError> {
        let qr = self.client.create_wechat_qr().await?;
        let qr_dir = dirs::cache_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("qqmusic-rs")
            .join("qr");
        tokio::fs::create_dir_all(&qr_dir)
            .await
            .map_err(WechatLoginError::CreateQrDirectory)?;
        let sequence = QR_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
        let qr_path = qr_dir.join(format!("wechat-{sequence}.jpg"));
        tokio::fs::write(&qr_path, &qr.bytes)
            .await
            .map_err(WechatLoginError::SaveQrImage)?;
        Ok(QrLoginAttempt {
            client: self.client.clone(),
            uuid: qr.uuid,
            qr_path,
            last_status: None,
            scanned_reported: false,
            authorized_code: None,
        })
    }
}

/// One active QR login attempt that advances by meaningful login events.
pub struct QrLoginAttempt {
    client: MusicClient,
    uuid: String,
    qr_path: PathBuf,
    last_status: Option<u32>,
    scanned_reported: bool,
    authorized_code: Option<String>,
}

impl QrLoginAttempt {
    /// Local QR image path that the UI should render.
    pub fn qr_path(&self) -> &Path {
        &self.qr_path
    }

    /// Polls until the next meaningful event or a terminal login state.
    pub async fn next_event(&mut self) -> Result<QrLoginEvent, WechatLoginError> {
        if let Some(code) = self.authorized_code.take() {
            let session = self.client.exchange_wechat_code(&code).await?;
            return Ok(QrLoginEvent::Confirmed(Box::new(session)));
        }

        loop {
            let poll = self
                .client
                .poll_wechat_qr(&self.uuid, self.last_status)
                .await?;
            match self.advance_with_poll(poll) {
                PollStep::Wait => tokio::time::sleep(QR_POLL_INTERVAL).await,
                PollStep::Continue => {}
                PollStep::Event(event) => return Ok(event),
            }
        }
    }

    fn advance_with_poll(&mut self, poll: QrPoll) -> PollStep {
        match poll {
            QrPoll::Waiting => PollStep::Wait,
            QrPoll::Scanned => {
                // WeChat needs last=404 on follow-up polls to advance to 405.
                self.last_status = Some(SCANNED_CURSOR);
                if self.scanned_reported {
                    PollStep::Continue
                } else {
                    self.scanned_reported = true;
                    PollStep::Event(QrLoginEvent::Scanned)
                }
            }
            QrPoll::Authorized(code) => {
                self.authorized_code = Some(code);
                PollStep::Event(QrLoginEvent::Exchanging)
            }
            QrPoll::Expired => PollStep::Event(QrLoginEvent::Expired),
            QrPoll::Cancelled => PollStep::Event(QrLoginEvent::Cancelled),
        }
    }
}

enum PollStep {
    Wait,
    Continue,
    Event(QrLoginEvent),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attempt() -> QrLoginAttempt {
        QrLoginAttempt {
            client: MusicClient::new(None).unwrap(),
            uuid: "test-uuid".into(),
            qr_path: PathBuf::from("qr.jpg"),
            last_status: None,
            scanned_reported: false,
            authorized_code: None,
        }
    }

    #[test]
    fn scanned_poll_sets_cursor_and_reports_once() {
        let mut attempt = attempt();

        assert!(matches!(
            attempt.advance_with_poll(QrPoll::Scanned),
            PollStep::Event(QrLoginEvent::Scanned)
        ));
        assert_eq!(attempt.last_status, Some(SCANNED_CURSOR));
        assert!(matches!(
            attempt.advance_with_poll(QrPoll::Scanned),
            PollStep::Continue
        ));
    }

    #[test]
    fn authorized_poll_requests_exchange_and_keeps_code() {
        let mut attempt = attempt();

        assert!(matches!(
            attempt.advance_with_poll(QrPoll::Authorized("code-1".into())),
            PollStep::Event(QrLoginEvent::Exchanging)
        ));
        assert_eq!(attempt.authorized_code.as_deref(), Some("code-1"));
    }
}
