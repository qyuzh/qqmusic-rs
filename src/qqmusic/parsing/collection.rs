use serde_json::Value;

use crate::qqmusic::models::{AlbumDetail, Artist, SingerDetail, TrackPage, album_cover_url};

use super::track::normalize_track;
use super::{first_string, strip_html, value_to_usize};

pub(in crate::qqmusic) fn normalize_track_page(
    data: &Value,
    page: usize,
    limit: usize,
) -> TrackPage {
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

pub(in crate::qqmusic) fn normalize_album_detail(
    data: &Value,
    fallback_mid: &str,
) -> Option<AlbumDetail> {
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

pub(in crate::qqmusic) fn normalize_singer_detail(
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
