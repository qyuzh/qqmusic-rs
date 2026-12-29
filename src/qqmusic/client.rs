use std::sync::{Arc, RwLock};
use std::time::Duration;

use reqwest::Client;
use reqwest::cookie::Jar;
use reqwest::header::{COOKIE, REFERER, USER_AGENT};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::transport::{
    BROWSER_UA, MOBILE_UA, MUSIC_REFERER, MUSICU_URL, hash33, safe_account_number,
};
use crate::session::Session;

#[derive(Clone)]
pub struct MusicClient {
    pub(super) api_http: Client,
    pub(super) auth_http: Client,
    pub(super) download_http: Client,
    pub(super) session: Arc<RwLock<Option<Session>>>,
    pub(super) guid: String,
}

pub(super) struct CgiResponse {
    pub(super) data: Value,
    pub(super) set_cookies: Vec<String>,
}

impl MusicClient {
    pub fn new(session: Option<Session>) -> Result<Self, QqMusicError> {
        let guid = session
            .as_ref()
            .map(|session| session.guid.clone())
            .filter(|guid| !guid.is_empty())
            .unwrap_or_else(|| Uuid::new_v4().simple().to_string());

        let api_http = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(20))
            .build()?;
        let auth_http = Client::builder()
            .cookie_provider(Arc::new(Jar::default()))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(40))
            .user_agent(BROWSER_UA)
            .build()?;
        let download_http = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(45))
            .build()?;

        Ok(Self {
            api_http,
            auth_http,
            download_http,
            session: Arc::new(RwLock::new(session)),
            guid,
        })
    }

    pub fn session(&self) -> Option<Session> {
        self.session.read().ok().and_then(|guard| guard.clone())
    }

    pub fn set_session(&self, session: Option<Session>) {
        if let Ok(mut guard) = self.session.write() {
            *guard = session;
        }
    }

    pub fn update_session<F>(&self, update: F) -> Option<Session>
    where
        F: FnOnce(&mut Session),
    {
        let mut guard = self.session.write().ok()?;
        let session = guard.as_mut()?;
        update(session);
        Some(session.clone())
    }

    /// Atomically replace a session only if its credentials are still the ones
    /// the caller started from. This prevents a concurrent logout or QR login
    /// from being overwritten by a late refresh response.
    pub fn replace_session_if_matches(&self, expected: &Session, next: Session) -> bool {
        let Ok(mut guard) = self.session.write() else {
            return false;
        };
        let still_same = guard.as_ref().is_some_and(|current| {
            current.musicid == expected.musicid && current.musickey == expected.musickey
        });
        if still_same {
            *guard = Some(next);
        }
        still_same
    }

    pub fn is_logged_in(&self) -> bool {
        self.session().is_some()
    }

    pub fn guid(&self) -> &str {
        &self.guid
    }

    pub(super) fn cookie_header(&self) -> Option<String> {
        self.session().map(|session| session.cookie_header())
    }

    pub(super) fn mobile_comm(&self) -> Value {
        let session = self.session();
        let uin = session
            .as_ref()
            .map(|session| session.musicid.clone())
            .unwrap_or_else(|| "0".into());
        let mut comm = Map::new();
        comm.insert("ct".into(), json!(11));
        comm.insert("cv".into(), json!(0));
        comm.insert("uin".into(), Value::String(uin));
        comm.insert("format".into(), json!("json"));
        if let Some(session) = session {
            comm.insert("qq".into(), Value::String(session.musicid));
            comm.insert("authst".into(), Value::String(session.musickey));
            comm.insert("tmeLoginType".into(), json!(session.login_type));
        }
        Value::Object(comm)
    }

    pub(super) fn mobile_auth_comm(&self) -> Value {
        self.mobile_auth_comm_with_session(self.session().as_ref())
    }

    pub(super) fn mobile_auth_comm_with_session(&self, session: Option<&Session>) -> Value {
        let uin = session
            .map(|session| session.musicid.clone())
            .unwrap_or_else(|| "0".into());
        let mut comm = Map::new();
        comm.insert("ct".into(), json!(11));
        comm.insert("cv".into(), json!(14090008));
        comm.insert("v".into(), json!(14090008));
        comm.insert("chid".into(), json!("10003505"));
        comm.insert("tmeAppID".into(), json!("qqmusic"));
        comm.insert("uin".into(), Value::String(uin));
        if let Some(session) = session {
            comm.insert("qq".into(), Value::String(session.musicid.clone()));
            comm.insert("authst".into(), Value::String(session.musickey.clone()));
            comm.insert("tmeLoginType".into(), json!(session.login_type));
        }
        Value::Object(comm)
    }

    pub(super) fn web_comm(&self, overrides: Option<Value>) -> Value {
        self.web_comm_with_session(self.session().as_ref(), overrides)
    }

    pub(super) fn web_comm_with_session(
        &self,
        session: Option<&Session>,
        overrides: Option<Value>,
    ) -> Value {
        let uin = session
            .map(|session| session.musicid.clone())
            .unwrap_or_else(|| "0".into());
        let g_tk = session
            .map(|session| hash33(&session.musickey, 5381))
            .unwrap_or(5381);
        let uin_value = safe_account_number(&uin);

        let mut comm = Map::new();
        comm.insert("ct".into(), json!(24));
        comm.insert("cv".into(), json!(4747474));
        comm.insert("platform".into(), json!("yqq.json"));
        comm.insert("chid".into(), json!("0"));
        comm.insert("uin".into(), uin_value);
        comm.insert("g_tk".into(), json!(g_tk));
        comm.insert("g_tk_new_20200303".into(), json!(g_tk));
        comm.insert("format".into(), json!("json"));
        comm.insert("inCharset".into(), json!("utf-8"));
        comm.insert("outCharset".into(), json!("utf-8"));
        comm.insert("notice".into(), json!(0));
        comm.insert("need_new_code".into(), json!(1));

        if let Some(session) = session {
            comm.insert("qq".into(), Value::String(session.musicid.clone()));
            comm.insert("authst".into(), Value::String(session.musickey.clone()));
            comm.insert("tmeLoginType".into(), json!(session.login_type));
        }

        if let Some(Value::Object(overrides)) = overrides {
            for (key, value) in overrides {
                if value.is_null() {
                    comm.remove(&key);
                } else {
                    comm.insert(key, value);
                }
            }
        }
        Value::Object(comm)
    }

    pub(super) async fn call_cgi(
        &self,
        module: &str,
        method: &str,
        param: Value,
        comm: Value,
        include_cookie: bool,
    ) -> Result<Value, QqMusicError> {
        Ok(self
            .call_cgi_raw(module, method, param, comm, include_cookie, None)
            .await?
            .data)
    }

    pub(super) async fn call_cgi_raw(
        &self,
        module: &str,
        method: &str,
        param: Value,
        comm: Value,
        include_cookie: bool,
        cookie_override: Option<String>,
    ) -> Result<CgiResponse, QqMusicError> {
        let payload = json!({
            "comm": comm,
            "req_0": {
                "module": module,
                "method": method,
                "param": param,
            }
        });

        let mut request = self
            .api_http
            .post(MUSICU_URL)
            .header(USER_AGENT, MOBILE_UA)
            .header(REFERER, MUSIC_REFERER)
            .header("Origin", MUSIC_REFERER)
            .json(&payload);
        let cookie =
            cookie_override.or_else(|| include_cookie.then(|| self.cookie_header()).flatten());
        if let Some(cookie) = cookie {
            request = request.header(COOKIE, cookie);
        }

        let response = request.send().await?;
        let status = response.status();
        let set_cookies = response
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok().map(str::to_string))
            .collect::<Vec<_>>();
        let text = response.text().await?;
        if !status.is_success() {
            return Err(QqMusicError::InvalidResponse(format!(
                "HTTP {status}: {}",
                text.chars().take(180).collect::<String>()
            )));
        }
        let body: Value = serde_json::from_str(&text)?;
        let top_code = body.get("code").and_then(Value::as_i64).unwrap_or(0);
        let req = body
            .get("req_0")
            .ok_or_else(|| QqMusicError::InvalidResponse("missing req_0".into()))?;
        let req_code = req.get("code").and_then(Value::as_i64).unwrap_or(0);
        let subcode = req.get("subcode").and_then(Value::as_i64);
        let subcode_nonzero = subcode.unwrap_or(0) != 0;
        let data = req.get("data").cloned().unwrap_or(Value::Null);
        let data_code = data.get("code").and_then(Value::as_i64).unwrap_or(0);
        let data_retcode = data.get("retcode").and_then(Value::as_i64).unwrap_or(0);
        let has_error = top_code != 0
            || req_code != 0
            || subcode_nonzero
            || data_code != 0
            || data_retcode != 0;

        if has_error {
            let effective_code = if req_code != 0 {
                req_code
            } else if top_code != 0 {
                top_code
            } else if subcode_nonzero {
                subcode.unwrap_or(-1)
            } else if data_code != 0 {
                data_code
            } else {
                data_retcode
            };
            let detail = data
                .get("msg")
                .or_else(|| data.get("message"))
                .or_else(|| req.get("msg"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if include_cookie && self.session().is_some() && matches!(effective_code, 301 | 1000) {
                return Err(QqMusicError::SessionExpired);
            }
            return Err(QqMusicError::Api {
                module: module.to_string(),
                method: method.to_string(),
                code: effective_code,
                subcode,
                code_text: format!("{top_code}/{req_code}/{data_code}/{data_retcode}"),
                detail,
            });
        }

        let data = if data.is_null() { req.clone() } else { data };
        Ok(CgiResponse { data, set_cookies })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_session(musickey: &str) -> Session {
        Session {
            musicid: "123456789012345678".into(),
            musickey: musickey.into(),
            login_type: 1,
            guid: "0123456789abcdef0123456789abcdef".into(),
            nickname: String::new(),
            avatar_url: String::new(),
            openid: Some("openid".into()),
            unionid: None,
            refresh_token: Some("refresh-token".into()),
            refresh_key: None,
            access_token: None,
            encrypt_uin: None,
            expires_at_ms: None,
        }
    }

    #[test]
    fn replace_session_is_compare_and_swap() {
        let original = test_session("original");
        let stale_expected = test_session("stale");
        let replacement = test_session("replacement");
        let client = MusicClient::new(Some(original.clone())).unwrap();

        assert!(!client.replace_session_if_matches(&stale_expected, replacement.clone()));
        assert_eq!(client.session(), Some(original.clone()));

        assert!(client.replace_session_if_matches(&original, replacement.clone()));
        assert_eq!(client.session(), Some(replacement));
    }

    #[test]
    fn update_session_modifies_the_current_session() {
        let client = MusicClient::new(Some(test_session("key"))).unwrap();

        let updated = client
            .update_session(|session| {
                session.nickname = "测试账号".into();
                session.avatar_url = "https://example.invalid/avatar.png".into();
            })
            .unwrap();

        assert_eq!(updated.nickname, "测试账号");
        assert_eq!(updated.avatar_url, "https://example.invalid/avatar.png");
        assert_eq!(client.session(), Some(updated));
    }
}
