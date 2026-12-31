use super::super::theme::*;
use super::QqMusicApp;
use crate::gpui::prelude::*;
use crate::gpui::{AnyElement, Bounds, Context, Pixels, Window, div, point, px, rgb, rgba};
use crate::lyrics::active_line_index;

const MIN_LYRICS_EDGE_PADDING: f32 = 8.;
const CENTERED_LYRIC_ROW_HEIGHT: f32 = 56.;

fn lyrics_scroll_padding(viewport_height: f32) -> (f32, f32) {
    if viewport_height <= 0. {
        return (MIN_LYRICS_EDGE_PADDING, MIN_LYRICS_EDGE_PADDING);
    }
    let top = ((viewport_height - CENTERED_LYRIC_ROW_HEIGHT) / 2.0).max(MIN_LYRICS_EDGE_PADDING);
    let bottom = (viewport_height / 2.0).max(MIN_LYRICS_EDGE_PADDING);
    (top, bottom)
}

fn lyric_center_scroll_y(
    viewport: Bounds<Pixels>,
    item: Bounds<Pixels>,
    max_scroll: Pixels,
) -> Pixels {
    (viewport.center().y - item.center().y).clamp(-max_scroll, px(0.))
}

impl QqMusicApp {
    fn sync_lyrics_scroll(
        &mut self,
        active: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let window_height = window.viewport_size().height.as_f32();
        let window_resized = self.lyrics.window_height > 0.
            && (window_height - self.lyrics.window_height).abs() > 0.5;
        self.lyrics.window_height = window_height;

        let viewport_height = self.lyrics.scroll.bounds().size.height.as_f32();
        let mut needs_layout = window_resized;
        if viewport_height > 0. {
            let padding = lyrics_scroll_padding(viewport_height);
            if padding != self.lyrics.scroll_padding {
                self.lyrics.scroll_padding = padding;
                needs_layout = true;
            }
        }
        if needs_layout {
            self.lyrics.centered_line = None;
        }

        let Some(active) = active else {
            self.lyrics.centered_line = None;
            return;
        };
        if !needs_layout && self.lyrics.centered_line == Some(active) {
            return;
        }
        if !needs_layout && self.center_lyrics_line_now(active) {
            self.lyrics.centered_line = Some(active);
            return;
        }

        // Ensure the active line is visible in this prepaint, then center it
        // after the frame has measured the current layout.
        self.lyrics.scroll.scroll_to_item(active);
        self.schedule_lyrics_center_retry(window, cx);
    }

    fn center_lyrics_line_now(&self, active: usize) -> bool {
        let viewport = self.lyrics.scroll.bounds();
        let Some(item) = self.lyrics.scroll.bounds_for_item(active) else {
            return false;
        };
        if viewport.size.height <= px(0.) || item.size.height <= px(0.) {
            return false;
        }
        let target_y = lyric_center_scroll_y(viewport, item, self.lyrics.scroll.max_offset().y);
        let offset = self.lyrics.scroll.offset();
        if offset.y != target_y {
            self.lyrics.scroll.set_offset(point(offset.x, target_y));
        }
        true
    }

    fn schedule_lyrics_center_retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lyrics.center_retry_scheduled {
            return;
        }
        self.lyrics.center_retry_scheduled = true;
        let view = cx.entity();
        window.on_next_frame(move |_, cx| {
            view.update(cx, |this, cx| {
                this.lyrics.center_retry_scheduled = false;
                let Some(active) = active_line_index(&this.lyrics.lines, this.playback.position_ms)
                else {
                    return;
                };
                let viewport_height = this.lyrics.scroll.bounds().size.height.as_f32();
                if viewport_height > 0.
                    && lyrics_scroll_padding(viewport_height) != this.lyrics.scroll_padding
                {
                    // Apply the new edge padding on the next render before
                    // measuring the final centered offset.
                    cx.notify();
                    return;
                }
                if this.center_lyrics_line_now(active) {
                    this.lyrics.centered_line = Some(active);
                    cx.notify();
                }
            });
        });
    }

    pub(super) fn render_lyrics_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current_track = self.playback.current_track.clone();
        if let Some(track) = current_track {
            let active = active_line_index(&self.lyrics.lines, self.playback.position_ms);
            self.sync_lyrics_scroll(active, window, cx);
            let (top_padding, bottom_padding) = self.lyrics.scroll_padding;
            let cover = self.render_cover(&track.resolved_cover_url(), 46.);
            let lyrics_body = if let Some(error) = self.lyrics.error.as_ref() {
                div()
                    .p_3()
                    .text_sm()
                    .text_color(DANGER)
                    .child(error.clone())
                    .into_any_element()
            } else if self.lyrics.lines.is_empty() {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(FAINT)
                    .child("正在加载歌词…")
                    .into_any_element()
            } else {
                let mut lines = Vec::with_capacity(self.lyrics.lines.len());
                for (index, line) in self.lyrics.lines.iter().enumerate() {
                    let is_active = active == Some(index);
                    let timestamp_ms = line.timestamp_ms;
                    lines.push(
                        div()
                            .id(("lyrics-line", index))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .px_3()
                            .py_1p5()
                            .rounded_lg()
                            .cursor_pointer()
                            .when(is_active, |this| this.bg(rgba(0x163a2dbb)))
                            .when(!is_active, |this| this.hover(|style| style.bg(CARD_HOVER)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.seek_to_lyric(timestamp_ms, cx);
                            }))
                            .child(
                                div()
                                    .text_size(px(if is_active { 16. } else { 13. }))
                                    .text_color(if is_active { ACCENT } else { TEXT })
                                    .child(line.text.clone()),
                            )
                            .when_some(line.translation.clone(), |this, translation| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .text_color(if is_active { rgb(0x9dddc3) } else { FAINT })
                                        .child(translation),
                                )
                            })
                            .into_any_element(),
                    );
                }
                div()
                    .id("lyrics-scroll")
                    .track_scroll(&self.lyrics.scroll)
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .px(px(8.))
                    .pt(px(top_padding))
                    .pb(px(bottom_padding))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(lines)
                    .into_any_element()
            };

            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .mx_4()
                        .mb_3()
                        .p_3()
                        .rounded_xl()
                        .bg(CARD)
                        .border_1()
                        .border_color(BORDER)
                        .flex()
                        .items_center()
                        .gap_3()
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
                                        .text_sm()
                                        .text_color(TEXT)
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(track.title.clone()),
                                )
                                .child(self.render_track_metadata(
                                    &track,
                                    &format!("lyrics-current-{}", track.mid),
                                    cx,
                                )),
                        )
                        .when(self.playback.is_preview, |this| {
                            this.child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(rgba(0x6b4b17cc))
                                    .text_xs()
                                    .text_color(WARN)
                                    .child("试听"),
                            )
                        }),
                )
                .child(lyrics_body)
                .into_any_element()
        } else {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .text_color(FAINT)
                .child(div().text_3xl().text_color(ACCENT_DARK).child("词"))
                .child(div().text_sm().child("播放歌曲后显示歌词"))
                .child(div().text_xs().child("支持普通 LRC 与翻译"))
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpui::size;

    #[test]
    fn lyric_offset_centers_target_line() {
        let viewport = Bounds::new(point(px(20.), px(100.)), size(px(280.), px(400.)));
        let item = Bounds::new(point(px(20.), px(1000.)), size(px(280.), px(48.)));

        let offset = lyric_center_scroll_y(viewport, item, px(1200.));
        assert_eq!(offset, px(-724.));
        assert_eq!(item.center().y + offset, viewport.center().y);
    }

    #[test]
    fn lyric_offset_clamps_at_scroll_bounds() {
        let viewport = Bounds::new(point(px(0.), px(100.)), size(px(280.), px(400.)));

        let first = Bounds::new(point(px(0.), px(110.)), size(px(280.), px(40.)));
        assert_eq!(lyric_center_scroll_y(viewport, first, px(1000.)), px(0.));

        let last = Bounds::new(point(px(0.), px(2000.)), size(px(280.), px(40.)));
        assert_eq!(lyric_center_scroll_y(viewport, last, px(1500.)), px(-1500.));
    }

    #[test]
    fn lyric_padding_allows_both_ends_to_reach_center() {
        let viewport_height = 400.;
        let (top, bottom) = lyrics_scroll_padding(viewport_height);
        assert_eq!(top, 172.);
        assert_eq!(bottom, 200.);
        assert!(top + CENTERED_LYRIC_ROW_HEIGHT / 2.0 >= viewport_height / 2.0);
        assert!(bottom >= viewport_height / 2.0);
    }
}
