use serde_json::json;

use crate::qqmusic::client::MusicClient;
use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::parsing::first_string;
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
}
