//! Session mutation policy across live client state and private persistence.
//!
//! Every mutation updates `MusicClient` first so stale refresh responses can no
//! longer match the previous credentials. Persistence happens afterward; an
//! error therefore means the live session changed but could not be saved.

use crate::qqmusic::{MusicClient, QqMusicError};
use crate::session::{Session, SessionStore, SessionStoreError};

/// Result of conditionally committing a refreshed session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshCommit {
    /// The expected session was still current; the refreshed session was installed.
    Applied,
    /// A newer login or logout replaced the expected session first.
    Stale,
}

/// Coordinates live session state with private credential persistence.
#[derive(Clone)]
pub struct SessionManager {
    client: MusicClient,
    store: SessionStore,
}

impl SessionManager {
    pub fn new(client: MusicClient, store: SessionStore) -> Self {
        Self { client, store }
    }

    pub fn session(&self) -> Option<Session> {
        self.client.session()
    }

    pub async fn refresh_session(
        &self,
        session: &Session,
    ) -> Result<Option<Session>, QqMusicError> {
        self.client.refresh_session(session).await
    }

    /// Installs a newly authenticated session, then persists it.
    ///
    /// Memory is updated first to block late refresh commits. An error means
    /// the session is active for this process but was not persisted.
    pub fn activate(&self, session: Session) -> Result<(), SessionStoreError> {
        self.client.set_session(Some(session.clone()));
        self.store.save(&session)
    }

    /// Clears the active session, then removes its persisted credentials.
    ///
    /// An error means the process is logged out in memory but credential
    /// removal from disk failed.
    pub fn clear(&self) -> Result<(), SessionStoreError> {
        self.client.set_session(None);
        self.store.clear()
    }

    /// Applies a compare-and-swap refresh, then persists only if it still applies.
    pub fn commit_refresh(
        &self,
        expected: &Session,
        refreshed: Session,
    ) -> Result<RefreshCommit, SessionStoreError> {
        if !self
            .client
            .replace_session_if_matches(expected, refreshed.clone())
        {
            return Ok(RefreshCommit::Stale);
        }
        self.store.save(&refreshed)?;
        Ok(RefreshCommit::Applied)
    }

    /// Mutates the current session and persists the resulting snapshot.
    pub fn update_session<F>(&self, update: F) -> Result<Option<Session>, SessionStoreError>
    where
        F: FnOnce(&mut Session),
    {
        let Some(session) = self.client.update_session(update) else {
            return Ok(None);
        };
        self.store.save(&session)?;
        Ok(Some(session))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(musickey: &str) -> Session {
        Session {
            musicid: "10001".into(),
            musickey: musickey.into(),
            login_type: 1,
            guid: "0123456789abcdef0123456789abcdef".into(),
            nickname: "Test User".into(),
            avatar_url: String::new(),
            openid: None,
            unionid: None,
            refresh_token: Some("test-refresh-token".into()),
            refresh_key: None,
            access_token: None,
            encrypt_uin: None,
            expires_at_ms: None,
        }
    }

    fn manager(temp: &tempfile::TempDir) -> (SessionManager, SessionStore) {
        let store = SessionStore::new(temp.path().join("session.json"));
        let client = MusicClient::new(None).unwrap();
        (SessionManager::new(client, store.clone()), store)
    }

    #[test]
    fn activate_installs_and_persists_session() {
        let temp = tempfile::tempdir().unwrap();
        let (manager, store) = manager(&temp);
        let session = session("W_X_first");

        manager.activate(session.clone()).unwrap();

        assert_eq!(manager.session(), Some(session.clone()));
        assert_eq!(store.load().unwrap(), Some(session));
    }

    #[test]
    fn clear_removes_memory_and_persisted_session() {
        let temp = tempfile::tempdir().unwrap();
        let (manager, store) = manager(&temp);
        manager.activate(session("W_X_first")).unwrap();

        manager.clear().unwrap();

        assert_eq!(manager.session(), None);
        assert_eq!(store.load().unwrap(), None);
    }

    #[test]
    fn stale_refresh_does_not_replace_new_login() {
        let temp = tempfile::tempdir().unwrap();
        let (manager, store) = manager(&temp);
        let old = session("W_X_old");
        let current = session("W_X_current");
        manager.activate(old.clone()).unwrap();
        manager.activate(current.clone()).unwrap();

        let commit = manager
            .commit_refresh(&old, session("W_X_refreshed"))
            .unwrap();

        assert_eq!(commit, RefreshCommit::Stale);
        assert_eq!(manager.session(), Some(current.clone()));
        assert_eq!(store.load().unwrap(), Some(current));
    }

    #[test]
    fn matching_refresh_updates_memory_and_disk() {
        let temp = tempfile::tempdir().unwrap();
        let (manager, store) = manager(&temp);
        let expected = session("W_X_old");
        let refreshed = session("W_X_refreshed");
        manager.activate(expected.clone()).unwrap();

        let commit = manager
            .commit_refresh(&expected, refreshed.clone())
            .unwrap();

        assert_eq!(commit, RefreshCommit::Applied);
        assert_eq!(manager.session(), Some(refreshed.clone()));
        assert_eq!(store.load().unwrap(), Some(refreshed));
    }

    #[test]
    fn update_session_mutates_and_persists_current_credentials() {
        let temp = tempfile::tempdir().unwrap();
        let (manager, store) = manager(&temp);
        manager.activate(session("W_X_first")).unwrap();

        manager
            .update_session(|session| session.nickname = "Updated User".into())
            .unwrap();

        assert_eq!(manager.session().unwrap().nickname, "Updated User");
        assert_eq!(store.load().unwrap().unwrap().nickname, "Updated User");
    }

    #[test]
    fn persistence_failure_reports_error_after_live_session_changes() {
        let temp = tempfile::tempdir().unwrap();
        let blocker = temp.path().join("not-a-directory");
        std::fs::write(&blocker, b"x").unwrap();
        let store = SessionStore::new(blocker.join("session.json"));
        let manager = SessionManager::new(MusicClient::new(None).unwrap(), store);
        let session = session("W_X_live");

        assert!(manager.activate(session.clone()).is_err());
        assert_eq!(manager.session(), Some(session));
    }
}
