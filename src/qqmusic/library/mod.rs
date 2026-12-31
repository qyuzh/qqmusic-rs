//! Logged-in library protocols: profile, playlists and daily recommendations.

use serde_json::Value;

use crate::qqmusic::models::Track;
use crate::qqmusic::parsing::normalize_playlist_track;

mod daily;
mod playlists;
mod profile;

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
