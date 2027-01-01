use super::QqMusicApp;
use super::events::RightPanelTab;
use super::state::Route;
use super::theme::*;
use crate::gpui::prelude::*;
use crate::gpui::{AnyElement, Context, div, px, uniform_list};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};

impl QqMusicApp {
    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let account_card = if let Some(account) = self.session.account.as_ref() {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_xl()
                .bg(CARD)
                .border_1()
                .border_color(BORDER)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .size(px(38.))
                                .rounded_full()
                                .bg(ACCENT_DARK)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(ACCENT)
                                .child(account.nickname.chars().next().unwrap_or('Q').to_string()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w(px(0.))
                                .flex_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(TEXT)
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(account.nickname.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(FAINT)
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(format!("ID {}", account.musicid)),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("logout")
                        .px_2()
                        .py_1()
                        .rounded_lg()
                        .text_xs()
                        .text_color(MUTED)
                        .cursor_pointer()
                        .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                        .on_click(cx.listener(|this, _, _, cx| this.logout(cx)))
                        .child("退出登录"),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_xl()
                .bg(CARD)
                .border_1()
                .border_color(BORDER)
                .child(div().text_sm().text_color(TEXT).child("尚未登录"))
                .child(
                    div()
                        .text_xs()
                        .text_color(MUTED)
                        .child("扫码一次即可，后续启动会自动恢复会话。"),
                )
                .child(
                    Button::new("sidebar-login")
                        .primary()
                        .small()
                        .label("微信扫码登录")
                        .on_click(cx.listener(|this, _, _, cx| this.open_wechat_login(cx))),
                )
                .into_any_element()
        };

        let recent = if self.playback.recent_tracks.is_empty() {
            div()
                .flex_1()
                .min_h(px(0.))
                .px_3()
                .py_2()
                .text_xs()
                .text_color(FAINT)
                .child("播放过的歌曲会出现在这里")
                .into_any_element()
        } else {
            uniform_list(
                "recent-tracks-list",
                self.playback.recent_tracks.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|index| {
                            let track = this.playback.recent_tracks[index].clone();
                            let playing = this
                                .playback
                                .current_track
                                .as_ref()
                                .is_some_and(|current| current.mid == track.mid);
                            div()
                                .id(("recent-row", index))
                                .w_full()
                                .h(px(46.))
                                .px_3()
                                .rounded_lg()
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .gap_2()
                                .cursor_pointer()
                                .hover(|style| style.bg(CARD))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.play_recent_index(index, cx);
                                }))
                                .child(
                                    div()
                                        .w(px(16.))
                                        .text_xs()
                                        .text_color(if playing { ACCENT } else { FAINT })
                                        .child(if playing { "▶" } else { "♪" }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(if playing { ACCENT } else { TEXT })
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .child(track.title.clone()),
                                        )
                                        .child(this.render_artist_links(
                                            &track.artists,
                                            "未知歌手",
                                            &format!("recent-artists-{index}"),
                                            cx,
                                        )),
                                )
                                .into_any_element()
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .into_any_element()
        };

        div()
            .w(px(232.))
            .h_full()
            .bg(SIDEBAR)
            .border_r_1()
            .border_color(BORDER)
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().px_2().text_xs().text_color(FAINT).child("音乐"))
            .child(self.nav_item("搜索音乐", "⌕", Route::Search, cx))
            .child(self.nav_item("每日推荐", "☀", Route::Daily, cx))
            .child(self.nav_item("我的音乐", "♫", Route::Library, cx))
            .child(self.nav_item("本地缓存", "⇩", Route::Cache, cx))
            .child(div().h(px(1.)).w_full().bg(BORDER))
            .child(div().px_2().text_xs().text_color(FAINT).child("快捷面板"))
            .child(self.panel_item("歌词", "词", RightPanelTab::Lyrics, None, cx))
            .child(self.panel_item(
                "播放队列",
                "列",
                RightPanelTab::Queue,
                Some(self.playback.queue.len()),
                cx,
            ))
            .child(div().h(px(1.)).w_full().bg(BORDER))
            .child(
                div()
                    .px_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_xs().text_color(FAINT).child("最近播放"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(FAINT)
                            .child(self.playback.recent_tracks.len().to_string()),
                    ),
            )
            .child(recent)
            .child(account_card)
            .into_any_element()
    }

    pub(super) fn panel_item(
        &self,
        label: &'static str,
        icon: &'static str,
        tab: RightPanelTab,
        count: Option<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.window.right_panel_open && self.window.right_panel_tab == tab;
        div()
            .id(format!("panel-{label}"))
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded_xl()
            .bg(if active { CARD } else { SIDEBAR })
            .text_color(if active { TEXT } else { MUTED })
            .cursor_pointer()
            .hover(|style| style.bg(CARD))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_right_panel(tab, cx);
            }))
            .child(
                div()
                    .w(px(20.))
                    .text_color(if active { ACCENT } else { FAINT })
                    .child(icon),
            )
            .child(div().text_sm().flex_1().child(label))
            .when_some(count, |this, count| {
                this.child(
                    div()
                        .px_2()
                        .rounded_full()
                        .bg(if active { ACCENT_DARK } else { CARD })
                        .text_xs()
                        .text_color(if active { ACCENT } else { FAINT })
                        .child(count.to_string()),
                )
            })
            .into_any_element()
    }

    pub(super) fn nav_item(
        &self,
        label: &'static str,
        icon: &'static str,
        target: Route,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.navigation.route() == &target;
        div()
            .id(format!("nav-{label}"))
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded_xl()
            .bg(if active { ACCENT_DARK } else { SIDEBAR })
            .text_color(if active { ACCENT } else { MUTED })
            .cursor_pointer()
            .hover(move |style| style.bg(if active { ACCENT_DARK } else { CARD }))
            .on_click(cx.listener(move |this, _, _, cx| {
                let target = target.clone();
                let is_daily = target == Route::Daily;
                let is_cache = target == Route::Cache;
                this.navigation.replace(target);
                if is_daily {
                    this.load_daily_if_needed(cx);
                }
                if is_cache {
                    this.refresh_audio_cache(cx);
                }
                cx.notify();
            }))
            .child(div().w(px(20.)).child(icon))
            .child(div().text_sm().child(label))
            .into_any_element()
    }
}
