use serde_json::json;

use super::COLLECTION_PAGE_LIMIT;
use super::ensure_collection_mid;
use crate::qqmusic::client::MusicClient;
use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::models::{SingerDetail, TrackPage};
use crate::qqmusic::parsing::{normalize_singer_detail, normalize_track_page};

impl MusicClient {
    pub async fn singer_detail(&self, singer_mid: &str) -> Result<SingerDetail, QqMusicError> {
        ensure_collection_mid(singer_mid, "singer")?;
        let data = self
            .call_cgi(
                "music.musichallSinger.SingerInfoInter",
                "GetSingerDetail",
                json!({
                    "singer_mids": [singer_mid],
                    "ex_singer": 1,
                    "wiki_singer": 0,
                    "group_singer": 0,
                    "pic": 1,
                    "photos": 0,
                }),
                self.web_comm(None),
                true,
            )
            .await?;
        normalize_singer_detail(&data, singer_mid, "未知歌手")
            .ok_or_else(|| QqMusicError::InvalidResponse("singer detail has no MID".into()))
    }

    pub async fn singer_songs(
        &self,
        singer_mid: &str,
        page: usize,
        limit: usize,
    ) -> Result<TrackPage, QqMusicError> {
        ensure_collection_mid(singer_mid, "singer")?;
        let page = page.max(1);
        let limit = limit.clamp(1, COLLECTION_PAGE_LIMIT);
        let data = self
            .call_cgi(
                "musichall.song_list_server",
                "GetSingerSongList",
                json!({
                    "singerMid": singer_mid,
                    "order": 1,
                    "begin": (page - 1).saturating_mul(limit),
                    "num": limit,
                }),
                self.web_comm(None),
                true,
            )
            .await?;
        Ok(normalize_track_page(&data, page, limit))
    }
}
