//! Login, account profile and QR state.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use crate::session::AccountProfile;
use crate::ui::events::LoginState;

pub(in crate::ui) struct SessionUiState {
    pub(in crate::ui) account: Option<AccountProfile>,
    pub(in crate::ui) login_visible: bool,
    pub(in crate::ui) login_state: LoginState,
    pub(in crate::ui) qr_path: Option<PathBuf>,
    pub(in crate::ui) login_generation: Arc<AtomicU64>,
}

impl Default for SessionUiState {
    fn default() -> Self {
        Self {
            account: None,
            login_visible: false,
            login_state: LoginState::Idle,
            qr_path: None,
            login_generation: Arc::new(AtomicU64::new(0)),
        }
    }
}
