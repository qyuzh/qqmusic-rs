//! Route identity and back-stack for top-level and catalog detail pages.

/// Lightweight route identity; view data lives in dedicated state containers.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub(in crate::ui) enum Route {
    Search,
    Daily,
    #[default]
    Library,
    Cache,
    Album(String),
    Artist(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ui) struct NavigationState {
    route: Route,
    history: Vec<Route>,
}

impl Default for NavigationState {
    fn default() -> Self {
        Self {
            route: Route::Library,
            history: Vec::new(),
        }
    }
}

impl NavigationState {
    pub(in crate::ui) fn route(&self) -> &Route {
        &self.route
    }

    pub(in crate::ui) fn navigate(&mut self, route: Route) {
        if self.route == route {
            return;
        }
        let previous = std::mem::replace(&mut self.route, route);
        self.history.push(previous);
    }

    pub(in crate::ui) fn replace(&mut self, route: Route) {
        self.route = route;
        self.history.clear();
    }

    pub(in crate::ui) fn back(&mut self) {
        self.route = self.history.pop().unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_restores_previous_detail_routes() {
        let mut navigation = NavigationState::default();
        navigation.navigate(Route::Artist("singer".into()));
        navigation.navigate(Route::Album("album".into()));
        assert_eq!(navigation.route(), &Route::Album("album".into()));
        navigation.back();
        assert_eq!(navigation.route(), &Route::Artist("singer".into()));
        navigation.back();
        assert_eq!(navigation.route(), &Route::Library);
    }

    #[test]
    fn replacing_route_clears_history() {
        let mut navigation = NavigationState::default();
        navigation.navigate(Route::Artist("singer".into()));
        navigation.replace(Route::Cache);
        navigation.back();
        assert_eq!(navigation.route(), &Route::Library);
    }
}
