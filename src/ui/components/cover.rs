use super::*;

impl QqMusicApp {
    pub(in crate::ui) fn cached_cover_path(&self, url: &str) -> Option<PathBuf> {
        self.cache.cover_paths.get(url).cloned()
    }

    pub(in crate::ui) fn render_cover(&self, url: &str, size: f32) -> AnyElement {
        if let Some(path) = self.cached_cover_path(url) {
            img(path)
                .size(px(size))
                .rounded_lg()
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            div()
                .size(px(size))
                .rounded_lg()
                .bg(ACCENT_DARK)
                .flex()
                .items_center()
                .justify_center()
                .text_color(ACCENT)
                .child("♪")
                .into_any_element()
        }
    }
}
