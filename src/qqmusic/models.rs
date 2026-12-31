use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    #[default]
    Standard,
    High,
    Lossless,
    Preview,
}

impl Quality {
    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "标准 128K",
            Self::High => "高品 320K",
            Self::Lossless => "无损 FLAC",
            Self::Preview => "试听片段",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Standard | Self::High => "mp3",
            Self::Lossless => "flac",
            Self::Preview => "m4a",
        }
    }

    pub fn cache_key(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::High => "high",
            Self::Lossless => "lossless",
            Self::Preview => "preview",
        }
    }

    pub(crate) fn cache_filename(self, track_mid: &str) -> String {
        format!("{track_mid}-{}.{}", self.cache_key(), self.extension())
    }

    pub(crate) fn prefix(self) -> &'static str {
        match self {
            Self::Standard => "M500",
            Self::High => "M800",
            Self::Lossless => "F000",
            Self::Preview => "C400",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Artist {
    pub mid: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Album {
    pub mid: String,
    pub name: String,
    pub cover_url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Track {
    pub mid: String,
    #[serde(default)]
    pub song_id: u64,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub artists: Vec<Artist>,
    #[serde(default)]
    pub album: Album,
    #[serde(default)]
    pub duration_secs: u32,
    #[serde(default)]
    pub media_mid: String,
    #[serde(default)]
    pub cover_url: String,
    #[serde(default)]
    pub pay_play: bool,
}

impl Track {
    pub fn artist_names(&self) -> String {
        if self.artists.is_empty() {
            return "未知歌手".into();
        }
        self.artists
            .iter()
            .map(|artist| artist.name.as_str())
            .collect::<Vec<_>>()
            .join(" / ")
    }

    pub fn duration_text(&self) -> String {
        format_duration(self.duration_secs as u64)
    }

    pub fn resolved_cover_url(&self) -> String {
        if !self.cover_url.is_empty() {
            return self.cover_url.clone();
        }
        if !self.album.mid.is_empty() {
            return album_cover_url(&self.album.mid);
        }
        String::new()
    }
}

pub fn album_cover_url(album_mid: &str) -> String {
    format!("https://y.gtimg.cn/music/photo_new/T002R300x300M000{album_mid}.jpg")
}

pub fn format_duration(total_secs: u64) -> String {
    let minutes = total_secs / 60;
    let seconds = total_secs % 60;
    format!("{minutes}:{seconds:02}")
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearchResult {
    pub tracks: Vec<Track>,
    pub total: usize,
    pub page: usize,
    pub has_more: bool,
}

/// One page of a paginated catalog collection such as an artist's songs.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrackPage {
    pub tracks: Vec<Track>,
    pub total: usize,
    pub page: usize,
    pub has_more: bool,
}

/// Album header data and identity used by the album detail page.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AlbumDetail {
    pub mid: String,
    pub name: String,
    pub artists: Vec<Artist>,
    pub cover_url: String,
    pub description: String,
    pub publish_date: String,
    pub total_songs: usize,
}

/// Singer header data used by the artist detail page.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SingerDetail {
    pub mid: String,
    pub name: String,
    pub avatar_url: String,
    pub brief: String,
    pub total_songs: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlaylistSummary {
    pub id: String,
    pub name: String,
    pub cover_url: String,
    pub description: String,
    pub track_count: u32,
    pub owned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StreamInfo {
    pub url: String,
    pub quality: Quality,
    pub preview: bool,
    pub expires_in_secs: u64,
    pub filename: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Lyrics {
    pub lrc: String,
    pub translation: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct QrImage {
    pub uuid: String,
    pub bytes: Vec<u8>,
    pub content_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum QrPoll {
    Waiting,
    Scanned,
    Authorized(String),
    Expired,
    Cancelled,
}
