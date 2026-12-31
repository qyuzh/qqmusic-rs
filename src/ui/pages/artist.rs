use super::*;
use crate::ui::components::TrackRowSource;

impl QqMusicApp {
    pub(in crate::ui) fn render_artist_page(
        &self,
        state: &ArtistViewState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let detail = &state.detail;
        let name = if detail.name.is_empty() {
            state.singer_mid.clone()
        } else {
            detail.name.clone()
        };
        let brief = detail.brief.clone();
        let count_text = if state.tracks.total > 0 {
            format!(
                "已加载 {} / 共 {} 首",
                state.tracks.items.len(),
                state.tracks.total
            )
        } else {
            "正在加载歌曲…".into()
        };
        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .child(self.render_back_button("artist-back", cx))
            .child(self.render_cover(&detail.avatar_url, 84.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_2xl()
                            .text_color(TEXT)
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(name),
                    )
                    .child(div().text_xs().text_color(FAINT).child(count_text))
                    .when(!brief.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(MUTED)
                                .max_h(px(34.))
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(brief),
                        )
                    }),
            )
            .when(
                !state.tracks.items.is_empty() && !state.tracks.is_loading(),
                |this| {
                    this.child(
                        div()
                            .id("artist-play-all")
                            .px_4()
                            .py_2()
                            .rounded_full()
                            .bg(ACCENT)
                            .text_sm()
                            .text_color(rgb(0x06130e))
                            .cursor_pointer()
                            .hover(|style| style.opacity(0.9))
                            .on_click(cx.listener(|this, _, _, cx| this.play_artist_all(cx)))
                            .child("▶ 播放全部"),
                    )
                },
            );

        let body = if state.tracks.is_loading() && state.tracks.items.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(MUTED)
                .child("正在加载歌手歌曲…")
                .into_any_element()
        } else if state.tracks.items.is_empty() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .text_color(MUTED)
                .child("该歌手暂无歌曲")
                .child(
                    div()
                        .id("artist-retry")
                        .px_4()
                        .py_2()
                        .rounded_full()
                        .bg(ACCENT_DARK)
                        .text_sm()
                        .text_color(ACCENT)
                        .cursor_pointer()
                        .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reload_current_detail(cx);
                        }))
                        .child("重试"),
                )
                .into_any_element()
        } else {
            let footer = if state.tracks.is_loading_more() {
                div()
                    .flex_none()
                    .flex()
                    .justify_center()
                    .pt_2()
                    .text_xs()
                    .text_color(MUTED)
                    .child("正在加载剩余歌曲…")
                    .into_any_element()
            } else if state.tracks.has_more {
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .pt_2()
                    .child(
                        div()
                            .id("artist-load-more")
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
                            .on_click(cx.listener(|this, _, _, cx| this.load_more_artist(cx)))
                            .child("加载更多"),
                    )
                    .child(
                        div()
                            .id("artist-load-all")
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .bg(ACCENT_DARK)
                            .text_xs()
                            .text_color(ACCENT)
                            .cursor_pointer()
                            .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                            .on_click(cx.listener(|this, _, _, cx| this.load_all_artist(cx)))
                            .child("加载全部"),
                    )
                    .into_any_element()
            } else {
                div()
                    .flex_none()
                    .flex()
                    .justify_center()
                    .pt_2()
                    .text_xs()
                    .text_color(FAINT)
                    .child(format!("已加载全部 {} 首", state.tracks.items.len()))
                    .into_any_element()
            };
            let list = uniform_list(
                "artist-tracks-list",
                state.tracks.items.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|index| {
                            let Route::Artist(singer_mid) = this.navigation.route() else {
                                return div().into_any_element();
                            };
                            let Some(track) = this
                                .artist_views
                                .get(singer_mid)
                                .and_then(|state| state.tracks.items.get(index))
                                .cloned()
                            else {
                                return div().into_any_element();
                            };
                            let is_loading =
                                this.playback.loading_mid.as_deref() == Some(track.mid.as_str());
                            this.render_track_row(
                                index,
                                track,
                                is_loading,
                                TrackRowSource::Artist,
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
                .child(list)
                .child(footer)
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
            .child(self.render_workspace_header("歌手", "查看歌手全部歌曲".into(), cx))
            .child(header)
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
