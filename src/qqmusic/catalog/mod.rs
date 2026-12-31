//! Catalog protocols: search, songs, albums, singers, lyrics and media caching.

use crate::qqmusic::error::QqMusicError;

const COLLECTION_PAGE_LIMIT: usize = 100;

mod album;
mod lyrics;
mod media;
mod search;
mod singer;
mod song;

fn ensure_collection_mid(mid: &str, kind: &str) -> Result<(), QqMusicError> {
    if mid.trim().is_empty() {
        return Err(QqMusicError::InvalidResponse(format!(
            "{kind} MID is empty"
        )));
    }
    Ok(())
}
