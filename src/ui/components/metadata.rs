use super::*;

impl QqMusicApp {
    pub(in crate::ui) fn render_artist_links(
        &self,
        artists: &[Artist],
        fallback: &str,
        id_prefix: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = div()
            .flex()
            .items_center()
            .gap_1()
            .min_w(px(0.))
            .overflow_hidden();
        if artists.is_empty() {
            return row
                .child(
                    div()
                        .text_xs()
                        .text_color(MUTED)
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(fallback.to_string()),
                )
                .into_any_element();
        }
        for (index, artist) in artists.iter().enumerate() {
            if index > 0 {
                row = row.child(div().text_xs().text_color(FAINT).child("/"));
            }
            let name = if artist.name.is_empty() {
                "未知歌手".to_string()
            } else {
                artist.name.clone()
            };
            if artist.mid.is_empty() {
                row = row.child(
                    div()
                        .text_xs()
                        .text_color(MUTED)
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(name),
                );
            } else {
                let mid = artist.mid.clone();
                let display_name = name.clone();
                row = row.child(
                    div()
                        .id(format!("{id_prefix}-artist-{index}"))
                        .text_xs()
                        .text_color(ACCENT)
                        .cursor_pointer()
                        .hover(|style| style.text_color(TEXT))
                        .overflow_hidden()
                        .text_ellipsis()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_artist(
                                Artist {
                                    mid: mid.clone(),
                                    name: display_name.clone(),
                                },
                                cx,
                            );
                        }))
                        .child(name),
                );
            }
        }
        row.into_any_element()
    }

    pub(in crate::ui) fn render_album_link(
        &self,
        album: &Album,
        artists: &[Artist],
        id_prefix: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = if album.name.is_empty() {
            "未知专辑".to_string()
        } else {
            album.name.clone()
        };
        if album.mid.is_empty() {
            return div()
                .text_xs()
                .text_color(FAINT)
                .overflow_hidden()
                .text_ellipsis()
                .child(name)
                .into_any_element();
        }
        let album_for_click = album.clone();
        let artists_for_click = artists.to_vec();
        div()
            .id(format!("{id_prefix}-album"))
            .text_xs()
            .text_color(ACCENT)
            .cursor_pointer()
            .hover(|style| style.text_color(TEXT))
            .overflow_hidden()
            .text_ellipsis()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_album(album_for_click.clone(), artists_for_click.clone(), cx);
            }))
            .child(name)
            .into_any_element()
    }

    pub(in crate::ui) fn render_track_metadata(
        &self,
        track: &Track,
        id_prefix: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = div()
            .flex()
            .items_center()
            .gap_1()
            .min_w(px(0.))
            .overflow_hidden();
        row = row.child(self.render_artist_links(
            &track.artists,
            "未知歌手",
            &format!("{id_prefix}-artists"),
            cx,
        ));
        if !track.album.name.is_empty() || !track.album.mid.is_empty() {
            row = row
                .child(div().text_xs().text_color(FAINT).child("·"))
                .child(self.render_album_link(
                    &track.album,
                    &track.artists,
                    &format!("{id_prefix}-album"),
                    cx,
                ));
        }
        row.into_any_element()
    }
}
