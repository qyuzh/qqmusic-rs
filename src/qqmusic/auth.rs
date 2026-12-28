use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use regex::Regex;
use reqwest::header::{ACCEPT, REFERER};
use serde_json::{Value, json};

use crate::qqmusic::client::MusicClient;
use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::models::{QrImage, QrPoll};
use crate::qqmusic::parsing::find_object_with_keys;
use crate::session::Session;

pub const WECHAT_APP_ID: &str = "wx48db31d50e334801";
const WECHAT_CONNECT_URL: &str = "https://open.weixin.qq.com/connect/qrconnect?appid=wx48db31d50e334801&redirect_uri=https%3A%2F%2Fy.qq.com%2Fportal%2Fwx_redirect.html%3Flogin_type%3D2%26surl%3Dhttps%3A%2F%2Fy.qq.com%2F&response_type=code&scope=snsapi_login&state=STATE&href=https%3A%2F%2Fy.qq.com%2Fmediastyle%2Fmusic_v17%2Fsrc%2Fcss%2Fpopup_wechat.css%23wechat_redirect";
const WECHAT_QR_BASE: &str = "https://open.weixin.qq.com/connect/qrcode/";
const WECHAT_POLL_URL: &str = "https://lp.open.weixin.qq.com/connect/l/qrconnect";

impl MusicClient {
    /// Create a QQ Music WeChat web-login QR code.
    ///
    /// The returned bytes are a JPEG/PNG image. The `uuid` is a temporary
    /// capability for this login attempt and should never be written to logs.
    pub async fn create_wechat_qr(&self) -> Result<QrImage, QqMusicError> {
        let html = self
            .auth_http
            .get(WECHAT_CONNECT_URL)
            .header(ACCEPT, "text/html,application/xhtml+xml")
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        let uuid = extract_wechat_uuid(&html)
            .ok_or_else(|| QqMusicError::InvalidResponse("WeChat login page has no uuid".into()))?;

        let response = self
            .auth_http
            .get(format!("{WECHAT_QR_BASE}{uuid}"))
            .header(REFERER, "https://open.weixin.qq.com/")
            .send()
            .await?
            .error_for_status()?;
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("image/jpeg")
            .to_string();
        let bytes = response.bytes().await?.to_vec();
        if bytes.is_empty() || bytes.len() > 2 * 1024 * 1024 {
            return Err(QqMusicError::InvalidResponse(
                "WeChat returned an invalid QR image".into(),
            ));
        }
        tracing::info!("WeChat login QR generated");
        Ok(QrImage {
            uuid,
            bytes,
            content_type,
        })
    }

    /// Poll the WeChat QR authorization endpoint once.
    ///
    /// The endpoint is a long poll. A timeout is mapped to `Waiting` because
    /// the QR code is still valid until the server returns 402/500. Once the
    /// phone reports `404` (scanned), pass `last = Some(404)` on subsequent
    /// polls; WeChat requires this cursor to advance to `405` after the user
    /// confirms on the phone.
    pub async fn poll_wechat_qr(
        &self,
        uuid: &str,
        last: Option<u32>,
    ) -> Result<QrPoll, QqMusicError> {
        if uuid.is_empty() {
            return Err(QqMusicError::InvalidResponse("missing QR uuid".into()));
        }
        let timestamp = now_millis().to_string();
        let mut request = self
            .auth_http
            .get(WECHAT_POLL_URL)
            .query(&[("uuid", uuid), ("_", timestamp.as_str())])
            .header(REFERER, "https://open.weixin.qq.com/")
            .timeout(Duration::from_secs(25));
        if let Some(last) = last {
            request = request.query(&[("last", last)]);
        }
        tracing::debug!(last, "sending WeChat QR long poll");
        let response = match request.send().await {
            Ok(response) => response,
            Err(error) if error.is_timeout() || error.is_connect() => {
                tracing::debug!(last, "WeChat QR poll timed out; continuing");
                return Ok(QrPoll::Waiting);
            }
            Err(error) => {
                tracing::warn!(last, error = %error, "WeChat QR poll request failed");
                return Err(error.into());
            }
        };
        let status = response.status();
        if !status.is_success() {
            return Err(QqMusicError::InvalidResponse(format!(
                "WeChat poll HTTP {status}"
            )));
        }
        let text = response.text().await?;
        tracing::debug!(
            last,
            body_len = text.len(),
            "received WeChat QR poll response"
        );
        let Some(errcode) = wechat_errcode_regex()
            .captures(&text)
            .and_then(|captures| captures.get(1))
            .and_then(|capture| capture.as_str().parse::<u32>().ok())
        else {
            tracing::warn!(
                last,
                body = %redact_wechat_code(&text),
                "WeChat QR poll response has no wx_errcode"
            );
            // Some gateways return an empty 200 while the long poll is still pending.
            return Ok(QrPoll::Waiting);
        };
        let code = wechat_code_regex()
            .captures(&text)
            .and_then(|captures| captures.get(1))
            .map(|capture| capture.as_str().trim().to_string())
            .unwrap_or_default();

        if errcode == 408 {
            tracing::debug!(last, "WeChat QR still waiting for scan");
        } else {
            tracing::info!(errcode, last, "WeChat QR status changed");
        }
        match errcode {
            408 => Ok(QrPoll::Waiting),
            404 => Ok(QrPoll::Scanned),
            403 => Ok(QrPoll::Cancelled),
            402 | 500 => Ok(QrPoll::Expired),
            405 => {
                if code.is_empty() {
                    return Err(QqMusicError::InvalidResponse(
                        "WeChat confirmed login without a code".into(),
                    ));
                }
                Ok(QrPoll::Authorized(code))
            }
            other => Err(QqMusicError::InvalidResponse(format!(
                "unknown WeChat QR status {other}"
            ))),
        }
    }

    pub async fn exchange_wechat_code(&self, code: &str) -> Result<Session, QqMusicError> {
        let comm = self.web_comm(Some(json!({
            "platform": "web",
            "tmeAppID": "qqmusic",
            "tmeLoginType": "1",
        })));
        let data = self
            .call_cgi(
                "music.login.LoginServer",
                "Login",
                json!({
                    "code": code,
                    "strAppid": WECHAT_APP_ID,
                }),
                comm,
                false,
            )
            .await?;

        let session = session_from_login_payload(&data, 1, &self.guid)?;
        tracing::info!("WeChat authorization exchanged for a QQ Music session");
        Ok(session)
    }

    /// Refresh a WeChat web session when QQ Music returned refresh credentials.
    /// Returns `None` when this session cannot be refreshed without another QR scan.
    pub async fn refresh_session(
        &self,
        session: &Session,
    ) -> Result<Option<Session>, QqMusicError> {
        let (Some(refresh_token), Some(refresh_key)) = (
            session.refresh_token.as_deref(),
            session.refresh_key.as_deref(),
        ) else {
            return Ok(None);
        };
        if refresh_token.is_empty() || refresh_key.is_empty() {
            return Ok(None);
        }

        let comm = self.web_comm_with_session(
            Some(session),
            Some(json!({
                "platform": "web",
                "tmeAppID": "qqmusic",
                "tmeLoginType": session.login_type.to_string(),
            })),
        );
        let data = self
            .call_cgi(
                "music.login.LoginServer",
                "Login",
                json!({
                    "openid": session.openid.clone().unwrap_or_default(),
                    "refresh_token": refresh_token,
                    "refresh_key": refresh_key,
                    "access_token": session.access_token.clone().unwrap_or_default(),
                    "str_musicid": session.musicid,
                    "musickey": session.musickey,
                    "unionid": session.unionid.clone().unwrap_or_default(),
                    "loginMode": 2,
                }),
                comm,
                false,
            )
            .await?;

        let mut next = session_from_login_payload(&data, session.login_type, &session.guid)?;
        if next.musicid != session.musicid {
            return Err(QqMusicError::InvalidResponse(
                "refresh returned a different account".into(),
            ));
        }
        if next.openid.is_none() {
            next.openid = session.openid.clone();
        }
        if next.unionid.is_none() {
            next.unionid = session.unionid.clone();
        }
        if next.refresh_token.is_none() {
            next.refresh_token = session.refresh_token.clone();
        }
        if next.refresh_key.is_none() {
            next.refresh_key = session.refresh_key.clone();
        }
        if next.access_token.is_none() {
            next.access_token = session.access_token.clone();
        }
        if next.nickname.is_empty() {
            next.nickname = session.nickname.clone();
        }
        if next.avatar_url.is_empty() {
            next.avatar_url = session.avatar_url.clone();
        }
        Ok(Some(next))
    }
}

pub(super) fn session_from_login_payload(
    data: &Value,
    login_type: u8,
    guid: &str,
) -> Result<Session, QqMusicError> {
    let object = find_object_with_keys(data, &["musickey"])
        .or_else(|| data.get("data").filter(|value| value.is_object()))
        .ok_or_else(|| QqMusicError::InvalidResponse("login payload has no musickey".into()))?;

    let musickey = text_field(object, &["musickey", "qm_keyst", "qqmusic_key"])
        .filter(|value| !value.is_empty())
        .ok_or_else(|| QqMusicError::InvalidResponse("login payload has no musickey".into()))?;
    let musicid = text_field(
        object,
        &["str_musicid", "strMusicid", "musicid", "uin", "qq"],
    )
    .filter(|value| !value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit()))
    .ok_or_else(|| QqMusicError::InvalidResponse("login payload has no musicid".into()))?;

    let key_expires_in = object
        .get("keyExpiresIn")
        .and_then(value_to_u64)
        .or_else(|| object.get("expiration").and_then(value_to_u64));
    let created_at = object.get("musickeyCreateTime").and_then(value_to_u64);
    let expired_at = object.get("expired_at").and_then(value_to_u64);
    let expires_at_ms = expired_at
        .map(|value| {
            if value > 1_000_000_000_000 {
                value
            } else {
                value * 1000
            }
        })
        .or_else(|| {
            created_at
                .zip(key_expires_in)
                .map(|(created, expires)| created.saturating_add(expires).saturating_mul(1000))
        })
        .or_else(|| {
            key_expires_in.map(|expires| now_millis().saturating_add(expires.saturating_mul(1000)))
        });

    Ok(Session {
        musicid,
        musickey,
        login_type,
        guid: guid.to_string(),
        nickname: text_field(object, &["nick", "nickname", "name"]).unwrap_or_default(),
        avatar_url: text_field(object, &["logo", "headurl", "avatar_url", "avatar"])
            .unwrap_or_default(),
        openid: non_empty_text(object, &["openid"]),
        unionid: non_empty_text(object, &["unionid"]),
        refresh_token: non_empty_text(object, &["refresh_token"]),
        refresh_key: non_empty_text(object, &["refresh_key"]),
        access_token: non_empty_text(object, &["access_token"]),
        encrypt_uin: non_empty_text(object, &["encryptUin", "euin"]),
        expires_at_ms,
    })
}

fn text_field(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(found) = value.get(*key) {
            let text = match found {
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                _ => String::new(),
            };
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn non_empty_text(value: &Value, keys: &[&str]) -> Option<String> {
    text_field(value, keys).filter(|text| !text.trim().is_empty())
}

fn value_to_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

fn wechat_uuid_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r#"(?:uuid=|/connect/qrcode/)([A-Za-z0-9_-]{8,})"#)
            .expect("valid WeChat uuid regex")
    })
}

fn wechat_errcode_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r"wx_errcode\s*=\s*(\d+)").expect("valid WeChat errcode regex"))
}

fn wechat_code_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r#"wx_code\s*=\s*['"]([^'"]*)['"]"#).expect("valid WeChat code regex")
    })
}

fn redact_wechat_code(text: &str) -> String {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    let regex = REGEX.get_or_init(|| {
        Regex::new(r#"wx_code\s*=\s*'[^']*'"#).expect("valid WeChat redaction regex")
    });
    regex.replace_all(text, "wx_code='<redacted>'").into_owned()
}

fn extract_wechat_uuid(html: &str) -> Option<String> {
    wechat_uuid_regex()
        .captures(html)
        .and_then(|captures| captures.get(1))
        .map(|capture| capture.as_str().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_uuid_from_both_page_forms() {
        assert_eq!(
            extract_wechat_uuid(r#"var x = "uuid=ABCdef123456&foo=1""#),
            Some("ABCdef123456".into())
        );
        assert_eq!(
            extract_wechat_uuid(
                r#"<img src="https://open.weixin.qq.com/connect/qrcode/XYZ_123456789">"#
            ),
            Some("XYZ_123456789".into())
        );
    }

    #[test]
    fn parses_wechat_poll_status_formats() {
        let waiting = "window.wx_errcode=408;window.wx_code='';";
        assert_eq!(
            wechat_errcode_regex()
                .captures(waiting)
                .unwrap()
                .get(1)
                .unwrap()
                .as_str(),
            "408"
        );
        let auth = "window.wx_errcode=405; window.wx_code='ABC123';";
        assert_eq!(
            wechat_errcode_regex()
                .captures(auth)
                .unwrap()
                .get(1)
                .unwrap()
                .as_str(),
            "405"
        );
        assert_eq!(
            wechat_code_regex()
                .captures(auth)
                .unwrap()
                .get(1)
                .unwrap()
                .as_str(),
            "ABC123"
        );
    }

    #[test]
    fn builds_session_without_precision_loss() {
        let payload = json!({
            "musicid": "12345678901234567890",
            "str_musicid": "12345678901234567890",
            "musickey": "W_X_SECRET_KEY",
            "nick": "测试用户",
            "logo": "https://example.invalid/avatar.jpg",
            "openid": "openid-1",
            "refresh_token": "refresh-1",
            "refresh_key": "refresh-key-1",
            "musickeyCreateTime": 1_700_000_000u64,
            "keyExpiresIn": 7_776_000u64,
        });
        let session = session_from_login_payload(&payload, 1, "guid").unwrap();
        assert_eq!(session.musicid, "12345678901234567890");
        assert_eq!(session.musickey, "W_X_SECRET_KEY");
        assert_eq!(session.login_type, 1);
        assert_eq!(session.nickname, "测试用户");
        assert_eq!(session.refresh_key.as_deref(), Some("refresh-key-1"));
        assert_eq!(session.guid, "guid");
        assert_eq!(
            session.expires_at_ms,
            Some(1_700_000_000_000 + 7_776_000_000)
        );
    }
}
