//! A live-preview markdown editor, from the one a note is written in: the text is
//! drawn as it reads while it is typed. A span's marks (`**`, `*`,
//! backticks, `#`, a link's address) hide unless the caret or the
//! selection touches them; a heading is larger; code is monospace on a
//! plate; a list has its bullets, numbers and boxes with their lines
//! hung under them; a quote has its bar; a table is a grid of cells.
//!
//! `Editor` is a view as tall as its text: the view around it puts it in
//! a scroller (`Editor::scroll`), gives it its look (`Look`, `set_look`),
//! binds its keys (`key_bindings`, under `LIVE_CONTEXT`), hears what it
//! says (`EditorEvent`), and draws a placeholder of its own, since an
//! empty editor draws its caret and nothing else. Typed text arrives
//! through gpui's input handler, never a binding; a key that moves or
//! changes is an action here, and Copy, Cut, Paste, Select All, Undo and
//! Redo are the toolkit's own (`gpui_component::input`).
//!
//! Pictures, files in frames, cards and blocks of HTML show as the text they
//! are written as, unless the view around draws them over their lines
//! (`Piece`: a markdown file written in as it reads), and a `[[wikilink]]` is
//! one where that view says which lead somewhere (`Wiki`).
#![allow(dead_code)]

mod again;
mod dialect;
mod editor;
mod field;
mod html;
pub mod langs;
mod layout;
mod lines;
mod markdown;
mod rhythm;
mod rows;
mod tables;
#[cfg(test)]
pub(crate) mod trials;

#[allow(unused_imports)]
pub use editor::{
    key_bindings, Backspace, Bold, CellAt, Code, Link, Strike, Underline, Colors, Delete, DeleteLineBack, DeleteWordBack, DocEnd, DocStart, Down, Editor, EditorEvent, Enter, Escape, Italic, Left, LineEnd, LineStart, Look, Mark, MenuAt, MenuIssue, MenuLink, Mode, NewLine, Outdent, Piece, PageDown, Stop, PageUp, Right, Scope, SelectDocEnd, SelectDocStart, SelectDown, SelectLeft, SelectLineEnd,
    Block, Here, LinkAsk, Listed, Make, SelectLineStart, SelectRight, SelectUp, SelectWordLeft, SelectWordRight, Tab, TableFacts, ToggleTask, Up, WordLeft, WordRight, LIVE_CONTEXT,
};
pub(crate) use editor::{address, Looks, Capitals, Still, StillElement};
pub(crate) use lines::{begins_block, begins_item};
pub(crate) use markdown::{alert_title, is_alert};
#[allow(unused_imports)]
pub use markdown::{analyze_with, code_around, prose, wiki_of, Align, Prose, Wiki};
pub use dialect::{analyze as analyze_dialect, Dialect, Fold, FoldKind};
pub use rhythm::Heading;
