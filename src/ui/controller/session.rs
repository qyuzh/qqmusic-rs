use std::path::PathBuf;

use super::*;
use crate::qqmusic::PlaylistSummary;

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
        let generation = self.session.login_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let generation_flag = self.session.login_generation.clone();
        self.session.login_visible = true;
        self.session.login_state = LoginState::Preparing;
        self.session.qr_path = None;
        self.error_message = None;

        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let qr = match client.create_wechat_qr().await {
                Ok(qr) => qr,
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
            let qr_dir = dirs::cache_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("qqmusic-rs")
                .join("qr");
            if tokio::fs::create_dir_all(&qr_dir).await.is_err() {
                let _ = tx
                    .send(AppEvent::QrSignal {
                        generation,
                        signal: QrSignal::Failed(UiError {
                            message: "无法创建二维码缓存目录。".into(),
                            needs_login: false,
                        }),
                    })
                    .await;
                return;
            }
            let path = qr_dir.join(format!("wechat-{generation}.jpg"));
            if let Err(error) = tokio::fs::write(&path, &qr.bytes).await {
                let _ = tx
                    .send(AppEvent::QrSignal {
                        generation,
                        signal: QrSignal::Failed(UiError {
                            message: format!("保存二维码失败：{error}"),
                            needs_login: false,
                        }),
                    })
                    .await;
                return;
            }
            if tx
                .send(AppEvent::QrReady { generation, path })
                .await
                .is_err()
            {
                return;
            }

            let mut scanned_reported = false;
            let mut last_status = None;
            while generation_flag.load(Ordering::SeqCst) == generation {
                match client.poll_wechat_qr(&qr.uuid, last_status).await {
                    Ok(QrPoll::Waiting) => {
                        tokio::time::sleep(Duration::from_millis(450)).await;
                    }
                    Ok(QrPoll::Scanned) => {
                        // WeChat expects last=404 on follow-up polls so the
                        // authorization can advance to 405 after confirmation.
                        last_status = Some(404);
                        if !scanned_reported {
                            scanned_reported = true;
                            let _ = tx
                                .send(AppEvent::QrSignal {
                                    generation,
                                    signal: QrSignal::Scanned,
                                })
                                .await;
                        }
                    }
                    Ok(QrPoll::Authorized(code)) => {
                        let _ = tx
                            .send(AppEvent::QrSignal {
                                generation,
                                signal: QrSignal::Exchanging,
                            })
                            .await;
                        match client.exchange_wechat_code(&code).await {
                            Ok(session) => {
                                let _ = tx
                                    .send(AppEvent::QrConfirmed {
                                        generation,
                                        session,
                                    })
                                    .await;
                            }
                            Err(error) => {
                                let _ = tx
                                    .send(AppEvent::QrSignal {
                                        generation,
                                        signal: QrSignal::Failed(UiError::from(error)),
                                    })
                                    .await;
                            }
                        }
                        break;
                    }
                    Ok(QrPoll::Expired) => {
                        let _ = tx
                            .send(AppEvent::QrSignal {
                                generation,
                                signal: QrSignal::Expired,
                            })
                            .await;
                        break;
                    }
                    Ok(QrPoll::Cancelled) => {
                        let _ = tx
                            .send(AppEvent::QrSignal {
                                generation,
                                signal: QrSignal::Cancelled,
                            })
                            .await;
                        break;
                    }
                    Err(error) => {
                        let _ = tx
                            .send(AppEvent::QrSignal {
                                generation,
                                signal: QrSignal::Failed(UiError::from(error)),
                            })
                            .await;
                        break;
                    }
                }
            }
        });
        cx.notify();
    }

    pub(in crate::ui) fn close_login(&mut self, cx: &mut Context<Self>) {
        self.session.login_generation.fetch_add(1, Ordering::SeqCst);
        self.session.login_visible = false;
        self.session.login_state = LoginState::Idle;
        self.session.qr_path = None;
        cx.notify();
    }

    pub(in crate::ui) fn logout(&mut self, cx: &mut Context<Self>) {
        self.session.login_generation.fetch_add(1, Ordering::SeqCst);
        self.services.client.set_session(None);
        let _ = self.services.session_store.clear();
        self.session.account = None;
        self.library.playlists.clear();
        self.library.selected_playlist = None;
        self.library.daily.loaded_day = None;
        self.library.daily.tracks.fail(true);
        self.library.daily.tracks.generation = self.library.daily.tracks.generation.wrapping_add(1);
        self.navigation.replace(Route::Search);
        cx.notify();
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
        let _ = self.services.session_store.save(&session);
        self.services.client.set_session(Some(session.clone()));
        self.session.account = Some(account_profile_from_session(&session));
        self.session.login_visible = false;
        self.session.login_state = LoginState::Idle;
        self.session.qr_path = None;
        self.error_message = None;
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
                if let Some(updated) = self.services.client.update_session(|session| {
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
                    let _ = self.services.session_store.save(&updated);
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
