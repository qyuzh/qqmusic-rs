use std::path::PathBuf;

use futures_util::StreamExt as _;
use reqwest::header::{REFERER, USER_AGENT};
use tokio::io::AsyncWriteExt as _;
use url::Url;

use crate::qqmusic::client::MusicClient;
use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::transport::{BROWSER_UA, MUSIC_REFERER};

impl MusicClient {
    pub async fn cache_image(&self, url: &str) -> Result<PathBuf, QqMusicError> {
        let parsed = Url::parse(url)?;
        let host = parsed
            .host_str()
            .ok_or_else(|| QqMusicError::UnsafeUrl("image URL has no host".into()))?
            .to_ascii_lowercase();
        let allowed = host.ends_with(".gtimg.cn")
            || host == "gtimg.cn"
            || host == "qq.com"
            || host.ends_with(".qq.com");
        if !allowed || !matches!(parsed.scheme(), "http" | "https") {
            return Err(QqMusicError::UnsafeUrl(format!(
                "unexpected image host {host}"
            )));
        }

        let cache_dir = dirs::cache_dir()
            .ok_or_else(|| QqMusicError::InvalidResponse("cache directory unavailable".into()))?
            .join("qqmusic-rs")
            .join("covers");
        tokio::fs::create_dir_all(&cache_dir).await?;
        let stem = format!("{:016x}", fnv1a(url));
        for existing in ["jpg", "png", "webp", "gif"] {
            let candidate = cache_dir.join(format!("{stem}.{existing}"));
            if tokio::fs::metadata(&candidate)
                .await
                .map(|metadata| metadata.len() > 0)
                .unwrap_or(false)
            {
                return Ok(candidate);
            }
        }

        let response = self
            .download_http
            .get(url)
            .header(USER_AGENT, BROWSER_UA)
            .header(REFERER, MUSIC_REFERER)
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(QqMusicError::Unavailable(format!(
                "cover CDN returned HTTP {status}"
            )));
        }
        if response.content_length().unwrap_or(0) > 16 * 1024 * 1024 {
            return Err(QqMusicError::Unavailable("cover image is too large".into()));
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("image/jpeg")
            .to_ascii_lowercase();
        if content_type.starts_with("text/") || content_type.contains("json") {
            return Err(QqMusicError::Unavailable(format!(
                "cover CDN returned {content_type}"
            )));
        }
        let extension = if content_type.contains("png") {
            "png"
        } else if content_type.contains("webp") {
            "webp"
        } else if content_type.contains("gif") {
            "gif"
        } else {
            "jpg"
        };
        let path = cache_dir.join(format!("{stem}.{extension}"));
        let temp_path = cache_dir.join(format!("{stem}.{extension}.part"));
        let mut file = tokio::fs::File::create(&temp_path).await?;
        let mut body = response.bytes_stream();
        let mut written = 0u64;
        while let Some(chunk) = body.next().await {
            let chunk = chunk?;
            written = written.saturating_add(chunk.len() as u64);
            if written > 16 * 1024 * 1024 {
                drop(file);
                let _ = tokio::fs::remove_file(&temp_path).await;
                return Err(QqMusicError::Unavailable("cover image is too large".into()));
            }
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        drop(file);
        if written == 0 {
            let _ = tokio::fs::remove_file(&temp_path).await;
            return Err(QqMusicError::Unavailable("cover image is empty".into()));
        }
        if tokio::fs::rename(&temp_path, &path).await.is_err() {
            let _ = tokio::fs::remove_file(&path).await;
            tokio::fs::rename(&temp_path, &path).await?;
        }
        Ok(path)
    }
}

fn fnv1a(text: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}
