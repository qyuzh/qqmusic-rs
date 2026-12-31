use super::QqMusicApp;
use super::events::RightPanelTab;
use super::theme::*;
use crate::gpui::prelude::*;
use crate::gpui::{
    AnyElement, Bounds, Context, Pixels, Render, Window, div, point, px, rgb, rgba, uniform_list,
};
use crate::lyrics::active_line_index;
use crate::qqmusic::Track;

const MIN_LYRICS_EDGE_PADDING: f32 = 8.;
const CENTERED_LYRIC_ROW_HEIGHT: f32 = 56.;
const QUEUE_PANEL_WIDTH: f32 = 324.;
#[cfg(test)]
const QUEUE_LIST_HORIZONTAL_PADDING: f32 = 16.;
#[cfg(test)]
const QUEUE_ROW_HORIZONTAL_PADDING: f32 = 16.;
const QUEUE_ROW_NUMBER_WIDTH: f32 = 18.;
const QUEUE_ROW_COVER_SIZE: f32 = 36.;
const QUEUE_ROW_DURATION_WIDTH: f32 = 28.;
const QUEUE_ROW_DRAG_WIDTH: f32 = 20.;
const QUEUE_ROW_NEXT_WIDTH: f32 = 42.;
const QUEUE_ROW_REMOVE_WIDTH: f32 = 22.;
#[cfg(test)]
const QUEUE_ROW_GAP: f32 = 8.;
#[cfg(test)]
const QUEUE_ROW_GAP_COUNT: f32 = 6.;

#[cfg(test)]
fn queue_row_info_width_budget() -> f32 {
    QUEUE_PANEL_WIDTH
        - QUEUE_LIST_HORIZONTAL_PADDING
        - QUEUE_ROW_HORIZONTAL_PADDING
        - (QUEUE_ROW_NUMBER_WIDTH
            + QUEUE_ROW_COVER_SIZE
            + QUEUE_ROW_DURATION_WIDTH
            + QUEUE_ROW_DRAG_WIDTH
            + QUEUE_ROW_NEXT_WIDTH
            + QUEUE_ROW_REMOVE_WIDTH)
        - QUEUE_ROW_GAP * QUEUE_ROW_GAP_COUNT
}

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

#[derive(Clone)]
struct QueueDrag {
    from: usize,
    title: String,
}

struct QueueDragPreview {
    title: String,
}

impl Render for QueueDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_2()
            .rounded_lg()
            .bg(CARD)
            .border_1()
            .border_color(ACCENT)
            .text_sm()
            .text_color(TEXT)
            .child(self.title.clone())
    }
}

impl QqMusicApp {
    pub(super) fn right_tab_button(
        &self,
        label: &'static str,
        tab: RightPanelTab,
        count: Option<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.right_panel_tab == tab;
        div()
            .id(format!("right-tab-{label}"))
            .flex()
            .items_center()
            .gap_1()
            .px_3()
            .py_1()
            .rounded_full()
            .bg(if active { ACCENT_DARK } else { CARD })
            .text_color(if active { ACCENT } else { MUTED })
            .cursor_pointer()
            .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.right_panel_tab = tab;
                this.right_panel_open = true;
                cx.notify();
            }))
            .child(label)
            .when_some(count, |this, count| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(if active { ACCENT } else { FAINT })
                        .child(count.to_string()),
                )
            })
            .into_any_element()
    }
    fn sync_lyrics_scroll(
        &mut self,
        active: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let window_height = window.viewport_size().height.as_f32();
        let window_resized = self.lyrics_window_height > 0.
            && (window_height - self.lyrics_window_height).abs() > 0.5;
        self.lyrics_window_height = window_height;

        let viewport_height = self.lyrics_scroll.bounds().size.height.as_f32();
        let mut needs_layout = window_resized;
        if viewport_height > 0. {
            let padding = lyrics_scroll_padding(viewport_height);
            if padding != self.lyrics_scroll_padding {
                self.lyrics_scroll_padding = padding;
                needs_layout = true;
            }
        }
        if needs_layout {
            self.lyrics_centered_line = None;
        }

        let Some(active) = active else {
            self.lyrics_centered_line = None;
            return;
        };
        if !needs_layout && self.lyrics_centered_line == Some(active) {
            return;
        }
        if !needs_layout && self.center_lyrics_line_now(active) {
            self.lyrics_centered_line = Some(active);
            return;
        }

        // Ensure the active line is visible in this prepaint, then center it
        // after the frame has measured the current layout.
        self.lyrics_scroll.scroll_to_item(active);
        self.schedule_lyrics_center_retry(window, cx);
    }

    fn center_lyrics_line_now(&self, active: usize) -> bool {
        let viewport = self.lyrics_scroll.bounds();
        let Some(item) = self.lyrics_scroll.bounds_for_item(active) else {
            return false;
        };
        if viewport.size.height <= px(0.) || item.size.height <= px(0.) {
            return false;
        }
        let target_y = lyric_center_scroll_y(viewport, item, self.lyrics_scroll.max_offset().y);
        let offset = self.lyrics_scroll.offset();
        if offset.y != target_y {
            self.lyrics_scroll.set_offset(point(offset.x, target_y));
        }
        true
    }

    fn schedule_lyrics_center_retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lyrics_center_retry_scheduled {
            return;
        }
        self.lyrics_center_retry_scheduled = true;
        let view = cx.entity();
        window.on_next_frame(move |_, cx| {
            view.update(cx, |this, cx| {
                this.lyrics_center_retry_scheduled = false;
                let Some(active) = active_line_index(&this.lyrics, this.position_ms) else {
                    return;
                };
                let viewport_height = this.lyrics_scroll.bounds().size.height.as_f32();
                if viewport_height > 0.
                    && lyrics_scroll_padding(viewport_height) != this.lyrics_scroll_padding
                {
                    // Apply the new edge padding on the next render before
                    // measuring the final centered offset.
                    cx.notify();
                    return;
                }
                if this.center_lyrics_line_now(active) {
                    this.lyrics_centered_line = Some(active);
                    cx.notify();
                }
            });
        });
    }

    fn render_queue_row(
        &self,
        index: usize,
        track: Track,
        active: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cover = self.render_cover(&track.resolved_cover_url(), QUEUE_ROW_COVER_SIZE);
        let drag = QueueDrag {
            from: index,
            title: track.title.clone(),
        };
        div()
            .id(("queue-row", index))
            .w_full()
            .h(px(56.))
            .px_2()
            .rounded_lg()
            .overflow_hidden()
            .flex()
            .items_center()
            .gap_2()
            .bg(if active { ACCENT_DARK } else { SIDEBAR })
            .cursor_pointer()
            .hover(|style| style.bg(CARD))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.play_queue_index(index, cx);
            }))
            .on_drop::<QueueDrag>(cx.listener(move |this, drag: &QueueDrag, _, cx| {
                cx.stop_propagation();
                this.reorder_queue(drag.from, index, cx);
            }))
            .child(
                div()
                    .w(px(QUEUE_ROW_NUMBER_WIDTH))
                    .text_xs()
                    .text_color(if active { ACCENT } else { FAINT })
                    .child(if active {
                        "▶".to_string()
                    } else {
                        format!("{:02}", index + 1)
                    }),
            )
            .child(cover)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_sm()
                            .text_color(if active { ACCENT } else { TEXT })
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(track.title.clone()),
                    )
                    .child(self.render_artist_links(
                        &track.artists,
                        "未知歌手",
                        &format!("queue-artists-{index}"),
                        cx,
                    )),
            )
            .child(
                div()
                    .w(px(QUEUE_ROW_DURATION_WIDTH))
                    .text_xs()
                    .text_color(FAINT)
                    .child(track.duration_text()),
            )
            .child(
                div()
                    .id(("queue-drag", index))
                    .w(px(QUEUE_ROW_DRAG_WIDTH))
                    .h(px(22.))
                    .rounded_lg()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(FAINT)
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .on_drag(drag, |drag, _, _, cx| {
                        cx.new(|_| QueueDragPreview {
                            title: drag.title.clone(),
                        })
                    })
                    .child("⋮⋮"),
            )
            .child(
                div()
                    .id(("queue-play-next", index))
                    .w(px(QUEUE_ROW_NEXT_WIDTH))
                    .h(px(22.))
                    .rounded_lg()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(MUTED)
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.queue_play_next(index, cx);
                    }))
                    .child("下一首"),
            )
            .child(
                div()
                    .id(("queue-remove", index))
                    .w(px(QUEUE_ROW_REMOVE_WIDTH))
                    .h(px(22.))
                    .rounded_lg()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(MUTED)
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD_HOVER).text_color(DANGER))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.remove_queue_track(index, cx);
                    }))
                    .child("×"),
            )
            .into_any_element()
    }

    pub(super) fn render_right_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = match self.right_panel_tab {
            RightPanelTab::Queue => {
                if self.queue.is_empty() {
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .text_color(FAINT)
                        .child(div().text_3xl().text_color(ACCENT_DARK).child("☰"))
                        .child(div().text_sm().child("队列还是空的"))
                        .child(div().text_xs().child("在搜索结果或歌单中点击歌曲即可加入"))
                        .into_any_element()
                } else {
                    let header = div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .pb_1()
                        .child(div().text_xs().text_color(FAINT).child(format!(
                            "{} · 共 {} 首",
                            self.playback_mode.label(),
                            self.queue.len()
                        )))
                        .child(
                            div()
                                .id("queue-clear")
                                .px_2()
                                .py_0p5()
                                .rounded_full()
                                .bg(CARD)
                                .text_xs()
                                .text_color(MUTED)
                                .cursor_pointer()
                                .hover(|style| style.bg(CARD_HOVER).text_color(DANGER))
                                .on_click(cx.listener(|this, _, _, cx| this.clear_queue(cx)))
                                .child("清空"),
                        )
                        .into_any_element();
                    let list = uniform_list(
                        "queue-list",
                        self.queue.len(),
                        cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                            range
                                .map(|index| {
                                    let track = this.queue[index].clone();
                                    let active =
                                        index == this.queue_index && this.current_track.is_some();
                                    this.render_queue_row(index, track, active, cx)
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .flex_1()
                    .min_h(px(0.))
                    .px_2();

                    div()
                        .flex_1()
                        .min_h(px(0.))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(header)
                        .child(list)
                        .into_any_element()
                }
            }
            RightPanelTab::Lyrics => {
                let current_track = self.current_track.clone();
                if let Some(track) = current_track {
                    let active = active_line_index(&self.lyrics, self.position_ms);
                    self.sync_lyrics_scroll(active, window, cx);
                    let (top_padding, bottom_padding) = self.lyrics_scroll_padding;
                    let cover = self.render_cover(&track.resolved_cover_url(), 46.);
                    let lyrics_body = if let Some(error) = self.lyrics_error.as_ref() {
                        div()
                            .p_3()
                            .text_sm()
                            .text_color(DANGER)
                            .child(error.clone())
                            .into_any_element()
                    } else if self.lyrics.is_empty() {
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
                        let mut lines = Vec::with_capacity(self.lyrics.len());
                        for (index, line) in self.lyrics.iter().enumerate() {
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
                                    .when(!is_active, |this| {
                                        this.hover(|style| style.bg(CARD_HOVER))
                                    })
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
                                                .text_color(if is_active {
                                                    rgb(0x9dddc3)
                                                } else {
                                                    FAINT
                                                })
                                                .child(translation),
                                        )
                                    })
                                    .into_any_element(),
                            );
                        }
                        div()
                            .id("lyrics-scroll")
                            .track_scroll(&self.lyrics_scroll)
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
                                .when(self.is_preview, |this| {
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
        };

        div()
            .w(px(QUEUE_PANEL_WIDTH))
            .h_full()
            .bg(SIDEBAR)
            .border_l_1()
            .border_color(BORDER)
            .flex()
            .flex_col()
            .child(
                div()
                    .p_4()
                    .pb_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(self.right_tab_button("歌词", RightPanelTab::Lyrics, None, cx))
                            .child(self.right_tab_button(
                                "队列",
                                RightPanelTab::Queue,
                                Some(self.queue.len()),
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .id("right-panel-close")
                            .size(px(30.))
                            .rounded_lg()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(MUTED)
                            .cursor_pointer()
                            .hover(|style| style.bg(CARD).text_color(TEXT))
                            .on_click(cx.listener(|this, _, _, cx| this.close_right_panel(cx)))
                            .child("×"),
                    ),
            )
            .child(body)
            .into_any_element()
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

    #[test]
    fn queue_rows_reserve_width_for_title_and_controls() {
        let info_width = queue_row_info_width_budget();
        assert!(info_width >= 72.);
        assert!(info_width < 90.);
    }
}
