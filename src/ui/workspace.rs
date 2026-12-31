use super::QqMusicApp;
use super::events::{AlbumViewState, ArtistViewState, Page, RightPanelTab};
use super::theme::*;
use crate::audio_cache::AudioCacheEntry;
use crate::gpui::prelude::*;
use crate::gpui::{AnyElement, Context, ObjectFit, div, img, px, rgb, rgba, uniform_list};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;

const CACHE_LIMIT_OPTIONS: [(&str, Option<u64>); 5] = [
    ("512 MB", Some(512 * 1024 * 1024)),
    ("1 GB", Some(1024 * 1024 * 1024)),
    ("2 GB", Some(2 * 1024 * 1024 * 1024)),
    ("4 GB", Some(4 * 1024 * 1024 * 1024)),
    ("不限制", None),
];

fn format_cache_size(bytes: u64) -> String {
    const KB: f64 = 1024.;
    const MB: f64 = 1024. * 1024.;
    const GB: f64 = 1024. * 1024. * 1024.;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.0} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

impl QqMusicApp {
    pub(super) fn render_workspace_header(
        &self,
        title: &'static str,
        subtitle: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let search_bar = div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .child(
                div().flex_1().child(
                    Input::new(
                        self.search_input
                            .as_ref()
                            .expect("search input is bound to a window"),
                    )
                    .cleanable(true)
                    .w_full(),
                ),
            )
            .child(
                div()
                    .id("search-submit")
                    .h(px(36.))
                    .px_5()
                    .rounded_xl()
                    .bg(ACCENT)
                    .text_color(rgb(0x06130e))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|style| style.opacity(0.9))
                    .on_click(cx.listener(|this, _, _, cx| this.start_search(cx)))
                    .child(if self.searching {
                        "搜索中…"
                    } else {
                        "搜索"
                    }),
            );

        div()
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .flex_none()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_2xl().text_color(TEXT).child(title))
                            .child(div().text_sm().text_color(FAINT).child(subtitle)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .px_3()
                                    .py_1()
                                    .rounded_full()
                                    .bg(if self.services.client.is_logged_in() {
                                        ACCENT_DARK
                                    } else {
                                        CARD
                                    })
                                    .border_1()
                                    .border_color(BORDER)
                                    .text_xs()
                                    .text_color(if self.services.client.is_logged_in() {
                                        ACCENT
                                    } else {
                                        MUTED
                                    })
                                    .child(if self.services.client.is_logged_in() {
                                        "已登录"
                                    } else {
                                        "匿名浏览"
                                    }),
                            )
                            .child(
                                div()
                                    .id("toggle-details")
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
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.right_panel_open {
                                            this.close_right_panel(cx);
                                        } else {
                                            this.open_right_panel(RightPanelTab::Lyrics, cx);
                                        }
                                    }))
                                    .child(if self.right_panel_open {
                                        "收起详情"
                                    } else {
                                        "展开歌词"
                                    }),
                            ),
                    ),
            )
            .child(search_bar)
            .into_any_element()
    }
    pub(super) fn render_search_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let body = if self.searching {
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
        } else if self.search_result.tracks.is_empty() {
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
            let total = self
                .search_result
                .total
                .max(self.search_result.tracks.len());
            let header = div()
                .flex()
                .items_center()
                .justify_between()
                .px_2()
                .pb_2()
                .flex_none()
                .child(div().text_sm().text_color(MUTED).child(format!(
                    "已加载 {} 首 · 共 {} 首",
                    self.search_result.tracks.len(),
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
                self.search_result.tracks.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|index| {
                            let track = this.search_result.tracks[index].clone();
                            let is_loading =
                                this.loading_mid.as_deref() == Some(track.mid.as_str());
                            this.render_track_row(
                                index,
                                track,
                                is_loading,
                                super::components::TrackRowSource::Search,
                                cx,
                            )
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .flex_1()
            .min_h(px(0.));

            let footer = if self.search_result.has_more {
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
                            .text_color(if self.searching_more { FAINT } else { MUTED })
                            .cursor_pointer()
                            .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                            .on_click(cx.listener(|this, _, _, cx| this.load_more_search(cx)))
                            .child(if self.searching_more {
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
                    .child(format!("已加载全部 {} 首", self.search_result.tracks.len()))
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
            .when(!self.search_history.is_empty(), |this| {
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
        let mut chips = Vec::with_capacity(self.search_history.len());
        for query in &self.search_history {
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
    pub(super) fn render_daily_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let subtitle = if self.account.is_some() {
            "根据你的音乐口味每日更新 30 首"
        } else {
            "登录后获取每日推荐"
        };
        let content = div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.render_workspace_header("每日推荐", subtitle.into(), cx));

        if !self.services.client.is_logged_in() {
            return content
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(
                            div()
                                .size(px(68.))
                                .rounded_full()
                                .bg(ACCENT_DARK)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_3xl()
                                .text_color(ACCENT)
                                .child("☀"),
                        )
                        .child(div().text_lg().text_color(TEXT).child("登录后查看每日推荐"))
                        .child(
                            div()
                                .text_sm()
                                .text_color(MUTED)
                                .child("每天为你准备 30 首歌曲"),
                        )
                        .child(
                            Button::new("daily-login")
                                .primary()
                                .label("微信扫码登录")
                                .on_click(cx.listener(|this, _, _, cx| this.open_wechat_login(cx))),
                        ),
                )
                .into_any_element();
        }

        let body = if self.loading_daily && self.daily_tracks.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(MUTED)
                .child("正在加载每日推荐…")
                .into_any_element()
        } else if self.daily_tracks.is_empty() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .text_color(MUTED)
                .child("暂时没有每日推荐")
                .child(
                    div()
                        .id("daily-retry")
                        .px_4()
                        .py_2()
                        .rounded_full()
                        .bg(ACCENT_DARK)
                        .text_sm()
                        .text_color(ACCENT)
                        .cursor_pointer()
                        .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.load_daily_recommendations(cx);
                        }))
                        .child("重试"),
                )
                .into_any_element()
        } else {
            let header = div()
                .flex()
                .items_center()
                .justify_between()
                .px_2()
                .pb_2()
                .flex_none()
                .child(
                    div()
                        .text_sm()
                        .text_color(MUTED)
                        .child(format!("共 {} 首", self.daily_tracks.len())),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id("daily-refresh")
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
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.load_daily_recommendations(cx);
                                }))
                                .child(if self.loading_daily {
                                    "刷新中…"
                                } else {
                                    "刷新"
                                }),
                        )
                        .child(
                            div()
                                .id("daily-play-all")
                                .px_3()
                                .py_1()
                                .rounded_full()
                                .bg(ACCENT_DARK)
                                .text_xs()
                                .text_color(ACCENT)
                                .cursor_pointer()
                                .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                                .on_click(cx.listener(|this, _, _, cx| this.play_daily_all(cx)))
                                .child("▶ 播放全部"),
                        ),
                )
                .into_any_element();
            let list = uniform_list(
                "daily-tracks-list",
                self.daily_tracks.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|index| {
                            let track = this.daily_tracks[index].clone();
                            let is_loading =
                                this.loading_mid.as_deref() == Some(track.mid.as_str());
                            this.render_track_row(
                                index,
                                track,
                                is_loading,
                                super::components::TrackRowSource::Daily,
                                cx,
                            )
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .flex_1()
            .min_h(px(0.));

            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .gap_1()
                .child(header)
                .child(list)
                .into_any_element()
        };

        content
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
    fn render_back_button(&self, id: &'static str, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id(id)
            .px_3()
            .py_2()
            .rounded_lg()
            .bg(CARD)
            .border_1()
            .border_color(BORDER)
            .text_sm()
            .text_color(MUTED)
            .cursor_pointer()
            .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
            .on_click(cx.listener(|this, _, _, cx| this.go_back(cx)))
            .child("← 返回")
            .into_any_element()
    }
    pub(super) fn render_album_page(
        &self,
        state: &AlbumViewState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let detail = &state.detail;
        let title = if detail.name.is_empty() {
            state.album_mid.clone()
        } else {
            detail.name.clone()
        };
        let publish_date = if detail.publish_date.is_empty() {
            "未知发行日期".to_string()
        } else {
            detail.publish_date.clone()
        };
        let total = state.total.max(state.tracks.len());
        let description = detail.description.clone();
        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .child(self.render_back_button("album-back", cx))
            .child(self.render_cover(&detail.cover_url, 84.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_2xl()
                            .text_color(TEXT)
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(title),
                    )
                    .child(self.render_artist_links(
                        &detail.artists,
                        "未知歌手",
                        "album-detail-artists",
                        cx,
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(FAINT)
                            .child(format!("{publish_date} · {total} 首")),
                    )
                    .when(!description.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(MUTED)
                                .max_h(px(34.))
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(description),
                        )
                    }),
            )
            .when(!state.tracks.is_empty() && !state.loading, |this| {
                this.child(
                    div()
                        .id("album-play-all")
                        .px_4()
                        .py_2()
                        .rounded_full()
                        .bg(ACCENT)
                        .text_sm()
                        .text_color(rgb(0x06130e))
                        .cursor_pointer()
                        .hover(|style| style.opacity(0.9))
                        .on_click(cx.listener(|this, _, _, cx| this.play_album_all(cx)))
                        .child("▶ 播放全部"),
                )
            });

        let body = if state.loading && state.tracks.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(MUTED)
                .child("正在加载专辑歌曲…")
                .into_any_element()
        } else if state.tracks.is_empty() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .text_color(MUTED)
                .child("专辑暂无歌曲")
                .child(
                    div()
                        .id("album-retry")
                        .px_4()
                        .py_2()
                        .rounded_full()
                        .bg(ACCENT_DARK)
                        .text_sm()
                        .text_color(ACCENT)
                        .cursor_pointer()
                        .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reload_current_detail(cx);
                        }))
                        .child("重试"),
                )
                .into_any_element()
        } else {
            uniform_list(
                "album-tracks-list",
                state.tracks.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|index| {
                            let Page::Album(state) = &this.page else {
                                return div().into_any_element();
                            };
                            let track = state.tracks[index].clone();
                            let is_loading =
                                this.loading_mid.as_deref() == Some(track.mid.as_str());
                            this.render_track_row(
                                index,
                                track,
                                is_loading,
                                super::components::TrackRowSource::Album,
                                cx,
                            )
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .flex_1()
            .min_h(px(0.))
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
            .child(self.render_workspace_header("专辑", "查看专辑全部歌曲".into(), cx))
            .child(header)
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
    pub(super) fn render_artist_page(
        &self,
        state: &ArtistViewState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let detail = &state.detail;
        let name = if detail.name.is_empty() {
            state.singer_mid.clone()
        } else {
            detail.name.clone()
        };
        let brief = detail.brief.clone();
        let count_text = if state.total > 0 {
            format!("已加载 {} / 共 {} 首", state.tracks.len(), state.total)
        } else {
            "正在加载歌曲…".into()
        };
        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .child(self.render_back_button("artist-back", cx))
            .child(self.render_cover(&detail.avatar_url, 84.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_2xl()
                            .text_color(TEXT)
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(name),
                    )
                    .child(div().text_xs().text_color(FAINT).child(count_text))
                    .when(!brief.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(MUTED)
                                .max_h(px(34.))
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(brief),
                        )
                    }),
            )
            .when(!state.tracks.is_empty() && !state.loading, |this| {
                this.child(
                    div()
                        .id("artist-play-all")
                        .px_4()
                        .py_2()
                        .rounded_full()
                        .bg(ACCENT)
                        .text_sm()
                        .text_color(rgb(0x06130e))
                        .cursor_pointer()
                        .hover(|style| style.opacity(0.9))
                        .on_click(cx.listener(|this, _, _, cx| this.play_artist_all(cx)))
                        .child("▶ 播放全部"),
                )
            });

        let body = if state.loading && state.tracks.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(MUTED)
                .child("正在加载歌手歌曲…")
                .into_any_element()
        } else if state.tracks.is_empty() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .text_color(MUTED)
                .child("该歌手暂无歌曲")
                .child(
                    div()
                        .id("artist-retry")
                        .px_4()
                        .py_2()
                        .rounded_full()
                        .bg(ACCENT_DARK)
                        .text_sm()
                        .text_color(ACCENT)
                        .cursor_pointer()
                        .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reload_current_detail(cx);
                        }))
                        .child("重试"),
                )
                .into_any_element()
        } else {
            let footer = if state.loading_more {
                div()
                    .flex_none()
                    .flex()
                    .justify_center()
                    .pt_2()
                    .text_xs()
                    .text_color(MUTED)
                    .child("正在加载剩余歌曲…")
                    .into_any_element()
            } else if state.has_more {
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .pt_2()
                    .child(
                        div()
                            .id("artist-load-more")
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
                            .on_click(cx.listener(|this, _, _, cx| this.load_more_artist(cx)))
                            .child("加载更多"),
                    )
                    .child(
                        div()
                            .id("artist-load-all")
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .bg(ACCENT_DARK)
                            .text_xs()
                            .text_color(ACCENT)
                            .cursor_pointer()
                            .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                            .on_click(cx.listener(|this, _, _, cx| this.load_all_artist(cx)))
                            .child("加载全部"),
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
                    .child(format!("已加载全部 {} 首", state.tracks.len()))
                    .into_any_element()
            };
            let list = uniform_list(
                "artist-tracks-list",
                state.tracks.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|index| {
                            let Page::Artist(state) = &this.page else {
                                return div().into_any_element();
                            };
                            let track = state.tracks[index].clone();
                            let is_loading =
                                this.loading_mid.as_deref() == Some(track.mid.as_str());
                            this.render_track_row(
                                index,
                                track,
                                is_loading,
                                super::components::TrackRowSource::Artist,
                                cx,
                            )
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .flex_1()
            .min_h(px(0.));

            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .gap_1()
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
            .child(self.render_workspace_header("歌手", "查看歌手全部歌曲".into(), cx))
            .child(header)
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
    fn render_cache_row(
        &self,
        index: usize,
        entry: AudioCacheEntry,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let track = entry.track.clone();
        let cover = self.render_cover(&track.resolved_cover_url(), 44.);
        let is_current = self
            .current_track
            .as_ref()
            .is_some_and(|current| current.mid == track.mid);
        let title = if track.title.is_empty() {
            track.mid.clone()
        } else {
            track.title.clone()
        };
        let mid_for_pin = track.mid.clone();
        let quality = entry.quality;
        let pinned = entry.pinned;
        let mid_for_remove = track.mid.clone();
        let mut metadata = div()
            .flex()
            .items_center()
            .gap_1()
            .min_w(px(0.))
            .overflow_hidden()
            .child(self.render_artist_links(
                &track.artists,
                "未知歌手",
                &format!("cache-artists-{index}"),
                cx,
            ));
        if !track.album.name.is_empty() || !track.album.mid.is_empty() {
            metadata = metadata
                .child(div().text_xs().text_color(FAINT).child("·"))
                .child(self.render_album_link(
                    &track.album,
                    &track.artists,
                    &format!("cache-album-{index}"),
                    cx,
                ));
        }
        metadata = metadata
            .child(div().text_xs().text_color(FAINT).child("·"))
            .child(div().text_xs().text_color(MUTED).child(quality.label()));

        div()
            .id(("audio-cache-row", index))
            .w_full()
            .h(px(66.))
            .px_3()
            .rounded_xl()
            .overflow_hidden()
            .flex()
            .items_center()
            .gap_3()
            .bg(if is_current { rgba(0x163a2d99) } else { BG })
            .cursor_pointer()
            .hover(|style| style.bg(CARD))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.play_cache_index(index, cx);
            }))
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
                                    .text_color(if is_current { ACCENT } else { TEXT })
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(title),
                            )
                            .when(entry.preview, |this| {
                                this.child(
                                    div()
                                        .px_1p5()
                                        .rounded_sm()
                                        .bg(rgba(0x6b4b17cc))
                                        .text_xs()
                                        .text_color(WARN)
                                        .child("试听"),
                                )
                            })
                            .when(entry.pinned, |this| {
                                this.child(
                                    div()
                                        .px_1p5()
                                        .rounded_sm()
                                        .bg(ACCENT_DARK)
                                        .text_xs()
                                        .text_color(ACCENT)
                                        .child("已固定"),
                                )
                            }),
                    )
                    .child(metadata),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(FAINT)
                    .child(format_cache_size(entry.size_bytes)),
            )
            .child(
                div()
                    .id(format!("cache-pin-{}-{}", track.mid, quality.cache_key()))
                    .px_2()
                    .py_1()
                    .rounded_lg()
                    .bg(if pinned { ACCENT_DARK } else { CARD })
                    .border_1()
                    .border_color(BORDER)
                    .text_xs()
                    .text_color(if pinned { ACCENT } else { MUTED })
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_cache_pin(mid_for_pin.clone(), quality, !pinned, cx);
                    }))
                    .child(if pinned { "取消固定" } else { "固定" }),
            )
            .child(
                div()
                    .id(format!(
                        "cache-remove-{}-{}",
                        track.mid,
                        quality.cache_key()
                    ))
                    .px_2()
                    .py_1()
                    .rounded_lg()
                    .bg(CARD)
                    .text_xs()
                    .text_color(MUTED)
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD_HOVER).text_color(DANGER))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.remove_cache_entry(mid_for_remove.clone(), quality, cx);
                    }))
                    .child("删除"),
            )
            .into_any_element()
    }
    pub(super) fn render_cache_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let content = div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.render_workspace_header(
                "本地缓存",
                "固定保留常用歌曲，命中缓存后可直接离线播放".into(),
                cx,
            ));

        let snapshot = &self.cache_snapshot;
        let limit_label = snapshot
            .limit_bytes
            .map(format_cache_size)
            .unwrap_or_else(|| "不限制".into());
        let over_limit = snapshot
            .limit_bytes
            .is_some_and(|limit| snapshot.total_bytes > limit);
        let pinned_count = snapshot.entries.iter().filter(|entry| entry.pinned).count();
        let unpinned_count = snapshot.entries.len().saturating_sub(pinned_count);
        let unique_track_count = snapshot
            .entries
            .iter()
            .map(|entry| entry.track.mid.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len();

        let mut limit_controls = div().flex().items_center().flex_wrap().gap_2();
        for (label, limit) in CACHE_LIMIT_OPTIONS {
            let active = snapshot.limit_bytes == limit;
            limit_controls = limit_controls.child(
                div()
                    .id(format!("cache-limit-{label}"))
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(if active { ACCENT_DARK } else { CARD })
                    .border_1()
                    .border_color(if active { ACCENT } else { BORDER })
                    .text_xs()
                    .text_color(if active { ACCENT } else { MUTED })
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_cache_limit(limit, cx)))
                    .child(label),
            );
        }

        let summary = div()
            .flex_none()
            .rounded_xl()
            .bg(CARD)
            .border_1()
            .border_color(BORDER)
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(if over_limit { WARN } else { TEXT })
                                    .child(format!(
                                        "已使用 {} / {}",
                                        format_cache_size(snapshot.total_bytes),
                                        limit_label
                                    )),
                            )
                            .child(div().text_xs().text_color(FAINT).child(format!(
                                "{} 个缓存文件 · {} 首固定保留",
                                snapshot.entries.len(),
                                pinned_count
                            ))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("cache-refresh")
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
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_audio_cache(cx);
                                    }))
                                    .child(if self.cache_loading {
                                        "刷新中…"
                                    } else {
                                        "刷新"
                                    }),
                            )
                            .child(
                                div()
                                    .id("cache-clear-unpinned")
                                    .px_3()
                                    .py_1()
                                    .rounded_full()
                                    .bg(CARD)
                                    .border_1()
                                    .border_color(BORDER)
                                    .text_xs()
                                    .text_color(if unpinned_count > 0 { MUTED } else { FAINT })
                                    .cursor_pointer()
                                    .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.clear_unpinned_cache(cx);
                                    }))
                                    .child("清理未固定"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(div().text_xs().text_color(FAINT).child("容量上限"))
                    .child(limit_controls),
            );

        let body = if self.cache_loading && snapshot.entries.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(MUTED)
                .child("正在扫描本地缓存…")
                .into_any_element()
        } else if snapshot.entries.is_empty() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    div()
                        .size(px(68.))
                        .rounded_full()
                        .bg(ACCENT_DARK)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_3xl()
                        .text_color(ACCENT)
                        .child("⇩"),
                )
                .child(div().text_lg().text_color(TEXT).child("还没有本地缓存"))
                .child(
                    div()
                        .text_sm()
                        .text_color(MUTED)
                        .child("在搜索、每日推荐或歌单中点击歌曲旁的“缓存”按钮"),
                )
                .into_any_element()
        } else {
            let actions = div().flex().items_center().gap_2().child(
                div()
                    .id("cache-play-all")
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(ACCENT_DARK)
                    .text_xs()
                    .text_color(ACCENT)
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                    .on_click(cx.listener(|this, _, _, cx| this.play_cache_all(cx)))
                    .child(format!("▶ 播放缓存（{unique_track_count} 首）")),
            );
            let list = uniform_list(
                "audio-cache-list",
                snapshot.entries.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|index| {
                            let entry = this.cache_snapshot.entries[index].clone();
                            this.render_cache_row(index, entry, cx)
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .flex_1()
            .min_h(px(0.));

            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .gap_2()
                .child(actions)
                .child(list)
                .into_any_element()
        };

        content
            .child(summary)
            .when_some(self.cache_notice.clone(), |this, notice| {
                this.child(
                    div()
                        .px_4()
                        .py_2()
                        .rounded_xl()
                        .bg(ACCENT_DARK)
                        .text_sm()
                        .text_color(ACCENT)
                        .child(notice),
                )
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
    pub(super) fn render_library_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let subtitle = if self.account.is_some() {
            "同步自当前账号，点击歌单即可查看并播放".into()
        } else {
            "登录后同步歌单、收藏与账号权益".into()
        };
        let content = div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.render_workspace_header("我的音乐", subtitle, cx));

        if self.account.is_none() {
            return content
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(
                            div()
                                .size(px(68.))
                                .rounded_full()
                                .bg(ACCENT_DARK)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_3xl()
                                .text_color(ACCENT)
                                .child("♫"),
                        )
                        .child(div().text_lg().text_color(TEXT).child("登录后查看你的歌单"))
                        .child(
                            div()
                                .text_sm()
                                .text_color(MUTED)
                                .child("扫码一次，后续启动会自动恢复登录状态。"),
                        )
                        .child(
                            Button::new("library-login")
                                .primary()
                                .label("微信扫码登录")
                                .on_click(cx.listener(|this, _, _, cx| this.open_wechat_login(cx))),
                        ),
                )
                .into_any_element();
        }

        if let Some(playlist_name) = self.selected_playlist_name.clone() {
            let cover_url = self.selected_playlist_cover.clone().unwrap_or_default();
            let cover = self.render_cover(&cover_url, 64.);
            let body = if self.loading_playlist {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(MUTED)
                    .child("正在加载歌单…")
                    .into_any_element()
            } else {
                uniform_list(
                    "playlist-tracks-list",
                    self.playlist_tracks.len(),
                    cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                        range
                            .map(|index| {
                                let track = this.playlist_tracks[index].clone();
                                let is_loading =
                                    this.loading_mid.as_deref() == Some(track.mid.as_str());
                                this.render_track_row(
                                    index,
                                    track,
                                    is_loading,
                                    super::components::TrackRowSource::Playlist,
                                    cx,
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .flex_1()
                .min_h(px(0.))
                .into_any_element()
            };

            return content
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .id("playlist-back")
                                .px_3()
                                .py_2()
                                .rounded_lg()
                                .bg(CARD)
                                .text_sm()
                                .text_color(MUTED)
                                .cursor_pointer()
                                .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.selected_playlist_name = None;
                                    this.selected_playlist_cover = None;
                                    this.playlist_tracks.clear();
                                    this.loading_playlist = false;
                                    cx.notify();
                                }))
                                .child("← 返回"),
                        )
                        .child(cover)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .flex_1()
                                .min_w(px(0.))
                                .child(div().text_xl().text_color(TEXT).child(playlist_name))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(FAINT)
                                        .child(format!("{} 首歌曲", self.playlist_tracks.len())),
                                ),
                        )
                        .when(!self.playlist_tracks.is_empty(), |this| {
                            this.child(
                                div()
                                    .id("playlist-play-all")
                                    .px_4()
                                    .py_2()
                                    .rounded_full()
                                    .bg(ACCENT)
                                    .text_sm()
                                    .text_color(rgb(0x06130e))
                                    .cursor_pointer()
                                    .hover(|style| style.opacity(0.9))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.play_playlist_all(cx)),
                                    )
                                    .child("▶ 播放全部"),
                            )
                        }),
                )
                .when_some(self.error_message.clone(), |this, error| {
                    this.child(
                        div()
                            .px_4()
                            .py_3()
                            .rounded_xl()
                            .bg(rgba(0x4a1d24cc))
                            .text_sm()
                            .text_color(rgb(0xffc7cd))
                            .child(error),
                    )
                })
                .child(body)
                .into_any_element();
        }

        let mut cards = Vec::new();
        for playlist in &self.playlists {
            let id = playlist.id.clone();
            let name = playlist.name.clone();
            cards.push(
                div()
                    .id(format!("playlist-card-{}", playlist.id))
                    .w(px(196.))
                    .p_3()
                    .rounded_xl()
                    .bg(CARD)
                    .border_1()
                    .border_color(BORDER)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD_HOVER))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.load_playlist(id.clone(), name.clone(), cx);
                    }))
                    .child(
                        div()
                            .w_full()
                            .h(px(158.))
                            .rounded_lg()
                            .overflow_hidden()
                            .bg(ACCENT_DARK)
                            .child(
                                if let Some(path) = self.cached_cover_path(&playlist.cover_url) {
                                    img(path)
                                        .size_full()
                                        .rounded_lg()
                                        .object_fit(ObjectFit::Cover)
                                        .into_any_element()
                                } else {
                                    div()
                                        .size_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_3xl()
                                        .text_color(ACCENT)
                                        .child("♫")
                                        .into_any_element()
                                },
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(TEXT)
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(playlist.name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(FAINT)
                                    .child(format!("{} 首", playlist.track_count)),
                            )
                            .child(div().text_xs().text_color(ACCENT).child("查看 →")),
                    )
                    .into_any_element(),
            );
        }

        let grid = if cards.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(MUTED)
                .child("当前账号还没有可见歌单。")
                .into_any_element()
        } else {
            div()
                .id("playlist-grid-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .flex()
                .flex_wrap()
                .gap_4()
                .children(cards)
                .into_any_element()
        };

        content
            .when_some(self.error_message.clone(), |this, error| {
                this.child(
                    div()
                        .px_4()
                        .py_3()
                        .rounded_xl()
                        .bg(rgba(0x4a1d24cc))
                        .text_sm()
                        .text_color(rgb(0xffc7cd))
                        .child(error),
                )
            })
            .child(grid)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::format_cache_size;

    #[test]
    fn formats_cache_sizes_for_the_manager_page() {
        assert_eq!(format_cache_size(512), "512 B");
        assert_eq!(format_cache_size(2048), "2 KB");
        assert_eq!(format_cache_size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_cache_size(2 * 1024 * 1024 * 1024), "2.0 GB");
    }
}
