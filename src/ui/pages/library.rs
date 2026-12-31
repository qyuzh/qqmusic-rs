use super::*;
use crate::ui::components::TrackRowSource;

impl QqMusicApp {
    pub(in crate::ui) fn render_library_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let subtitle = if self.session.account.is_some() {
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

        if self.session.account.is_none() {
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

        if let Some(playlist) = self.library.selected_playlist.clone() {
            let playlist_name = playlist.name.clone();
            let cover_url = playlist.cover_url.clone().unwrap_or_default();
            let cover = self.render_cover(&cover_url, 64.);
            let body = if playlist.tracks.is_loading() {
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
                    playlist.tracks.items.len(),
                    cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                        range
                            .map(|index| {
                                let Some(track) = this
                                    .library
                                    .selected_playlist
                                    .as_ref()
                                    .and_then(|playlist| playlist.tracks.items.get(index))
                                    .cloned()
                                else {
                                    return div().into_any_element();
                                };
                                let is_loading = this.playback.loading_mid.as_deref()
                                    == Some(track.mid.as_str());
                                this.render_track_row(
                                    index,
                                    track,
                                    is_loading,
                                    TrackRowSource::Playlist,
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
                                    this.library.selected_playlist = None;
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
                                        .child(format!("{} 首歌曲", playlist.tracks.items.len())),
                                ),
                        )
                        .when(!playlist.tracks.items.is_empty(), |this| {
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
        for playlist in &self.library.playlists {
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
