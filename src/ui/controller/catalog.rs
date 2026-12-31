use super::*;
use crate::ui::state::append_unique_tracks;

impl QqMusicApp {
    pub(in crate::ui) fn play_playlist_all(&mut self, cx: &mut Context<Self>) {
        let Some(playlist) = self.library.selected_playlist.as_ref() else {
            return;
        };
        let Some(first) = playlist.tracks.items.first().cloned() else {
            return;
        };
        self.playback
            .queue
            .replace(playlist.tracks.items.clone(), 0);
        self.resolve_and_play(first, cx);
    }

    pub(in crate::ui) fn play_playlist_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(playlist) = self.library.selected_playlist.as_ref() else {
            return;
        };
        let Some(track) = playlist.tracks.items.get(index).cloned() else {
            return;
        };
        self.playback
            .queue
            .replace(playlist.tracks.items.clone(), index);
        self.resolve_and_play(track, cx);
    }

    pub(in crate::ui) fn play_daily_all(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.library.daily.tracks.items.first().cloned() else {
            return;
        };
        self.playback
            .queue
            .replace(self.library.daily.tracks.items.clone(), 0);
        self.resolve_and_play(first, cx);
    }

    pub(in crate::ui) fn play_daily_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.library.daily.tracks.items.get(index).cloned() else {
            return;
        };
        self.playback
            .queue
            .replace(self.library.daily.tracks.items.clone(), index);
        self.resolve_and_play(track, cx);
    }

    pub(super) fn current_album_state(&self) -> Option<&AlbumViewState> {
        let Route::Album(album_mid) = self.navigation.route() else {
            return None;
        };
        self.album_views.get(album_mid)
    }

    pub(super) fn current_album_state_mut(&mut self) -> Option<&mut AlbumViewState> {
        let album_mid = match self.navigation.route() {
            Route::Album(album_mid) => album_mid.clone(),
            _ => return None,
        };
        self.album_views.get_mut(&album_mid)
    }

    pub(super) fn current_artist_state(&self) -> Option<&ArtistViewState> {
        let Route::Artist(singer_mid) = self.navigation.route() else {
            return None;
        };
        self.artist_views.get(singer_mid)
    }

    pub(super) fn current_artist_state_mut(&mut self) -> Option<&mut ArtistViewState> {
        let singer_mid = match self.navigation.route() {
            Route::Artist(singer_mid) => singer_mid.clone(),
            _ => return None,
        };
        self.artist_views.get_mut(&singer_mid)
    }

    pub(in crate::ui) fn open_album(
        &mut self,
        album: Album,
        artists: Vec<Artist>,
        cx: &mut Context<Self>,
    ) {
        let album_mid = album.mid.trim().to_string();
        if album_mid.is_empty()
            || self
                .current_album_state()
                .is_some_and(|state| state.album_mid == album_mid)
        {
            return;
        }
        self.detail_generation = self.detail_generation.wrapping_add(1);
        let generation = self.detail_generation;
        let cover_url = if album.cover_url.is_empty() {
            album_cover_url(&album_mid)
        } else {
            album.cover_url.clone()
        };
        let detail = AlbumDetail {
            mid: album_mid.clone(),
            name: if album.name.is_empty() {
                "未知专辑".into()
            } else {
                album.name
            },
            artists,
            cover_url,
            ..AlbumDetail::default()
        };
        let tracks = PagedState {
            generation,
            request: RequestState::Loading,
            ..PagedState::default()
        };
        self.album_views.insert(
            album_mid.clone(),
            AlbumViewState {
                album_mid: album_mid.clone(),
                detail,
                tracks,
            },
        );
        self.navigation.navigate(Route::Album(album_mid.clone()));
        self.error_message = None;
        self.spawn_album_load(album_mid, generation);
        cx.notify();
    }

    pub(in crate::ui) fn open_artist(&mut self, artist: Artist, cx: &mut Context<Self>) {
        let singer_mid = artist.mid.trim().to_string();
        if singer_mid.is_empty()
            || self
                .current_artist_state()
                .is_some_and(|state| state.singer_mid == singer_mid)
        {
            return;
        }
        self.detail_generation = self.detail_generation.wrapping_add(1);
        let generation = self.detail_generation;
        let detail = SingerDetail {
            mid: singer_mid.clone(),
            name: if artist.name.is_empty() {
                "未知歌手".into()
            } else {
                artist.name
            },
            ..SingerDetail::default()
        };
        let tracks = PagedState {
            generation,
            request: RequestState::Loading,
            ..PagedState::default()
        };
        self.artist_views.insert(
            singer_mid.clone(),
            ArtistViewState {
                singer_mid: singer_mid.clone(),
                detail,
                tracks,
            },
        );
        self.navigation.navigate(Route::Artist(singer_mid.clone()));
        self.error_message = None;
        self.spawn_artist_load(singer_mid, generation);
        cx.notify();
    }

    pub(super) fn spawn_album_load(&self, album_mid: String, generation: u64) {
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let (detail, tracks) = tokio::join!(
                client.album_detail(&album_mid),
                client.album_tracks(&album_mid),
            );
            let result = match (detail, tracks) {
                (Ok(detail), Ok(tracks)) => Ok((detail, tracks)),
                (Err(error), _) | (_, Err(error)) => Err(UiError::from(error)),
            };
            let _ = tx.send(AppEvent::AlbumLoaded { generation, result }).await;
        });
    }

    pub(super) fn spawn_artist_load(&self, singer_mid: String, generation: u64) {
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let (detail, songs) = tokio::join!(
                client.singer_detail(&singer_mid),
                client.singer_songs(&singer_mid, 1, ARTIST_PAGE_SIZE),
            );
            let result = match (detail, songs) {
                (Ok(detail), Ok(songs)) => Ok((detail, songs)),
                (Err(error), _) | (_, Err(error)) => Err(UiError::from(error)),
            };
            let _ = tx.send(AppEvent::ArtistLoaded { generation, result }).await;
        });
    }

    pub(in crate::ui) fn reload_current_detail(&mut self, cx: &mut Context<Self>) {
        self.detail_generation = self.detail_generation.wrapping_add(1);
        let generation = self.detail_generation;
        match self.navigation.route().clone() {
            Route::Album(album_mid) => {
                let Some(state) = self.album_views.get_mut(&album_mid) else {
                    return;
                };
                state.tracks.generation = generation;
                state.tracks.request = RequestState::Loading;
                state.tracks.items.clear();
                state.tracks.page = 0;
                state.tracks.total = 0;
                state.tracks.has_more = false;
                self.spawn_album_load(album_mid, generation);
            }
            Route::Artist(singer_mid) => {
                let Some(state) = self.artist_views.get_mut(&singer_mid) else {
                    return;
                };
                state.tracks.generation = generation;
                state.tracks.request = RequestState::Loading;
                state.tracks.items.clear();
                state.tracks.page = 0;
                state.tracks.total = 0;
                state.tracks.has_more = false;
                state.detail.total_songs = 0;
                self.spawn_artist_load(singer_mid, generation);
            }
            _ => return,
        }
        self.error_message = None;
        cx.notify();
    }

    pub(in crate::ui) fn go_back(&mut self, cx: &mut Context<Self>) {
        self.navigation.back();
        self.error_message = None;
        cx.notify();
    }

    pub(in crate::ui) fn play_album_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(state) = self.current_album_state() else {
            return;
        };
        let Some(track) = state.tracks.items.get(index).cloned() else {
            return;
        };
        let tracks = state.tracks.items.clone();
        self.playback.queue.replace(tracks, index);
        self.resolve_and_play(track, cx);
    }

    pub(in crate::ui) fn play_album_all(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.current_album_state() else {
            return;
        };
        let Some(first) = state.tracks.items.first().cloned() else {
            return;
        };
        let tracks = state.tracks.items.clone();
        self.playback.queue.replace(tracks, 0);
        self.resolve_and_play(first, cx);
    }

    pub(in crate::ui) fn play_artist_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(state) = self.current_artist_state() else {
            return;
        };
        let Some(track) = state.tracks.items.get(index).cloned() else {
            return;
        };
        let tracks = state.tracks.items.clone();
        self.playback.queue.replace(tracks, index);
        self.resolve_and_play(track, cx);
    }

    pub(in crate::ui) fn play_artist_all(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.current_artist_state() else {
            return;
        };
        if state.tracks.is_busy() {
            return;
        }
        if state.tracks.has_more {
            self.load_artist_songs(true, true, cx);
        } else {
            self.play_artist_all_loaded(cx);
        }
    }

    pub(super) fn play_artist_all_loaded(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.current_artist_state() else {
            return;
        };
        let Some(first) = state.tracks.items.first().cloned() else {
            return;
        };
        let tracks = state.tracks.items.clone();
        self.playback.queue.replace(tracks, 0);
        self.resolve_and_play(first, cx);
    }

    pub(in crate::ui) fn load_more_artist(&mut self, cx: &mut Context<Self>) {
        self.load_artist_songs(false, false, cx);
    }

    pub(in crate::ui) fn load_all_artist(&mut self, cx: &mut Context<Self>) {
        self.load_artist_songs(true, false, cx);
    }

    pub(super) fn load_artist_songs(
        &mut self,
        load_all: bool,
        play_after: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.current_artist_state_mut() else {
            return;
        };
        if state.tracks.is_busy() || !state.tracks.has_more {
            return;
        }
        state.tracks.request = RequestState::LoadingMore;
        let generation = state.tracks.generation;
        let singer_mid = state.singer_mid.clone();
        let start_page = state.tracks.page.saturating_add(1).max(1);
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = async {
                if load_all {
                    let mut combined = TrackPage {
                        tracks: Vec::new(),
                        total: 0,
                        page: start_page.saturating_sub(1),
                        has_more: true,
                    };
                    let mut next_page = start_page;
                    loop {
                        let page = client
                            .singer_songs(&singer_mid, next_page, ARTIST_PAGE_SIZE)
                            .await?;
                        combined.total = page.total;
                        combined.page = page.page.max(next_page);
                        combined.has_more = page.has_more;
                        let page_empty = page.tracks.is_empty();
                        combined.tracks.extend(page.tracks);
                        if !page.has_more || page_empty {
                            break;
                        }
                        let following = combined.page.saturating_add(1);
                        if following <= next_page {
                            break;
                        }
                        next_page = following;
                    }
                    Ok::<_, UiError>(combined)
                } else {
                    client
                        .singer_songs(&singer_mid, start_page, ARTIST_PAGE_SIZE)
                        .await
                        .map_err(UiError::from)
                }
            }
            .await;
            let _ = tx
                .send(AppEvent::ArtistSongsLoaded {
                    generation,
                    play_after,
                    result,
                })
                .await;
        });
        cx.notify();
    }

    pub(in crate::ui) fn load_daily_if_needed(&mut self, cx: &mut Context<Self>) {
        if !self.services.client.is_logged_in() || self.library.daily.tracks.is_loading() {
            return;
        }
        let day = current_china_day();
        if self.library.daily.loaded_day != Some(day) {
            self.load_daily_recommendations(cx);
        }
    }

    pub(in crate::ui) fn load_daily_recommendations(&mut self, cx: &mut Context<Self>) {
        if self.library.daily.tracks.is_loading() || !self.services.client.is_logged_in() {
            return;
        }
        let day = current_china_day();
        let generation = self.library.daily.tracks.start_new_request();
        self.error_message = None;
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = client.daily_recommendations().await.map_err(UiError::from);
            let _ = tx
                .send(AppEvent::DailyLoaded {
                    generation,
                    day,
                    result,
                })
                .await;
        });
        cx.notify();
    }

    pub(in crate::ui) fn load_playlist(
        &mut self,
        id: String,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let cover_url = self
            .library
            .playlists
            .iter()
            .find(|playlist| playlist.id == id)
            .map(|playlist| playlist.cover_url.clone());
        let mut tracks = PagedState::default();
        tracks.start_new_request();
        self.library.selected_playlist = Some(PlaylistViewState {
            name: name.clone(),
            cover_url,
            tracks,
        });
        self.error_message = None;
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = client.playlist_tracks(&id).await.map_err(UiError::from);
            let _ = tx.send(AppEvent::PlaylistLoaded { name, result }).await;
        });
        cx.notify();
    }
}

impl QqMusicApp {
    pub(super) fn handle_daily_loaded(
        &mut self,
        generation: u64,
        day: u64,
        result: Result<Vec<Track>, UiError>,
    ) {
        if generation != self.library.daily.tracks.generation {
            return;
        }
        match result {
            Ok(tracks) => {
                let covers = tracks
                    .iter()
                    .map(Track::resolved_cover_url)
                    .filter(|url| !url.is_empty())
                    .collect::<Vec<_>>();
                let total = tracks.len();
                self.library
                    .daily
                    .tracks
                    .complete_replace(tracks, total, 1, false);
                self.library.daily.loaded_day = Some(day);
                self.error_message = None;
                self.prefetch_covers(covers);
            }
            Err(error) => {
                self.library.daily.tracks.fail(false);
                self.error_message = Some(error.message);
            }
        }
    }

    pub(super) fn handle_album_loaded(
        &mut self,
        generation: u64,
        result: Result<(AlbumDetail, Vec<Track>), UiError>,
    ) {
        if !self
            .current_album_state()
            .is_some_and(|state| state.tracks.generation == generation)
        {
            return;
        }
        match result {
            Ok((detail, tracks)) => {
                let mut covers = Vec::with_capacity(tracks.len() + 1);
                if !detail.cover_url.is_empty() {
                    covers.push(detail.cover_url.clone());
                }
                covers.extend(
                    tracks
                        .iter()
                        .map(Track::resolved_cover_url)
                        .filter(|url| !url.is_empty()),
                );
                if let Some(state) = self.current_album_state_mut() {
                    let total = detail.total_songs.max(tracks.len());
                    state.detail = detail;
                    state.tracks.complete_replace(tracks, total, 1, false);
                }
                self.error_message = None;
                self.prefetch_covers(covers);
            }
            Err(error) => {
                if let Some(state) = self.current_album_state_mut() {
                    state.tracks.fail(false);
                }
                self.error_message = Some(error.message);
            }
        }
    }

    pub(super) fn handle_artist_loaded(
        &mut self,
        generation: u64,
        result: Result<(SingerDetail, TrackPage), UiError>,
    ) {
        if !self
            .current_artist_state()
            .is_some_and(|state| state.tracks.generation == generation)
        {
            return;
        }
        match result {
            Ok((mut detail, page)) => {
                detail.total_songs = page.total;
                let mut covers = Vec::with_capacity(page.tracks.len() + 1);
                if !detail.avatar_url.is_empty() {
                    covers.push(detail.avatar_url.clone());
                }
                covers.extend(
                    page.tracks
                        .iter()
                        .map(Track::resolved_cover_url)
                        .filter(|url| !url.is_empty()),
                );
                if let Some(state) = self.current_artist_state_mut() {
                    state.detail = detail;
                    state.tracks.complete_replace(
                        page.tracks,
                        page.total,
                        page.page,
                        page.has_more,
                    );
                }
                self.error_message = None;
                self.prefetch_covers(covers);
            }
            Err(error) => {
                if let Some(state) = self.current_artist_state_mut() {
                    state.tracks.fail(false);
                }
                self.error_message = Some(error.message);
            }
        }
    }

    pub(super) fn handle_artist_songs_loaded(
        &mut self,
        generation: u64,
        play_after: bool,
        result: Result<TrackPage, UiError>,
        cx: &mut Context<Self>,
    ) {
        if !self
            .current_artist_state()
            .is_some_and(|state| state.tracks.generation == generation)
        {
            return;
        }
        match result {
            Ok(page) => {
                let added = if let Some(state) = self.current_artist_state_mut() {
                    let added = append_unique_tracks(&mut state.tracks.items, page.tracks);
                    state
                        .tracks
                        .complete_append(page.total, page.page, page.has_more);
                    added
                } else {
                    Vec::new()
                };
                let covers = added
                    .iter()
                    .map(Track::resolved_cover_url)
                    .filter(|url| !url.is_empty())
                    .collect::<Vec<_>>();
                self.error_message = None;
                self.prefetch_covers(covers);
                if play_after {
                    self.play_artist_all_loaded(cx);
                }
            }
            Err(error) => {
                if let Some(state) = self.current_artist_state_mut() {
                    state.tracks.fail(false);
                }
                self.error_message = Some(error.message);
            }
        }
    }

    pub(super) fn handle_playlist_loaded(
        &mut self,
        name: String,
        result: Result<Vec<Track>, UiError>,
    ) {
        let Some(playlist) = self.library.selected_playlist.as_mut() else {
            return;
        };
        if playlist.name != name {
            return;
        }
        let (covers, error) = match result {
            Ok(tracks) => {
                let covers = tracks
                    .iter()
                    .map(Track::resolved_cover_url)
                    .filter(|url| !url.is_empty())
                    .collect::<Vec<_>>();
                let total = tracks.len();
                playlist.tracks.complete_replace(tracks, total, 1, false);
                (covers, None)
            }
            Err(error) => {
                playlist.tracks.fail(true);
                (Vec::new(), Some(error.message))
            }
        };
        self.error_message = error;
        self.prefetch_covers(covers);
    }
}

fn current_china_day() -> u64 {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    (seconds + 8 * 60 * 60) / (24 * 60 * 60)
}
