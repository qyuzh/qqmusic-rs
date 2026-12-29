use std::sync::Arc;
use std::time::Duration;

use async_channel::{Receiver, Sender};
use tokio::runtime::Runtime;
use tokio::time::Instant;

use crate::qqmusic::{MusicClient, QqMusicError};
use crate::session::{Session, SessionStore};

#[derive(Debug, Clone)]
pub enum SessionEvent {
    Ready,
    Refreshed { session: Box<Session> },
    RefreshFailed { message: String, needs_login: bool },
}

#[derive(Debug)]
enum SessionCommand {
    RefreshNow,
    Stop,
}

#[derive(Clone)]
pub struct SessionSupervisor {
    command_tx: Sender<SessionCommand>,
}

impl SessionSupervisor {
    pub fn spawn(
        runtime: &Runtime,
        client: MusicClient,
        store: SessionStore,
    ) -> (Self, Receiver<SessionEvent>) {
        let (command_tx, command_rx) = async_channel::unbounded();
        let (event_tx, event_rx) = async_channel::unbounded();
        runtime.spawn(run_supervisor(client, store, command_rx, event_tx));
        (Self { command_tx }, event_rx)
    }

    pub fn refresh_now(&self) {
        let _ = self.command_tx.try_send(SessionCommand::RefreshNow);
    }

    pub fn stop(&self) {
        let _ = self.command_tx.try_send(SessionCommand::Stop);
    }
}

async fn run_supervisor(
    client: MusicClient,
    store: SessionStore,
    command_rx: Receiver<SessionCommand>,
    event_tx: Sender<SessionEvent>,
) {
    let mut interval = tokio::time::interval(Duration::from_secs(5 * 60));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    interval.tick().await;

    // Run the startup check before announcing readiness, so the UI can load
    // profile/playlists with a refreshed key whenever renewal is needed.
    if let Some(session) = client.session()
        && session.can_refresh()
        && session.is_expiring_within(3600)
    {
        let _ = attempt_refresh(&client, &store, &event_tx, true, &session).await;
    }
    let _ = event_tx.send(SessionEvent::Ready).await;

    let mut retry_after = Instant::now();
    let mut last_checked = Instant::now();

    loop {
        tokio::select! {
            _ = interval.tick() => {
                let now = Instant::now();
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
                if attempt_refresh(&client, &store, &event_tx, false, &session).await {
                    retry_after = Instant::now();
                } else {
                    retry_after = now + Duration::from_secs(30 * 60);
                }
            }
            command = command_rx.recv() => {
                match command {
                    Ok(SessionCommand::RefreshNow) => {
                        let Some(session) = client.session() else {
                            let _ = event_tx.send(SessionEvent::RefreshFailed {
                                message: "当前没有可续期的登录会话。".into(),
                                needs_login: true,
                            }).await;
                            continue;
                        };
                        if !session.can_refresh() {
                            let _ = event_tx.send(SessionEvent::RefreshFailed {
                                message: "当前会话没有可用的刷新凭证，请重新扫码登录。".into(),
                                needs_login: true,
                            }).await;
                            continue;
                        }
                        if attempt_refresh(&client, &store, &event_tx, true, &session).await {
                            let now = Instant::now();
                            last_checked = now;
                            retry_after = now;
                        } else {
                            retry_after = Instant::now() + Duration::from_secs(30 * 60);
                        }
                    }
                    Ok(SessionCommand::Stop) | Err(_) => break,
                }
            }
        }
    }
}

async fn attempt_refresh(
    client: &MusicClient,
    store: &SessionStore,
    event_tx: &Sender<SessionEvent>,
    emit_failure: bool,
    session: &Session,
) -> bool {
    match client.refresh_session(session).await {
        Ok(Some(next)) => {
            if !client.replace_session_if_matches(session, next.clone()) {
                return false;
            }
            if let Err(error) = store.save(&next) {
                tracing::warn!(error = %error, "failed to persist refreshed QQ Music session");
            }
            let _ = event_tx
                .send(SessionEvent::Refreshed {
                    session: Box::new(next),
                })
                .await;
            true
        }
        Ok(None) => {
            if emit_failure {
                let _ = event_tx
                    .send(SessionEvent::RefreshFailed {
                        message: "当前会话没有可用的刷新凭证，请重新扫码登录。".into(),
                        needs_login: true,
                    })
                    .await;
            }
            false
        }
        Err(error) => {
            tracing::warn!(error = %error, "QQ Music session refresh failed");
            if emit_failure {
                let (message, needs_login) = describe_refresh_error(&error);
                let _ = event_tx
                    .send(SessionEvent::RefreshFailed {
                        message,
                        needs_login,
                    })
                    .await;
            }
            false
        }
    }
}

fn describe_refresh_error(error: &QqMusicError) -> (String, bool) {
    let needs_login =
        error.is_auth_failure() || matches!(error.api_code(), Some(301 | 1000 | 104400 | 104401));
    (format!("自动续期失败：{error}"), needs_login)
}

#[allow(dead_code)]
fn _assert_send_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Arc<SessionSupervisor>>();
}
