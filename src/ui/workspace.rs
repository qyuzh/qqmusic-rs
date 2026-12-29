use super::QqMusicApp;
use super::events::RightPanelTab;
use super::theme::*;
use crate::gpui::prelude::*;
use crate::gpui::{AnyElement, Context, ObjectFit, div, img, px, rgb, rgba};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;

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
            let mut rows = Vec::with_capacity(self.search_result.tracks.len() + 1);
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .pb_2()
                    .child(div().text_sm().text_color(MUTED).child(format!(
                        "显示前 {} 首 · 共 {} 首",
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
                    .into_any_element(),
            );
            for (index, track) in self.search_result.tracks.iter().enumerate() {
                let is_loading = self.loading_mid.as_deref() == Some(track.mid.as_str());
                rows.push(self.render_track_row(index, track.clone(), is_loading, false, cx));
            }
            div()
                .id("search-results-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_1()
                .children(rows)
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
                let mut rows = Vec::new();
                for (index, track) in self.playlist_tracks.iter().enumerate() {
                    let is_loading = self.loading_mid.as_deref() == Some(track.mid.as_str());
                    rows.push(self.render_track_row(index, track.clone(), is_loading, true, cx));
                }
                div()
                    .id("playlist-tracks-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(rows)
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
