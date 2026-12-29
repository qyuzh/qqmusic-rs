use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SessionStoreError {
    #[error("failed to read session: {0}")]
    Read(#[from] std::io::Error),
    #[error("failed to decode session: {0}")]
    Decode(#[from] serde_json::Error),
    #[error("session directory is unavailable")]
    NoConfigDirectory,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Session {
    pub musicid: String,
    pub musickey: String,
    pub login_type: u8,
    pub guid: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub avatar_url: String,
    #[serde(default)]
    pub openid: Option<String>,
    #[serde(default)]
    pub unionid: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub refresh_key: Option<String>,
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub encrypt_uin: Option<String>,
    #[serde(default)]
    pub expires_at_ms: Option<u64>,
}

impl Session {
    pub fn can_refresh(&self) -> bool {
        self.refresh_token
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
            || self
                .refresh_key
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
    }

    pub fn is_expiring_within(&self, seconds: u64) -> bool {
        let Some(expires_at_ms) = self.expires_at_ms else {
            return false;
        };
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or_default();
        expires_at_ms <= now_ms.saturating_add(seconds.saturating_mul(1000))
    }

    pub fn cookie_header(&self) -> String {
        let mut parts = vec![
            format!("uin={}", self.musicid),
            format!("qqmusic_uin={}", self.musicid),
            format!("qm_keyst={}", self.musickey),
            format!("qqmusic_key={}", self.musickey),
        ];
        if !self.guid.is_empty() {
            parts.push(format!("guid={}", self.guid));
        }
        if let Some(openid) = self.openid.as_deref().filter(|value| !value.is_empty()) {
            parts.push(format!("openid={openid}"));
        }
        if let Some(access_token) = self
            .access_token
            .as_deref()
            .filter(|value| !value.is_empty())
        {
            parts.push(format!("access_token={access_token}"));
        }
        parts.join("; ")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccountProfile {
    pub musicid: String,
    pub nickname: String,
    pub avatar_url: String,
}

#[derive(Debug, Clone)]
pub struct SessionStore {
    path: PathBuf,
}

impl SessionStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn default_location() -> Result<Self, SessionStoreError> {
        let base = dirs::config_dir().ok_or(SessionStoreError::NoConfigDirectory)?;
        Ok(Self::new(base.join("qqmusic-rs").join("session.json")))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<Option<Session>, SessionStoreError> {
        if !self.path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&self.path)?;
        let session = serde_json::from_slice(&bytes)?;
        Ok(Some(session))
    }

    pub fn save(&self, session: &Session) -> Result<(), SessionStoreError> {
        let parent = self
            .path
            .parent()
            .ok_or(SessionStoreError::NoConfigDirectory)?;
        fs::create_dir_all(parent)?;

        let bytes = serde_json::to_vec_pretty(session)?;
        let temp_path = self.path.with_extension("json.tmp");
        fs::write(&temp_path, bytes)?;
        set_private_permissions(&temp_path)?;

        match fs::rename(&temp_path, &self.path) {
            Ok(()) => {}
            Err(first_error) => {
                // Windows refuses to replace an existing destination with rename.
                if self.path.exists() {
                    fs::remove_file(&self.path)?;
                    fs::rename(&temp_path, &self.path)?;
                } else {
                    return Err(first_error.into());
                }
            }
        }
        Ok(())
    }

    pub fn clear(&self) -> Result<(), SessionStoreError> {
        if self.path.exists() {
            fs::remove_file(&self.path)?;
        }
        Ok(())
    }
}

#[cfg(unix)]
fn set_private_permissions(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn set_private_permissions(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_session() -> Session {
        Session {
            musicid: "123456789012345678".into(),
            musickey: "W_X_test_key".into(),
            login_type: 1,
            guid: "0123456789abcdef0123456789abcdef".into(),
            nickname: "测试账号".into(),
            avatar_url: String::new(),
            openid: Some("openid".into()),
            unionid: None,
            refresh_token: Some("refresh".into()),
            refresh_key: Some("refresh-key".into()),
            access_token: None,
            encrypt_uin: None,
            expires_at_ms: Some(4_102_444_800_000),
        }
    }

    #[test]
    fn round_trips_session_with_private_permissions() {
        let temp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(temp.path().join("session.json"));
        let session = sample_session();

        store.save(&session).unwrap();
        assert_eq!(store.load().unwrap(), Some(session));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(store.path()).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn refresh_token_alone_is_enough_to_refresh() {
        let mut session = sample_session();
        session.refresh_key = None;
        assert!(session.can_refresh());
        session.refresh_token = None;
        assert!(!session.can_refresh());
    }

    #[test]
    fn cookie_header_keeps_large_music_id_as_text() {
        let header = sample_session().cookie_header();
        assert!(header.contains("uin=123456789012345678"));
        assert!(header.contains("qm_keyst=W_X_test_key"));
        assert!(header.contains("openid=openid"));
    }
}
