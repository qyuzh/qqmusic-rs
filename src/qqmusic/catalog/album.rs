use serde_json::json;

use super::COLLECTION_PAGE_LIMIT;
use super::ensure_collection_mid;
use crate::qqmusic::client::MusicClient;
use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::models::{AlbumDetail, Track, TrackPage};
use crate::qqmusic::parsing::{normalize_album_detail, normalize_track_page};

impl MusicClient {
    pub async fn album_detail(&self, album_mid: &str) -> Result<AlbumDetail, QqMusicError> {
        ensure_collection_mid(album_mid, "album")?;
        let data = self
            .call_cgi(
                "music.musichallAlbum.AlbumInfoServer",
                "GetAlbumDetail",
                json!({ "albumMid": album_mid, "albumID": 0 }),
                self.web_comm(None),
                true,
            )
            .await?;
        normalize_album_detail(&data, album_mid)
            .ok_or_else(|| QqMusicError::InvalidResponse("album detail has no MID".into()))
    }

    pub async fn album_songs(
        &self,
        album_mid: &str,
        page: usize,
        limit: usize,
    ) -> Result<TrackPage, QqMusicError> {
        ensure_collection_mid(album_mid, "album")?;
        let page = page.max(1);
        let limit = limit.clamp(1, COLLECTION_PAGE_LIMIT);
        let data = self
            .call_cgi(
                "music.musichallAlbum.AlbumSongList",
                "GetAlbumSongList",
                json!({
                    "albumMid": album_mid,
                    "albumID": 0,
                    "begin": (page - 1).saturating_mul(limit),
                    "num": limit,
                    "order": 2,
                }),
                self.web_comm(None),
                true,
            )
            .await?;
        Ok(normalize_track_page(&data, page, limit))
    }

    pub async fn album_tracks(&self, album_mid: &str) -> Result<Vec<Track>, QqMusicError> {
        let mut tracks = Vec::new();
        let mut page = 1usize;
        loop {
            let result = self
                .album_songs(album_mid, page, COLLECTION_PAGE_LIMIT)
                .await?;
            let has_more = result.has_more;
            let page_tracks = result.tracks;
            if page_tracks.is_empty() {
                break;
            }
            tracks.extend(page_tracks);
            if !has_more {
                break;
            }
            page = page
                .checked_add(1)
                .ok_or_else(|| QqMusicError::InvalidResponse("album page overflow".into()))?;
        }
        Ok(tracks)
    }
}
