use base64::Engine as _;
use serde_json::Value;

use crate::qqmusic::models::{
    Album, AlbumDetail, Artist, SingerDetail, Track, TrackPage, album_cover_url,
};

pub(super) fn normalize_track(value: &Value) -> Option<Track> {
    let mid = track_mid(value);
    if mid.is_empty() {
        return None;
    }
    Some(normalize_track_fields(value, mid))
}

// Liked playlists can retain unavailable songs whose upstream MID is blank.
// Keep those rows visible so the list matches the account's playlist count;
// playback still rejects them at the stream boundary because no MID exists.
pub(super) fn normalize_playlist_track(value: &Value) -> Option<Track> {
    let mid = track_mid(value);
    if mid.is_empty() {
        let has_title = first_string(value, &["title", "name", "songname", "songName"]).is_some();
        let has_song_id = value
            .get("id")
            .or_else(|| value.get("songid"))
            .and_then(value_to_u64)
            .is_some_and(|id| id > 0);
        if !has_title && !has_song_id {
            return None;
        }
    }
    Some(normalize_track_fields(value, mid))
}

fn track_mid(value: &Value) -> String {
    first_string(value, &["mid", "songmid", "songMid", "song_mid"]).unwrap_or_default()
}

fn normalize_track_fields(value: &Value, mid: String) -> Track {
    let title = first_string(value, &["title", "name", "songname", "songName"])
        .map(|title| strip_html(&title))
        .unwrap_or_else(|| "未知歌曲".into());
    let subtitle = first_string(value, &["subtitle", "sub_title"]).unwrap_or_default();
    let song_id = value
        .get("id")
        .or_else(|| value.get("songid"))
        .and_then(value_to_u64)
        .unwrap_or(0);

    let mut artists = Vec::new();
    if let Some(singers) = value
        .get("singer")
        .or_else(|| value.get("singers"))
        .or_else(|| value.get("singer_list"))
        .and_then(Value::as_array)
    {
        for singer in singers {
            let name = first_string(singer, &["name", "title", "singerName"])
                .map(|name| strip_html(&name))
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            artists.push(Artist {
                mid: first_string(singer, &["mid", "singermid", "singer_mid"]).unwrap_or_default(),
                name,
            });
        }
    } else if let Some(name) = first_string(value, &["singername", "singer_name"]) {
        artists.push(Artist {
            mid: String::new(),
            name: strip_html(&name),
        });
    }

    let album_value = value.get("album").cloned().unwrap_or(Value::Null);
    let album_mid = first_string(&album_value, &["mid", "albummid", "album_mid"])
        .or_else(|| first_string(value, &["albummid", "album_mid"]))
        .unwrap_or_default();
    let album_name = first_string(&album_value, &["name", "title", "albumname"])
        .or_else(|| first_string(value, &["albumname", "album_name"]))
        .map(|name| strip_html(&name))
        .unwrap_or_default();
    let cover_url = if album_mid.is_empty() {
        String::new()
    } else {
        album_cover_url(&album_mid)
    };

    let duration_secs = value
        .get("interval")
        .or_else(|| value.get("duration"))
        .and_then(value_to_u32)
        .unwrap_or(0);
    let media_mid = value
        .pointer("/file/media_mid")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| first_string(value, &["strMediaMid", "media_mid", "mediaMid"]))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| mid.clone());
    let pay_play = value
        .pointer("/pay/playplay")
        .and_then(value_to_u64)
        .map(|value| value > 0)
        .unwrap_or(false);

    Track {
        mid,
        song_id,
        title,
        subtitle,
        artists,
        album: Album {
            mid: album_mid,
            name: album_name,
            cover_url: cover_url.clone(),
        },
        duration_secs,
        media_mid,
        cover_url,
        pay_play,
    }
}

pub(super) fn normalize_track_page(data: &Value, page: usize, limit: usize) -> TrackPage {
    let list = data
        .get("songList")
        .or_else(|| data.get("song_list"))
        .or_else(|| data.get("list"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let tracks = list
        .iter()
        .filter_map(|item| normalize_track(item.get("songInfo").unwrap_or(item)))
        .collect::<Vec<_>>();
    let total = data
        .get("totalNum")
        .or_else(|| data.get("total"))
        .or_else(|| data.get("total_song_num"))
        .and_then(value_to_usize)
        .unwrap_or(tracks.len());
    let has_more = data
        .get("hasmore")
        .and_then(value_to_usize)
        .map(|value| value != 0)
        .unwrap_or_else(|| page.saturating_mul(limit) < total);
    TrackPage {
        tracks,
        total,
        page,
        has_more,
    }
}

pub(super) fn normalize_album_detail(data: &Value, fallback_mid: &str) -> Option<AlbumDetail> {
    let basic = data.get("basicInfo").unwrap_or(data);
    let mid = first_string(basic, &["albumMid", "mid"])
        .or_else(|| first_string(data, &["albumMid", "mid"]))
        .unwrap_or_else(|| fallback_mid.to_string());
    if mid.is_empty() {
        return None;
    }
    let name = first_string(basic, &["albumName", "name", "title"])
        .map(|name| strip_html(&name))
        .unwrap_or_else(|| "未知专辑".into());
    let description = first_string(basic, &["desc", "description"])
        .map(|text| strip_html(&text))
        .unwrap_or_default();
    let publish_date = first_string(basic, &["publishDate", "publish_date"]).unwrap_or_default();
    let total_songs = basic
        .get("recordNum")
        .or_else(|| basic.get("songNum"))
        .or_else(|| basic.get("total"))
        .and_then(value_to_usize)
        .unwrap_or(0);

    let artists = data
        .get("singer")
        .and_then(|singer| singer.get("singerList"))
        .or_else(|| data.get("singerList"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|singer| {
                    let name = first_string(singer, &["name", "singerName"])
                        .map(|name| strip_html(&name))?;
                    Some(Artist {
                        mid: first_string(singer, &["mid", "singer_mid"]).unwrap_or_default(),
                        name,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Some(AlbumDetail {
        cover_url: album_cover_url(&mid),
        mid,
        name,
        artists,
        description,
        publish_date,
        total_songs,
    })
}

pub(super) fn normalize_singer_detail(
    data: &Value,
    fallback_mid: &str,
    fallback_name: &str,
) -> Option<SingerDetail> {
    let item = data
        .get("singer_list")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .unwrap_or(data);
    let basic = item.get("basic_info").unwrap_or(item);
    let mid = first_string(basic, &["singer_mid", "mid", "singerMid"])
        .unwrap_or_else(|| fallback_mid.to_string());
    if mid.is_empty() {
        return None;
    }
    let name = first_string(basic, &["name", "singer_name", "singerName"])
        .map(|name| strip_html(&name))
        .unwrap_or_else(|| fallback_name.to_string());
    let avatar_url = item
        .pointer("/pic/pic")
        .and_then(Value::as_str)
        .or_else(|| item.pointer("/pic/big_white").and_then(Value::as_str))
        .or_else(|| item.pointer("/pic/big_black").and_then(Value::as_str))
        .unwrap_or_default()
        .to_string();
    let brief = first_string(item.get("ex_info").unwrap_or(&Value::Null), &["desc"])
        .map(|text| strip_html(&text))
        .unwrap_or_default();

    Some(SingerDetail {
        mid,
        name,
        avatar_url,
        brief,
        total_songs: 0,
    })
}

pub(super) fn first_string(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(found) = value.get(*key) {
            let text = value_to_string(found);
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

pub(super) fn value_to_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(boolean) => boolean.to_string(),
        _ => String::new(),
    }
}

pub(super) fn value_to_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.parse::<u64>().ok(),
        _ => None,
    }
}

pub(super) fn value_to_u32(value: &Value) -> Option<u32> {
    value_to_u64(value).and_then(|value| u32::try_from(value).ok())
}

pub(super) fn value_to_usize(value: &Value) -> Option<usize> {
    value_to_u64(value).and_then(|value| usize::try_from(value).ok())
}

fn strip_html(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut inside_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => inside_tag = true,
            '>' => inside_tag = false,
            _ if !inside_tag => output.push(ch),
            _ => {}
        }
    }
    output
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .to_string()
}

pub(super) fn decode_possible_base64(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains('[') || trimmed.contains('\n') {
        return value.to_string();
    }
    match base64::engine::general_purpose::STANDARD.decode(trimmed) {
        Ok(bytes) => String::from_utf8(bytes).unwrap_or_else(|_| value.to_string()),
        Err(_) => value.to_string(),
    }
}

pub(super) fn find_object_with_keys<'a>(value: &'a Value, required: &[&str]) -> Option<&'a Value> {
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(value);
    while let Some(current) = queue.pop_front() {
        if let Some(object) = current.as_object() {
            if required.iter().all(|key| object.contains_key(*key)) {
                return Some(current);
            }
            for child in object.values() {
                if child.is_object() || child.is_array() {
                    queue.push_back(child);
                }
            }
        } else if let Some(array) = current.as_array() {
            for child in array {
                if child.is_object() || child.is_array() {
                    queue.push_back(child);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalizes_legacy_search_track() {
        let raw = json!({
            "songmid": "0039MnYb0qxYhV",
            "songid": 97773,
            "songname": "<span>晴天</span>",
            "albummid": "000MkMni19ClKG",
            "albumname": "叶惠美",
            "interval": 269,
            "strMediaMid": "003Qui1q2u1Zho",
            "singer": [{"mid": "0025NhlN2yWrP4", "name": "周杰伦"}]
        });
        let track = normalize_track(&raw).unwrap();
        assert_eq!(track.title, "晴天");
        assert_eq!(track.artist_names(), "周杰伦");
        assert_eq!(track.media_mid, "003Qui1q2u1Zho");
        assert!(track.cover_url.contains("000MkMni19ClKG"));
    }

    #[test]
    fn playlist_track_keeps_unavailable_song_without_mid() {
        let raw = json!({
            "id": 1495398395,
            "mid": "",
            "title": "童话镇",
            "singer": [{"name": "陈一发儿"}]
        });
        assert!(normalize_track(&raw).is_none());

        let track = normalize_playlist_track(&raw).unwrap();
        assert_eq!(track.mid, "");
        assert_eq!(track.song_id, 1495398395);
        assert_eq!(track.title, "童话镇");
    }

    #[test]
    fn decodes_base64_lyrics_but_keeps_plain_lrc() {
        assert_eq!(decode_possible_base64("5pm05aSp"), "晴天");
        assert_eq!(decode_possible_base64("[00:00.00]test"), "[00:00.00]test");
    }

    #[test]
    fn normalizes_album_detail_and_song_page() {
        let detail = json!({
            "basicInfo": {
                "albumMid": "album-mid",
                "albumName": "叶惠美",
                "publishDate": "2003-07-31",
                "desc": "专辑简介",
                "recordNum": 11
            },
            "singer": {
                "singerList": [{"mid": "singer-mid", "name": "周杰伦"}]
            }
        });
        let album = normalize_album_detail(&detail, "fallback").unwrap();
        assert_eq!(album.mid, "album-mid");
        assert_eq!(album.name, "叶惠美");
        assert_eq!(album.publish_date, "2003-07-31");
        assert_eq!(album.artists[0].mid, "singer-mid");
        assert_eq!(album.total_songs, 11);

        let page = normalize_track_page(
            &json!({
                "totalNum": 2,
                "songList": [
                    {"songInfo": {"mid": "song-a", "name": "晴天"}},
                    {"songInfo": {"mid": "song-b", "name": "以父之名"}}
                ]
            }),
            1,
            2,
        );
        assert_eq!(page.total, 2);
        assert_eq!(page.tracks.len(), 2);
        assert!(!page.has_more);
    }

    #[test]
    fn normalizes_singer_detail() {
        let raw = json!({
            "singer_list": [{
                "basic_info": {
                    "singer_mid": "singer-mid",
                    "name": "周杰伦"
                },
                "ex_info": {"desc": "华语流行歌手"},
                "pic": {"pic": "https://example.com/avatar.jpg"}
            }]
        });
        let singer = normalize_singer_detail(&raw, "fallback", "未知歌手").unwrap();
        assert_eq!(singer.mid, "singer-mid");
        assert_eq!(singer.name, "周杰伦");
        assert_eq!(singer.avatar_url, "https://example.com/avatar.jpg");
        assert_eq!(singer.brief, "华语流行歌手");
    }
}
