use super::*;
use crate::ui::state::append_unique_tracks;

impl QqMusicApp {
    pub(in crate::ui) fn start_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search.query.trim().to_string();
        if query.is_empty() {
            self.error_message = Some("请输入要搜索的歌曲、歌手或专辑。".into());
            cx.notify();
            return;
        }
        if self.search.paged.is_loading() && self.search.active_query == query {
            return;
        }
        self.record_search_history(&query);
        let generation = self.search.paged.start_new_request();
        self.search.active_query = query.clone();
        self.navigation.replace(Route::Search);
        self.error_message = None;
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = client
                .search(&query, 1, SEARCH_PAGE_SIZE)
                .await
                .map_err(UiError::from);
            let _ = tx
                .send(AppEvent::SearchFinished {
                    generation,
                    page: 1,
                    result,
                })
                .await;
        });
        cx.notify();
    }

    pub(in crate::ui) fn load_more_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search.active_query.clone();
        if query.is_empty() {
            return;
        }
        let Some(generation) = self.search.paged.start_next_page() else {
            return;
        };
        let page = self.search.paged.page.saturating_add(1).max(1);
        let client = self.services.client.clone();
        let tx = self.events_tx.clone();
        self.services.runtime.spawn(async move {
            let result = client
                .search(&query, page, SEARCH_PAGE_SIZE)
                .await
                .map_err(UiError::from);
            let _ = tx
                .send(AppEvent::SearchFinished {
                    generation,
                    page,
                    result,
                })
                .await;
        });
        cx.notify();
    }

    pub(super) fn record_search_history(&mut self, query: &str) {
        if update_search_history(&mut self.search.history, query) {
            self.persist_user_history();
        }
    }

    pub(in crate::ui) fn clear_search_history(&mut self, cx: &mut Context<Self>) {
        self.search.history.clear();
        self.persist_user_history();
        cx.notify();
    }

    pub(in crate::ui) fn search_example(
        &mut self,
        query: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_for_query(query.to_string(), window, cx);
    }

    pub(in crate::ui) fn search_from_history(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_for_query(query, window, cx);
    }

    pub(super) fn search_for_query(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search.query = query.clone();
        if let Some(search_input) = self.window.search_input.as_ref() {
            search_input.update(cx, |input, cx| {
                input.set_value(&query, window, cx);
            });
        }
        self.start_search(cx);
    }

    pub(in crate::ui) fn play_search_all(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.search.paged.items.first().cloned() else {
            return;
        };
        self.playback
            .queue
            .replace(self.search.paged.items.clone(), 0);
        self.resolve_and_play(first, cx);
    }

    pub(in crate::ui) fn play_search_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.search.paged.items.get(index).cloned() else {
            return;
        };
        self.playback
            .queue
            .replace(self.search.paged.items.clone(), index);
        self.resolve_and_play(track, cx);
    }
}

impl QqMusicApp {
    pub(super) fn handle_search_finished(
        &mut self,
        generation: u64,
        page: usize,
        result: Result<crate::qqmusic::SearchResult, UiError>,
    ) {
        if generation != self.search.paged.generation {
            return;
        }
        match result {
            Ok(result) => {
                if page > 1 {
                    let added = append_unique_tracks(&mut self.search.paged.items, result.tracks);
                    let covers = added
                        .iter()
                        .map(Track::resolved_cover_url)
                        .filter(|url| !url.is_empty())
                        .collect::<Vec<_>>();
                    self.search
                        .paged
                        .complete_append(result.total, result.page, result.has_more);
                    self.prefetch_covers(covers);
                } else {
                    let covers = result
                        .tracks
                        .iter()
                        .map(Track::resolved_cover_url)
                        .filter(|url| !url.is_empty())
                        .collect::<Vec<_>>();
                    self.search.paged.complete_replace(
                        result.tracks,
                        result.total,
                        result.page,
                        result.has_more,
                    );
                    self.prefetch_covers(covers);
                }
                self.error_message = None;
            }
            Err(error) => {
                self.search.paged.fail(page <= 1);
                self.error_message = Some(error.message);
            }
        }
    }
}

fn update_search_history(history: &mut Vec<String>, query: &str) -> bool {
    let query = query.trim();
    if query.is_empty() {
        return false;
    }
    history.retain(|existing| existing != query);
    history.insert(0, query.to_string());
    history.truncate(crate::user_history::SEARCH_HISTORY_LIMIT);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_history::SEARCH_HISTORY_LIMIT;

    #[test]
    fn search_history_moves_existing_query_to_front_and_bounds() {
        let mut history = (0..SEARCH_HISTORY_LIMIT)
            .map(|index| format!("q{index}"))
            .collect::<Vec<_>>();
        assert!(update_search_history(&mut history, " q3 "));
        assert_eq!(history[0], "q3");
        assert_eq!(history.len(), SEARCH_HISTORY_LIMIT);
        assert!(!update_search_history(&mut history, "  "));
    }
}
