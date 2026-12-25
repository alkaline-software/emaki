mod scrollable;

pub use gpui_base::AutoScroll;
pub use gpui_base::ScrollableMask;
pub use gpui_base::{
    Scrollbar, ScrollbarAxis, ScrollbarEntrance, ScrollbarHandle, ScrollbarMode, ScrollbarMotion,
    ScrollbarPlacement, ScrollbarStyles, ScrollbarThumbStyle, ScrollbarTrackStyle,
};
pub use scrollable::*;
// (Studio addition.)
pub use gpui_base::{SideWheel, name_side, name_side_handle, side_under};

/// A horizontal scroll viewport for a text view's tables and wide blocks:
/// clipped at its box, and taking the horizontal wheel only, so a vertical
/// one goes on to the page. The same as gpui-base's own, without its frame
/// cover, which paints the theme's background over the corners and would show
/// on another ground. (Studio.)
pub(crate) fn horizontal_scroll_area(
    id: impl Into<gpui::ElementId>,
    scroll_handle: &gpui::ScrollHandle,
    style: &gpui::StyleRefinement,
    child: impl gpui::IntoElement,
) -> impl gpui::IntoElement {
    use gpui::{InteractiveElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _};
    use crate::StyledExt as _;

    let id = id.into();
    gpui::div()
        .w_full()
        .relative()
        .child(
            gpui::div()
                .id(id.clone())
                .w_full()
                .refine_style(style)
                .overflow_hidden()
                .track_scroll(scroll_handle)
                .child(child),
        )
        .child(ScrollableMask::new(gpui::Axis::Horizontal, scroll_handle).id(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_scrollbar_is_the_base_type() {
        fn accepts_base(_: gpui_base::Scrollbar) {}
        fn accepts_handle(_: impl gpui_base::ScrollbarHandle) {}

        let handle = gpui::ScrollHandle::default();
        let scrollbar: crate::scroll::Scrollbar = Scrollbar::vertical(&handle).styles(|styles| {
            styles
                .track(|style| style.bg(gpui::transparent_black()))
                .thumb(|style| style.bg(gpui::transparent_black()))
                .thumb_hover(|style| style.bg(gpui::transparent_black()))
                .thumb_active(|style| style.bg(gpui::transparent_black()))
        });
        accepts_base(scrollbar);
        accepts_handle(handle);
    }
}
