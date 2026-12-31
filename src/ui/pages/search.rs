use super::*;
use crate::ui::components::TrackRowSource;

impl QqMusicApp {
    pub(in crate::ui) fn render_search_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let body = if self.search.paged.is_loading() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(div().text_lg().text_color(TEXT).child("正在搜索 QQ 音乐…"))
                .child(
                    div()
                        .text_sm()
                        .text_color(FAINT)
                        .child("结果会自动出现在这里"),
                )
                .into_any_element()
        } else if self.search.paged.items.is_empty() {
            let mut examples = div().flex().items_center().gap_2();
            for example in ["周杰伦", "晴天", "古典音乐", "Taylor Swift"] {
                examples = examples.child(
                    div()
                        .id(format!("example-{example}"))
                        .px_3()
                        .py_2()
                        .rounded_full()
                        .bg(CARD)
                        .border_1()
                        .border_color(BORDER)
                        .text_sm()
                        .text_color(MUTED)
                        .cursor_pointer()
                        .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.search_example(example, window, cx);
                        }))
                        .child(example),
                );
            }
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_4()
                .child(
                    div()
                        .size(px(72.))
                        .rounded_full()
                        .bg(ACCENT_DARK)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_3xl()
                        .text_color(ACCENT)
                        .child("♪"),
                )
                .child(div().text_lg().text_color(TEXT).child("想听什么？直接搜索"))
                .child(
                    div()
                        .text_sm()
                        .text_color(MUTED)
                        .child("输入歌名、歌手或专辑，点击任意歌曲即可播放"),
                )
                .child(examples)
                .into_any_element()
        } else {
            let total = self.search.paged.total.max(self.search.paged.items.len());
            let header = div()
                .flex()
                .items_center()
                .justify_between()
                .px_2()
                .pb_2()
                .flex_none()
                .child(div().text_sm().text_color(MUTED).child(format!(
                    "已加载 {} 首 · 共 {} 首",
                    self.search.paged.items.len(),
                    total
                )))
                .child(
                    div()
                        .id("search-play-all")
                        .px_3()
                        .py_1()
                        .rounded_full()
                        .bg(ACCENT_DARK)
                        .text_xs()
                        .text_color(ACCENT)
                        .cursor_pointer()
                        .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                        .on_click(cx.listener(|this, _, _, cx| this.play_search_all(cx)))
                        .child("▶ 播放全部"),
                )
                .into_any_element();

            let list = uniform_list(
                "search-results-list",
                self.search.paged.items.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|index| {
                            let track = this.search.paged.items[index].clone();
                            let is_loading =
                                this.playback.loading_mid.as_deref() == Some(track.mid.as_str());
                            this.render_track_row(
                                index,
                                track,
                                is_loading,
                                TrackRowSource::Search,
                                cx,
                            )
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .flex_1()
            .min_h(px(0.));

            let footer = if self.search.paged.has_more {
                div()
                    .flex_none()
                    .flex()
                    .justify_center()
                    .pt_2()
                    .child(
                        div()
                            .id("search-load-more")
                            .px_4()
                            .py_1()
                            .rounded_full()
                            .bg(CARD)
                            .border_1()
                            .border_color(BORDER)
                            .text_sm()
                            .text_color(if self.search.paged.is_loading_more() {
                                FAINT
                            } else {
                                MUTED
                            })
                            .cursor_pointer()
                            .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                            .on_click(cx.listener(|this, _, _, cx| this.load_more_search(cx)))
                            .child(if self.search.paged.is_loading_more() {
                                "正在加载…"
                            } else {
                                "加载更多"
                            }),
                    )
                    .into_any_element()
            } else {
                div()
                    .flex_none()
                    .flex()
                    .justify_center()
                    .pt_2()
                    .text_xs()
                    .text_color(FAINT)
                    .child(format!("已加载全部 {} 首", self.search.paged.items.len()))
                    .into_any_element()
            };

            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .gap_1()
                .child(header)
                .child(list)
                .child(footer)
                .into_any_element()
        };

        div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.render_workspace_header(
                "搜索音乐",
                "搜索、播放并管理你的 QQ 音乐体验".into(),
                cx,
            ))
            .when(!self.search.history.is_empty(), |this| {
                this.child(self.render_search_history(cx))
            })
            .when_some(self.error_message.clone(), |this, error| {
                this.child(
                    div()
                        .px_4()
                        .py_3()
                        .rounded_xl()
                        .bg(rgba(0x4a1d24cc))
                        .border_1()
                        .border_color(rgb(0x8a3440))
                        .text_sm()
                        .text_color(rgb(0xffc7cd))
                        .child(error),
                )
            })
            .child(body)
            .into_any_element()
    }

    fn render_search_history(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut chips = Vec::with_capacity(self.search.history.len());
        for query in &self.search.history {
            let query_for_click = query.clone();
            chips.push(
                div()
                    .id(format!("search-history-{query}"))
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(CARD)
                    .border_1()
                    .border_color(BORDER)
                    .text_xs()
                    .text_color(MUTED)
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.search_from_history(query_for_click.clone(), window, cx);
                    }))
                    .child(query.clone())
                    .into_any_element(),
            );
        }
        div()
            .flex_none()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_2()
            .child(div().text_xs().text_color(FAINT).child("最近搜索"))
            .children(chips)
            .child(
                div()
                    .id("search-history-clear")
                    .px_2()
                    .py_1()
                    .rounded_full()
                    .text_xs()
                    .text_color(FAINT)
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD).text_color(TEXT))
                    .on_click(cx.listener(|this, _, _, cx| this.clear_search_history(cx)))
                    .child("清空"),
            )
            .into_any_element()
    }
}
