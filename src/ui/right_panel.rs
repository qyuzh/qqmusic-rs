use super::QqMusicApp;
use super::events::RightPanelTab;
use super::theme::*;
use crate::gpui::prelude::*;
use crate::gpui::{AnyElement, Context, div, px, rgb, rgba};
use crate::lyrics::active_line_index;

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
    pub(super) fn render_right_panel(&self, cx: &mut Context<Self>) -> AnyElement {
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
                    let mut rows = Vec::new();
                    for (index, track) in self.queue.iter().enumerate() {
                        let active = index == self.queue_index;
                        let cover = self.render_cover(&track.resolved_cover_url(), 36.);
                        rows.push(
                            div()
                                .id(("queue-row", index))
                                .px_2()
                                .py_2()
                                .rounded_lg()
                                .flex()
                                .items_center()
                                .gap_2()
                                .bg(if active { ACCENT_DARK } else { SIDEBAR })
                                .cursor_pointer()
                                .hover(|style| style.bg(CARD))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.play_queue_index(index, cx);
                                }))
                                .child(
                                    div()
                                        .w(px(18.))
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
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(FAINT)
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .child(track.artist_names()),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(FAINT)
                                        .child(track.duration_text()),
                                )
                                .into_any_element(),
                        );
                    }
                    div()
                        .flex_1()
                        .min_h(px(0.))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .px_3()
                                .pb_1()
                                .text_xs()
                                .text_color(FAINT)
                                .child(format!("顺序播放 · 共 {} 首", self.queue.len())),
                        )
                        .child(
                            div()
                                .id("queue-scroll")
                                .flex_1()
                                .min_h(px(0.))
                                .overflow_y_scroll()
                                .px_2()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .children(rows),
                        )
                        .into_any_element()
                }
            }
            RightPanelTab::Lyrics => {
                if let Some(track) = self.current_track.as_ref() {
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
                        let active = active_line_index(&self.lyrics, self.position_ms);
                        let mut lines = Vec::with_capacity(self.lyrics.len());
                        for (index, line) in self.lyrics.iter().enumerate() {
                            let is_active = active == Some(index);
                            lines.push(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .px_3()
                                    .py_1p5()
                                    .rounded_lg()
                                    .when(is_active, |this| this.bg(rgba(0x163a2dbb)))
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
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .p_2()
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
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(MUTED)
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .child(track.artist_names()),
                                        ),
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
            .w(px(324.))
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
