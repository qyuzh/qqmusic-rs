use std::path::PathBuf;

use futures_util::StreamExt as _;
use reqwest::header::{REFERER, USER_AGENT};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt as _;
use uuid::Uuid;

use crate::qqmusic::client::MusicClient;
use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::models::{Quality, StreamInfo, Track};
use crate::qqmusic::transport::{BROWSER_UA, MUSIC_REFERER, safe_media_url};

impl MusicClient {
    pub async fn stream_url(
        &self,
        track: &Track,
        quality: Quality,
    ) -> Result<StreamInfo, QqMusicError> {
        if track.mid.is_empty() {
            return Err(QqMusicError::InvalidResponse("track has no MID".into()));
        }
        let session = self.session();
        let detail = if track.media_mid.is_empty() {
            Some(self.song_detail(&track.mid).await?)
        } else {
            None
        };
        let media_mid = detail
            .as_ref()
            .map(|track| track.media_mid.as_str())
            .filter(|value| !value.is_empty())
            .or_else(|| (!track.media_mid.is_empty()).then_some(track.media_mid.as_str()))
            .unwrap_or(track.mid.as_str());

        let mut candidates = Vec::new();
        match (session.is_some(), quality) {
            (true, Quality::Lossless) => {
                candidates.extend([Quality::Lossless, Quality::High, Quality::Standard]);
            }
            (true, Quality::High) => {
                candidates.extend([Quality::High, Quality::Standard]);
            }
            (true, Quality::Standard) | (false, Quality::Standard) => {
                candidates.push(Quality::Standard);
            }
            (_, other) => candidates.push(other),
        }

        let mut preview_url: Option<(String, String)> = None;
        let mut last_error: Option<QqMusicError> = None;
        let mut last_detail = String::new();

        for candidate in candidates {
            let filename = format!(
                "{}{}{}.{}",
                candidate.prefix(),
                track.mid,
                media_mid,
                candidate.extension()
            );
            let (module, method, param, comm) = if let Some(session) = session.as_ref() {
                let param = json!({
                    "filename": [filename],
                    "guid": self.guid,
                    "songmid": [track.mid],
                    "songtype": [0],
                    "uin": session.musicid,
                    "ctx": 0,
                });
                (
                    "music.vkey.GetVkey",
                    "UrlGetVkey",
                    param,
                    self.web_comm(None),
                )
            } else {
                let param = json!({
                    "filename": [filename],
                    "guid": self.guid,
                    "songmid": [track.mid],
                    "songtype": [0],
                    "uin": "0",
                    "loginflag": 1,
                    "platform": "20",
                });
                (
                    "vkey.GetVkeyServer",
                    "CgiGetVkey",
                    param,
                    self.mobile_comm(),
                )
            };

            let response = self.call_cgi(module, method, param, comm, true).await;
            let data = match response {
                Ok(data) => data,
                Err(error) => {
                    // Some web sessions prefer the mobile-authenticated comm. Retry
                    // only the authenticated VKey endpoint with that profile.
                    if session.is_some() && module == "music.vkey.GetVkey" {
                        let retry_param = json!({
                            "filename": [filename],
                            "guid": self.guid,
                            "songmid": [track.mid],
                            "songtype": [0],
                            "uin": session.as_ref().map(|s| s.musicid.clone()).unwrap_or_default(),
                            "ctx": 0,
                        });
                        match self
                            .call_cgi(module, method, retry_param, self.mobile_auth_comm(), true)
                            .await
                        {
                            Ok(data) => data,
                            Err(retry_error) => {
                                last_error = Some(retry_error);
                                continue;
                            }
                        }
                    } else {
                        last_error = Some(error);
                        continue;
                    }
                }
            };

            last_detail = data
                .get("msg")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let expires = data
                .get("expiration")
                .and_then(Value::as_u64)
                .unwrap_or(7200);
            let sips = data
                .get("sip")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let default_sip = sips
                .iter()
                .find(|sip| safe_media_url(sip, "").is_ok())
                .cloned()
                .unwrap_or_else(|| "https://isure.stream.qqmusic.qq.com/".into());

            if preview_url.is_none() {
                let preview = data
                    .get("testfilewifi")
                    .or_else(|| data.get("testfile2g"))
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty());
                if let Some(preview) = preview
                    && let Ok(url) = safe_media_url(&default_sip, preview)
                {
                    preview_url = Some((url, filename.clone()));
                }
            }

            if let Some(info) = data
                .get("midurlinfo")
                .and_then(Value::as_array)
                .and_then(|items| items.first())
            {
                let raw = info
                    .get("wifiurl")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                    .or_else(|| {
                        info.get("purl")
                            .and_then(Value::as_str)
                            .filter(|value| !value.is_empty() && !value.contains("RS02"))
                    });
                if let Some(raw) = raw
                    && let Ok(url) = safe_media_url(&default_sip, raw)
                {
                    return Ok(StreamInfo {
                        url,
                        quality: candidate,
                        preview: false,
                        expires_in_secs: expires,
                        filename,
                    });
                }
            }
        }

        if let Some((url, filename)) = preview_url {
            return Ok(StreamInfo {
                url,
                quality: Quality::Preview,
                preview: true,
                expires_in_secs: 300,
                filename,
            });
        }

        if session.is_none() {
            return Err(QqMusicError::AuthRequired);
        }
        if let Some(error) = last_error {
            return Err(error);
        }
        Err(QqMusicError::Unavailable(if last_detail.is_empty() {
            "QQ Music did not return a playable URL".into()
        } else {
            last_detail
        }))
    }

    pub async fn download_stream(
        &self,
        track_mid: &str,
        stream: &StreamInfo,
    ) -> Result<PathBuf, QqMusicError> {
        if track_mid.is_empty() || track_mid.chars().any(|ch| !ch.is_ascii_alphanumeric()) {
            return Err(QqMusicError::InvalidResponse("invalid track MID".into()));
        }
        let cache_dir = dirs::cache_dir()
            .ok_or_else(|| QqMusicError::InvalidResponse("cache directory unavailable".into()))?
            .join("qqmusic-rs")
            .join("audio");
        tokio::fs::create_dir_all(&cache_dir).await?;
        let path = cache_dir.join(stream.quality.cache_filename(track_mid));
        if let Ok(metadata) = tokio::fs::metadata(&path).await {
            if metadata.len() >= 2048 {
                return Ok(path);
            }
            let _ = tokio::fs::remove_file(&path).await;
        }

        let response = self
            .download_http
            .get(&stream.url)
            .header(USER_AGENT, BROWSER_UA)
            .header(REFERER, MUSIC_REFERER)
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(QqMusicError::Unavailable(format!(
                "audio CDN returned HTTP {status}"
            )));
        }
        if let Some(content_type) = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
        {
            let lower = content_type.to_ascii_lowercase();
            if lower.starts_with("text/") || lower.contains("json") {
                return Err(QqMusicError::Unavailable(format!(
                    "audio CDN returned {content_type}"
                )));
            }
        }

        // Use a unique partial file so concurrent downloads of the same track
        // cannot truncate each other before the final atomic rename.
        let temp_path = cache_dir.join(format!(
            "{}-{}.{}.{}.part",
            track_mid,
            stream.quality.cache_key(),
            stream.quality.extension(),
            Uuid::new_v4().simple()
        ));
        let mut file = tokio::fs::File::create(&temp_path).await?;
        let mut body = response.bytes_stream();
        let mut written = 0u64;
        while let Some(chunk) = body.next().await {
            let chunk = chunk?;
            written = written.saturating_add(chunk.len() as u64);
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        drop(file);

        if written < 2048 {
            // QQ Music sometimes returns a tiny, valid-looking M4A container
            // when no trial stream exists (exactly 100 bytes in practice).
            // Treat it as unavailable instead of handing it to the decoder.
            let _ = tokio::fs::remove_file(&temp_path).await;
            if self.session().is_none() {
                return Err(QqMusicError::AuthRequired);
            }
            return Err(QqMusicError::Unavailable(
                "QQ 音乐返回了空试听片段，请检查账号权益后重试".into(),
            ));
        }

        if tokio::fs::rename(&temp_path, &path).await.is_err() {
            let _ = tokio::fs::remove_file(&path).await;
            tokio::fs::rename(&temp_path, &path).await?;
        }
        Ok(path)
    }
}
