use super::*;
use crate::ui::components::TrackRowSource;

impl QqMusicApp {
    pub(in crate::ui) fn render_album_page(
        &self,
        state: &AlbumViewState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let detail = &state.detail;
        let title = if detail.name.is_empty() {
            state.album_mid.clone()
        } else {
            detail.name.clone()
        };
        let publish_date = if detail.publish_date.is_empty() {
            "未知发行日期".to_string()
        } else {
            detail.publish_date.clone()
        };
        let total = state.tracks.total.max(state.tracks.items.len());
        let description = detail.description.clone();
        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .child(self.render_back_button("album-back", cx))
            .child(self.render_cover(&detail.cover_url, 84.))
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
                            .child(title),
                    )
                    .child(self.render_artist_links(
                        &detail.artists,
                        "未知歌手",
                        "album-detail-artists",
                        cx,
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(FAINT)
                            .child(format!("{publish_date} · {total} 首")),
                    )
                    .when(!description.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(MUTED)
                                .max_h(px(34.))
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(description),
                        )
                    }),
            )
            .when(
                !state.tracks.items.is_empty() && !state.tracks.is_loading(),
                |this| {
                    this.child(
                        div()
                            .id("album-play-all")
                            .px_4()
                            .py_2()
                            .rounded_full()
                            .bg(ACCENT)
                            .text_sm()
                            .text_color(rgb(0x06130e))
                            .cursor_pointer()
                            .hover(|style| style.opacity(0.9))
                            .on_click(cx.listener(|this, _, _, cx| this.play_album_all(cx)))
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
                .child("正在加载专辑歌曲…")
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
                .child("专辑暂无歌曲")
                .child(
                    div()
                        .id("album-retry")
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
            uniform_list(
                "album-tracks-list",
                state.tracks.items.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|index| {
                            let Route::Album(album_mid) = this.navigation.route() else {
                                return div().into_any_element();
                            };
                            let Some(track) = this
                                .album_views
                                .get(album_mid)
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
                                TrackRowSource::Album,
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

        div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.render_workspace_header("专辑", "查看专辑全部歌曲".into(), cx))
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
