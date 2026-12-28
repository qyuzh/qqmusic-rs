use serde_json::{Value, json};

use crate::qqmusic::client::MusicClient;
use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::models::{PlaylistSummary, Track};
use crate::qqmusic::parsing::{first_string, normalize_track, value_to_string, value_to_u32};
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

    pub async fn playlist_tracks(&self, playlist_id: &str) -> Result<Vec<Track>, QqMusicError> {
        let numeric_id = playlist_id
            .parse::<u64>()
            .map_err(|_| QqMusicError::InvalidResponse("invalid playlist id".into()))?;
        let data = self
            .call_cgi(
                "music.srfDissInfo.DissInfo",
                "CgiGetDiss",
                json!({
                    "disstid": numeric_id,
                    "dirid": 0,
                    "tag": 1,
                    "song_begin": 0,
                    "song_num": 100,
                    "userinfo": 1,
                    "orderlist": 1,
                    "onlysonglist": 0,
                }),
                self.web_comm(None),
                true,
            )
            .await;
        let data = match data {
            Ok(data) => data,
            Err(_) => {
                self.call_cgi(
                    "music.srfDissInfo.aiDissInfo",
                    "uniform_get_Dissinfo",
                    json!({
                        "disstid": numeric_id,
                        "song_begin": 0,
                        "song_num": 100,
                    }),
                    self.web_comm(None),
                    true,
                )
                .await?
            }
        };
        let list = data
            .get("songlist")
            .or_else(|| data.get("song_list"))
            .or_else(|| data.get("list"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(list.iter().filter_map(normalize_track).collect())
    }
}
