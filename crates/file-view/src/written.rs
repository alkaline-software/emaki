//! The panes a Word document, a workbook and a deck are written in, held by a
//! file's tab (`Pane::take_word`, `grid_sync`, `sync_deck`). A product that
//! only looks at these files (`Pane::look_at`) never makes one: without the
//! feature `office` a pane is a thing there can be none of, so the compiler
//! knows it and leaves out all that is behind one, their tools, their keys and
//! what they write.

use gpui::Entity;

#[cfg(feature = "office")]
pub(crate) type Office<T> = Entity<T>;

#[cfg(feature = "office")]
pub(crate) fn made<T>(make: impl FnOnce() -> Entity<T>) -> Option<Office<T>> {
    Some(make())
}

#[cfg(not(feature = "office"))]
pub(crate) use none::{made, Office};

#[cfg(not(feature = "office"))]
mod none {
    use super::Entity;

    pub(crate) struct Office<T: 'static>(std::convert::Infallible, std::marker::PhantomData<T>);

    impl<T> std::ops::Deref for Office<T> {
        type Target = Entity<T>;

        fn deref(&self) -> &Entity<T> {
            match self.0 {}
        }
    }

    impl<T> Clone for Office<T> {
        fn clone(&self) -> Self {
            match self.0 {}
        }
    }

    impl<T> gpui::IntoElement for Office<T> {
        type Element = gpui::Empty;

        fn into_element(self) -> gpui::Empty {
            match self.0 {}
        }
    }

    pub(crate) fn made<T>(_: impl FnOnce() -> Entity<T>) -> Option<Office<T>> {
        None
    }
}
