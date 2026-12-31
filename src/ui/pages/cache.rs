use super::*;

const CACHE_LIMIT_OPTIONS: [(&str, Option<u64>); 5] = [
    ("512 MB", Some(512 * 1024 * 1024)),
    ("1 GB", Some(1024 * 1024 * 1024)),
    ("2 GB", Some(2 * 1024 * 1024 * 1024)),
    ("4 GB", Some(4 * 1024 * 1024 * 1024)),
    ("不限制", None),
];

fn format_cache_size(bytes: u64) -> String {
    const KB: f64 = 1024.;
    const MB: f64 = 1024. * 1024.;
    const GB: f64 = 1024. * 1024. * 1024.;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.0} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

impl QqMusicApp {
    fn render_cache_row(
        &self,
        index: usize,
        entry: AudioCacheEntry,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let track = entry.track.clone();
        let cover = self.render_cover(&track.resolved_cover_url(), 44.);
        let is_current = self
            .playback
            .current_track
            .as_ref()
            .is_some_and(|current| current.mid == track.mid);
        let title = if track.title.is_empty() {
            track.mid.clone()
        } else {
            track.title.clone()
        };
        let mid_for_pin = track.mid.clone();
        let quality = entry.quality;
        let pinned = entry.pinned;
        let mid_for_remove = track.mid.clone();
        let mut metadata = div()
            .flex()
            .items_center()
            .gap_1()
            .min_w(px(0.))
            .overflow_hidden()
            .child(self.render_artist_links(
                &track.artists,
                "未知歌手",
                &format!("cache-artists-{index}"),
                cx,
            ));
        if !track.album.name.is_empty() || !track.album.mid.is_empty() {
            metadata = metadata
                .child(div().text_xs().text_color(FAINT).child("·"))
                .child(self.render_album_link(
                    &track.album,
                    &track.artists,
                    &format!("cache-album-{index}"),
                    cx,
                ));
        }
        metadata = metadata
            .child(div().text_xs().text_color(FAINT).child("·"))
            .child(div().text_xs().text_color(MUTED).child(quality.label()));

        div()
            .id(("audio-cache-row", index))
            .w_full()
            .h(px(66.))
            .px_3()
            .rounded_xl()
            .overflow_hidden()
            .flex()
            .items_center()
            .gap_3()
            .bg(if is_current { rgba(0x163a2d99) } else { BG })
            .cursor_pointer()
            .hover(|style| style.bg(CARD))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.play_cache_index(index, cx);
            }))
            .child(cover)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(if is_current { ACCENT } else { TEXT })
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(title),
                            )
                            .when(entry.preview, |this| {
                                this.child(
                                    div()
                                        .px_1p5()
                                        .rounded_sm()
                                        .bg(rgba(0x6b4b17cc))
                                        .text_xs()
                                        .text_color(WARN)
                                        .child("试听"),
                                )
                            })
                            .when(entry.pinned, |this| {
                                this.child(
                                    div()
                                        .px_1p5()
                                        .rounded_sm()
                                        .bg(ACCENT_DARK)
                                        .text_xs()
                                        .text_color(ACCENT)
                                        .child("已固定"),
                                )
                            }),
                    )
                    .child(metadata),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(FAINT)
                    .child(format_cache_size(entry.size_bytes)),
            )
            .child(
                div()
                    .id(format!("cache-pin-{}-{}", track.mid, quality.cache_key()))
                    .px_2()
                    .py_1()
                    .rounded_lg()
                    .bg(if pinned { ACCENT_DARK } else { CARD })
                    .border_1()
                    .border_color(BORDER)
                    .text_xs()
                    .text_color(if pinned { ACCENT } else { MUTED })
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_cache_pin(mid_for_pin.clone(), quality, !pinned, cx);
                    }))
                    .child(if pinned { "取消固定" } else { "固定" }),
            )
            .child(
                div()
                    .id(format!(
                        "cache-remove-{}-{}",
                        track.mid,
                        quality.cache_key()
                    ))
                    .px_2()
                    .py_1()
                    .rounded_lg()
                    .bg(CARD)
                    .text_xs()
                    .text_color(MUTED)
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD_HOVER).text_color(DANGER))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.remove_cache_entry(mid_for_remove.clone(), quality, cx);
                    }))
                    .child("删除"),
            )
            .into_any_element()
    }

    pub(in crate::ui) fn render_cache_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let content = div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.render_workspace_header(
                "本地缓存",
                "固定保留常用歌曲，命中缓存后可直接离线播放".into(),
                cx,
            ));

        let snapshot = &self.cache.snapshot;
        let limit_label = snapshot
            .limit_bytes
            .map(format_cache_size)
            .unwrap_or_else(|| "不限制".into());
        let over_limit = snapshot
            .limit_bytes
            .is_some_and(|limit| snapshot.total_bytes > limit);
        let pinned_count = snapshot.entries.iter().filter(|entry| entry.pinned).count();
        let unpinned_count = snapshot.entries.len().saturating_sub(pinned_count);
        let unique_track_count = snapshot
            .entries
            .iter()
            .map(|entry| entry.track.mid.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len();

        let mut limit_controls = div().flex().items_center().flex_wrap().gap_2();
        for (label, limit) in CACHE_LIMIT_OPTIONS {
            let active = snapshot.limit_bytes == limit;
            limit_controls = limit_controls.child(
                div()
                    .id(format!("cache-limit-{label}"))
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(if active { ACCENT_DARK } else { CARD })
                    .border_1()
                    .border_color(if active { ACCENT } else { BORDER })
                    .text_xs()
                    .text_color(if active { ACCENT } else { MUTED })
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_cache_limit(limit, cx)))
                    .child(label),
            );
        }

        let summary = div()
            .flex_none()
            .rounded_xl()
            .bg(CARD)
            .border_1()
            .border_color(BORDER)
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(if over_limit { WARN } else { TEXT })
                                    .child(format!(
                                        "已使用 {} / {}",
                                        format_cache_size(snapshot.total_bytes),
                                        limit_label
                                    )),
                            )
                            .child(div().text_xs().text_color(FAINT).child(format!(
                                "{} 个缓存文件 · {} 首固定保留",
                                snapshot.entries.len(),
                                pinned_count
                            ))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("cache-refresh")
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
                                        this.refresh_audio_cache(cx);
                                    }))
                                    .child(if self.cache.loading {
                                        "刷新中…"
                                    } else {
                                        "刷新"
                                    }),
                            )
                            .child(
                                div()
                                    .id("cache-clear-unpinned")
                                    .px_3()
                                    .py_1()
                                    .rounded_full()
                                    .bg(CARD)
                                    .border_1()
                                    .border_color(BORDER)
                                    .text_xs()
                                    .text_color(if unpinned_count > 0 { MUTED } else { FAINT })
                                    .cursor_pointer()
                                    .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.clear_unpinned_cache(cx);
                                    }))
                                    .child("清理未固定"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(div().text_xs().text_color(FAINT).child("容量上限"))
                    .child(limit_controls),
            );

        let body = if self.cache.loading && snapshot.entries.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(MUTED)
                .child("正在扫描本地缓存…")
                .into_any_element()
        } else if snapshot.entries.is_empty() {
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
                        .child("⇩"),
                )
                .child(div().text_lg().text_color(TEXT).child("还没有本地缓存"))
                .child(
                    div()
                        .text_sm()
                        .text_color(MUTED)
                        .child("在搜索、每日推荐或歌单中点击歌曲旁的“缓存”按钮"),
                )
                .into_any_element()
        } else {
            let actions = div().flex().items_center().gap_2().child(
                div()
                    .id("cache-play-all")
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(ACCENT_DARK)
                    .text_xs()
                    .text_color(ACCENT)
                    .cursor_pointer()
                    .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                    .on_click(cx.listener(|this, _, _, cx| this.play_cache_all(cx)))
                    .child(format!("▶ 播放缓存（{unique_track_count} 首）")),
            );
            let list = uniform_list(
                "audio-cache-list",
                snapshot.entries.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range
                        .map(|index| {
                            let entry = this.cache.snapshot.entries[index].clone();
                            this.render_cache_row(index, entry, cx)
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
                .gap_2()
                .child(actions)
                .child(list)
                .into_any_element()
        };

        content
            .child(summary)
            .when_some(self.cache.notice.clone(), |this, notice| {
                this.child(
                    div()
                        .px_4()
                        .py_2()
                        .rounded_xl()
                        .bg(ACCENT_DARK)
                        .text_sm()
                        .text_color(ACCENT)
                        .child(notice),
                )
            })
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

#[cfg(test)]
mod tests {
    use super::format_cache_size;

    #[test]
    fn formats_cache_sizes_for_the_manager_page() {
        assert_eq!(format_cache_size(512), "512 B");
        assert_eq!(format_cache_size(2048), "2 KB");
        assert_eq!(format_cache_size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_cache_size(2 * 1024 * 1024 * 1024), "2.0 GB");
    }
}
