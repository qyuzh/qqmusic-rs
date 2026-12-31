use super::QqMusicApp;
use super::theme::*;
use crate::gpui::prelude::*;
use crate::gpui::{AnyElement, Context, ObjectFit, div, img, px, rgb, rgba};
use crate::qqmusic::{Album, Artist, Track};
use std::path::PathBuf;

/// Identifies which page owns a rendered track row so clicks resolve against the right list.
#[derive(Clone, Copy)]
pub(super) enum TrackRowSource {
    Search,
    Playlist,
    Daily,
    Album,
    Artist,
}

impl TrackRowSource {
    fn key(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Playlist => "playlist",
            Self::Daily => "daily",
            Self::Album => "album",
            Self::Artist => "artist",
        }
    }
}

impl QqMusicApp {
    pub(super) fn cached_cover_path(&self, url: &str) -> Option<PathBuf> {
        self.cover_paths.get(url).cloned()
    }
    pub(super) fn render_cover(&self, url: &str, size: f32) -> AnyElement {
        if let Some(path) = self.cached_cover_path(url) {
            img(path)
                .size(px(size))
                .rounded_lg()
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            div()
                .size(px(size))
                .rounded_lg()
                .bg(ACCENT_DARK)
                .flex()
                .items_center()
                .justify_center()
                .text_color(ACCENT)
                .child("♪")
                .into_any_element()
        }
    }
    pub(super) fn render_artist_links(
        &self,
        artists: &[Artist],
        fallback: &str,
        id_prefix: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = div()
            .flex()
            .items_center()
            .gap_1()
            .min_w(px(0.))
            .overflow_hidden();
        if artists.is_empty() {
            return row
                .child(
                    div()
                        .text_xs()
                        .text_color(MUTED)
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(fallback.to_string()),
                )
                .into_any_element();
        }
        for (index, artist) in artists.iter().enumerate() {
            if index > 0 {
                row = row.child(div().text_xs().text_color(FAINT).child("/"));
            }
            let name = if artist.name.is_empty() {
                "未知歌手".to_string()
            } else {
                artist.name.clone()
            };
            if artist.mid.is_empty() {
                row = row.child(
                    div()
                        .text_xs()
                        .text_color(MUTED)
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(name),
                );
            } else {
                let mid = artist.mid.clone();
                let display_name = name.clone();
                row = row.child(
                    div()
                        .id(format!("{id_prefix}-artist-{index}"))
                        .text_xs()
                        .text_color(ACCENT)
                        .cursor_pointer()
                        .hover(|style| style.text_color(TEXT))
                        .overflow_hidden()
                        .text_ellipsis()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_artist(
                                Artist {
                                    mid: mid.clone(),
                                    name: display_name.clone(),
                                },
                                cx,
                            );
                        }))
                        .child(name),
                );
            }
        }
        row.into_any_element()
    }
    pub(super) fn render_album_link(
        &self,
        album: &Album,
        artists: &[Artist],
        id_prefix: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = if album.name.is_empty() {
            "未知专辑".to_string()
        } else {
            album.name.clone()
        };
        if album.mid.is_empty() {
            return div()
                .text_xs()
                .text_color(FAINT)
                .overflow_hidden()
                .text_ellipsis()
                .child(name)
                .into_any_element();
        }
        let album_for_click = album.clone();
        let artists_for_click = artists.to_vec();
        div()
            .id(format!("{id_prefix}-album"))
            .text_xs()
            .text_color(ACCENT)
            .cursor_pointer()
            .hover(|style| style.text_color(TEXT))
            .overflow_hidden()
            .text_ellipsis()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_album(album_for_click.clone(), artists_for_click.clone(), cx);
            }))
            .child(name)
            .into_any_element()
    }
    pub(super) fn render_track_metadata(
        &self,
        track: &Track,
        id_prefix: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = div()
            .flex()
            .items_center()
            .gap_1()
            .min_w(px(0.))
            .overflow_hidden();
        row = row.child(self.render_artist_links(
            &track.artists,
            "未知歌手",
            &format!("{id_prefix}-artists"),
            cx,
        ));
        if !track.album.name.is_empty() || !track.album.mid.is_empty() {
            row = row
                .child(div().text_xs().text_color(FAINT).child("·"))
                .child(self.render_album_link(
                    &track.album,
                    &track.artists,
                    &format!("{id_prefix}-album"),
                    cx,
                ));
        }
        row.into_any_element()
    }
    pub(super) fn render_track_row(
        &self,
        index: usize,
        track: Track,
        loading: bool,
        source: TrackRowSource,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cover = self.render_cover(&track.resolved_cover_url(), 44.);
        let is_current = self
            .current_track
            .as_ref()
            .is_some_and(|current| current.mid == track.mid);
        let cache_downloading = self.cache_downloading.contains(&track.mid);
        let cached_entries = self
            .cache_snapshot
            .entries
            .iter()
            .filter(|entry| entry.track.mid == track.mid)
            .collect::<Vec<_>>();
        let has_complete_cache = cached_entries
            .iter()
            .any(|entry| !entry.preview && entry.quality != crate::qqmusic::Quality::Preview);
        let has_preview_cache = !cached_entries.is_empty();
        let cache_control = if cache_downloading {
            div()
                .px_2()
                .py_1()
                .rounded_lg()
                .bg(CARD)
                .text_xs()
                .text_color(FAINT)
                .child("缓存中…")
                .into_any_element()
        } else if has_complete_cache {
            div()
                .px_2()
                .py_1()
                .rounded_lg()
                .bg(ACCENT_DARK)
                .text_xs()
                .text_color(ACCENT)
                .child("已缓存")
                .into_any_element()
        } else if has_preview_cache {
            div()
                .px_2()
                .py_1()
                .rounded_lg()
                .bg(rgba(0x6b4b17cc))
                .text_xs()
                .text_color(WARN)
                .child("试听已缓存")
                .into_any_element()
        } else {
            let track_for_cache = track.clone();
            div()
                .id(format!("cache-track-{}-{index}", source.key()))
                .px_2()
                .py_1()
                .rounded_lg()
                .bg(CARD)
                .border_1()
                .border_color(BORDER)
                .text_xs()
                .text_color(MUTED)
                .cursor_pointer()
                .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.cache_track(track_for_cache.clone(), cx);
                }))
                .child("缓存")
                .into_any_element()
        };

        div()
            .id(format!("track-row-{}-{index}", source.key()))
            .w_full()
            .h(px(62.))
            .px_3()
            .flex()
            .items_center()
            .gap_3()
            .rounded_xl()
            .bg(if is_current { rgba(0x163a2d99) } else { BG })
            .cursor_pointer()
            .hover(|style| style.bg(CARD))
            .on_click(cx.listener(move |this, _, _, cx| match source {
                TrackRowSource::Search => this.play_search_index(index, cx),
                TrackRowSource::Playlist => this.play_playlist_index(index, cx),
                TrackRowSource::Daily => this.play_daily_index(index, cx),
                TrackRowSource::Album => this.play_album_index(index, cx),
                TrackRowSource::Artist => this.play_artist_index(index, cx),
            }))
            .child(
                div()
                    .w(px(24.))
                    .text_sm()
                    .text_color(if is_current { ACCENT } else { FAINT })
                    .child(format!("{:02}", index + 1)),
            )
            .child(cover)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(TEXT)
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(track.title.clone()),
                            )
                            .when(is_current, |this| {
                                this.child(
                                    div()
                                        .px_1p5()
                                        .rounded_sm()
                                        .bg(ACCENT_DARK)
                                        .text_xs()
                                        .text_color(ACCENT)
                                        .child("播放中"),
                                )
                            })
                            .when(track.pay_play, |this| {
                                this.child(
                                    div()
                                        .px_1p5()
                                        .rounded_sm()
                                        .bg(rgba(0x6b4b17cc))
                                        .text_xs()
                                        .text_color(WARN)
                                        .child("VIP"),
                                )
                            }),
                    )
                    .child(self.render_track_metadata(
                        &track,
                        &format!("track-meta-{}-{index}", source.key()),
                        cx,
                    )),
            )
            .child(cache_control)
            .child(
                div()
                    .text_xs()
                    .text_color(FAINT)
                    .child(track.duration_text()),
            )
            .child(
                div()
                    .size(px(32.))
                    .rounded_full()
                    .bg(if loading || is_current {
                        ACCENT
                    } else {
                        ACCENT_DARK
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(if loading || is_current {
                        rgb(0x06130e)
                    } else {
                        ACCENT
                    })
                    .child(if loading { "…" } else { "▶" }),
            )
            .into_any_element()
    }
}
