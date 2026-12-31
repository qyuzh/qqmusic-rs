use reqwest::header::{REFERER, USER_AGENT};
use serde_json::{Value, json};

use crate::qqmusic::client::MusicClient;
use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::models::SearchResult;
use crate::qqmusic::parsing::{normalize_track, value_to_usize};
use crate::qqmusic::transport::{BROWSER_UA, MUSIC_REFERER};

const LEGACY_SEARCH_URL: &str = "https://c.y.qq.com/soso/fcgi-bin/search_cp";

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
}
