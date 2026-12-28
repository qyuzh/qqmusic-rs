use std::path::PathBuf;

use futures_util::StreamExt as _;
use reqwest::header::{REFERER, USER_AGENT};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt as _;
use url::Url;

use crate::qqmusic::client::MusicClient;
use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::models::{Lyrics, SearchResult, Track};
use crate::qqmusic::parsing::{decode_possible_base64, normalize_track, value_to_usize};
use crate::qqmusic::transport::{BROWSER_UA, MUSIC_REFERER};

const LEGACY_SEARCH_URL: &str = "https://c.y.qq.com/soso/fcgi-bin/search_cp";
const LEGACY_LYRIC_URL: &str = "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg";

impl MusicClient {
    pub async fn search(
        &self,
        query: &str,
        page: usize,
        limit: usize,
    ) -> Result<SearchResult, QqMusicError> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(SearchResult::default());
        }
        let page = page.max(1);
        let limit = limit.clamp(1, 50);

        let desktop = self.search_desktop(query, page, limit).await;
        if let Ok(result) = &desktop
            && !result.tracks.is_empty()
        {
            return Ok(result.clone());
        }

        match self.search_legacy(query, page, limit).await {
            Ok(result) => Ok(result),
            Err(fallback_error) => match desktop {
                Err(primary_error) => Err(primary_error),
                Ok(_) => Err(fallback_error),
            },
        }
    }

    async fn search_desktop(
        &self,
        query: &str,
        page: usize,
        limit: usize,
    ) -> Result<SearchResult, QqMusicError> {
        let data = self
            .call_cgi(
                "music.search.SearchCgiService",
                "DoSearchForQQMusicDesktop",
                json!({
                    "query": query,
                    "search_type": 0,
                    "num_per_page": limit,
                    "page_num": page,
                }),
                self.mobile_comm(),
                true,
            )
            .await?;
        let list = data
            .pointer("/body/song/list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let total = data
            .pointer("/meta/sum")
            .and_then(value_to_usize)
            .unwrap_or(list.len());
        let tracks = list.iter().filter_map(normalize_track).collect::<Vec<_>>();
        Ok(SearchResult {
            has_more: page.saturating_mul(limit) < total,
            tracks,
            total,
            page,
        })
    }

    async fn search_legacy(
        &self,
        query: &str,
        page: usize,
        limit: usize,
    ) -> Result<SearchResult, QqMusicError> {
        let response = self
            .api_http
            .get(LEGACY_SEARCH_URL)
            .query(&[
                ("w", query.to_string()),
                ("p", page.to_string()),
                ("n", limit.to_string()),
                ("format", "json".to_string()),
            ])
            .header(USER_AGENT, BROWSER_UA)
            .header(REFERER, MUSIC_REFERER)
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(QqMusicError::InvalidResponse(format!(
                "legacy search HTTP {status}"
            )));
        }
        let body: Value = response.json().await?;
        let song = body.pointer("/data/song").cloned().unwrap_or(Value::Null);
        let list = song
            .get("list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let total = song
            .get("totalnum")
            .and_then(value_to_usize)
            .unwrap_or(list.len());
        let tracks = list.iter().filter_map(normalize_track).collect::<Vec<_>>();
        Ok(SearchResult {
            has_more: page.saturating_mul(limit) < total,
            tracks,
            total,
            page,
        })
    }

    pub async fn song_detail(&self, mid: &str) -> Result<Track, QqMusicError> {
        let data = self
            .call_cgi(
                "music.pf_song_detail_svr",
                "get_song_detail_yqq",
                json!({
                    "song_type": 0,
                    "song_mid": mid,
                    "song_id": "0",
                }),
                self.mobile_comm(),
                true,
            )
            .await?;
        let track_info = data
            .get("track_info")
            .cloned()
            .ok_or_else(|| QqMusicError::InvalidResponse("missing track_info".into()))?;
        normalize_track(&track_info)
            .ok_or_else(|| QqMusicError::InvalidResponse("track has no MID".into()))
    }

    /// Download a cover image into the local cache. GPUI's image element
    /// intentionally has no remote HTTP client on native builds, so the app
    /// fetches images here and renders local files instead.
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

    pub async fn lyrics(&self, mid: &str) -> Result<Lyrics, QqMusicError> {
        if let Ok(response) = self
            .api_http
            .get(LEGACY_LYRIC_URL)
            .query(&[("songmid", mid), ("format", "json"), ("nobase64", "0")])
            .header(USER_AGENT, BROWSER_UA)
            .header(REFERER, MUSIC_REFERER)
            .send()
            .await
            && response.status().is_success()
            && let Ok(body) = response.json::<Value>().await
        {
            let lyric =
                decode_possible_base64(body.get("lyric").and_then(Value::as_str).unwrap_or(""));
            let translation =
                decode_possible_base64(body.get("trans").and_then(Value::as_str).unwrap_or(""));
            if !lyric.trim().is_empty() {
                return Ok(Lyrics {
                    lrc: lyric,
                    translation,
                });
            }
        }

        let data = self
            .call_cgi(
                "music.musichallSong.PlayLyricInfo",
                "GetPlayLyricInfo",
                json!({
                    "songMID": mid,
                    "songName": "",
                    "singerName": "",
                    "albumName": "",
                    "interval": 0,
                    "crypt": 0,
                    "ct": 19,
                    "cv": 2111,
                    "lrc_t": 0,
                    "qrc": 0,
                    "qrc_t": 0,
                    "roma": 0,
                    "roma_t": 0,
                    "trans": 1,
                    "trans_t": 0,
                    "type": 0,
                }),
                self.mobile_comm(),
                true,
            )
            .await?;
        Ok(Lyrics {
            lrc: decode_possible_base64(data.get("lyric").and_then(Value::as_str).unwrap_or("")),
            translation: decode_possible_base64(
                data.get("trans").and_then(Value::as_str).unwrap_or(""),
            ),
        })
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
