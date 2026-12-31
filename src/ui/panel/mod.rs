use super::QqMusicApp;
use super::events::RightPanelTab;
use super::theme::*;
use crate::gpui::prelude::*;
use crate::gpui::{AnyElement, Context, Window, div, px};

mod lyrics;
mod queue;

const PANEL_WIDTH: f32 = 324.;

impl QqMusicApp {
    pub(super) fn right_tab_button(
        &self,
        label: &'static str,
        tab: RightPanelTab,
        count: Option<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.window.right_panel_tab == tab;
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
                this.window.right_panel_tab = tab;
                this.window.right_panel_open = true;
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

    pub(in crate::ui) fn render_right_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = match self.window.right_panel_tab {
            RightPanelTab::Queue => self.render_queue_panel(cx),
            RightPanelTab::Lyrics => self.render_lyrics_panel(window, cx),
        };

        div()
            .w(px(PANEL_WIDTH))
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
                                Some(self.playback.queue.len()),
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
