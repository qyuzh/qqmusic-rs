use serde_json::{Value, json};
use url::Url;

use crate::qqmusic::error::QqMusicError;

pub(super) const MUSICU_URL: &str = "https://u.y.qq.com/cgi-bin/musicu.fcg";
pub(super) const MUSIC_REFERER: &str = "https://y.qq.com/";
pub(super) const MOBILE_UA: &str = "QQMusic 20090008(android 14)";
pub(super) const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

pub(super) fn safe_account_number(uin: &str) -> Value {
    if let Ok(number) = uin.parse::<i64>()
        && number.unsigned_abs() <= 9_007_199_254_740_991
    {
        return json!(number);
    }
    if uin.is_empty() {
        json!(0)
    } else {
        Value::String(uin.to_string())
    }
}

pub(super) fn hash33(value: &str, initial: u32) -> u32 {
    let mut hash = initial;
    for byte in value.as_bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(*byte as u32);
    }
    hash & 0x7fff_ffff
}

pub(super) fn safe_media_url(base: &str, raw: &str) -> Result<String, QqMusicError> {
    let candidate = if raw.starts_with("http://") || raw.starts_with("https://") {
        Url::parse(raw)
    } else {
        let mut base_url = Url::parse(base)?;
        if base_url.scheme() == "http" {
            let _ = base_url.set_scheme("https");
        }
        if !base_url.path().ends_with('/') {
            base_url.set_path(&format!("{}/", base_url.path()));
        }
        base_url.join(raw)
    }
    .map_err(|error| QqMusicError::UnsafeUrl(error.to_string()))?;

    let host = candidate
        .host_str()
        .ok_or_else(|| QqMusicError::UnsafeUrl("missing host".into()))?
        .to_ascii_lowercase();
    if candidate.scheme() != "https" && candidate.scheme() != "http" {
        return Err(QqMusicError::UnsafeUrl("unsupported scheme".into()));
    }
    if host != "qq.com" && !host.ends_with(".qq.com") {
        return Err(QqMusicError::UnsafeUrl(format!("unexpected host {host}")));
    }
    let mut candidate = candidate;
    if candidate.scheme() == "http" {
        let _ = candidate.set_scheme("https");
    }
    Ok(candidate.to_string())
}

impl From<url::ParseError> for QqMusicError {
    fn from(error: url::ParseError) -> Self {
        QqMusicError::UnsafeUrl(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash33_matches_qq_gtk_formula() {
        assert_eq!(hash33("abc", 5381), 193485963);
        assert_eq!(hash33("", 5381), 5381);
    }

    #[test]
    fn media_url_is_restricted_to_qq_hosts() {
        let url =
            safe_media_url("http://ws.stream.qqmusic.qq.com/", "M500abc.mp3?vkey=test").unwrap();
        assert_eq!(
            url,
            "https://ws.stream.qqmusic.qq.com/M500abc.mp3?vkey=test"
        );
        assert!(safe_media_url("https://example.com/", "file.mp3").is_err());
    }
}
