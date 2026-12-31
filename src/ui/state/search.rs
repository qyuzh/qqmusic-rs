//! Search query, history and paged-result state.

use crate::qqmusic::Track;
use crate::ui::state::PagedState;

#[derive(Debug, Clone, Default)]
pub(in crate::ui) struct SearchState {
    pub(in crate::ui) query: String,
    pub(in crate::ui) active_query: String,
    pub(in crate::ui) history: Vec<String>,
    pub(in crate::ui) paged: PagedState<Track>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_starts_empty_without_prefilled_query() {
        let state = SearchState::default();
        assert!(state.query.is_empty());
        assert!(state.active_query.is_empty());
        assert!(!state.paged.is_busy());
    }
}
