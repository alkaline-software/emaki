//! Marks on a PDF, and what else is done to one: highlights, notes, drawings and typed words put on its pages, its form filled in, its pages turned, moved, taken out and brought from another file. The file is read by the parser its pages are drawn with, everything done to it is kept apart as `Edits`, and `Base::tail` writes that after the file's own bytes, which stay as they are. `docs/pdf.md` of `file-view` has the rules.
//!
//! `Base::read` once for a file; `Base::marks` and `Base::fields` for a page of it; `Base::tail` for what is seen and saved. All of it is for a thread that may wait, and none of it panics on a stranger's file.

mod base;
mod form;
mod lock;
mod look;
mod mark;
pub mod redrawn;
pub mod shapes;
mod typeset;
mod val;
mod widths;
mod write;

#[cfg(test)]
mod tests;

pub use base::{Base, May, Why};
pub use form::{Field, FieldKind, Filled};
pub use look::{closed_curves, curves, line_on, shaft, text_box, thinly, thinned, upright};
pub use mark::{Dash, Family, Kind, Mark, Rgb, Spot, Type};
pub use typeset::{FaceFile, Faces, NoFaces, LINE};
pub use write::{Edits, From, How, Leaf};

/// The time now as a file has it.
pub fn now() -> String {
    let now = chrono::Local::now().format("D:%Y%m%d%H%M%S%z").to_string();
    // Its zone is written `+10'00'`.
    let (day, zone) = now.split_at(now.len() - 5);
    format!("{day}{}'{}'", &zone[..3], &zone[3..])
}

/// The words of a string as a file has it.
pub fn said(bytes: &[u8]) -> String {
    val::said(bytes)
}

/// The words others open a file with, by its owner's, where its kind of lock gives them back.
pub fn users_password(bytes: &[u8], owner: &str) -> Option<String> {
    let read = || base::users(bytes, owner.as_bytes());
    let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok()??;
    String::from_utf8(found).ok()
}
