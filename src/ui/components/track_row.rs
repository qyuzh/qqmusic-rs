use super::*;

#[derive(Clone, Copy)]
pub(in crate::ui) enum TrackRowSource {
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
    pub(in crate::ui) fn render_track_row(
        &self,
        index: usize,
        track: Track,
        loading: bool,
        source: TrackRowSource,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cover = self.render_cover(&track.resolved_cover_url(), 44.);
        let is_current = self
            .playback
            .current_track
            .as_ref()
            .is_some_and(|current| current.mid == track.mid);
        let cache_downloading = self.cache.downloading.contains(&track.mid);
        let cached_entries = self
            .cache
            .snapshot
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
