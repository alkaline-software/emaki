//! Ink: the Draw page of Word, Excel and PowerPoint, knowing no kind of document. `docs/ink.md` says how a host takes it in.

mod card;
pub mod hand;
pub mod inkml;
pub mod pad;
pub mod page;
pub mod paint;
pub mod part;
pub mod pens;
pub mod shape;
pub mod stroke;
pub mod words;

pub use hand::{card, escape, key, layer, Change, Did, Ink, InkHost, Sheet, Tool};
pub use page::{chose, sets, For, PAGE};
pub use stroke::{Brush, Dot, Drawing, Effect, Frame, Id, Kind, Place, Spot, Stroke};
