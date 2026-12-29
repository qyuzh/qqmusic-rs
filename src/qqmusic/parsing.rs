use base64::Engine as _;
use serde_json::Value;

use crate::qqmusic::models::{Album, Artist, Track, album_cover_url};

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
}
