use super::QqMusicApp;
use super::theme::*;
use crate::gpui::prelude::*;
use crate::gpui::{AnyElement, Context, ObjectFit, div, img, px, rgb, rgba};
use crate::qqmusic::Track;
use std::path::PathBuf;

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
    pub(super) fn render_track_row(
        &self,
        index: usize,
        track: Track,
        loading: bool,
        from_playlist: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cover = self.render_cover(&track.resolved_cover_url(), 44.);
        let is_current = self
            .current_track
            .as_ref()
            .is_some_and(|current| current.mid == track.mid);

        div()
            .id(format!("track-row-{from_playlist}-{index}"))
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
            .on_click(cx.listener(move |this, _, _, cx| {
                if from_playlist {
                    this.play_playlist_index(index, cx);
                } else {
                    this.play_search_index(index, cx);
                }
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
                    .child(
                        div()
                            .text_xs()
                            .text_color(MUTED)
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(format!(
                                "{} · {}",
                                track.artist_names(),
                                if track.album.name.is_empty() {
                                    "未知专辑"
                                } else {
                                    track.album.name.as_str()
                                }
                            )),
                    ),
            )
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
