use gpui::{App, Bounds, IntoElement, ParentElement, Pixels, Styled as _, Window, canvas};

use crate::TextSelectionScopeId;

/// Extends a GPUI parent element with post-layout prepaint observation.
pub trait ElementExt: ParentElement + Sized {
    /// Marks this element subtree as belonging to a text-selection scope.
    fn text_selection_scope(self, scope: TextSelectionScopeId) -> impl IntoElement
    where
        Self: IntoElement,
    {
        crate::text_selection::text_selection_scope(scope, self)
    }

    /// Marks this element subtree as a region of the window's selection:
    /// a drag begun in it selects in it alone. (Studio addition.)
    fn text_selection_region(self, region: u64) -> impl IntoElement
    where
        Self: IntoElement,
    {
        crate::text_selection::text_selection_region(region, self)
    }

    /// Invokes `callback` during prepaint with this element's resolved bounds.
    ///
    /// Its corner is named: left where the layout puts it, what measures a
    /// box that is no flex row stood under the box's last child, a whole
    /// height too low, and a tooltip's trigger was not under the pointer that
    /// was on it. (Studio addition.)
    fn on_prepaint<F>(self, callback: F) -> Self
    where
        F: FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static,
    {
        self.child(
            canvas(
                move |bounds, window, cx| callback(bounds, window, cx),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

impl<T: ParentElement> ElementExt for T {}
