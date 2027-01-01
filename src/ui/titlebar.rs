use super::QqMusicApp;
use super::events::TitlebarAction;
use super::theme::*;
use crate::gpui::prelude::*;
use crate::gpui::{
    AnyElement, Context, MouseButton, ObjectFit, WindowControlArea, div, img, px, rgb, rgba,
};

impl QqMusicApp {
    pub(super) fn render_titlebar(&self, _cx: &mut Context<Self>) -> AnyElement {
        div()
            .h(px(38.))
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .bg(rgb(0x080c11))
            .border_b_1()
            .border_color(BORDER)
            .child(
                div()
                    .id("titlebar-drag")
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .window_control_area(WindowControlArea::Drag)
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        window.start_window_move();
                    })
                    .child(
                        div().size(px(22.)).rounded_md().overflow_hidden().child(
                            img(app_icon_path())
                                .size_full()
                                .object_fit(ObjectFit::Cover),
                        ),
                    )
                    .child(div().text_xs().text_color(MUTED).child("QQ Music RS"))
                    .child(
                        div()
                            .ml_2()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .bg(rgba(0x31c48d22))
                            .text_xs()
                            .text_color(ACCENT)
                            .child(if self.services.client.is_logged_in() {
                                "已登录 · 会话已保存"
                            } else {
                                "未登录"
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h_full()
                    .child(self.titlebar_button("window-min", "—", TitlebarAction::Minimize))
                    .child(self.titlebar_button("window-max", "□", TitlebarAction::Maximize))
                    .child(self.titlebar_button("window-close", "×", TitlebarAction::Close)),
            )
            .into_any_element()
    }

    pub(super) fn titlebar_button(
        &self,
        id: &'static str,
        label: &'static str,
        action: TitlebarAction,
    ) -> AnyElement {
        let close = action == TitlebarAction::Close;
        let control_area = match action {
            TitlebarAction::Minimize => WindowControlArea::Min,
            TitlebarAction::Maximize => WindowControlArea::Max,
            TitlebarAction::Close => WindowControlArea::Close,
        };
        div()
            .id(id)
            .w(px(44.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(if close { rgb(0xd5dde8) } else { MUTED })
            .cursor_pointer()
            .window_control_area(control_area)
            .hover(move |style| {
                if close {
                    style.bg(rgb(0xc93535)).text_color(rgb(0xffffff))
                } else {
                    style.bg(CARD_HOVER).text_color(TEXT)
                }
            })
            .on_click(move |_, window, _| match action {
                TitlebarAction::Minimize => window.minimize_window(),
                TitlebarAction::Maximize => window.zoom_window(),
                TitlebarAction::Close => window.remove_window(),
            })
            .child(label)
            .into_any_element()
    }
}
