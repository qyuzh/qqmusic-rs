use super::super::theme::*;
use super::QqMusicApp;
use crate::gpui::prelude::*;
use crate::gpui::{AnyElement, Context, Render, Window, div, px, uniform_list};
use crate::qqmusic::Track;

#[cfg(test)]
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

    pub(super) fn render_queue_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.playback.queue.is_empty() {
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
                    self.playback.queue.mode().label(),
                    self.playback.queue.len()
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
                self.playback.queue.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|index| {
                            let track = this.playback.queue[index].clone();
                            let active = index == this.playback.queue.current_index()
                                && this.playback.current_track.is_some();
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_rows_reserve_width_for_title_and_controls() {
        let info_width = queue_row_info_width_budget();
        assert!(info_width >= 72.);
        assert!(info_width < 90.);
    }
}
