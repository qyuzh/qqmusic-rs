use super::*;
use crate::ui::components::TrackRowSource;

impl QqMusicApp {
    pub(in crate::ui) fn render_daily_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let subtitle = if self.session.account.is_some() {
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

        let body = if self.library.daily.tracks.is_loading()
            && self.library.daily.tracks.items.is_empty()
        {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(MUTED)
                .child("正在加载每日推荐…")
                .into_any_element()
        } else if self.library.daily.tracks.items.is_empty() {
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
                        .child(format!("共 {} 首", self.library.daily.tracks.items.len())),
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
                                .child(if self.library.daily.tracks.is_loading() {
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
                self.library.daily.tracks.items.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|index| {
                            let track = this.library.daily.tracks.items[index].clone();
                            let is_loading =
                                this.playback.loading_mid.as_deref() == Some(track.mid.as_str());
                            this.render_track_row(
                                index,
                                track,
                                is_loading,
                                TrackRowSource::Daily,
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
}
