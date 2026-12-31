use serde_json::json;

use crate::qqmusic::client::MusicClient;
use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::models::Track;
use crate::qqmusic::parsing::normalize_track;

impl MusicClient {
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
}
