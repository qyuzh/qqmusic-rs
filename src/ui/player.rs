use super::QqMusicApp;
use super::events::RightPanelTab;
use super::theme::*;
use crate::gpui::prelude::*;
use crate::gpui::{AnyElement, Context, Window, div, px, rgb, rgba};
use crate::qqmusic::format_duration;
use gpui_kit::component::slider::Slider;

pub(super) fn playback_slider_max_seconds(duration_ms: u64) -> f32 {
    (duration_ms as f32 / 1000.0).max(1.0)
}

pub(super) fn playback_slider_value_seconds(position_ms: u64, duration_ms: u64) -> f32 {
    if duration_ms == 0 {
        return 0.0;
    }
    (position_ms as f32 / 1000.0).clamp(0.0, duration_ms as f32 / 1000.0)
}

pub(super) fn slider_seconds_to_ms(seconds: f32, duration_ms: u64) -> u64 {
    if !seconds.is_finite() || duration_ms == 0 {
        return 0;
    }
    ((seconds.max(0.0) * 1000.0).round() as u64).min(duration_ms)
}

impl QqMusicApp {
    pub(super) fn player_panel_button(
        &self,
        label: String,
        tab: RightPanelTab,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.window.right_panel_open && self.window.right_panel_tab == tab;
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

    fn sync_playback_slider(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(slider) = self.window.playback_slider.as_ref() else {
            return;
        };
        let max = playback_slider_max_seconds(self.playback.duration_ms);
        let value =
            playback_slider_value_seconds(self.playback.position_ms, self.playback.duration_ms);
        slider.update(cx, |slider, cx| {
            if (slider.max_value() - max).abs() > 0.001 {
                slider.set_max(max, window, cx);
            }
            if !self.playback.seeking_progress && (slider.value().end() - value).abs() > 0.01 {
                slider.set_value(value, window, cx);
            }
        });
    }

    pub(super) fn render_player_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.sync_playback_slider(window, cx);
        let (title, cover) = if let Some(track) = self.playback.current_track.as_ref() {
            (track.title.clone(), track.resolved_cover_url())
        } else {
            ("还没有播放歌曲".into(), String::new())
        };
        let metadata = if let Some(track) = self.playback.current_track.as_ref() {
            self.render_track_metadata(track, &format!("player-{}", track.mid), cx)
        } else {
            div()
                .text_xs()
                .text_color(MUTED)
                .child("选择一首歌曲开始播放")
                .into_any_element()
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
                            .child(metadata)
                            .when(self.playback.current_track.is_some(), |this| {
                                this.child(
                                    div()
                                        .mt_1()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded_full()
                                                .bg(if self.playback.is_preview {
                                                    rgba(0x6b4b17cc)
                                                } else {
                                                    ACCENT_DARK
                                                })
                                                .text_xs()
                                                .text_color(if self.playback.is_preview {
                                                    WARN
                                                } else {
                                                    ACCENT
                                                })
                                                .child(self.playback.quality.label()),
                                        )
                                        .when(self.playback.playing_from_cache, |this| {
                                            this.child(
                                                div()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded_full()
                                                    .bg(CARD)
                                                    .text_xs()
                                                    .text_color(MUTED)
                                                    .child("本地缓存"),
                                            )
                                        }),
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
                            .gap_3()
                            .child(
                                div()
                                    .id("playback-mode")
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
                                        this.cycle_playback_mode(cx);
                                    }))
                                    .child(self.playback.queue.mode().label()),
                            )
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
                                    .child(if self.playback.is_playing {
                                        "⏸"
                                    } else {
                                        "▶"
                                    }),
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
                                    .child(format_duration(self.playback.position_ms / 1000)),
                            )
                            .child(
                                div().flex_1().child(
                                    Slider::new(
                                        self.window
                                            .playback_slider
                                            .as_ref()
                                            .expect("playback slider is bound to a window"),
                                    )
                                    .accessibility_label("播放进度")
                                    .disabled(
                                        self.playback.current_track.is_none()
                                            || self.playback.current_audio_path.is_none()
                                            || self.playback.duration_ms == 0
                                            || self.playback.loading_mid.is_some(),
                                    )
                                    .w_full(),
                                ),
                            )
                            .child(
                                div()
                                    .w(px(38.))
                                    .text_xs()
                                    .text_color(FAINT)
                                    .child(format_duration(self.playback.duration_ms / 1000)),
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
                                    .text_color(if self.playback.volume <= 0.01 {
                                        WARN
                                    } else {
                                        MUTED
                                    })
                                    .cursor_pointer()
                                    .hover(|style| style.bg(CARD).text_color(TEXT))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_mute(window, cx);
                                    }))
                                    .child(if self.playback.volume <= 0.01 {
                                        "🔇"
                                    } else {
                                        "🔊"
                                    }),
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
                                        self.window
                                            .volume_slider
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
                                    .child(format!("{:.0}%", self.playback.volume * 100.0)),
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
                                format!("队列 {}", self.playback.queue.len()),
                                RightPanelTab::Queue,
                                cx,
                            )),
                    )
                    .when_some(self.playback.audio_unavailable.clone(), |this, error| {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_slider_maps_seconds_with_duration_bounds() {
        assert_eq!(playback_slider_max_seconds(0), 1.0);
        assert_eq!(playback_slider_max_seconds(181_500), 181.5);
        assert_eq!(playback_slider_value_seconds(1_500, 10_000), 1.5);
        assert_eq!(playback_slider_value_seconds(12_000, 10_000), 10.0);
        assert_eq!(playback_slider_value_seconds(1_500, 0), 0.0);
    }

    #[test]
    fn slider_seconds_are_clamped_to_track_duration() {
        assert_eq!(slider_seconds_to_ms(12.34, 20_000), 12_340);
        assert_eq!(slider_seconds_to_ms(99.0, 20_000), 20_000);
        assert_eq!(slider_seconds_to_ms(-1.0, 20_000), 0);
        assert_eq!(slider_seconds_to_ms(f32::NAN, 20_000), 0);
    }
}
