use std::future::Future;

use serde_json::{Value, json};

use crate::qqmusic::client::MusicClient;
use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::models::{PlaylistSummary, Track};
use crate::qqmusic::parsing::{
    first_string, normalize_playlist_track, value_to_string, value_to_u32, value_to_usize,
};
use crate::session::AccountProfile;

impl MusicClient {
    pub async fn fetch_user_profile(&self) -> Result<AccountProfile, QqMusicError> {
        let session = self.session().ok_or(QqMusicError::AuthRequired)?;
        let data = self
            .call_cgi(
                "music.UserInfo.userInfoServer",
                "GetLoginUserInfo",
                json!({}),
                self.web_comm(None),
                true,
            )
            .await?;
        let info = data.get("info").cloned().unwrap_or_else(|| data.clone());
        let nickname = first_string(&info, &["nick", "nickname", "name"])
            .unwrap_or_else(|| session.nickname.clone());
        let avatar_url = first_string(&info, &["headurl", "logo", "avatarUrl", "avatar"])
            .unwrap_or_else(|| session.avatar_url.clone());
        Ok(AccountProfile {
            musicid: session.musicid,
            nickname: if nickname.is_empty() {
                "QQ 音乐用户".into()
            } else {
                nickname
            },
            avatar_url,
        })
    }

    pub async fn user_playlists(&self) -> Result<Vec<PlaylistSummary>, QqMusicError> {
        let session = self.session().ok_or(QqMusicError::AuthRequired)?;
        let data = self
            .call_cgi(
                "music.musicasset.PlaylistBaseRead",
                "GetPlaylistByUin",
                json!({ "uin": session.musicid }),
                self.web_comm(None),
                true,
            )
            .await?;
        let items = data
            .get("v_playlist")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(items
            .iter()
            .filter_map(|item| {
                let id = first_string(item, &["tid", "dissid", "id"])?;
                let name = first_string(item, &["dirName", "title", "dissname", "name"])
                    .unwrap_or_else(|| "未命名歌单".into());
                let cover_url =
                    first_string(item, &["bigpicUrl", "picUrl", "picurl", "coverUrl", "logo"])
                        .unwrap_or_default();
                let description = first_string(item, &["desc", "description"]).unwrap_or_default();
                let track_count = item
                    .get("songNum")
                    .or_else(|| item.get("songnum"))
                    .or_else(|| item.get("song_cnt"))
                    .and_then(value_to_u32)
                    .unwrap_or(0);
                let owned = item
                    .get("uin")
                    .map(|uin| value_to_string(uin) == session.musicid)
                    .unwrap_or(true);
                Some(PlaylistSummary {
                    id,
                    name,
                    cover_url,
                    description,
                    track_count,
                    owned,
                })
            })
            .collect())
    }

    /// Fetch the logged-in user's daily recommended songs (normally 30 tracks).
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

    pub async fn playlist_tracks(&self, playlist_id: &str) -> Result<Vec<Track>, QqMusicError> {
        let numeric_id = playlist_id
            .parse::<u64>()
            .map_err(|_| QqMusicError::InvalidResponse("invalid playlist id".into()))?;
        let client = self.clone();
        collect_playlist_tracks(PLAYLIST_PAGE_SIZE, move |song_begin, song_num| {
            let client = client.clone();
            async move {
                client
                    .fetch_playlist_page(numeric_id, song_begin, song_num)
                    .await
            }
        })
        .await
    }

    async fn fetch_playlist_page(
        &self,
        numeric_id: u64,
        song_begin: usize,
        song_num: usize,
    ) -> Result<Value, QqMusicError> {
        let data = self
            .call_cgi(
                "music.srfDissInfo.DissInfo",
                "CgiGetDiss",
                json!({
                    "disstid": numeric_id,
                    "dirid": 0,
                    "tag": 1,
                    "song_begin": song_begin,
                    "song_num": song_num,
                    "userinfo": 1,
                    "orderlist": 1,
                    "onlysonglist": 0,
                }),
                self.web_comm(None),
                true,
            )
            .await;
        match data {
            Ok(data) => Ok(data),
            Err(_) => {
                self.call_cgi(
                    "music.srfDissInfo.aiDissInfo",
                    "uniform_get_Dissinfo",
                    json!({
                        "disstid": numeric_id,
                        "song_begin": song_begin,
                        "song_num": song_num,
                    }),
                    self.web_comm(None),
                    true,
                )
                .await
            }
        }
    }
}

const PLAYLIST_PAGE_SIZE: usize = 1000;
const DAILY_RECOMMEND_DIRID: u64 = 202;
const DAILY_RECOMMENDATION_LIMIT: usize = 30;

fn playlist_songlist(data: &Value) -> &[Value] {
    data.get("songlist")
        .or_else(|| data.get("song_list"))
        .or_else(|| data.get("list"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn playlist_tracks_from_value(data: &Value) -> Vec<Track> {
    playlist_songlist(data)
        .iter()
        .filter_map(normalize_playlist_track)
        .collect()
}

async fn collect_playlist_tracks<F, Fut>(
    page_size: usize,
    mut fetch_page: F,
) -> Result<Vec<Track>, QqMusicError>
where
    F: FnMut(usize, usize) -> Fut,
    Fut: Future<Output = Result<Value, QqMusicError>>,
{
    let page_size = page_size.max(1);
    let mut tracks = Vec::new();
    let mut song_begin = 0;

    loop {
        let data = fetch_page(song_begin, page_size).await?;
        let list = playlist_songlist(&data);
        let page_count = list.len();
        tracks.extend(playlist_tracks_from_value(&data));

        if page_count == 0 {
            break;
        }

        let next_begin = song_begin.saturating_add(page_count);
        if next_begin == song_begin {
            break;
        }
        let total = data
            .get("total_song_num")
            .or_else(|| data.get("songnum"))
            .and_then(value_to_usize);
        let has_more = data
            .get("hasmore")
            .and_then(value_to_usize)
            .map(|value| value != 0);
        let has_next_page = has_more
            .unwrap_or_else(|| total.map_or(page_count >= page_size, |total| next_begin < total));
        if !has_next_page || total.is_some_and(|total| next_begin >= total) {
            break;
        }
        song_begin = next_begin;
    }

    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playlist_page(begin: usize, count: usize, total: usize) -> Value {
        let songlist = (begin..begin + count)
            .map(|index| {
                if index == 381 {
                    json!({
                        "mid": "",
                        "id": index + 1,
                        "title": "无版权歌曲",
                    })
                } else {
                    json!({
                        "mid": format!("mid-{index}"),
                        "id": index + 1,
                        "name": format!("歌曲 {}", index + 1),
                    })
                }
            })
            .collect::<Vec<_>>();
        json!({
            "hasmore": usize::from(begin + count < total),
            "total_song_num": total,
            "songlist": songlist,
        })
    }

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

        let tracks = playlist_tracks_from_value(&data);
        assert_eq!(tracks.len(), 30);
        assert_eq!(tracks[0].mid, "daily-0");
        assert_eq!(tracks[29].mid, "daily-29");
    }

    #[tokio::test]
    async fn playlist_tracks_collects_every_page() {
        let total = 610;
        let page_size = 100;
        let mut requested = Vec::new();

        let tracks = collect_playlist_tracks(page_size, |begin, size| {
            requested.push((begin, size));
            let count = (total - begin).min(size);
            std::future::ready(Ok(playlist_page(begin, count, total)))
        })
        .await
        .unwrap();

        assert_eq!(tracks.len(), total);
        assert_eq!(tracks.first().unwrap().mid, "mid-0");
        assert_eq!(tracks.last().unwrap().mid, "mid-609");
        assert_eq!(tracks[381].mid, "");
        assert_eq!(tracks[381].title, "无版权歌曲");
        assert_eq!(
            requested,
            vec![
                (0, 100),
                (100, 100),
                (200, 100),
                (300, 100),
                (400, 100),
                (500, 100),
                (600, 100),
            ]
        );
    }
}
