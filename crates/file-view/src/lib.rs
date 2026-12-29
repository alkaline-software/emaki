//! A file shown and written in: markdown, Quarto, LaTeX and Typst as they
//! read and as they are written, code, notebooks, tables, workbooks, Word
//! documents, decks, PDFs and pages of HTML. The studio's own, one source
//! for every product that shows files.
//!
//! A product says once who it is (`install`, a `Host`), hands over its
//! settings (`pane::set`), the faces words are set in (`fonts::set`) and the
//! language (`i18n::set`), and keeps a `Pane` for each file it has open. A
//! `Viewer` draws the one showing: its tools, the panel beside it, the file,
//! and its menus and cards over the window. What a pane asks of the window
//! it is in (a menu, another file, a place to save) is an event of it.
//!
//! The crate names no product and draws with the theme and the accent of the
//! one it is in. How each kind of file works is in `docs/` here.

pub mod ambient;
pub mod aptos;
pub mod asking;
pub mod ask;
mod bring;
pub mod deck;
pub mod drafts;
mod editing;
pub mod embedded;
pub mod empty;
pub mod export;
mod fetch;
mod figure;
pub mod font_list;
pub mod fonts;
pub mod fresh;
pub mod grammars;
mod host;
pub mod hear;
pub mod html_shot;
pub mod html_web;
pub mod i18n;
pub mod ink;
pub mod links;
mod left;
mod lightbox;
pub mod live;
pub mod looks;
pub mod look;
pub mod magnet;
pub mod media;
pub mod menu;
mod mtx;
mod naming;
pub mod office_faces;
pub mod office_ui;
mod ole;
pub mod pane;
pub mod panel;
pub mod parts;
pub mod pictures;
pub mod proof;
pub mod prose;
pub mod reader;
pub mod ribbon;
pub mod scroll;
pub mod shapes;
pub mod sheet;
pub mod shortcuts;
pub mod sight;
pub mod size;
mod spelling;
pub mod sublime;
pub mod suggest;
pub mod sys;
pub mod touch;
mod viewer;
pub mod widgets;
pub mod word;
mod words;
mod written;

pub use fetch::Fetcher;
pub use viewer::{press, ways, ways_w, ActsHere, Export, FindHere, PastePlain, Print, ReplaceHere, Save, ToggleContents, ToggleRaw, ToggleWrap, Viewer, ViewerEvent, ZoomIn, ZoomOut, ZoomReset};
pub use file_core::notes;
pub use host::{install, key_bindings, load, notes_changed, set_author, Acts, Asked, Choice, Host, Kept, Navigation, Page, Rows, Settings, BEGAN};
pub(crate) use host::{app, ask as ask_host, env, host, kept, notes, on, page};
