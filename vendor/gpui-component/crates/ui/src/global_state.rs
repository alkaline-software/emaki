use gpui::{App, Entity, Global};

use crate::text::TextViewState;

pub use gpui_base::GlobalState;

pub(crate) fn init(cx: &mut App) {
    // Preserve the legacy initialization point while `gpui_base::init` remains
    // after Root initialization for focus-trap ordering compatibility.
    GlobalState::init(cx);
    cx.set_global(UiGlobalState::default());
}

/// What the text views being painted need of one another. (Studio.)
#[derive(Default)]
pub(crate) struct UiGlobalState {
    pub(crate) text_view_state_stack: Vec<Entity<TextViewState>>,
    /// The tables being painted, the innermost last, each with the cell of
    /// it being painted (`text/cells.rs`).
    pub(crate) table_spots: Vec<crate::text::TableSpot>,
}

impl Global for UiGlobalState {}

impl UiGlobalState {
    pub(crate) fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub(crate) fn global_mut(cx: &mut App) -> &mut Self {
        cx.global_mut::<Self>()
    }

    pub(crate) fn text_view_state(&self) -> Option<&Entity<TextViewState>> {
        self.text_view_state_stack.last()
    }

    /// The table a run of text is being painted in, if it is in one.
    pub(crate) fn table_spot(&self) -> Option<crate::text::TableSpot> {
        self.table_spots.last().copied()
    }
}
