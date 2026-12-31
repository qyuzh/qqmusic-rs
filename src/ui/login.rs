use super::QqMusicApp;
use super::events::LoginState;
use super::theme::*;
use crate::gpui::prelude::*;
use crate::gpui::{AnyElement, Context, ObjectFit, div, img, px, rgb, rgba};
use gpui_kit::component::button::{Button, ButtonVariants as _};

impl QqMusicApp {
    pub(super) fn render_login_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let (status_text, can_retry): (String, bool) = match &self.session.login_state {
            LoginState::Idle => (String::new(), false),
            LoginState::Preparing => ("正在生成微信登录二维码…".into(), false),
            LoginState::Waiting => ("请使用微信扫一扫，并在手机上确认登录".into(), false),
            LoginState::Scanned => ("已扫码，请在微信中确认".into(), false),
            LoginState::Exchanging => ("已确认，正在换取 QQ 音乐会话…".into(), false),
            LoginState::Expired => ("二维码已过期，请重新生成".into(), true),
            LoginState::Cancelled => ("你已在手机上取消登录".into(), true),
            LoginState::Failed(error) => (error.clone(), true),
        };

        let qr = if let Some(path) = self.session.qr_path.as_ref() {
            div()
                .size(px(248.))
                .rounded_xl()
                .bg(rgb(0xffffff))
                .p_2()
                .flex()
                .items_center()
                .justify_center()
                .child(img(path.clone()).size_full().object_fit(ObjectFit::Contain))
                .into_any_element()
        } else {
            div()
                .size(px(248.))
                .rounded_xl()
                .bg(CARD)
                .border_1()
                .border_color(BORDER)
                .flex()
                .items_center()
                .justify_center()
                .text_color(MUTED)
                .child(
                    if matches!(self.session.login_state, LoginState::Preparing) {
                        "生成中…"
                    } else {
                        "二维码不可用"
                    },
                )
                .into_any_element()
        };

        let mut actions = div().flex().items_center().gap_2();
        if can_retry {
            actions = actions.child(
                Button::new("qr-retry")
                    .primary()
                    .label("重新生成二维码")
                    .on_click(cx.listener(|this, _, _, cx| this.open_wechat_login(cx))),
            );
        }
        actions = actions.child(
            Button::new("login-close")
                .ghost()
                .label("关闭")
                .on_click(cx.listener(|this, _, _, cx| this.close_login(cx))),
        );

        div()
            .absolute()
            .inset_0()
            .bg(rgba(0x03060acc))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(430.))
                    .p_6()
                    .rounded_2xl()
                    .bg(PANEL)
                    .border_1()
                    .border_color(BORDER)
                    .shadow_xl()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_1()
                            .child(div().text_xl().text_color(TEXT).child("微信扫码登录"))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(MUTED)
                                    .child("登录后可使用自己的歌单、收藏与账号权益"),
                            ),
                    )
                    .child(qr)
                    .child(
                        div()
                            .text_sm()
                            .text_color(
                                if matches!(self.session.login_state, LoginState::Failed(_)) {
                                    DANGER
                                } else {
                                    MUTED
                                },
                            )
                            .child(status_text),
                    )
                    .child(actions),
            )
            .into_any_element()
    }
}
