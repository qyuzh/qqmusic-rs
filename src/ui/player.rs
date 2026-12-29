use super::QqMusicApp;
use super::events::RightPanelTab;
use super::theme::*;
use crate::gpui::prelude::*;
use crate::gpui::{AnyElement, Context, div, px, rgb, rgba};
use crate::qqmusic::format_duration;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::slider::Slider;

impl QqMusicApp {
    pub(super) fn player_panel_button(
        &self,
        label: String,
        tab: RightPanelTab,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.right_panel_open && self.right_panel_tab == tab;
        div()
            .id(format!("player-panel-{label}"))
            .px_3()
            .py_1()
            .rounded_full()
            .bg(if active { ACCENT_DARK } else { CARD })
            .text_xs()
            .text_color(if active { ACCENT } else { MUTED })
            .cursor_pointer()
            .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_right_panel(tab, cx);
            }))
            .child(label)
            .into_any_element()
    }
    pub(super) fn render_player_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let progress = if self.duration_ms > 0 {
            ((self.position_ms as f32 / self.duration_ms as f32) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        let (title, artists, cover) = if let Some(track) = self.current_track.as_ref() {
            (
                track.title.clone(),
                track.artist_names(),
                track.resolved_cover_url(),
            )
        } else {
            (
                "还没有播放歌曲".into(),
                "选择一首歌曲开始播放".into(),
                String::new(),
            )
        };
        let cover_element = self.render_cover(&cover, 58.);

        div()
            .h(px(104.))
            .w_full()
            .flex_none()
            .bg(PLAYER)
            .border_t_1()
            .border_color(BORDER)
            .px_5()
            .flex()
            .items_center()
            .gap_5()
            .child(
                div()
                    .w(px(280.))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(cover_element)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .min_w(px(0.))
                            .flex_1()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(TEXT)
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(MUTED)
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(artists),
                            )
                            .when(self.current_track.is_some(), |this| {
                                this.child(
                                    div().mt_1().flex().items_center().gap_2().child(
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(if self.is_preview {
                                                rgba(0x6b4b17cc)
                                            } else {
                                                ACCENT_DARK
                                            })
                                            .text_xs()
                                            .text_color(if self.is_preview { WARN } else { ACCENT })
                                            .child(self.quality.label()),
                                    ),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_5()
                            .child(
                                div()
                                    .id("player-prev")
                                    .size(px(36.))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(MUTED)
                                    .cursor_pointer()
                                    .hover(|style| style.bg(CARD).text_color(TEXT))
                                    .on_click(cx.listener(|this, _, _, cx| this.play_previous(cx)))
                                    .child("⏮"),
                            )
                            .child(
                                div()
                                    .id("player-toggle")
                                    .size(px(46.))
                                    .rounded_full()
                                    .bg(ACCENT)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(rgb(0x06130e))
                                    .cursor_pointer()
                                    .hover(|style| style.opacity(0.9))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.toggle_playback(cx)),
                                    )
                                    .child(if self.is_playing { "⏸" } else { "▶" }),
                            )
                            .child(
                                div()
                                    .id("player-next")
                                    .size(px(36.))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(MUTED)
                                    .cursor_pointer()
                                    .hover(|style| style.bg(CARD).text_color(TEXT))
                                    .on_click(cx.listener(|this, _, _, cx| this.play_next(cx)))
                                    .child("⏭"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .w(px(38.))
                                    .text_xs()
                                    .text_color(FAINT)
                                    .child(format_duration(self.position_ms / 1000)),
                            )
                            .child(
                                div().flex_1().child(
                                    Progress::new("playback-progress")
                                        .loading(self.loading_mid.is_some())
                                        .value(progress)
                                        .color(ACCENT)
                                        .w_full(),
                                ),
                            )
                            .child(
                                div()
                                    .w(px(38.))
                                    .text_xs()
                                    .text_color(FAINT)
                                    .child(format_duration(self.duration_ms / 1000)),
                            ),
                    ),
            )
            .child(
                div()
                    .w(px(270.))
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("volume-mute")
                                    .size(px(28.))
                                    .rounded_lg()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(if self.volume <= 0.01 { WARN } else { MUTED })
                                    .cursor_pointer()
                                    .hover(|style| style.bg(CARD).text_color(TEXT))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_mute(window, cx);
                                    }))
                                    .child(if self.volume <= 0.01 { "🔇" } else { "🔊" }),
                            )
                            .child(
                                div()
                                    .id("volume-down")
                                    .size(px(26.))
                                    .rounded_lg()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(MUTED)
                                    .cursor_pointer()
                                    .hover(|style| style.bg(CARD).text_color(TEXT))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.adjust_volume(-0.1, window, cx);
                                    }))
                                    .child("−"),
                            )
                            .child(
                                div().w(px(82.)).child(
                                    Slider::new(
                                        self.volume_slider
                                            .as_ref()
                                            .expect("volume slider is bound to a window"),
                                    )
                                    .w_full(),
                                ),
                            )
                            .child(
                                div()
                                    .id("volume-up")
                                    .size(px(26.))
                                    .rounded_lg()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(MUTED)
                                    .cursor_pointer()
                                    .hover(|style| style.bg(CARD).text_color(TEXT))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.adjust_volume(0.1, window, cx);
                                    }))
                                    .child("+"),
                            )
                            .child(
                                div()
                                    .w(px(36.))
                                    .text_xs()
                                    .text_color(MUTED)
                                    .child(format!("{:.0}%", self.volume * 100.0)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(self.player_panel_button(
                                "歌词".into(),
                                RightPanelTab::Lyrics,
                                cx,
                            ))
                            .child(self.player_panel_button(
                                format!("队列 {}", self.queue.len()),
                                RightPanelTab::Queue,
                                cx,
                            )),
                    )
                    .when_some(self.audio_unavailable.clone(), |this, error| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(DANGER)
                                .child(if error.len() > 32 {
                                    "音频输出设备不可用".to_string()
                                } else {
                                    error
                                }),
                        )
                    }),
            )
            .into_any_element()
    }
}
