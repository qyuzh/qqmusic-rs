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
    Album, Artist, Lyrics, PlaylistSummary, QrImage, QrPoll, Quality, SearchResult, StreamInfo,
    Track, album_cover_url, format_duration,
};
