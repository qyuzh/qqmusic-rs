mod auth;
mod catalog;
mod client;
mod error;
mod library;
mod models;
mod parsing;
mod playback;
mod transport;

pub use client::MusicClient;
pub use error::QqMusicError;
pub use models::{
    Album, AlbumDetail, Artist, Lyrics, PlaylistSummary, QrImage, QrPoll, Quality, SearchResult,
    SingerDetail, StreamInfo, Track, TrackPage, album_cover_url, format_duration,
};
