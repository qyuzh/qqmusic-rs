use reqwest::header::{REFERER, USER_AGENT};
use serde_json::{Value, json};

use crate::qqmusic::client::MusicClient;
use crate::qqmusic::error::QqMusicError;
use crate::qqmusic::models::Lyrics;
use crate::qqmusic::parsing::decode_possible_base64;
use crate::qqmusic::transport::{BROWSER_UA, MUSIC_REFERER};

const LEGACY_LYRIC_URL: &str = "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg";

impl MusicClient {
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
