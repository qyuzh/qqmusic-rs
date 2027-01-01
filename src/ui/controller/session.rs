use std::path::PathBuf;

use super::*;
use crate::qqmusic::PlaylistSummary;
use crate::wechat_login::QrLoginEvent;

impl QqMusicApp {
    pub(in crate::ui) fn trigger_session_refresh(&self) {
        self.services.session_supervisor.refresh_now();
    }

    pub(in crate::ui) fn load_account_data(&self) {
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let (profile, playlists) =
                tokio::join!(client.fetch_user_profile(), client.user_playlists());
            let _ = tx
                .send(AppEvent::AccountLoaded {
                    profile: profile.map_err(UiError::from),
                    playlists: playlists.map_err(UiError::from),
                })
                .await;
        });
    }

    pub(crate) fn open_wechat_login(&mut self, cx: &mut Context<Self>) {
        self.invalidate_login_attempt();
        let generation = self.session.login_generation.load(Ordering::SeqCst);
        self.session.login_visible = true;
        self.session.login_state = LoginState::Preparing;
        self.session.qr_path = None;
        self.error_message = None;

        let login = self.services.wechat_login.clone();
        let tx = self.events_tx.clone();
        let task = self.services.runtime.spawn(async move {
            let mut attempt = match login.start().await {
                Ok(attempt) => attempt,
                Err(error) => {
                    let _ = tx
                        .send(AppEvent::QrSignal {
                            generation,
                            signal: QrSignal::Failed(UiError::from(error)),
                        })
                        .await;
                    return;
                }
            };
            let qr_path = attempt.qr_path().to_path_buf();
            if tx
                .send(AppEvent::QrReady {
                    generation,
                    path: qr_path,
                })
                .await
                .is_err()
            {
                return;
            }

            loop {
                let (event, terminal) = match attempt.next_event().await {
                    Ok(QrLoginEvent::Scanned) => (
                        AppEvent::QrSignal {
                            generation,
                            signal: QrSignal::Scanned,
                        },
                        false,
                    ),
                    Ok(QrLoginEvent::Exchanging) => (
                        AppEvent::QrSignal {
                            generation,
                            signal: QrSignal::Exchanging,
                        },
                        false,
                    ),
                    Ok(QrLoginEvent::Confirmed(session)) => (
                        AppEvent::QrConfirmed {
                            generation,
                            session: *session,
                        },
                        true,
                    ),
                    Ok(QrLoginEvent::Expired) => (
                        AppEvent::QrSignal {
                            generation,
                            signal: QrSignal::Expired,
                        },
                        true,
                    ),
                    Ok(QrLoginEvent::Cancelled) => (
                        AppEvent::QrSignal {
                            generation,
                            signal: QrSignal::Cancelled,
                        },
                        true,
                    ),
                    Err(error) => (
                        AppEvent::QrSignal {
                            generation,
                            signal: QrSignal::Failed(UiError::from(error)),
                        },
                        true,
                    ),
                };
                if tx.send(event).await.is_err() || terminal {
                    break;
                }
            }
        });
        self.session.login_task = Some(task);
        cx.notify();
    }

    pub(in crate::ui) fn close_login(&mut self, cx: &mut Context<Self>) {
        self.invalidate_login_attempt();
        self.session.login_visible = false;
        self.session.login_state = LoginState::Idle;
        self.session.qr_path = None;
        cx.notify();
    }

    pub(in crate::ui) fn logout(&mut self, cx: &mut Context<Self>) {
        self.invalidate_login_attempt();
        self.error_message = self
            .services
            .session_manager
            .clear()
            .err()
            .map(|error| format!("已退出登录，但清除本地会话失败：{error}"));
        self.session.account = None;
        self.library.playlists.clear();
        self.library.selected_playlist = None;
        self.library.daily.loaded_day = None;
        self.library.daily.tracks.fail(true);
        self.library.daily.tracks.generation = self.library.daily.tracks.generation.wrapping_add(1);
        self.navigation.replace(Route::Search);
        cx.notify();
    }

    fn invalidate_login_attempt(&mut self) {
        self.session.login_generation.fetch_add(1, Ordering::SeqCst);
        if let Some(task) = self.session.login_task.take() {
            task.abort();
        }
    }
}

impl QqMusicApp {
    pub(super) fn handle_qr_ready(&mut self, generation: u64, path: PathBuf) {
        if generation != self.session.login_generation.load(Ordering::SeqCst) {
            return;
        }
        self.session.qr_path = Some(path);
        self.session.login_state = LoginState::Waiting;
    }

    pub(super) fn handle_qr_signal(&mut self, generation: u64, signal: QrSignal) {
        if generation != self.session.login_generation.load(Ordering::SeqCst) {
            return;
        }
        self.session.login_state = match signal {
            QrSignal::Scanned => LoginState::Scanned,
            QrSignal::Exchanging => LoginState::Exchanging,
            QrSignal::Expired => LoginState::Expired,
            QrSignal::Cancelled => LoginState::Cancelled,
            QrSignal::Failed(error) => LoginState::Failed(error.message),
        };
    }

    pub(super) fn handle_qr_confirmed(
        &mut self,
        generation: u64,
        session: Session,
        cx: &mut Context<Self>,
    ) {
        if generation != self.session.login_generation.load(Ordering::SeqCst) {
            return;
        }
        let persistence_error = self
            .services
            .session_manager
            .activate(session.clone())
            .err();
        self.session.account = Some(account_profile_from_session(&session));
        self.session.login_visible = false;
        self.session.login_state = LoginState::Idle;
        self.session.qr_path = None;
        self.error_message =
            persistence_error.map(|error| format!("已登录，但保存会话失败：{error}"));
        self.load_account_data();
        if matches!(self.navigation.route(), Route::Daily) {
            self.load_daily_recommendations(cx);
        }
    }

    pub(super) fn handle_account_loaded(
        &mut self,
        profile: Result<AccountProfile, UiError>,
        playlists: Result<Vec<PlaylistSummary>, UiError>,
    ) {
        match profile {
            Ok(profile) => {
                if let Err(error) = self.services.session_manager.update_session(|session| {
                    if !profile.musicid.is_empty() && session.musicid != profile.musicid {
                        return;
                    }
                    if !profile.nickname.is_empty() {
                        session.nickname = profile.nickname.clone();
                    }
                    if !profile.avatar_url.is_empty() {
                        session.avatar_url = profile.avatar_url.clone();
                    }
                }) {
                    self.error_message = Some(format!("已更新账号信息，但保存会话失败：{error}"));
                }
                self.session.account = Some(profile);
            }
            Err(error) => {
                if error.needs_login && self.session.account.is_some() {
                    self.error_message = Some(error.message);
                }
            }
        }
        match playlists {
            Ok(playlists) => {
                let covers = playlists
                    .iter()
                    .map(|playlist| playlist.cover_url.clone())
                    .filter(|url| !url.is_empty())
                    .collect::<Vec<_>>();
                self.library.playlists = playlists;
                self.prefetch_covers(covers);
            }
            Err(error) => {
                if error.needs_login {
                    self.error_message = Some(error.message);
                }
            }
        }
    }

    pub(super) fn handle_session_ready(&mut self) {
        if self.services.client.is_logged_in() {
            self.load_account_data();
        }
    }

    pub(super) fn handle_session_refreshed(&mut self, session: Session) {
        if let Some(account) = self.session.account.as_mut() {
            if account.musicid != session.musicid {
                return;
            }
            if !session.nickname.is_empty() {
                account.nickname = session.nickname.clone();
            }
            if !session.avatar_url.is_empty() {
                account.avatar_url = session.avatar_url.clone();
            }
        }
        self.error_message = None;
        tracing::info!("QQ Music session renewed automatically");
    }

    pub(super) fn handle_session_refresh_failed(&mut self, error: UiError, cx: &mut Context<Self>) {
        let UiError {
            message,
            needs_login,
        } = error;
        self.error_message = Some(message);
        if needs_login && !self.session.login_visible {
            self.open_wechat_login(cx);
        }
    }
}

pub(super) fn account_profile_from_session(session: &Session) -> AccountProfile {
    AccountProfile {
        musicid: session.musicid.clone(),
        nickname: if session.nickname.is_empty() {
            "QQ 音乐用户".into()
        } else {
            session.nickname.clone()
        },
        avatar_url: session.avatar_url.clone(),
    }
}
