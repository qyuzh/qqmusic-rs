//! Window-bound controls and persistent layout state.

use gpui_kit::component::input::InputState;
use gpui_kit::component::slider::SliderState;

use crate::gpui::{Entity, Subscription};
use crate::ui::events::RightPanelTab;
use crate::window_layout::WindowLayout;

pub(in crate::ui) struct WindowUiState {
    pub(in crate::ui) search_input: Option<Entity<InputState>>,
    pub(in crate::ui) volume_slider: Option<Entity<SliderState>>,
    pub(in crate::ui) playback_slider: Option<Entity<SliderState>>,
    pub(in crate::ui) layout: WindowLayout,
    pub(in crate::ui) subscriptions: Vec<Subscription>,
    pub(in crate::ui) right_panel_open: bool,
    pub(in crate::ui) right_panel_tab: RightPanelTab,
}
