//! Shared request and pagination state for list pages.

/// Current request phase for a paged list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::ui) enum RequestState {
    #[default]
    Idle,
    Loading,
    LoadingMore,
}

/// Generic list state with request phase, page metadata and stale-response token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ui) struct PagedState<T> {
    pub(in crate::ui) items: Vec<T>,
    pub(in crate::ui) page: usize,
    pub(in crate::ui) total: usize,
    pub(in crate::ui) has_more: bool,
    pub(in crate::ui) request: RequestState,
    pub(in crate::ui) generation: u64,
}

impl<T> Default for PagedState<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            page: 0,
            total: 0,
            has_more: false,
            request: RequestState::Idle,
            generation: 0,
        }
    }
}

impl<T> PagedState<T> {
    pub(in crate::ui) fn is_loading(&self) -> bool {
        self.request == RequestState::Loading
    }

    pub(in crate::ui) fn is_loading_more(&self) -> bool {
        self.request == RequestState::LoadingMore
    }

    pub(in crate::ui) fn is_busy(&self) -> bool {
        self.request != RequestState::Idle
    }

    pub(in crate::ui) fn start_new_request(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.request = RequestState::Loading;
        self.generation
    }

    pub(in crate::ui) fn start_next_page(&mut self) -> Option<u64> {
        if self.is_busy() || !self.has_more {
            return None;
        }
        self.request = RequestState::LoadingMore;
        Some(self.generation)
    }

    pub(in crate::ui) fn complete_replace(
        &mut self,
        items: Vec<T>,
        total: usize,
        page: usize,
        has_more: bool,
    ) {
        self.items = items;
        self.total = total.max(self.items.len());
        self.page = page;
        self.has_more = has_more;
        self.request = RequestState::Idle;
    }

    pub(in crate::ui) fn complete_append(&mut self, total: usize, page: usize, has_more: bool) {
        self.total = total.max(self.items.len());
        self.page = self.page.max(page);
        self.has_more = has_more;
        self.request = RequestState::Idle;
    }

    pub(in crate::ui) fn fail(&mut self, clear_items: bool) {
        if clear_items {
            self.items.clear();
            self.page = 0;
            self.total = 0;
            self.has_more = false;
        }
        self.request = RequestState::Idle;
    }
}

/// Append incoming tracks while preserving empty-MID rows and deduplicating non-empty MIDs.
pub(in crate::ui) fn append_unique_tracks(
    existing: &mut Vec<crate::qqmusic::Track>,
    incoming: Vec<crate::qqmusic::Track>,
) -> Vec<crate::qqmusic::Track> {
    let mut seen = existing
        .iter()
        .filter(|track| !track.mid.is_empty())
        .map(|track| track.mid.clone())
        .collect::<std::collections::HashSet<_>>();
    let mut added = Vec::new();
    for track in incoming {
        if track.mid.is_empty() || seen.insert(track.mid.clone()) {
            added.push(track.clone());
            existing.push(track);
        }
    }
    added
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_tokens_invalidate_old_results_and_track_loading_more() {
        let mut state = PagedState::<u8>::default();
        let first = state.start_new_request();
        state.complete_replace(vec![1, 2], 4, 1, true);
        assert_eq!(state.items, vec![1, 2]);
        assert!(!state.is_busy());
        let second = state.start_new_request();
        assert!(second > first);
        assert!(state.is_loading());
        let page_token = state.start_next_page();
        assert_eq!(page_token, None);
    }

    #[test]
    fn append_updates_total_page_and_has_more() {
        let mut state = PagedState::<u8>::default();
        state.complete_replace(vec![1, 2], 4, 1, true);
        assert_eq!(state.start_next_page(), Some(0));
        assert!(state.is_loading_more());
        state.items.extend([3, 4]);
        state.complete_append(4, 2, false);
        assert_eq!(state.items, vec![1, 2, 3, 4]);
        assert_eq!(state.page, 2);
        assert!(!state.has_more);
        assert!(!state.is_busy());
    }

    #[test]
    fn track_pages_append_without_duplicate_mids() {
        use crate::qqmusic::Track;

        let track = |mid: &str| Track {
            mid: mid.into(),
            title: mid.into(),
            ..Track::default()
        };
        let mut tracks = vec![track("a"), track("")];
        let added = append_unique_tracks(&mut tracks, vec![track("a"), track("b"), track("")]);
        assert_eq!(
            added
                .iter()
                .map(|item| item.mid.as_str())
                .collect::<Vec<_>>(),
            vec!["b", ""]
        );
        assert_eq!(
            tracks
                .iter()
                .map(|item| item.mid.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "", "b", ""]
        );
    }
}
