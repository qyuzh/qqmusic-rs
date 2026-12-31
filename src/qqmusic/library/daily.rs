use serde_json::json;

use super::playlist_tracks_from_value;
use crate::qqmusic::client::MusicClient;
use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::models::Track;

const DAILY_RECOMMEND_DIRID: u64 = 202;
const DAILY_RECOMMENDATION_LIMIT: usize = 30;

impl MusicClient {
    pub async fn daily_recommendations(&self) -> Result<Vec<Track>, QqMusicError> {
        if self.session().is_none() {
            return Err(QqMusicError::AuthRequired);
        }
        let data = self
            .call_cgi(
                "music.srfDissInfo.aiDissInfo",
                "uniform_get_Dissinfo",
                json!({
                    "dirid": DAILY_RECOMMEND_DIRID,
                    "optype": 3,
                    "tag": 1,
                    "userinfo": 0,
                    "pic_dpi": 300,
                }),
                self.web_comm(None),
                true,
            )
            .await?;
        Ok(playlist_tracks_from_value(&data)
            .into_iter()
            .take(DAILY_RECOMMENDATION_LIMIT)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn daily_recommendations_normalize_thirty_tracks() {
        let songlist = (0..30)
            .map(|index| {
                json!({
                    "mid": format!("daily-{index}"),
                    "id": index + 1,
                    "title": format!("Daily {index}"),
                })
            })
            .collect::<Vec<_>>();
        let data = json!({"songlist": songlist});

        let tracks = super::super::playlist_tracks_from_value(&data);
        assert_eq!(tracks.len(), 30);
        assert_eq!(tracks[0].mid, "daily-0");
        assert_eq!(tracks[29].mid, "daily-29");
    }
}
