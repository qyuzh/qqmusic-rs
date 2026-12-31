//! Top-level application event dispatch.

use super::*;

impl QqMusicApp {
    pub(in crate::ui) fn handle_event(&mut self, event: AppEvent, cx: &mut Context<Self>) {
        match event {
            AppEvent::SearchFinished {
                generation,
                page,
                result,
            } => self.handle_search_finished(generation, page, result),
            AppEvent::PlayReady {
                generation,
                track,
                start_position_ms,
                result,
            } => self.handle_play_ready(generation, track, start_position_ms, result, cx),
            AppEvent::DailyLoaded {
                generation,
                day,
                result,
            } => self.handle_daily_loaded(generation, day, result),
            AppEvent::AlbumLoaded { generation, result } => {
                self.handle_album_loaded(generation, result)
            }
            AppEvent::ArtistLoaded { generation, result } => {
                self.handle_artist_loaded(generation, result)
            }
            AppEvent::ArtistSongsLoaded {
                generation,
                play_after,
                result,
            } => self.handle_artist_songs_loaded(generation, play_after, result, cx),
            AppEvent::CacheLoaded { generation, result } => {
                self.handle_cache_loaded(generation, result)
            }
            AppEvent::CacheDownloadFinished { mid, result } => {
                self.handle_cache_download_finished(mid, result)
            }
            AppEvent::CacheChanged { result } => self.handle_cache_changed(result),
            AppEvent::LyricsLoaded { mid, result } => self.handle_lyrics_loaded(mid, result),
            AppEvent::QrReady { generation, path } => self.handle_qr_ready(generation, path),
            AppEvent::QrSignal { generation, signal } => self.handle_qr_signal(generation, signal),
            AppEvent::QrConfirmed {
                generation,
                session,
            } => self.handle_qr_confirmed(generation, session, cx),
            AppEvent::AccountLoaded { profile, playlists } => {
                self.handle_account_loaded(profile, playlists)
            }
            AppEvent::PlaylistLoaded { name, result } => self.handle_playlist_loaded(name, result),
            AppEvent::CoverCached { url, path } => self.handle_cover_cached(url, path),
            AppEvent::SessionReady => self.handle_session_ready(),
            AppEvent::SessionRefreshed { session } => self.handle_session_refreshed(session),
            AppEvent::SessionRefreshFailed { error } => {
                self.handle_session_refresh_failed(error, cx)
            }
            AppEvent::Audio(event) => self.handle_audio_event(event, cx),
        }
        cx.notify();
    }
}
