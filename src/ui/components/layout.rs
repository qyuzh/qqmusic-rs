use super::*;
use gpui_kit::component::input::Input;

impl QqMusicApp {
    pub(in crate::ui) fn render_workspace_header(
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
                        self.window
                            .search_input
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
                    .child(if self.search.paged.is_loading() {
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
                                        if this.window.right_panel_open {
                                            this.close_right_panel(cx);
                                        } else {
                                            this.open_right_panel(RightPanelTab::Lyrics, cx);
                                        }
                                    }))
                                    .child(if self.window.right_panel_open {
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

    pub(in crate::ui) fn render_back_button(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
}
