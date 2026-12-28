//! A table in the file's pane, to read and to write in: a text file of
//! rows, a Parquet file or a workbook, all on one grid with the same keys,
//! the same selection and the same menus.
//!
//! The grid is one drawing (`sheet/paint.rs`): the cells in view and
//! nothing else are looked up and drawn, so a million rows scroll as ten
//! do. It keeps its own place, in the window's points as a double: a
//! scroller's offset is a float, and 26 million points down one is off by
//! two. What it shows is `sheet/data.rs`.
//!
//! A field has the keyboard the whole time, standing unseen over the
//! chosen cell until something is typed: so a letter, an input method's
//! first stroke as well, opens the cell with it. The grid hears each key
//! before the field does (`key`) and takes the ones that are its own.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use cursors::Cursor;
use gpui_component::input::{Input, InputEvent, InputState, TextareaState};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};
use gridcraft_model::LineIndex;

use crate::i18n::{t, tf};
use crate::magnet::Magnet;
use crate::menu::Menus;
use crate::size::{self, Fit};
use crate::widgets::{Anchors, Motion};

mod books;
mod arrange;
mod art;
mod borders;
pub mod data;
mod dialogs;
mod edit;
mod filter;
mod find;
mod fit;
mod form;
mod ghost;
mod gutter;
#[cfg(test)]
mod keeps;
mod left;
mod letters;
mod menus;
mod more;
mod names;
mod objects;
mod pages;
mod paint;
mod pivots;
pub(crate) use paint::on_paper;
mod proof;
mod refer;
mod pull;
mod runs;
mod side;
mod controls;
mod forms;
mod leaves;
mod panes;
mod slicers;
mod slant;
mod inks;
mod steps;
mod things;
mod strip;
mod table;
mod tools;
mod turns;
mod works;

pub use data::{blank, is_book, of_text, opens, read, Data, Read};
use data::PX;

/// Said to the window.
pub enum SheetEvent {
    Dirty,
    /// Something did not go, or is not as it should be.
    Said(String),
    /// Something was done that is not all in view, or a plain fact.
    Done(String),
    /// It has no file of its own kind to be saved to: ask where.
    SaveAs,
}

/// A block of cells, its ends included. One whose last row or column is
/// `ALL` is whole columns or whole rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rg {
    pub r0: u32,
    pub c0: u32,
    pub r1: u32,
    pub c1: u32,
}

pub const ALL: u32 = u32::MAX;

impl Rg {
    pub fn of(a: (u32, u32), b: (u32, u32)) -> Rg {
        Rg { r0: a.0.min(b.0), c0: a.1.min(b.1), r1: a.0.max(b.0), c1: a.1.max(b.1) }
    }

    pub fn has(&self, r: u32, c: u32) -> bool {
        (self.r0..=self.r1).contains(&r) && (self.c0..=self.c1).contains(&c)
    }

    /// Inside a grid of this many rows and columns.
    pub fn within(&self, n: (u32, u32)) -> Option<Rg> {
        (self.r0 < n.0 && self.c0 < n.1).then(|| Rg { r1: self.r1.min(n.0 - 1), c1: self.c1.min(n.1 - 1), ..*self })
    }

    pub fn one(&self) -> bool {
        self.r0 == self.r1 && self.c0 == self.c1
    }

    pub fn rows(&self) -> bool {
        self.c1 == ALL
    }

    pub fn cols(&self) -> bool {
        self.r1 == ALL
    }
}

/// What is chosen: the cell that is written in, and the blocks, the last of
/// them the one that still grows, from `anchor` to `head`.
#[derive(Clone, Debug, PartialEq)]
pub struct Sel {
    pub active: (u32, u32),
    pub anchor: (u32, u32),
    pub head: (u32, u32),
    pub ranges: Vec<Rg>,
}

impl Sel {
    fn at(r: u32, c: u32) -> Sel {
        Sel { active: (r, c), anchor: (r, c), head: (r, c), ranges: vec![Rg::of((r, c), (r, c))] }
    }

    pub fn last(&self) -> Rg {
        *self.ranges.last().unwrap_or(&Rg::of(self.active, self.active))
    }

    pub fn has(&self, r: u32, c: u32) -> bool {
        self.ranges.iter().any(|g| g.has(r, c))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Cell,
    Bar,
}

/// A cell being written in.
#[derive(Clone, PartialEq)]
struct Edit {
    at: (u32, u32),
    /// The sheet it is on: another may show while cells are pointed at for a formula.
    on: usize,
    place: Place,
    /// Opened by typing over it: an arrow is then done with it.
    over: bool,
    /// The cells last pointed at for a formula: where they stand in its text, the first of them and the one the block goes to.
    pointed: Option<(std::ops::Range<usize>, (u32, u32), (u32, u32))>,
    /// Nothing but what an input method has not decided on is in it: taken back, the cell is as it was.
    composing: bool,
    /// The looks of its letters, in a workbook.
    letters: Option<runs::Letters>,
}

/// Where things stand: each row's and column's place in points of the grid.
pub struct Geo {
    rows: LineIndex,
    cols: LineIndex,
    /// The columns at the widths their file gives, which is where it says a picture or a chart stands. A table has none.
    filed: Option<LineIndex>,
    n: (u32, u32),
    /// How many stay in view at the top and the left.
    held: (u32, u32),
    /// A point of the grid in the window's.
    k: f64,
    num_w: f32,
    /// How tall the columns' names stand: nothing where a sheet hides them.
    head_h: f32,
    /// What of the two the outline has, left of the numbers and over the names, and before it the rulers.
    gut: (f32, f32),
    /// How thick the rulers are, where they show.
    rule: f32,
}

impl Geo {
    fn x(&self, c: u32) -> f64 {
        self.cols.start(c.min(self.n.1)) * self.k
    }
    fn y(&self, r: u32) -> f64 {
        self.rows.start(r.min(self.n.0)) * self.k
    }
    /// A place across a workbook's file, in points of the grid, and back.
    fn shown(&self, x: f32) -> f32 {
        self.filed.as_ref().map_or(x, |f| across(f, &self.cols, x as f64) as f32)
    }
    fn kept(&self, x: f32) -> f32 {
        self.filed.as_ref().map_or(x, |f| across(&self.cols, f, x as f64) as f32)
    }
    fn held_px(&self) -> (f64, f64) {
        (self.x(self.held.1), self.y(self.held.0))
    }
    fn col_at(&self, x: f64) -> u32 {
        self.cols.at(x / self.k).min(self.n.1.saturating_sub(1))
    }
    fn row_at(&self, y: f64) -> u32 {
        self.rows.at(y / self.k).min(self.n.0.saturating_sub(1))
    }
}

/// A place among columns of one set of widths, as far along the same column in another.
fn across(from: &LineIndex, to: &LineIndex, x: f64) -> f64 {
    let c = from.at(x);
    let (a, z) = (from.start(c), from.start(c + 1));
    let part = if z > a { ((x - a) / (z - a)).min(1.) } else { 0. };
    to.start(c) + part * (to.start(c + 1) - to.start(c))
}

/// The cell of some blocks `by` one on from another, along the rows or down the columns, among those that show.
fn next_of(blocks: &[Rg], from: (u32, u32), by: i64, across: bool, shows: impl Fn(u32, u32) -> bool) -> Option<(u32, u32)> {
    let mut ix = blocks.iter().position(|g| g.has(from.0, from.1))?;
    let (mut r, mut c) = (from.0 as i64, from.1 as i64);
    // Rows that do not show may be many, and no end of them is waited for.
    for _ in 0..1_000_000 {
        let g = blocks[ix];
        let (r0, r1, c0, c1) = (g.r0 as i64, g.r1 as i64, g.c0 as i64, g.c1 as i64);
        if across { c += by } else { r += by }
        if across && !(c0..=c1).contains(&c) {
            (r, c) = (r + by, if by > 0 { c0 } else { c1 });
        } else if !across && !(r0..=r1).contains(&r) {
            (r, c) = (if by > 0 { r0 } else { r1 }, c + by);
        }
        if !(r0..=r1).contains(&r) || !(c0..=c1).contains(&c) {
            ix = (ix as i64 + by).rem_euclid(blocks.len() as i64) as usize;
            let g = blocks[ix];
            (r, c) = if by > 0 { (g.r0 as i64, g.c0 as i64) } else { (g.r1 as i64, g.c1 as i64) };
        }
        if shows(r as u32, c as u32) {
            return Some((r as u32, c as u32));
        }
    }
    None
}

const HEAD_H: f32 = 24.;

/// Whether a point of the grid is in a cell with a button.
fn button_at(pane: &SheetPane, geo: &Geo, x: f64, y: f64) -> bool {
    x < geo.x(geo.n.1) && y < geo.y(geo.n.0) && pane.drops(geo.row_at(y), geo.col_at(x))
}

/// What is under a point.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
enum Hit {
    #[default]
    None,
    Cell(u32, u32),
    Col(u32),
    Row(u32),
    /// A column's or a row's far edge, to be dragged.
    ColEdge(u32),
    RowEdge(u32),
    Corner,
    Fill,
    /// The frame round the block chosen, by which it is carried elsewhere, over this cell.
    Edge(u32, u32),
    /// The button that drops a column's filter.
    Filter(u32, u32),
    /// The box in a cell that is ticked.
    Tick(u32, u32),
    /// What folds a label of a report.
    Fold(u32, u32),
    /// The end of a page, in the preview of them.
    Break(pages::Break),
    /// A button of the outline, and the room about them.
    Outline(gutter::Spot),
    Gutter,
    /// The button that drops the list the cell takes one of.
    List,
    /// A chart, a picture or a shape, and a corner of the one chosen.
    Object(objects::Object),
    Hand(u8),
    /// A part of a form control.
    Knob(u32, controls::Knob),
    /// The sheet, with a control in the hand that is to be drawn on it.
    Draw,
    /// The bar between two panes, the one across and the one down.
    Bars(bool, bool),
    /// What stands at the top or the foot of a leaf, and a margin on a ruler.
    End(leaves::End),
    Margin(leaves::Margin),
}

/// What the pointer is dragging.
#[derive(Clone, Copy, PartialEq)]
enum Grab {
    Cells,
    Cols,
    Rows,
    /// How large the line was and where the pointer took it.
    Size { col: bool, line: u32, from: f32, was: f32 },
    /// The chosen columns or rows, to stand before this one.
    Move { col: bool, from: f32, to: Option<u32> },
    Fill(Option<Rg>),
    /// The block chosen, from the cell it was taken by, to where it would stand.
    Carry { by: (u32, u32), to: Option<Rg> },
    /// Cells being pointed at for a formula, from this one.
    Point(u32, u32),
    /// The same for a field of a card (`refer.rs`).
    Refer(u32, u32),
    /// A chart, a picture or a shape, from where the pointer took it, with
    /// where it stood, by one of its corners or whole.
    Object { it: objects::Object, from: (f32, f32), was: objects::Place4, hand: Option<u8> },
    /// Spans of a timeline.
    Span { it: objects::Object },
    /// A form control held down, and where.
    Knob { id: u32, from: (f32, f32) },
    /// A form control being drawn, from this point of the sheet.
    Draw { from: (f32, f32) },
    Bars { x: bool, y: bool },
    Margin(leaves::Margin),
    /// The end of a page, to stand before this line.
    Break { it: pages::Break, to: Option<u32> },
}

type Kept = (u64, Arc<RenderImage>);

/// The least and the most a zoom goes to.
const ENDS: (f32, f32) = (0.25, 4.);
/// How small a table is made to bring all its columns into the room.
const LEAST_FIT: f32 = 0.8;
/// What the scrollbar at the right has of the room.
const BAR_ROOM: f32 = 14.;

pub struct SheetPane {
    pub path: PathBuf,
    pub mtime: Option<std::time::SystemTime>,
    pub data: Data,
    writes: bool,
    /// Whether what its file has comes back in a save: with something in it
    /// that does not, it is saved under another name.
    whole: bool,
    /// Whether a save has said that a copied sheet has less than the first.
    said_less: bool,
    /// What is said of it as it opens.
    said_first: Option<String>,
    field: Entity<TextareaState>,
    /// It opened with a password: nobody is asked about it.
    shut: bool,
    /// The window it is in, for what empties the field with no window at hand.
    here: AnyWindowHandle,
    edit: Option<Edit>,
    sel: Sel,
    /// The column Tab was first pressed in, for Enter to go back to.
    tab_from: Option<u32>,
    /// Each sheet's own place and selection.
    places: HashMap<usize, (Sel, (f64, f64))>,
    /// What was chosen before a change that is being made, and before each a text's table had, by the table's `rev` after it: an undo comes back to it.
    before: Option<Sel>,
    steps: HashMap<u64, Sel>,
    rev: u64,
    /// How many rows a filter lets through of how many, for the cells as they were counted.
    let_through: Cell<Option<LetThrough>>,
    left: crate::left::Left,
    at: Rc<Cell<(f64, f64)>>,
    /// Where the whole drawing is in the window.
    frame: Rc<Cell<Bounds<Pixels>>>,
    pub zoom: f32,
    /// How that was come to: by the room (`Fit::Page`), or chosen.
    shown: Fit,
    /// The sheet's room across, said before each draw, and what the table
    /// takes of it at 100% as it was when it was last fitted: a column
    /// written in or pulled wider does not turn the size of the rest.
    pub(crate) wide: f32,
    table_w: Option<f32>,
    magnet: Magnet,
    geo: RefCell<Option<(GeoKey, Rc<Geo>)>>,
    size: Option<(bool, u32, f32)>,
    grab: Option<Grab>,
    /// Where the words of each cell with a link were last drawn, and the
    /// one a press began on: let go of in the same place it is followed.
    link_words: RefCell<HashMap<(u32, u32), Bounds<Pixels>>>,
    link_down: Option<((u32, u32), Point<Pixels>)>,
    /// Whether the pointer is on such words.
    link_over: bool,
    pointer: Option<Point<Pixels>>,
    hit: Hit,
    /// What was last copied here, and the block it was, outlined until
    /// something changes.
    copied: Option<(Rg, usize)>,
    copied_text: String,
    /// A cut of rows with others between them that a filter keeps out: the sheet and the runs, which are moved one by one.
    cut_runs: Option<(usize, Vec<Rg>)>,
    /// Whether ⌥ is held as something is carried, which leaves the first where it is.
    copying: bool,
    pull: Cell<pull::Pull>,
    menus: Menus,
    menu_at: Point<Pixels>,
    pop: Option<filter::Pop>,
    ask: Option<menus::Ask>,
    /// The chart, picture or shape chosen, and where it is while it is
    /// carried.
    object: Option<objects::Object>,
    /// The others chosen with it.
    also: Vec<objects::Object>,
    carried: Option<(objects::Object, objects::Place4)>,
    /// One being turned, and how far it is by now.
    turning: Option<(objects::Object, f32)>,
    /// How it was turned as the hand was taken.
    turn_from: f32,
    /// A picture whose edges are being cut.
    cutting: Option<objects::Object>,
    /// A shape being written in.
    inside: Option<crate::naming::Written<objects::Object>>,
    /// The words of the cell being written in, where they are painted as they are read (`paint/writing.rs`).
    lettered: Option<crate::naming::Written<()>>,
    /// A title of a chart being written over where it is drawn, and the one a press may begin to be: let go where it was, the second press on a title is for its words.
    titled: Option<crate::naming::Written<(objects::Object, crate::naming::chart::Title)>>,
    /// A chart being turned by its handle.
    turned_chart: Option<turns::Turning>,
    title_down: Option<(objects::Object, crate::naming::chart::Title, Point<Pixels>)>,
    /// The cell whose note is out, or was last.
    noted: Cell<Option<(u32, u32)>>,
    /// The pointer is on that note, which has more than its room, and where it is scrolled to.
    note_held: Rc<Cell<bool>>,
    note_scroll: ScrollHandle,
    pages: crate::ribbon::Kept<tools::Tab>,
    was_here: Option<tools::Here>,
    /// The chart's series a color is chosen for.
    series_at: usize,
    asked: Option<crate::asking::Card<tools::Asked>>,
    form: Option<form::Form<dialogs::Topic>>,
    form_focus: FocusHandle,
    slicers: slicers::Slicers,
    controls: controls::Controls,
    /// The formula being worked out a step at a time, while its card is open.
    working: RefCell<Option<steps::Working>>,
    panes: panes::Panes,
    leaf: leaves::Paging,
    paged: RefCell<Option<((u64, u64, usize), Option<Rc<pages::Paged>>)>>,
    arrows: Vec<pages::Arrow>,
    /// Where the outline's buttons were drawn last.
    gutter: RefCell<Vec<(Bounds<Pixels>, gutter::Spot)>>,
    /// The cells whose values are watched, by their sheet's name.
    watched: Vec<(String, gridcraft_core::CellRef)>,
    picker: Entity<crate::office_ui::Picker>,
    pop_find: Entity<InputState>,
    pop_rule: Entity<InputState>,
    ask_field: Entity<InputState>,
    name_field: Entity<InputState>,
    proofed: proof::Proofed,
    /// Where the marks are drawn, for the pointer: the cell, the letters' room and their bytes.
    under: RefCell<Vec<((u32, u32), Bounds<Pixels>, std::ops::Range<usize>)>>,
    naming: bool,
    /// Whether what is written goes on in a new line at its side.
    wraps: bool,
    side: side::Side,
    find: find::FindBar,
    figures: RefCell<Option<(Sel, (u64, u64, usize), Option<strip::Sums>)>>,
    shots: RefCell<HashMap<u32, Kept>>,
    /// The charts in view as they were drawn last (`objects.rs`).
    charted: RefCell<HashMap<u32, objects::Charted>>,
    /// How large the picture kept for an object stands in it, where that is less than its box: an equation's letters.
    shot_sizes: RefCell<HashMap<u32, (f32, f32)>>,
    /// The Draw page and the ink of the sheets (`inks.rs`).
    inks: inks::Inks,
    refer: refer::Refer,
    /// The parts Word and PowerPoint have too (`things.rs`).
    things: things::Things,
    /// A workbook whose sheets are being chosen, and what they are called.
    bringing: Option<(String, Vec<String>)>,
    anchors: Anchors,
    /// Where the sheets at the foot are scrolled to.
    tabs_at: ScrollHandle,
    /// The one whose name is written on its tab.
    tab_named: Option<crate::naming::Naming<usize>>,
    /// And a table's, in its tool.
    table_named: Option<crate::naming::Naming<&'static str>>,
    /// The sheet they were last brought to, and in how much room.
    tabs_for: Cell<(usize, f32)>,
    /// The strip's groups that went to its More menu, short of room.
    motion: Motion,
    bar_tall: bool,
    was_dirty: bool,
    /// The table as last told of, and a workbook as last handed to the
    /// drafts.
    said: (u64, u64, usize),
    kept: RefCell<Option<Drafted>>,
    /// Something of the window's is over it: no key is its own.
    pub covered: bool,
    busy: u32,
    drafted: RefCell<Option<(u64, Arc<str>)>>,
    _subs: Vec<Subscription>,
}

/// The workbook a draft was made of, the words then being written, and the draft.
type Drafted = (Arc<gridcraft_model::Workbook>, Option<data::Typed>, Arc<crate::pane::Office>);

type LetThrough = ((u64, u64, usize), Option<(usize, usize)>);

type GeoKey = ((u64, u64, usize), u32, Option<(bool, u32, u32)>);

impl EventEmitter<SheetEvent> for SheetPane {}

impl Focusable for SheetPane {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.read(cx).focus_handle(cx)
    }
}

/// Whether all a file has comes back in a save, and what is said of one that is not all shown.
fn told(data: &Data, warnings: &[String]) -> (bool, Option<String>) {
    if let Some(d) = data.text() {
        return (d.shape.as_ref().is_none_or(|s| s.whole), d.cut());
    }
    let lost = warnings.iter().any(|w| w.starts_with(gridcraft_xlsx::LOST));
    // What the parts know is shown, though the engine reads none of it.
    let known = data.book().is_some_and(|b| b.wb().sheets.iter().all(|s| s.shapes.iter().filter(|x| gridcraft_xlsx::is_stranger(x)).all(|x| things::shows(s, x.id))));
    let unseen = warnings.iter().any(|w| w.contains("not shown") && !(known && w.starts_with("an embedded object")));
    if warnings.iter().any(|w| w == gridcraft_xlsx::FIXED_FORMULAS) {
        return (!lost, Some(t("Some formulas of this file are shown as what they came to, and do not follow a change.").into()));
    }
    let words = if lost {
        Some(t("This workbook has parts that cannot be written back, so it is saved under another name."))
    } else {
        unseen.then(|| t("Some objects in this workbook are not shown. They are kept when it is saved."))
    };
    (!lost, words.map(String::from))
}

impl SheetPane {
    pub fn new(path: &Path, read: Read, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let (data, warnings) = Data::new(read);
        let first = if data.book().is_some() { tools::Tab::Home } else { tools::Tab::Text };
        let (whole, said_first) = told(&data, &warnings);
        if data.book().is_some() {
            crate::office_faces::read_in(cx);
        }
        let here = window.window_handle();
        let field = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 8).soft_wrap(false));
        let ask_field = cx.new(|cx| InputState::new(window, cx));
        let name_field = cx.new(|cx| InputState::new(window, cx));
        let pop_find = cx.new(|cx| InputState::new(window, cx).placeholder(t("Find")));
        let pop_rule = cx.new(|cx| InputState::new(window, cx));
        let me = cx.weak_entity();
        field.update(cx, |s, _| s.set_suggester(crate::suggest::Field::new(me.clone(), Self::near_cell)));
        let mut subs = vec![
            cx.subscribe_in(&field, window, |this, field, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    // Typed over the chosen cell: it opens with it.
                    if this.edit.is_none() && !field.read(cx).value().is_empty() {
                        this.open_over(cx);
                    }
                    // What is typed is not in the file, and the drafts follow it.
                    if this.edit.is_some() {
                        cx.emit(SheetEvent::Dirty);
                    }
                    cx.notify();
                }
                // Another app in front takes nothing from what is being
                // written: the cell is as it was left on the way back.
                // Nor does a list of faces or sizes for its letters.
                InputEvent::Blur if this.edit.is_some() && window.is_window_active() && !this.picker.read(cx).out().is_some_and(|p| this.letters_take(p)) => {
                    this.commit(None, window, cx);
                }
                _ => {}
            }),
            // An input method's letters are in the field before they are typed, and said by no change.
            cx.observe_in(&field, window, |this, field, window, cx| {
                this.composed(window, cx);
                this.letters_follow(cx);
                // The cell is as wide as the gray words too, which are no change either.
                if this.edit.is_some() && field.read(cx).suggestion().is_some() {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&ask_field, window, |this, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.ask_done(window, cx);
                }
            }),
            cx.subscribe_in(&name_field, window, |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.go_named(window, cx),
                InputEvent::Blur => {
                    this.naming = false;
                    cx.notify();
                }
                _ => {}
            }),
            cx.subscribe_in(&pop_find, window, |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.pop_found(window, cx),
                _ => {}
            }),
            cx.subscribe_in(&pop_rule, window, |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change if this.pop.is_some() => this.pop_apply(cx),
                InputEvent::PressEnter { .. } => {
                    this.close_pop(cx);
                    window.focus(&this.focus_handle(cx), cx);
                }
                _ => {}
            }),
            // Heard for every window: another's keys are its own.
            cx.intercept_keystrokes(move |e, window, cx| {
                let ours = me.upgrade().is_some_and(|s| s.read(cx).here == window.window_handle());
                if ours && me.update(cx, |s, cx| s.key(&e.keystroke, window, cx)).unwrap_or(false) {
                    cx.stop_propagation();
                }
            }),
        ];
        let picker = cx.new(|cx| crate::office_ui::Picker::new(window, cx));
        subs.push(cx.subscribe_in(&picker, window, |this, _, e: &crate::office_ui::Picked, window, cx| this.picked(e.what, &e.key, window, cx)));
        subs.push(cx.observe(&picker, |_, _, cx| cx.notify()));
        let find = find::FindBar::new(window, cx, &mut subs);
        let side = side::Side::default();
        let things = things::Things::new(window, cx, &mut subs);
        let mut me = SheetPane {
            path: path.to_path_buf(),
            mtime: std::fs::metadata(path).ok().and_then(|m| m.modified().ok()),
            writes: opens(&ext).unwrap_or(false),
            whole,
            said_less: false,
            said_first,
            data,
            field,
            shut: false,
            here,
            edit: None,
            sel: Sel::at(0, 0),
            tab_from: None,
            places: HashMap::new(),
            before: None,
            steps: HashMap::new(),
            rev: 0,
            let_through: Cell::new(None),
            left: crate::left::Left::of(path),
            at: Default::default(),
            frame: Default::default(),
            zoom: 1.,
            shown: Fit::Page,
            wide: 0.,
            table_w: None,
            magnet: Magnet::default(),
            geo: Default::default(),
            size: None,
            grab: None,
            link_words: Default::default(),
            link_down: None,
            link_over: false,
            pointer: None,
            hit: Hit::None,
            copied: None,
            copied_text: String::new(),
            cut_runs: None,
            copying: false,
            pull: Default::default(),
            menus: Menus::default(),
            menu_at: Point::default(),
            pop: None,
            ask: None,
            object: None,
            also: Vec::new(),
            turning: None,
            turn_from: 0.,
            cutting: None,
            carried: None,
            inside: None,
            lettered: None,
            turned_chart: None,
            titled: None,
            title_down: None,
            noted: Default::default(),
            note_held: Default::default(),
            note_scroll: Default::default(),
            pages: crate::ribbon::Kept::new(first),
            was_here: None,
            series_at: 0,
            asked: None,
            picker,
            pop_find,
            pop_rule,
            ask_field,
            name_field,
            proofed: Default::default(),
            under: Default::default(),
            naming: false,
            wraps: false,
            side,
            find,
            figures: Default::default(),
            shots: Default::default(),
            charted: Default::default(),
            shot_sizes: Default::default(),
            inks: Default::default(),
            refer: Default::default(),
            things,
            bringing: None,
            anchors: Default::default(),
            tabs_at: Default::default(),
            tab_named: None,
            table_named: None,
            tabs_for: Cell::new((usize::MAX, 0.)),
            motion: Motion::default(),
            form: None,
            form_focus: cx.focus_handle(),
            watched: Vec::new(),
            slicers: Default::default(),
            controls: Default::default(),
            working: Default::default(),
            panes: Default::default(),
            leaf: Default::default(),
            gutter: Default::default(),
            paged: Default::default(),
            arrows: Vec::new(),
            bar_tall: false,
            was_dirty: false,
            said: Default::default(),
            kept: Default::default(),
            covered: false,
            busy: 0,
            drafted: Default::default(),
            _subs: subs,
        };
        me.land();
        me
    }

    /// Where a file opens: a text's first cell of data, a workbook where it
    /// was left. How large it was is the file's to keep, and no size it
    /// opens at: every file opens at the size that fits (`fit_on`).
    fn land(&mut self) {
        if let Some(b) = self.data.book() {
            let (at, top) = (b.doc().selection.active, b.sheet().view_top_left);
            self.sel = Sel::at(at.row, at.col);
            let g = self.whole(self.sel.last());
            self.sel.ranges = vec![g];
            let geo = self.geo();
            let held = geo.held_px();
            self.at.set(((geo.x(top.col) - held.0).max(0.), (geo.y(top.row) - held.1).max(0.)));
        } else if let Some(d) = self.data.text() {
            self.sel = Sel::at(d.head.min(d.rows().saturating_sub(1)), 0);
        }
    }

    /// The table goes to another window (`Pane::move_to`): a cell being
    /// written is written, as at a press outside it, and the keys are heard
    /// there.
    pub(crate) fn move_to(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.is_some() {
            self.commit(None, window, cx);
        }
        self.here = window.window_handle();
        cx.notify();
    }

    /// The file as the disk now has it, in place of what is here. The place
    /// and the choice stay.
    pub fn reload(&mut self, read: Read, cx: &mut Context<Self>) {
        let (sel, at, zoom) = (self.sel.clone(), self.at.get(), self.zoom);
        let widths = self.data.text().map(|d| d.cols.clone());
        let ix = self.data.book().map(|b| b.ix());
        let (data, warnings) = Data::new(read);
        (self.whole, _) = told(&data, &warnings);
        self.data = data;
        self.steps.clear();
        self.rev = self.data.text().map_or(0, |d| d.table.rev());
        if let (Some(d), Some(widths)) = (self.data.text_mut(), widths) {
            d.cols.extend(widths);
        }
        if let (Some(b), Some(ix)) = (self.data.book_mut(), ix) {
            let _ = b.run("sheet.activate", serde_json::json!({ "sheet": ix }));
        }
        (self.edit, self.copied, self.zoom) = (None, None, zoom);
        self.geo.borrow_mut().take();
        self.mtime = std::fs::metadata(&self.path).ok().and_then(|m| m.modified().ok());
        self.sel = sel;
        self.keep_inside();
        self.at.set(at);
        self.shots.borrow_mut().clear();
        self.inks.forget();
        self.things.forget();
        self.after(cx);
    }

    /// What was written as plain text, as one step.
    pub fn retext(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(d) = self.data.text_mut() {
            if d.table.text() != text {
                d.table.retext(text);
                d.measure(None);
                d.look_again();
                d.refilter();
                self.keep_inside();
                self.after(cx);
            }
        }
    }

    /// Where in the text the row of the cell in hand begins, for the file as it
    /// is written; none for a workbook.
    pub(crate) fn row_byte(&self) -> Option<usize> {
        let d = self.data.text()?;
        Some(d.table.row_start(d.row(self.sel.active.0).min(d.table.rows())))
    }

    /// The cell in hand on the row that holds a byte of the text, in its
    /// column: the place a person had in the file as it is written.
    pub(crate) fn to_byte(&mut self, byte: usize, cx: &mut Context<Self>) {
        let Some(d) = self.data.text().filter(|d| d.shown.is_none()) else { return };
        let row = d.table.row_at(byte) as u32;
        if row != self.sel.active.0 {
            self.select(row, self.sel.active.1, cx);
        }
    }

    /// Where in the text the row the eye is on begins, and how far down the
    /// window it stands: the cell in hand's where that is in view, else the
    /// first whole one's under what is held at the top.
    pub(crate) fn eye(&self) -> Option<(usize, Pixels)> {
        let d = self.data.text()?;
        let (geo, room) = (self.geo(), self.frame.get());
        let (held, foot) = (geo.held_px().1, f32::from(room.size.height));
        let top = |r: u32| f32::from(self.cell_box(&geo, r, 0).top());
        let within = |r: u32| r >= geo.held.0 && top(r) >= geo.head_h + held as f32 && top(r) < foot;
        let row = if within(self.sel.active.0) { self.sel.active.0 } else { (geo.held.0..d.rows()).find(|r| within(*r))? };
        Some((d.table.row_start(d.row(row).min(d.table.rows())), room.top() + px(top(row))))
    }

    /// The row that holds a byte of the text brought to that height.
    pub(crate) fn eye_to(&mut self, byte: usize, y: Pixels, cx: &mut Context<Self>) {
        let Some(d) = self.data.text().filter(|d| d.shown.is_none()) else { return };
        let row = d.table.row_at(byte) as u32;
        let geo = self.geo();
        if row >= geo.held.0 {
            // Under what is held at the top it would be out of sight.
            let down = (f32::from(y - self.frame.get().top()) - geo.head_h) as f64;
            self.scroll_to(self.at.get().0, geo.y(row) - down.max(geo.held_px().1));
            cx.notify();
        }
    }

    /// What is here is what the file holds.
    pub fn settle(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.data.text_mut() {
            d.table.mark_saved();
        }
        self.mtime = std::fs::metadata(&self.path).ok().and_then(|m| m.modified().ok());
        self.after(cx);
    }

    /// Where it scrolls by itself, and what moves it, for the router.
    pub fn scroller(&self, cx: &mut Context<Self>) -> (Rc<Cell<Bounds<Pixels>>>, crate::scroll::Wheel) {
        let me = cx.weak_entity();
        (self.frame.clone(), Rc::new(move |e, window, cx| {
            let _ = me.update(cx, |s, cx| s.wheeled(e, window, cx));
        }))
    }

    /// Whether anything is not in its file: a change, or words still being
    /// written in a cell or a shape.
    pub fn dirty(&self, cx: &App) -> bool {
        self.data.dirty() || self.typed(cx).is_some() || self.title_new(cx) || self.inside.as_ref().is_some_and(|w| self.shape_of(w.of).is_some_and(|s| s.text != w.typed(cx)))
    }

    /// The words of the open cell where they are not what it holds.
    fn typed(&self, cx: &App) -> Option<data::Typed> {
        let e = self.edit.as_ref()?;
        let (at, words) = (e.at, self.written(cx));
        let l = e.letters.as_ref().filter(|l| l.changed || l.several());
        (words != self.data.holds_on(e.on, at.0, at.1) || l.is_some_and(|l| l.changed)).then(|| data::Typed { at, looks: l.map(|l| l.given(&words)).unwrap_or_default(), words })
    }

    /// What is being written goes in, for a save or a turn to the text.
    /// False where the workbook refuses it: it stays open, and why is said.
    pub fn finish(&mut self, cx: &mut Context<Self>) -> bool {
        self.keep_words(cx);
        self.keep_title(cx);
        let open = self.edit.is_some();
        if !self.enter(cx) {
            return false;
        }
        if open {
            let (here, field) = (self.here, self.field.clone());
            cx.defer(move |cx| {
                let _ = here.update(cx, |_, window, cx| field.update(cx, |s, cx| s.set_value("", window, cx)));
            });
            cx.notify();
        }
        true
    }

    /// The text of a text file with what is still being written in it.
    pub(crate) fn text_typed(&self, cx: &App) -> Option<Arc<str>> {
        let Some(data::Typed { at, words, .. }) = self.typed(cx) else { return self.text() };
        let d = self.data.text()?;
        let mut table = d.table.clone();
        d.write_in(&mut table, vec![(at.0, at.1, words)]);
        Some(table.text().into())
    }

    /// The text of a text file as it is now, for its other view, its draft
    /// and its save.
    pub fn text(&self) -> Option<Arc<str>> {
        let d = self.data.text()?;
        let rev = d.table.rev();
        if let Some((r, text)) = &*self.drafted.borrow() {
            if *r == rev {
                return Some(text.clone());
            }
        }
        let text: Arc<str> = d.table.text().into();
        *self.drafted.borrow_mut() = Some((rev, text.clone()));
        Some(text)
    }

    fn keep_inside(&mut self) {
        let n = self.data.dims();
        let inside = |(r, c): (u32, u32)| (r.min(n.0.saturating_sub(1)), c.min(n.1.saturating_sub(1)));
        self.sel.active = inside(self.sel.active);
        self.sel.anchor = inside(self.sel.anchor);
        self.sel.head = inside(self.sel.head);
        let active = self.sel.active;
        self.sel.ranges.retain_mut(|g| {
            let at = (g.r0 < n.0.max(1)) && (g.c0 < n.1.max(1));
            if g.r1 != ALL {
                g.r1 = g.r1.min(n.0.saturating_sub(1));
            }
            if g.c1 != ALL {
                g.c1 = g.c1.min(n.1.saturating_sub(1));
            }
            at
        });
        if self.sel.ranges.is_empty() {
            self.sel = Sel::at(active.0, active.1);
        }
    }

    /// After anything that changed the cells.
    fn after(&mut self, cx: &mut Context<Self>) {
        // Each change is told, for the drafts to follow.
        let key = self.data.key();
        if self.data.dirty() != self.was_dirty || (self.data.dirty() && self.said != key) {
            (self.was_dirty, self.said) = (self.data.dirty(), key);
            cx.emit(SheetEvent::Dirty);
        }
        if let Some(rev) = self.data.text().map(|d| d.table.rev()).filter(|r| *r != self.rev) {
            self.rev = rev;
            let was = self.before.take().unwrap_or_else(|| self.sel.clone());
            self.steps.entry(rev).or_insert(was);
        }
        self.before = None;
        self.find_again(cx);
        if let Some(o) = self.object {
            if !self.objects().contains(&o) {
                self.object = None;
            }
        }
        self.follow();
        cx.notify();
    }

    /// Says, as it opens, that a file is not all here.
    pub(crate) fn say_cut(&mut self, cx: &mut Context<Self>) {
        match self.said_first.take() {
            Some(words) if self.whole => self.tell(words, cx),
            Some(words) => self.say(words, cx),
            None => {}
        }
    }

    fn say(&self, words: impl Into<String>, cx: &mut Context<Self>) {
        cx.emit(SheetEvent::Said(words.into()));
    }

    /// The same of what went as it was asked.
    fn tell(&self, words: impl Into<String>, cx: &mut Context<Self>) {
        cx.emit(SheetEvent::Done(words.into()));
    }

    /// A workbook as it stands, for the drafts: its sheets are shared with
    /// this one, and it is one thing until the next change.
    pub(crate) fn draft(&self, cx: &App) -> Option<Arc<crate::pane::Office>> {
        let wb = &self.data.book()?.doc().wb;
        let typed = self.typed(cx);
        if let Some((of, words, kept)) = &*self.kept.borrow() {
            if Arc::ptr_eq(of, wb) && *words == typed {
                return Some(kept.clone());
            }
        }
        let ext = self.path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let ext = if matches!(ext.as_str(), "xlsm" | "xltm") { "xlsm" } else { "xlsx" };
        let (mut what, words) = (wb.clone(), typed.clone());
        if let Some(e) = self.edit.as_ref().filter(|e| e.on != what.active_sheet) {
            Arc::make_mut(&mut what).active_sheet = e.on;
        }
        let kept = crate::pane::Office::new(ext, self.whole, move || {
            let what = words.as_ref().map_or_else(|| what.clone(), |typed| data::with_words(&what, typed));
            gridcraft_engine::io::save_bytes(&what, &format!("a.{ext}")).map_err(|e| e.to_string())
        });
        *self.kept.borrow_mut() = Some((wb.clone(), typed, kept.clone()));
        Some(kept)
    }

    /// The table or the workbook as it stands, what is being written in it
    /// too, for its export.
    pub(crate) fn for_export(&self, cx: &App) -> Option<crate::export::Source> {
        use crate::export::Source;
        let typed = self.typed(cx);
        Some(match &self.data {
            Data::Text(d) => Source::Table { shown: Box::new(on_paper::Shown::of(d, typed)), path: self.path.clone() },
            Data::Book(b) => {
                let g = self.sel.ranges.last().copied()?;
                let chosen = gridcraft_core::RangeRef::new(gridcraft_core::CellRef::new(g.r0, g.c0), gridcraft_core::CellRef::new(g.r1, g.c1));
                Source::Book { wb: b.wb().clone(), typed, chosen, path: self.path.clone(), whole: self.draft(cx)? }
            }
        })
    }

    /// What is here was read from a draft: it is still to be saved, over the
    /// file as it was at `base`. `whole` is whether the draft had all of it.
    pub(crate) fn restored(&mut self, base: Option<std::time::SystemTime>, whole: bool, cx: &mut Context<Self>) {
        self.whole &= whole;
        if let Data::Book(b) = &mut self.data {
            if let Some(d) = b.session.active_mut() {
                d.saved = Arc::new((*d.wb).clone());
            }
        }
        self.mtime = base;
        self.after(cx);
    }

    // -- saving

    /// Written to its file. What went wrong, when something did.
    pub fn save(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if !self.writes() {
            cx.emit(SheetEvent::SaveAs);
            return Err(String::new());
        }
        let path = self.path.clone();
        self.write_to(&path, cx)?;
        match &mut self.data {
            Data::Text(d) => d.table.mark_saved(),
            Data::Book(b) => {
                if let Some(d) = b.session.active_mut() {
                    d.saved = d.wb.clone();
                }
            }
        }
        self.mtime = std::fs::metadata(&self.path).ok().and_then(|m| m.modified().ok());
        self.after(cx);
        Ok(())
    }

    /// Whether its file can be written over: a kind that is written, and
    /// a Parquet file only with all of it here.
    pub fn writes(&self) -> bool {
        self.writes && self.whole
    }

    /// Written to another path, which is its file from now on.
    pub fn save_as(&mut self, to: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        let ext = to.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let same = data::is_book(&ext) == self.data.book().is_some();
        if opens(&ext) != Some(true) || !same {
            // Another kind of file: a copy, and this one stays what it is.
            return self.write_to(to, cx);
        }
        let mut turned = false;
        let mut shape = None;
        if let Some(d) = self.data.text_mut() {
            let was = self.path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            turned = was != ext;
            if turned && ext != "parquet" {
                d.table.set_sep(if ext == "csv" { ',' } else { '\t' });
                shape = d.shape.take();
            }
        }
        // The new file has all that is here, whatever the old one had more.
        let was = (std::mem::replace(&mut self.path, to.to_path_buf()), std::mem::replace(&mut self.writes, true), std::mem::replace(&mut self.whole, true));
        let saved = self.save(cx);
        if saved.is_err() {
            (self.path, self.writes, self.whole) = was;
            if let (Some(d), Some(shape)) = (self.data.text_mut(), shape) {
                d.shape = Some(shape);
            }
        } else if turned && ext == "parquet" {
            // Its columns have types from here on, and names.
            if let Ok(Read::Table(table, coding, shape, text)) = data::read(to, None) {
                match self.data.text_mut() {
                    Some(d) if d.head == 1 => {
                        d.table.rooted();
                        (d.shape, d.coding) = (shape, coding);
                        d.wide.clear();
                        d.measure(None);
                        d.look_again();
                        self.after(cx);
                    }
                    _ => self.reload(Read::Table(table, coding, shape, text), cx),
                }
            }
        }
        saved
    }

    /// The table as the extension of `to` has it, written in place, so the
    /// file keeps its permissions and what else the system keeps of it.
    fn write_to(&mut self, to: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        use file_core::table::export::{self, As};
        let ext = to.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let name = to.to_string_lossy().to_string();
        let other = |how: As, data: &Data| -> Vec<u8> {
            let head = data.text().is_some_and(|d| d.head > 0);
            let n = data.filled();
            match data {
                Data::Text(d) => {
                    let rows: Vec<u32> = (0..d.table.rows() as u32).collect();
                    export::write(&d.table, &rows, &(0..n.1 as usize).collect::<Vec<_>>(), head, how).into_bytes()
                }
                Data::Book(b) => {
                    let cells = data::BookCells(b.wb().clone(), b.ix(), n.0, n.1);
                    export::write(&cells, &(0..n.0).collect::<Vec<_>>(), &(0..n.1 as usize).collect::<Vec<_>>(), true, how).into_bytes()
                }
            }
        };
        let mut said = None;
        // Where a workbook opens again.
        let at = self.sel.active;
        if let Some(b) = self.data.book_mut() {
            let _ = b.run("selection.set", serde_json::json!({ "cell": gridcraft_core::CellRef::new(at.0, at.1).a1() }));
        }
        self.panes_sync();
        self.panes_keep();
        let bytes: Vec<u8> = match (ext.as_str(), &mut self.data) {
            ("md" | "markdown" | "qmd", data) => other(As::Markdown, data),
            ("html" | "htm", data) => other(As::Html, data),
            ("json", data) => other(As::Json, data),
            ("tex", data) => other(As::Latex, data),
            ("xlsx" | "xlsm" | "xltx" | "xltm", Data::Text(d)) => {
                let wb = data::as_book(&d.table, d.head, &name)?;
                gridcraft_engine::io::save_bytes(&wb, &name).map_err(|e| e.to_string())?
            }
            ("xlsx" | "xlsm" | "xltx" | "xltm", Data::Book(b)) => {


                gridcraft_engine::io::save_bytes(b.wb(), &name).map_err(|e| e.to_string())?
            }
            ("parquet", Data::Text(d)) => {
                let (bytes, words) = d.as_parquet()?;
                said = words;
                bytes
            }
            ("parquet", Data::Book(_)) => {
                let text = String::from_utf8(other(As::Csv, &self.data)).map_err(|e| e.to_string())?;
                file_core::parquet_file::write(&file_core::table::Table::new(text, ','), true, None)?.0
            }
            ("csv", Data::Book(_)) => other(As::Csv, &self.data),
            ("tsv" | "tab", Data::Book(_)) => other(As::Tsv, &self.data),
            (ext, Data::Text(d)) if matches!(ext, "csv" | "tsv" | "tab" | "txt") => {
                let same = to == self.path || ext == "txt";
                if same {
                    let (bytes, coding) = d.coding.write(&d.table.text());
                    if coding.name() != d.coding.name() {
                        said = Some(tf("This file is written in UTF-8 now: {was} does not have all of its letters.", &[("was", &d.coding.name())]));
                        // Its words are what they were, and only the foot has it to say.
                        d.coding = coding;
                    }
                    bytes
                } else {
                    other(if ext == "csv" { As::Csv } else { As::Tsv }, &self.data)
                }
            }
            _ => return Err(tf("a table is not written as .{ext}", &[("ext", &ext)])),
        };
        std::fs::write(to, &bytes).map_err(|e| e.to_string())?;
        if let Some(words) = said {
            self.tell(words, cx);
        }
        let less = self.data.book().is_some_and(|b| b.wb().sheets.iter().any(|s| gridcraft_xlsx::left_behind(s)));
        if less && !std::mem::replace(&mut self.said_less, true) {
            self.say(t("A copied sheet does not have the controls and embedded objects of the first one."), cx);
        }
        Ok(())
    }

    // -- where things are

    fn geo(&self) -> Rc<Geo> {
        let key = (self.data.key(), self.zoom.to_bits(), self.size.map(|(c, l, s)| (c, l, s.to_bits())));
        if let Some((k, geo)) = &*self.geo.borrow() {
            if *k == key {
                return geo.clone();
            }
        }
        let n = self.data.dims();
        let sized = |map: &std::collections::BTreeMap<u32, gridcraft_model::LineInfo>, col: bool| match self.size {
            Some((c, line, size)) if c == col => {
                let mut map = map.clone();
                map.entry(line).or_default().size = Some(size);
                map
            }
            _ => map.clone(),
        };
        let k = self.zoom as f64 * PX;
        let (rows, cols, filed, held) = match &self.data {
            Data::Text(d) => (LineIndex::new(&sized(&Default::default(), false), data::ROW_PT, n.0.max(1)), LineIndex::new(&sized(&d.cols, true), data::COL_PT, n.1.max(1)), None, (d.head.min(n.0), 0)),
            Data::Book(b) => {
                let s = b.sheet();
                let shown = |map: &std::collections::BTreeMap<u32, gridcraft_model::LineInfo>, how: fn(f32) -> f32| map.iter().map(|(n, i)| (*n, gridcraft_model::LineInfo { size: i.size.map(how), ..i.clone() })).collect();
                let tall = |h: f32| h * fit::DOT;
                let rows = LineIndex::new(&sized(&shown(&s.rows, tall), false), tall(s.default_row_height), n.0);
                let cols = LineIndex::new(&sized(&shown(&s.cols, fit::shown), true), fit::shown(s.default_col_width), n.1);
                // On its leaves nothing is held still.
                (rows, cols, Some(LineIndex::new(&s.cols, s.default_col_width, n.1)), s.freeze.filter(|_| !self.paging()).unwrap_or((0, 0)))
            }
        };
        let digits = match &self.data {
            Data::Text(d) => d.table.rows().to_string().len(),
            Data::Book(_) => n.0.to_string().len(),
        };
        let heads = self.data.book().is_none_or(|b| b.sheet().show_headings);
        let rule = if self.ruled() { leaves::RULE } else { 0. };
        let gut = self.data.book().map_or((0., 0.), |b| (gutter::room(&b.sheet().rows) + rule, gutter::room(&b.sheet().cols) + rule));
        let geo = Rc::new(Geo { rule, rows, cols, filed, n, held: (held.0.min(n.0), held.1.min(n.1)), k, num_w: gut.0 + if heads { (digits as f32 * 7. + 22.).max(44.) } else { 0. }, head_h: gut.1 + if heads { HEAD_H } else { 0. }, gut });
        *self.geo.borrow_mut() = Some((key, geo.clone()));
        geo
    }

    /// The room the cells have, beside the heads.
    fn room(&self, geo: &Geo) -> (f64, f64) {
        let b = self.frame.get();
        ((f32::from(b.size.width) - geo.num_w).max(0.) as f64, (f32::from(b.size.height) - geo.head_h).max(0.) as f64)
    }

    /// The farthest place the grid goes to.
    fn most(&self, geo: &Geo) -> (f64, f64) {
        (self.reach_of(geo, true).1, self.reach_of(geo, false).1)
    }

    fn scroll_to(&self, x: f64, y: f64) {
        let geo = self.geo();
        let (across, down) = (self.reach_of(&geo, true), self.reach_of(&geo, false));
        self.at.set((x.clamp(across.0, across.1), y.clamp(down.0, down.1)));
    }

    /// A workbook's grid goes on as it is scrolled to its end.
    fn grow(&mut self) {
        let geo = self.geo();
        let (most, at) = (self.most(&geo), self.at.get());
        if let Some(b) = self.data.book_mut() {
            let was = b.grown;
            if at.1 + 400. > most.1 {
                b.grown.0 = (b.grown.0 + 200).min(gridcraft_core::MAX_ROWS);
            }
            if at.0 + 300. > most.0 {
                b.grown.1 = (b.grown.1 + 13).min(gridcraft_core::MAX_COLS);
            }
            if was != b.grown {
                b.turn += 1;
            }
        }
    }

    /// Where a cell stands in the drawing, from its top left.
    fn cell_box(&self, geo: &Geo, r: u32, c: u32) -> Bounds<Pixels> {
        let merged = self.data.book().and_then(|b| b.sheet().merge_at(gridcraft_core::CellRef::new(r, c)));
        // Merged cells stand where the first of them does.
        let (r0, c0, r1, c1) = merged.map_or((r, c, r, c), |m| (m.start.row, m.start.col, m.end.row, m.end.col));
        let (x, y) = (geo.x(c0) - self.off_of(geo, true, c0), geo.y(r0) - self.off_of(geo, false, r0));
        let (w, h) = (geo.x(c1 + 1) - geo.x(c0), geo.y(r1 + 1) - geo.y(r0));
        Bounds::new(point(px(geo.num_w + x as f32), px(geo.head_h + y as f32)), size(px(w as f32), px(h as f32)))
    }

    fn hit_at(&self, p: Point<Pixels>) -> Hit {
        let (geo, b) = (self.geo(), self.frame.get());
        if !b.contains(&p) || geo.n.0 == 0 || geo.n.1 == 0 {
            return Hit::None;
        }
        let (x, y) = ((f32::from(p.x - b.left()) - geo.num_w) as f64, (f32::from(p.y - b.top()) - geo.head_h) as f64);
        if let Some(m) = self.margin_at(&geo, f32::from(p.x - b.left()), f32::from(p.y - b.top())) {
            return Hit::Margin(m);
        }
        if let Some((x, y)) = self.bar_at(&geo, x, y) {
            return Hit::Bars(x, y);
        }
        let ((gx, off_x, on_x), (gy, off_y, on_y)) = (self.place_under(&geo, true, x), self.place_under(&geo, false, y));
        if x >= 0. && y >= 0. && !(on_x && on_y) {
            return self.end_at(&geo, x, y).map_or(Hit::Gutter, Hit::End);
        }
        // What stands over the cells is told by where the pane in hand has it.
        let real = p;
        let p = point(p.x + px((off_x - self.off_of(&geo, true, geo.col_at(gx))) as f32), p.y + px((off_y - self.off_of(&geo, false, geo.row_at(gy))) as f32));
        const GRIP: f64 = 4.;
        if f32::from(real.x - b.left()) < geo.gut.0 || f32::from(real.y - b.top()) < geo.gut.1 {
            return self.gutter_at(real).map_or(Hit::Gutter, Hit::Outline);
        }
        if x < 0. && y < 0. {
            return Hit::Corner;
        }
        // An edge is taken from a little on either side of it. Hidden lines
        // have no width, so the edge found is the last one's that stands
        // there.
        let edge = |pos: f64, at: u32, start: &dyn Fn(u32) -> f64, n: u32| -> Option<u32> {
            if start(at + 1) - pos <= GRIP && at < n {
                Some(at)
            } else if pos - start(at) <= GRIP && at > 0 {
                Some(at - 1)
            } else {
                None
            }
        };
        if y < 0. {
            if gx > geo.x(geo.n.1) + GRIP {
                return Hit::None;
            }
            let c = geo.col_at(gx);
            return edge(gx, c, &|c| geo.x(c), geo.n.1).map_or(Hit::Col(c), Hit::ColEdge);
        }
        if x < 0. {
            if gy > geo.y(geo.n.0) + GRIP {
                return Hit::None;
            }
            let r = geo.row_at(gy);
            let grips = self.data.book().is_some();
            return edge(gy, r, &|r| geo.y(r), geo.n.0).filter(|_| grips).map_or(Hit::Row(r), Hit::RowEdge);
        }
        if self.controls.making.is_some() {
            return Hit::Draw;
        }
        if let Some(hit) = self.object_at(&geo, p - b.origin) {
            return hit;
        }
        if let Some(b) = self.break_at(&geo, gx, gy) {
            return Hit::Break(b);
        }
        if self.list_box(&geo).is_some_and(|l| l.contains(&(p - b.origin))) {
            return Hit::List;
        }
        if let Some(h) = self.handle_box(&geo) {
            // It is taken from a little around it, but for the button of a filter beside it.
            let h = Bounds::new(h.origin + b.origin, h.size);
            if h.contains(&p) || !button_at(self, &geo, gx, gy) && h.dilate(px(3.)).contains(&p) {
                return Hit::Fill;
            }
        }
        let edge = !button_at(self, &geo, gx, gy) && self.on_frame(&geo, p - b.origin);
        if gx >= geo.x(geo.n.1) || gy >= geo.y(geo.n.0) {
            return Hit::None;
        }
        let (r, c) = (geo.row_at(gy), geo.col_at(gx));
        if self.data.book().is_some_and(|b| b.box_at(gridcraft_core::CellRef::new(r, c)).is_some()) && paint::tick_box(self.cell_box(&geo, r, c), geo.k as f32).dilate(px(2.)).contains(&(p - b.origin)) {
            return Hit::Tick(r, c);
        }
        if let Some(b) = self.data.book().filter(|b| b.fold_at(gridcraft_core::CellRef::new(r, c)).is_some()) {
            let indent = b.style_of(gridcraft_core::CellRef::new(r, c)).align.indent as f32 * 6.75;
            if paint::fold_box(self.cell_box(&geo, r, c), indent, geo.k as f32).dilate(px(2.)).contains(&(p - self.frame.get().origin)) {
                return Hit::Fold(r, c);
            }
        }
        if self.drops(r, c) && geo.x(c + 1) - gx < 20. * self.zoom.min(1.) as f64 {
            return Hit::Filter(r, c);
        }
        if edge { Hit::Edge(r, c) } else { Hit::Cell(r, c) }
    }

    /// Whether a point is on the frame round the block chosen, where that can be carried.
    fn on_frame(&self, geo: &Geo, p: Point<Pixels>) -> bool {
        // A little to each side, and less of a small cell, which is mostly pressed to be chosen.
        const NEAR: Pixels = px(3.);
        if self.sel.ranges.len() != 1 || self.edit.is_some() || self.object.is_some() || self.data.book().is_some_and(|b| b.session.format_painter.is_some()) {
            return false;
        }
        let Some(g) = self.sel.last().within(geo.n).filter(|_| !self.sel.last().rows() && !self.sel.last().cols()) else { return false };
        let (a, z) = (self.cell_box(geo, g.r0, g.c0), self.cell_box(geo, g.r1, g.c1));
        let all = Bounds::from_corners(a.origin, z.bottom_right());
        // What has gone under the rows and columns that stay is not there to be taken.
        let held = geo.held_px();
        let under = (p.y < px(geo.head_h + held.1 as f32) && g.r0 >= geo.held.0) || (p.x < px(geo.num_w + held.0 as f32) && g.c0 >= geo.held.1);
        let near = NEAR.min(all.size.height / 6.);
        !under && all.dilate(near).contains(&p) && !all.dilate(-near).contains(&p)
    }

    /// Whether a column or a row is chosen whole.
    fn held_whole(&self, col: bool, line: u32) -> bool {
        self.sel.ranges.iter().any(|g| if col { g.cols() && !g.rows() && (g.c0..=g.c1).contains(&line) } else { g.rows() && !g.cols() && (g.r0..=g.r1).contains(&line) })
    }

    /// Whether a cell has the button that drops its column's filter: the
    /// columns' names of a text's table, and where a workbook has one.
    fn drops(&self, r: u32, c: u32) -> bool {
        match &self.data {
            Data::Text(d) => d.head > 0 && r + 1 == d.head,
            Data::Book(b) => b.sheet().has_filter_button(gridcraft_core::CellRef::new(r, c)),
        }
    }

    /// The small square at the end of what is chosen, which fills.
    fn handle_box(&self, geo: &Geo) -> Option<Bounds<Pixels>> {
        if self.sel.ranges.len() != 1 || self.edit.is_some() || self.object.is_some() || geo.n.0 == 0 {
            return None;
        }
        let g = self.sel.last();
        if g.rows() || g.cols() {
            return None;
        }
        let g = g.within(geo.n)?;
        let b = self.cell_box(geo, g.r1, g.c1);
        let end = point(b.right(), b.bottom());
        let held = geo.held_px();
        let seen = (g.r1 < geo.held.0 || f32::from(end.y) as f64 > held.1 + geo.head_h as f64) && (g.c1 < geo.held.1 || f32::from(end.x) as f64 > held.0 + geo.num_w as f64);
        seen.then(|| Bounds::new(point(end.x - px(4.), end.y - px(4.)), size(px(7.), px(7.))))
    }

    /// The button beside a cell that takes one of a list.
    fn list_box(&self, geo: &Geo) -> Option<Bounds<Pixels>> {
        let (r, c) = self.sel.active;
        let b = self.data.book().filter(|_| self.edit.is_none() && self.object.is_none())?;
        let rule = |v: &gridcraft_model::Validation| v.kind == gridcraft_model::ValidationKind::List && v.in_cell_dropdown && v.ranges.iter().any(|g| g.contains(gridcraft_core::CellRef::new(r, c)));
        b.sheet().validations.iter().any(rule).then(|| {
            let b = self.cell_box(geo, r, c);
            let s = px(18.);
            Bounds::new(point(b.right() + px(5.), b.top() + (b.size.height - s) / 2.), size(s, s))
        })
    }

    // -- choosing

    pub(crate) fn select(&mut self, r: u32, c: u32, cx: &mut Context<Self>) {
        self.choose(r, c, cx);
        self.reveal(self.sel.active);
    }

    /// A cell chosen, and the view left where it is.
    fn choose(&mut self, r: u32, c: u32, cx: &mut Context<Self>) {
        self.sel = Sel::at(r, c);
        self.keep_inside();
        self.extend(self.sel.active.0, self.sel.active.1, cx);
        self.side_again();
        cx.notify();
    }

    /// The block in hand taken to a cell.
    fn extend(&mut self, r: u32, c: u32, cx: &mut Context<Self>) {
        let was = self.sel.last();
        self.sel.head = (r, c);
        let mut g = Rg::of(self.sel.anchor, (r, c));
        if was.rows() {
            (g.c0, g.c1) = (0, ALL);
        }
        if was.cols() {
            (g.r0, g.r1) = (0, ALL);
        }
        let g = self.whole(g);
        if let Some(last) = self.sel.ranges.last_mut() {
            *last = g;
        }
        cx.notify();
    }

    /// A block with the merged cells it touches taken whole.
    fn whole(&self, g: Rg) -> Rg {
        let Some(b) = self.data.book().filter(|_| !g.rows() && !g.cols()) else { return g };
        let mut s = gridcraft_engine::Selection::range(gridcraft_core::RangeRef::new(gridcraft_core::CellRef::new(g.r0, g.c0), gridcraft_core::CellRef::new(g.r1, g.c1)));
        s.expand_merges(b.sheet());
        let e = s.current();
        Rg { r0: e.start.row, c0: e.start.col, r1: e.end.row, c1: e.end.col }
    }

    /// Whether what is chosen is one cell, merged ones being one.
    fn single(&self) -> bool {
        self.sel.ranges.len() == 1 && self.sel.last() == self.whole(Rg::of(self.sel.active, self.sel.active))
    }

    /// A whole column or row, or with `add` one more of them.
    fn select_line(&mut self, col: bool, line: u32, add: bool, cx: &mut Context<Self>) {
        let g = if col { Rg { r0: 0, r1: ALL, c0: line, c1: line } } else { Rg { r0: line, r1: line, c0: 0, c1: ALL } };
        let geo = self.geo();
        // The first cell of it in sight.
        let first = |col: bool| geo.line_at(col, self.place_under(&geo, col, self.span(&geo, col).0 + 1.).0);
        let at = if col { (first(false), line) } else { (line, first(true)) };
        let mut ranges = if add { std::mem::take(&mut self.sel.ranges) } else { Vec::new() };
        if add {
            if let Some(ix) = ranges.iter().position(|r| *r == g) {
                ranges.remove(ix);
                if !ranges.is_empty() {
                    self.sel.ranges = ranges;
                    cx.notify();
                    return;
                }
            }
        }
        ranges.push(g);
        self.sel = Sel { active: at, anchor: at, head: at, ranges };
        self.side_again();
        cx.notify();
    }

    /// ⌘A: the filled cells the chosen one stands among, and from those the whole sheet, as Excel has it. A text is one table, and all of it is taken at once.
    fn select_more(&mut self, cx: &mut Context<Self>) {
        let around = self.data.book().and_then(|b| {
            let r = gridcraft_engine::selection::current_region(b.sheet(), gridcraft_core::CellRef::new(self.sel.active.0, self.sel.active.1));
            (!r.is_single()).then(|| self.whole(Rg { r0: r.start.row, c0: r.start.col, r1: r.end.row, c1: r.end.col }))
        });
        let all = Rg { r0: 0, c0: 0, r1: ALL, c1: ALL };
        match around.filter(|g| self.sel.ranges != [*g] && self.sel.ranges != [all]) {
            Some(g) => {
                self.sel = Sel { active: self.sel.active, anchor: (g.r0, g.c0), head: (g.r1, g.c1), ranges: vec![g] };
                cx.notify();
            }
            None => self.select_all(cx),
        }
    }

    /// The next cell of several chosen, for Return and Tab: down each column or along each row of a block, then the next block, and from the last to the first again. None where one cell is chosen.
    fn next_in(&self, by: i64, across: bool) -> Option<(u32, u32)> {
        if self.single() {
            return None;
        }
        let geo = self.geo();
        let blocks: Vec<Rg> = self.sel.ranges.iter().filter_map(|g| g.within(geo.n)).collect();
        let shows = |r: u32, c: u32| {
            geo.x(c + 1) > geo.x(c) && geo.y(r + 1) > geo.y(r) && self.data.book().and_then(|b| b.sheet().merge_at(gridcraft_core::CellRef::new(r, c))).is_none_or(|m| (m.start.row, m.start.col) == (r, c))
        };
        next_of(&blocks, self.sel.active, by, across, shows)
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        let at = self.sel.active;
        self.sel.ranges = vec![Rg { r0: 0, c0: 0, r1: ALL, c1: ALL }];
        self.sel.anchor = (0, 0);
        self.sel.head = at;
        cx.notify();
    }

    /// The rows chosen, in order, and the columns.
    fn lines(&self, col: bool) -> Vec<u32> {
        let n = self.data.dims();
        // Rows a filter keeps out are not among those chosen: what is done to the rows is done to the ones in sight.
        let mut out: Vec<u32> = self.sel.ranges.iter().filter_map(|g| g.within(n)).flat_map(|g| if col { g.c0..=g.c1 } else { g.r0..=g.r1 }).filter(|l| col || !self.kept_out(*l)).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Whether a filter of a workbook keeps a row out. A text's grid has none of those rows.
    fn kept_out(&self, r: u32) -> bool {
        self.data.book().is_some_and(|b| b.sheet().is_row_filtered(r))
    }

    /// The nearest row that shows, this one or one after it, else one before.
    fn shown_row(&self, r: u32) -> u32 {
        let geo = self.geo();
        let shows = |r: &u32| geo.y(r + 1) > geo.y(*r);
        (r..geo.n.0).find(shows).or_else(|| (0..r).rev().find(shows)).unwrap_or(r)
    }

    /// Every chosen block, held to the cells with anything in them.
    fn blocks(&self) -> Vec<Rg> {
        let n = self.data.filled();
        self.sel.ranges.iter().filter_map(|g| g.within(if g.rows() || g.cols() { n } else { self.data.dims() })).collect()
    }

    /// A line of no size is passed over.
    fn step_line(&self, geo: &Geo, from: u32, by: i64, col: bool) -> u32 {
        let n = if col { geo.n.1 } else { geo.n.0 } as i64;
        let wide = |i: i64| if col { geo.x(i as u32 + 1) > geo.x(i as u32) } else { geo.y(i as u32 + 1) > geo.y(i as u32) };
        let (mut at, dir) = (from as i64, by.signum());
        for _ in 0..by.abs() {
            let mut to = at + dir;
            while to >= 0 && to < n && !wide(to) {
                to += dir;
            }
            if to < 0 || to >= n {
                break;
            }
            at = to;
        }
        at as u32
    }

    /// The choice moved by rows and columns. With `extend` the far corner
    /// moves and the block grows; with `edge` it goes to the end of the
    /// cells that are filled together.
    fn step(&mut self, rows: i64, cols: i64, extend: bool, edge: bool, cx: &mut Context<Self>) {
        let geo = self.geo();
        if geo.n.0 == 0 || geo.n.1 == 0 {
            return;
        }
        let from = if extend { self.sel.head } else { self.sel.active };
        let mut to = if edge { self.edge(from, rows, cols) } else { (self.step_line(&geo, from.0, rows, false), self.step_line(&geo, from.1, cols, true)) };
        // Out of merged cells, not into the middle of them.
        if let (Some(b), false) = (self.data.book(), edge) {
            let at = |p: (u32, u32)| b.sheet().merge_at(gridcraft_core::CellRef::new(p.0, p.1));
            if let Some(m) = at(from) {
                if m.contains(gridcraft_core::CellRef::new(to.0, to.1)) {
                    to = (if rows > 0 { m.end.row + 1 } else { to.0 }, if cols > 0 { m.end.col + 1 } else { to.1 });
                }
            }
            if let Some(m) = at(to).filter(|_| !extend) {
                to = (m.start.row, m.start.col);
            }
        }
        // Past the end of a workbook's grid there is more of it.
        if let Some(b) = self.data.book_mut() {
            if to.0 + 2 >= geo.n.0 && rows > 0 {
                b.grown.0 += 40;
                b.turn += 1;
            }
            if to.1 + 2 >= geo.n.1 && cols > 0 {
                b.grown.1 += 4;
                b.turn += 1;
            }
        }
        if extend {
            self.extend(to.0, to.1, cx);
            self.reveal(to);
        } else {
            self.select(to.0, to.1, cx);
        }
    }

    fn edge(&self, from: (u32, u32), rows: i64, cols: i64) -> (u32, u32) {
        if let Some(b) = self.data.book() {
            let used = b.used();
            let to = gridcraft_engine::selection::jump(b.sheet(), gridcraft_core::CellRef::new(from.0, from.1), rows, cols);
            // With nothing on the way it would be the last of a million.
            return (if rows > 0 { to.row.min(used.0.max(from.0 + 1).saturating_sub(1).max(from.0)) } else { to.row }, if cols > 0 { to.col.min(used.1.max(from.1 + 1).saturating_sub(1).max(from.1)) } else { to.col });
        }
        let n = self.data.dims();
        let (mut r, mut c) = (from.0 as i64, from.1 as i64);
        let inside = |r: i64, c: i64| r >= 0 && c >= 0 && r < n.0 as i64 && c < n.1 as i64;
        let full = |r: i64, c: i64| self.data.is_filled(r as u32, c as u32);
        if !inside(r + rows, c + cols) {
            return from;
        }
        // From inside a run to its end; from its end, or from an empty
        // cell, to where the next begins.
        let run = full(r, c) && full(r + rows, c + cols);
        loop {
            let (nr, nc) = (r + rows, c + cols);
            if !inside(nr, nc) || (run && !full(nr, nc)) {
                break;
            }
            (r, c) = (nr, nc);
            if !run && full(r, c) {
                break;
            }
        }
        (r as u32, c as u32)
    }

    /// A cell brought into view, with no more of a move than it takes.
    fn reveal(&self, (r, c): (u32, u32)) {
        let geo = self.geo();
        let room = self.room(&geo);
        if room.0 <= 0. || room.1 <= 0. {
            return;
        }
        let fit = |col: bool, line: u32, at: f64| {
            let (from, to) = self.span(&geo, col);
            // On a leaf a line stands farther on.
            let more = at - self.off_of(&geo, col, line);
            let (start, end) = (geo.line(col, line) + more, geo.line(col, line + 1) + more);
            let to_ = if start - at < from { start - from } else if end - at > to { (end - to).min(start - from) } else { at };
            to_.max(self.reach_of(&geo, col).0)
        };
        let (mut x, mut y) = self.at.get();
        if c >= geo.held.1 {
            x = fit(true, c, x);
        }
        if r >= geo.held.0 {
            y = fit(false, r, y);
        }
        self.at.set((x, y));
    }

    /// The view gone to a place jumped to: a match, a comment, a cell named (`sight.rs`). Rows and columns that stay in view are in sight wherever the rest is.
    fn look_at(&self, (r, c): (u32, u32)) {
        let geo = self.geo();
        let (across, down, at) = (self.span(&geo, true), self.span(&geo, false), self.at.get());
        if across.1 <= across.0 || down.1 <= down.0 {
            return;
        }
        let (mx, my) = (at.0 - self.off_of(&geo, true, c) - across.0, at.1 - self.off_of(&geo, false, r) - down.0);
        let y = (r >= geo.held.0).then(|| crate::sight::jump(geo.y(r) + my, geo.y(r + 1) + my, at.1, down.1 - down.0)).flatten();
        // Across, what is in sight at all is well in sight.
        let (left, right) = (geo.x(c) + mx, geo.x(c + 1) + mx);
        let x = (c >= geo.held.1 && (left < at.0 || right > at.0 + across.1 - across.0)).then(|| crate::sight::jump(left, right, at.0, across.1 - across.0)).flatten();
        self.scroll_to(x.unwrap_or(at.0), y.unwrap_or(at.1));
        self.reveal((r, c));
    }

    /// Whether any of what is chosen is in sight.
    fn chosen_seen(&self) -> bool {
        let geo = self.geo();
        let at = self.at.get();
        let seen = |col: bool, a: u32, z: u32, held: u32| {
            let ((from, to), at) = (self.span(&geo, col), if col { at.0 } else { at.1 });
            a < held || crate::sight::seen(geo.line(col, a) + at - self.off_of(&geo, col, a) - from, geo.line(col, z + 1) + at - self.off_of(&geo, col, z) - from, at, to - from)
        };
        self.sel.ranges.iter().filter_map(|g| g.within(geo.n)).any(|g| seen(false, g.r0, g.r1, geo.held.0) && seen(true, g.c0, g.c1, geo.held.1))
    }

    // -- the pointer

    fn press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The field keeps the keyboard.
        window.prevent_default();
        if self.refer_press(e, window, cx) {
            return;
        }
        self.close_pop(cx);
        self.equation_shut(window, cx);
        self.link_down = None;
        self.end_done(false, window, cx);
        self.take_pane(e.position);
        let add = e.modifiers.secondary(cx);
        // With ⌘ a form control is chosen, and not pressed.
        self.controls.reach = add;
        let hit = self.hit_at(e.position);
        // Without a key held, and once: with one, or twice, it is the cell under it that is meant.
        let hit = match hit {
            Hit::Edge(r, c) if e.modifiers.shift || add || e.click_count >= 2 => Hit::Cell(r, c),
            hit => hit,
        };
        // Merged cells are the first of them: the others hold nothing.
        let hit = match hit {
            Hit::Cell(r, c) => self.data.book().and_then(|b| b.sheet().merge_at(gridcraft_core::CellRef::new(r, c))).map_or(hit, |m| Hit::Cell(m.start.row, m.start.col)),
            hit => hit,
        };
        if self.edit.is_some() {
            // Any part of a cell names it, and a column's or a row's name all of it. With ⇧ the block goes on from where it began.
            let to = match hit {
                Hit::Cell(r, c) | Hit::Filter(r, c) | Hit::Tick(r, c) => Some(((r, c), (r, c))),
                Hit::Col(c) => Some(((0, c), (ALL, c))),
                Hit::Row(r) => Some(((r, 0), (r, ALL))),
                _ => None,
            };
            if let Some((mut from, to)) = to {
                if let Some((_, first, _)) = self.edit.as_ref().and_then(|e| e.pointed.clone()).filter(|_| e.modifiers.shift) {
                    from = first;
                }
                if self.point_at(from, to, window, cx) {
                    self.grab = (to.0 != ALL && to.1 != ALL).then_some(Grab::Point(from.0, from.1));
                    return;
                }
            }
            let away = self.away();
            if !self.commit(None, window, cx) || away {
                // From another sheet it is the formula's own that shows again, and the press was for this one.
                return;
            }
        }
        self.words_done(false, window, cx);
        window.focus(&self.focus_handle(cx), cx);
        self.tab_from = None;
        if hit == Hit::Draw {
            self.pointer = Some(e.position);
            self.grab = self.draw_begin(e.position, cx);
            return;
        }
        if let Hit::Object(_) | Hit::Hand(_) = hit {
            let hand = if let Hit::Hand(h) = hit { Some(h) } else { None };
            let Some(it) = (if let Hit::Object(o) = hit { Some(o) } else { self.object }) else { return };
            // With ⇧ or ⌘ one is chosen beside those that are, or let go of.
            if let (Hit::Object(it), true) = (hit, self.object.is_some() && (e.modifiers.shift || add)) {
                if it.what != objects::What::Slicer {
                    return self.choose_beside(it, cx);
                }
            }
            // On a title of a chart that is chosen it is the title's, and two are at once.
            let title = self.title_at(it, e.position, window, cx).filter(|_| hand.is_none() && (self.object == Some(it) || e.click_count >= 2));
            if !self.chosen_objects().contains(&it) {
                self.choose_object(Some(it), cx);
            } else if self.object != Some(it) {
                // Pressed among several it is the one the others go with.
                self.also.retain(|o| *o != it);
                self.also.extend(self.object.replace(it));
                self.follow();
            }
            if hand == Some(8) {
                self.turn_from = self.turn_of(it).angle;
            }
            if let Some(touch) = self.slicer_touch(it, e.position).filter(|_| hand.is_none()) {
                self.grab = self.slicer_press(it, touch, e, cx);
                return;
            }
            if hand.is_none() && self.thing_pressed(it, e.position, e.click_count, window, cx) {
                return;
            }
            if let Some(title) = title.filter(|_| e.click_count >= 2) {
                return self.write_title(it, title, window, cx);
            }
            if e.click_count >= 2 && hand.is_none() {
                let part = self.part_at(it, e.position).unwrap_or(it);
                return self.write_in(part, window, cx);
            }
            self.title_down = title.map(|title| (it, title, e.position));
            if let Some(was) = self.place_of(&self.geo(), it) {
                self.grab = Some(Grab::Object { it, from: (e.position.x.into(), e.position.y.into()), was, hand });
            }
            return;
        }
        self.choose_object(None, cx);
        match hit {
            Hit::Tick(r, c) => {
                self.sel = Sel::at(r, c);
                self.run("cell.toggleCheckbox", serde_json::json!({}), cx);
            }
            Hit::Fold(r, c) => {
                self.sel = Sel::at(r, c);
                self.fold_at((r, c), cx);
            }
            Hit::List => {
                let at = gridcraft_core::CellRef::new(self.sel.active.0, self.sel.active.1);
                let now = self.data.says(at.row, at.col);
                let rows = self.data.book().map(|b| b.offers(at)).unwrap_or_default();
                let rows = rows.into_iter().map(|w| crate::menu::Entry::Choice { id: format!("take-{w}").into(), icon: "icons/tag.svg", chosen: w == now, label: w.into(), picture: false }).collect();
                let b = self.cell_box(&self.geo(), at.row, at.col);
                self.menus.show_under("sheet", Bounds::new(b.origin + self.frame.get().origin, b.size), rows);
            }
            Hit::Cell(r, c) => {
                if e.click_count >= 2 && self.pivot_twice((r, c), cx) {
                    return;
                }
                if e.click_count >= 2 {
                    self.open(Place::Cell, window, cx);
                    self.caret_to(e.position, window, cx);
                    return;
                }
                if e.modifiers.shift {
                    self.extend(r, c, cx);
                } else if add && self.link_at((r, c)).is_some() {
                    self.sel = Sel::at(r, c);
                    self.follow_link((r, c), cx);
                    return cx.notify();
                } else if add {
                    self.sel.active = (r, c);
                    self.sel.anchor = (r, c);
                    self.sel.head = (r, c);
                    self.sel.ranges.push(Rg::of((r, c), (r, c)));
                } else {
                    self.link_down = self.on_link_words((r, c), e.position).then_some(((r, c), e.position));
                    self.sel = Sel::at(r, c);
                    self.extend(r, c, cx);
                    self.side_again();
                }
                self.grab = Some(Grab::Cells);
            }
            Hit::Col(line) | Hit::Row(line) => {
                let col = matches!(hit, Hit::Col(_));
                let chosen = self.held_whole(col, line);
                if e.modifiers.shift {
                    let anchor = self.sel.anchor;
                    if let Some(last) = self.sel.ranges.last_mut() {
                        *last = if col { Rg { r0: 0, r1: ALL, c0: anchor.1, c1: anchor.1 } } else { Rg { r0: anchor.0, r1: anchor.0, c0: 0, c1: ALL } };
                    }
                    let to = if col { (anchor.0, line) } else { (line, anchor.1) };
                    self.extend(to.0, to.1, cx);
                } else if chosen && !add && self.can_move(col) {
                    let from = if col { e.position.x } else { e.position.y };
                    self.grab = Some(Grab::Move { col, from: from.into(), to: None });
                    cx.notify();
                    return;
                } else {
                    self.select_line(col, line, add, cx);
                }
                self.grab = Some(if col { Grab::Cols } else { Grab::Rows });
            }
            Hit::ColEdge(line) | Hit::RowEdge(line) => {
                let col = matches!(hit, Hit::ColEdge(_));
                if e.click_count >= 2 {
                    self.fit(col, line, cx);
                    return;
                }
                let geo = self.geo();
                let was = if col { geo.x(line + 1) - geo.x(line) } else { geo.y(line + 1) - geo.y(line) };
                let from = if col { e.position.x } else { e.position.y };
                self.grab = Some(Grab::Size { col, line, from: from.into(), was: was as f32 });
            }
            Hit::Corner => self.select_all(cx),
            Hit::Edge(r, c) => {
                self.copying = e.modifiers.alt;
                self.grab = Some(Grab::Carry { by: (r, c), to: None });
            }
            Hit::Fill => {
                if e.click_count >= 2 {
                    self.grab = None;
                    self.fill_to_neighbors(window, cx);
                    return;
                }
                self.grab = Some(Grab::Fill(None));
            }
            Hit::Filter(r, c) => {
                self.sel = Sel::at(r, c);
                self.open_pop(c, window, cx);
            }
            Hit::Outline(spot) => self.gutter_press(spot, cx),
            Hit::Break(it) => self.grab = Some(Grab::Break { it, to: None }),
            Hit::Bars(x, y) => {
                if e.click_count >= 2 {
                    return self.whole_again((x, y), cx);
                }
                self.grab = Some(Grab::Bars { x, y });
            }
            Hit::End(end) => return self.write_end(end, window, cx),
            Hit::Margin(m) => self.grab = Some(Grab::Margin(m)),
            Hit::Knob(id, knob) => {
                self.pointer = None;
                self.grab = self.control_press(id, knob, e.position, cx);
            }
            Hit::None | Hit::Gutter | Hit::Object(_) | Hit::Hand(_) | Hit::Draw => {}
        }
        cx.notify();
    }

    fn drag(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.controls.reach = e.modifiers.secondary(cx);
        let hit = self.hit_at(e.position);
        if hit != self.hit {
            self.hit = hit;
            cx.notify();
        }
        // What of a slicer is under the pointer lights.
        if let Hit::Object(o) = hit {
            if o.what == objects::What::Slicer {
                self.slicers.over = self.slicer_touch(o, e.position).is_some();
                cx.notify();
            }
        }
        let over = matches!(hit, Hit::Cell(r, c) if self.on_link_words((r, c), e.position));
        if std::mem::replace(&mut self.link_over, over) != over {
            cx.notify();
        }
        let Some(grab) = self.grab else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.drop_grab(window, cx);
            return;
        }
        self.pointer = Some(e.position);
        self.copying = e.modifiers.alt;
        self.drag_to(grab, e.position, window, cx);
        // Held past an edge it goes on by itself, frame by frame.
        cx.notify();
    }

    /// The cell nearest a point, wherever it is.
    fn nearest(&self, p: Point<Pixels>) -> (u32, u32) {
        let (geo, b) = (self.geo(), self.frame.get());
        let room = self.room(&geo);
        let x = ((f32::from(p.x - b.left()) - geo.num_w) as f64).clamp(0., room.0);
        let y = ((f32::from(p.y - b.top()) - geo.head_h) as f64).clamp(0., room.1);
        (geo.row_at(self.place_under(&geo, false, y).0), geo.col_at(self.place_under(&geo, true, x).0))
    }

    fn drag_to(&mut self, grab: Grab, p: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (r, c) = self.nearest(p);
        match grab {
            Grab::Cells => {
                if self.sel.head != (r, c) {
                    self.extend(r, c, cx);
                }
            }
            Grab::Cols | Grab::Rows => {
                let col = grab == Grab::Cols;
                let to = if col { (self.sel.anchor.0, c) } else { (r, self.sel.anchor.1) };
                if self.sel.head != to {
                    self.extend(to.0, to.1, cx);
                }
            }
            Grab::Size { col, line, from, was } => {
                let now: f32 = if col { p.x } else { p.y }.into();
                let geo = self.geo();
                let least = if col { 18. } else { 10. };
                self.size = Some((col, line, ((was + now - from).max(least) as f64 / geo.k) as f32));
                cx.notify();
            }
            Grab::Move { col, from, to } => {
                let now: f32 = if col { p.x } else { p.y }.into();
                if to.is_none() && (now - from).abs() < 5. {
                    return;
                }
                let geo = self.geo();
                let (line, n) = if col { (c, geo.n.1) } else { (r, geo.n.0) };
                let b = self.cell_box(&geo, r, c);
                let frame = self.frame.get();
                let past = if col { p.x - frame.left() > b.left() + b.size.width / 2. } else { p.y - frame.top() > b.top() + b.size.height / 2. };
                let to = (line + u32::from(past)).min(n);
                self.grab = Some(Grab::Move { col, from, to: Some(to) });
                cx.notify();
            }
            Grab::Fill(was) => {
                let g = self.sel.last();
                // It goes down or across, whichever the pointer is farther
                // out by.
                let down = if r > g.r1 { (r - g.r1) as i64 } else if r < g.r0 { -((g.r0 - r) as i64) } else { 0 };
                let across = if c > g.c1 { (c - g.c1) as i64 } else if c < g.c0 { -((g.c0 - c) as i64) } else { 0 };
                let geo = self.geo();
                let b = self.cell_box(&geo, r, c);
                let wide = (f32::from(b.size.width) / f32::from(b.size.height).max(1.)).max(1.) as i64;
                let to = if down == 0 && across == 0 {
                    None
                } else if down.abs() >= across.abs() * wide {
                    Some(if down > 0 { Rg { r1: r, ..g } } else { Rg { r0: r, ..g } })
                } else {
                    Some(if across > 0 { Rg { c1: c, ..g } } else { Rg { c0: c, ..g } })
                };
                if to != was {
                    self.grab = Some(Grab::Fill(to));
                    cx.notify();
                }
            }
            Grab::Carry { by, to: was } => {
                let g = self.sel.last();
                let n = self.geo().n;
                // As far as the sheet goes, whole.
                let put = |from: u32, to: u32, by: u32, size: u32, n: u32| (from as i64 + to as i64 - by as i64).clamp(0, (n as i64 - size as i64).max(0)) as u32;
                let (h, w) = (g.r1 - g.r0 + 1, g.c1 - g.c0 + 1);
                let (r0, c0) = (put(g.r0, r, by.0, h, n.0), put(g.c0, c, by.1, w, n.1));
                // Taken up once it has left the cell it was taken by.
                let to = (was.is_some() || (r, c) != by).then_some(Rg { r0, c0, r1: r0 + h - 1, c1: c0 + w - 1 });
                self.grab = Some(Grab::Carry { by, to });
                cx.notify();
            }
            Grab::Refer(r0, c0) => self.refer_to((r0, c0), (r, c), false, window, cx),
            Grab::Point(r0, c0) => {
                self.point_at((r0, c0), (r, c), window, cx);
            }
            Grab::Break { it, .. } => {
                // Before the line whose beginning is nearest.
                let geo = self.geo();
                let b = self.frame.get();

                let (x, y) = ((f32::from(p.x - b.left()) - geo.num_w) as f64, (f32::from(p.y - b.top()) - geo.head_h) as f64);
                let (gx, gy) = (self.place_under(&geo, true, x).0, self.place_under(&geo, false, y).0);
                let to = if it.col {
                    let c = geo.col_at(gx.max(0.));
                    if gx - geo.x(c) > geo.x(c + 1) - gx { c + 1 } else { c }
                } else {
                    let r = geo.row_at(gy.max(0.));
                    if gy - geo.y(r) > geo.y(r + 1) - gy { r + 1 } else { r }
                };
                self.grab = Some(Grab::Break { it, to: Some(to) });
                cx.notify();
            }
            Grab::Span { it } => {
                if let (Some(n), Some(s)) = (self.span_near(it.id, p.x), self.slicers.spanning.as_mut()) {
                    s.2 = n;
                    cx.notify();
                }
            }
            Grab::Knob { id, from } => self.control_drag(id, from, p, cx),
            Grab::Draw { from } => self.draw_to(from, p, window.modifiers().shift, cx),
            Grab::Bars { x, y } => self.bar_to(&self.geo(), (x, y), p),
            Grab::Margin(m) => self.margin_to(m, p),
            Grab::Object { it, from, was, hand } => {
                let (x, y) = (f32::from(p.x) - from.0, f32::from(p.y) - from.1);
                // A press that only shook carries nothing.
                if self.carried.is_some() || x.hypot(y) > 3. {
                    let k = self.geo().k as f32;
                    self.carry(it, was, (x / k, y / k), hand, window.modifiers().shift, cx);
                }
            }
        }
    }

    /// Held past an edge, the grid goes on that way, faster the farther out.
    fn drag_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(grab), Some(p)) = (self.grab, self.pointer) else { return };
        if matches!(grab, Grab::Size { .. } | Grab::Object { .. } | Grab::Span { .. } | Grab::Knob { .. } | Grab::Draw { .. } | Grab::Bars { .. } | Grab::Margin(_)) {
            return;
        }
        let (geo, b) = (self.geo(), self.frame.get());
        let past = |at: f32, from: f32, to: f32| if at < from { (at - from).max(-200.) } else if at > to { (at - to).min(200.) } else { 0. };
        let mut dx = past(p.x.into(), f32::from(b.left()) + geo.num_w, f32::from(b.right())) as f64;
        let mut dy = past(p.y.into(), f32::from(b.top()) + geo.head_h, f32::from(b.bottom())) as f64;
        match grab {
            Grab::Cols | Grab::Move { col: true, .. } => dy = 0.,
            Grab::Rows | Grab::Move { col: false, .. } => dx = 0.,
            _ => {}
        }
        if dx == 0. && dy == 0. {
            return;
        }
        let was = self.at.get();
        self.scroll_to(was.0 + dx * 0.25, was.1 + dy * 0.25);
        if self.at.get() != was {
            if dx > 0. || dy > 0. {
                self.grow();
            }
            self.drag_to(grab, p, window, cx);
            window.request_animation_frame();
        }
    }

    fn drop_grab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(grab) = self.grab.take() else { return };
        self.pointer = None;
        match grab {
            Grab::Size { col, line, .. } => {
                if let Some((_, _, size)) = self.size.take() {
                    self.set_size(col, line, size, cx);
                }
            }
            Grab::Move { col, to: Some(to), .. } => self.move_lines(col, to, cx),
            // A press on chosen columns that went nowhere chooses the one.
            Grab::Move { col, to: None, .. } => {
                if let Hit::Col(line) | Hit::Row(line) = self.hit {
                    self.select_line(col, line, false, cx);
                }
            }
            Grab::Fill(Some(to)) => self.fill(to, window, cx),
            Grab::Carry { to: Some(to), .. } => self.carry_cells(to, self.copying, cx),
            // Put down where it was: a press on a cell, as any other.
            Grab::Carry { by, to: None } => {
                if self.sel.last().one() {
                    self.sel = Sel::at(by.0, by.1);
                    self.extend(by.0, by.1, cx);
                }
            }
            Grab::Object { .. } => {
                self.put_down(cx);
                let at = window.mouse_position();
                if let Some((o, title, _)) = self.title_down.take().filter(|(_, _, from)| crate::links::stayed(*from, at)) {
                    self.write_title(o, title, window, cx);
                }
            }
            Grab::Span { .. } => self.span_done(cx),
            Grab::Knob { .. } => self.control_done(),
            Grab::Draw { .. } => self.draw_done(window, cx),
            Grab::Bars { x, y } => self.bar_done((x, y), cx),
            Grab::Margin(_) => self.margin_done(cx),
            Grab::Break { it, to: Some(to) } => self.break_done(it, to, cx),
            Grab::Cells | Grab::Cols | Grab::Rows => self.paint_on(cx),
            _ => {}
        }
        self.side_again();
        cx.notify();
    }

    fn wheeled(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let d = e.delta.pixel_delta(px(20.));
        if e.modifiers.secondary(cx) {
            self.zoom_by(crate::magnet::by_wheel(e), e.position, cx);
            return;
        }
        let (mut dx, dy) = (f32::from(d.x), f32::from(d.y));
        if e.modifiers.shift && dx == 0. {
            dx = dy;
        }
        if self.control_wheel(e.position, dy, cx) {
            return;
        }
        if let Hit::Object(o) = self.hit_at(e.position) {
            if self.slicer_wheel(o, (dx, dy), cx) {
                return;
            }
        }
        // A scroll down the rows that leans a little stays down them.
        let dx = if dx.abs() < dy.abs() * 0.35 { 0. } else { dx };
        let dy = if e.modifiers.shift && dx == dy { 0. } else { dy };
        self.take_pane(e.position);
        let was = self.at.get();
        let (across, down) = (self.reach_of(&self.geo(), true), self.reach_of(&self.geo(), false));
        self.pull_on((was.0 - across.0, was.1 - down.0), (across.1 - across.0, down.1 - down.0), (dx, dy), e.touch_phase);
        self.scroll_to(was.0 - dx as f64, was.1 - dy as f64);
        if dy < 0. || dx < 0. {
            self.grow();
        }
        self.hit = self.hit_at(e.position);
        let _ = window;
        cx.notify();
    }

    /// How large the table is where it fits the room by itself: 100%, and
    /// in a room too narrow for all its columns as much smaller as brings
    /// them in, down to where it is still read well. What is wider than that
    /// is scrolled across.
    fn fitted(&mut self) -> f32 {
        let (geo, zoom) = (self.geo(), self.zoom as f64);
        let cols = self.data.filled().1.min(geo.n.1);
        let table = *self.table_w.get_or_insert_with(|| (geo.x(cols) / zoom) as f32);
        if self.wide <= 0. || table <= 0. {
            return self.zoom;
        }
        ((self.wide - geo.num_w - BAR_ROOM) / table).clamp(LEAST_FIT, 1.)
    }

    /// The size kept to the room, before each draw.
    fn fit_on(&mut self) {
        if self.shown != Fit::Page {
            return;
        }
        let to = self.fitted();
        if (to - self.zoom).abs() > 1e-4 {
            let (at, k) = (self.at.get(), (to / self.zoom) as f64);
            self.zoom = to;
            self.at.set((at.0 * k, at.1 * k));
        }
    }

    /// As the file opened: the size its room gives it.
    pub fn fit_page(&mut self, cx: &mut Context<Self>) {
        (self.shown, self.table_w) = (Fit::Page, None);
        self.fit_across();
        cx.notify();
    }

    /// A table that fits its room stands at its beginning, with none of it left out at the left.
    fn fit_across(&mut self) {
        let to = self.fitted();
        if self.table_w.is_some_and(|w| w * to + self.geo().num_w <= self.wide) {
            self.at.set((0., self.at.get().1));
        }
    }

    /// A pinch, or ⌘ and the wheel: through every size, held at 100% and at
    /// the one that fits (`magnet.rs`).
    fn zoom_by(&mut self, by: f32, about: Point<Pixels>, cx: &mut Context<Self>) {
        let fit = self.fitted();
        let notches = size::notches(fit, None, fit);
        match size::turned(self.magnet.turn(self.zoom, by, &notches.iter().map(|n| n.1).collect::<Vec<_>>(), ENDS), &notches) {
            Fit::At(to) => self.zoom_to(to, Some(about), cx),
            // Come to by hand, about the pointer, and kept to the room.
            _ => {
                self.zoom_to(fit, Some(about), cx);
                self.shown = Fit::Page;
                self.fit_across();
                cx.notify();
            }
        }
    }

    /// Larger or smaller about a point of the window, or about the view's
    /// top left, and so until another size is chosen.
    pub fn zoom_to(&mut self, to: f32, about: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        if self.shown != Fit::At(to) {
            self.shown = Fit::At(to);
            cx.notify();
        }
        if (to - self.zoom).abs() < 1e-4 {
            return;
        }
        if let Some(p) = about {
            self.take_pane(p);
        }
        let (geo, b, at) = (self.geo(), self.frame.get(), self.at.get());
        let from = (self.span(&geo, true).0, self.span(&geo, false).0);
        let p = about.unwrap_or(b.origin);
        let x = ((f32::from(p.x - b.left()) - geo.num_w) as f64).max(from.0);
        let y = ((f32::from(p.y - b.top()) - geo.head_h) as f64).max(from.1);
        let k = (to / self.zoom) as f64;
        self.zoom = to;
        self.panes_sized(k);
        self.scroll_to((x + at.0) * k - x, (y + at.1) * k - y);
        cx.notify();
    }

    /// One of the steps a zoom key takes, or with none as the file opened.
    pub fn zoom_step(&mut self, by: i32, cx: &mut Context<Self>) {
        if by == 0 {
            return self.fit_page(cx);
        }
        self.zoom_to(size::step(self.zoom, by > 0, ENDS), None, cx);
    }

    /// Another sheet of the workbook, each with its own place.
    fn show_sheet(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        // A formula that waits for a cell may be given one of another sheet.
        let pointing = self.pointing(cx);
        if !pointing && !self.commit(None, window, cx) {
            return;
        }
        self.end_done(false, window, cx);
        self.panes_keep();
        let Some(b) = self.data.book_mut() else { return };
        let was = b.ix();
        if was == ix || b.run("sheet.activate", serde_json::json!({ "sheet": ix })).is_err() {
            return;
        }
        b.grown = (0, 0);
        self.places.insert(was, (self.sel.clone(), self.at.get()));
        self.on_sheet(ix, cx);
        self.refer_away(was, window, cx);
        if let Some(e) = self.edit.as_mut() {
            // Its cell is not here to be written in, so its words stand in the bar.
            e.place = Place::Bar;
            window.focus(&self.focus_handle(cx), cx);
        }
    }

    /// Whether another sheet than that of the cell being written in shows.
    fn away(&self) -> bool {
        self.edit.as_ref().is_some_and(|e| e.on != self.data.key().2)
    }

    /// Back on the sheet of the cell being written in, before what is written goes in it or is given up.
    fn come_home(&mut self, cx: &mut Context<Self>) {
        let Some(on) = self.edit.as_ref().map(|e| e.on).filter(|_| self.away()) else { return };
        let here = self.data.key().2;
        self.panes_keep();
        self.places.insert(here, (self.sel.clone(), self.at.get()));
        if let Some(b) = self.data.book_mut() {
            let _ = b.run("sheet.activate", serde_json::json!({ "sheet": on }));
            b.grown = (0, 0);
        }
        self.on_sheet(on, cx);
    }

    /// The sheet that has come to show, where it was left.
    fn on_sheet(&mut self, ix: usize, cx: &mut Context<Self>) {
        (self.object, self.table_w) = (None, None);
        (self.controls.making, self.controls.drawing) = (None, None);
        match self.places.get(&ix).cloned() {
            Some((sel, at)) => {
                self.sel = sel;
                self.keep_inside();
                self.at.set(at);
            }
            None => {
                // Where the file was left on it.
                let (here, top) = self.data.book().map(|b| (b.sheet().view_active, b.sheet().view_top_left)).unwrap_or_default();
                self.sel = Sel::at(here.row, here.col);
                let geo = self.geo();
                let held = geo.held_px();
                self.at.set(((geo.x(top.col) - held.0).max(0.), (geo.y(top.row) - held.1).max(0.)));
            }
        }
        self.find_again(cx);
        self.side_again();
        self.follow();
        cx.notify();
    }
}

impl Render for SheetPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _within = crate::widgets::within();
        self.drag_on(window, cx);
        self.fit_on();
        crate::left::keep(self, window, cx);
        let theme = cx.theme().clone();
        self.panes_sync();
        let geo = self.geo();
        // Held to the grid, which may have got shorter or the window larger.
        if f32::from(self.frame.get().size.height) > 0. {
            let at = self.at.get();
            self.scroll_to(at.0, at.1);
        }
        let band = self.pull_band();
        if band != (0., 0.) && self.pull_wake(cx) {
            window.request_animation_frame();
        }
        let frame = self.frame.get();
        let bars: Vec<AnyElement> = self
            .bars(&geo)
            .into_iter()
            .enumerate()
            .map(|(i, (bar, col))| {
                use gpui_component::scroll::{ScrollbarAxis, ScrollbarHandle as _};
                let v = bar.viewport_bounds();
                let axis = match col {
                    None => ScrollbarAxis::Both,
                    Some(true) => ScrollbarAxis::Horizontal,
                    Some(false) => ScrollbarAxis::Vertical,
                };
                div().id(("sheet-bar", i)).absolute().left(v.left() - frame.left()).top(v.top() - frame.top()).w(v.size.width).h(v.size.height).child(div().size_full().scrollbar(&bar, axis)).into_any_element()
            })
            .collect();
        self.proof_sync(&geo, cx);
        self.refer_sync(window, cx);
        crate::parts::spell::Spells::spell_stand(self, window, cx);
        self.ink_sync(cx);
        self.things_sync(window, cx);
        let ink = (self.pages.on == tools::Tab::Draw).then(|| crate::ink::layer(self, window, cx));
        let over = self.things_over(&geo, cx);
        let looked = self.access_out(cx).then(|| div().absolute().right(px(12.)).top(px(geo.head_h + 12.)).bottom(px(12.)).flex().flex_col().child(self.things.access.clone()));
        let field = self.render_field(&geo, &theme, window, cx);
        let grid = div()
            .id("sheet-grid")
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::right_press))
            .on_mouse_move(cx.listener(Self::drag))
            // ⌘ on a cell with a link makes a press open it.
            .on_modifiers_changed(cx.listener(|this, _, _, cx| if matches!(this.hit, Hit::Cell(r, c) if this.link_at((r, c)).is_some()) { cx.notify() }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, e: &MouseUpEvent, window, cx| {
                this.drop_grab(window, cx);
                if let Some((at, _)) = this.link_down.take().filter(|(_, from)| crate::links::stayed(*from, e.position)) {
                    this.follow_link(at, cx);
                }
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, window, cx| this.drop_grab(window, cx)))
            .on_scroll(cx.listener(Self::wheeled))
            .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| this.zoom_by(crate::magnet::by_pinch(e.delta), e.position, cx)))
            .child(self.drawing(geo.clone(), band, cx))
            .children(over)
            .children(ink)
            .children(self.refer_edge(&geo, &theme))
            .children(self.link_label())
            .children(field)
            .children(self.render_inside(&geo, cx))
            .children(self.render_turn(&geo, &theme, cx))
            .children(self.render_title(&geo, window, cx))
            .children(self.render_note(&geo, &theme, cx.entity_id()))
            .children(self.render_end(&geo, cx))
            .children(bars)
            .children(looked)
            .children(self.render_find(&theme, cx));
        let side = self.render_side(&theme, window, cx);
        v_flex()
            .id("sheet-pane")
            .size_full()
            .capture_action(cx.listener(|this, _: &gpui_component::input::Copy, window, cx| this.menu_act("copy", window, cx)))
            .capture_action(cx.listener(|this, _: &gpui_component::input::Cut, window, cx| this.menu_act("cut", window, cx)))
            .capture_action(cx.listener(|this, _: &gpui_component::input::Paste, window, cx| this.menu_act("paste", window, cx)))
            .capture_action(cx.listener(|this, _: &gpui_component::input::SelectAll, window, cx| this.menu_act("all", window, cx)))
            .capture_action(cx.listener(|this, _: &gpui_component::input::Undo, window, cx| this.menu_act("undo", window, cx)))
            .capture_action(cx.listener(|this, _: &gpui_component::input::Redo, window, cx| this.menu_act("redo", window, cx)))
            .child(self.render_bar(&theme, cx))
            .child(h_flex().flex_1().min_h_0().items_stretch().child(grid).children(side))
    }
}

/// The line round the cell being written in, which stands outside it.
const EDGE: Pixels = px(2.);

impl SheetPane {
    /// What is written goes on in a new line at its side where the cell's words do, and in the bar while it is tall.
    pub(super) fn field_wraps(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.wraps, on) != on {
            self.field.update(cx, |s, cx| s.set_soft_wrap(on, window, cx));
        }
    }

    /// The field, over the cell it writes in: unseen while nothing is being
    /// written, so an input method's window opens by the cell. In the bar
    /// it stands there (`render_bar`).
    fn render_field(&mut self, geo: &Geo, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.edit.as_ref().is_none_or(|e| e.place == Place::Bar) {
            self.lettered = None;
        }
        if self.edit.as_ref().is_some_and(|e| e.place == Place::Bar) {
            self.field_wraps(self.bar_tall, window, cx);
            return None;
        }
        if geo.n.0 == 0 {
            return None;
        }
        let (r, c) = self.edit.as_ref().map_or(self.sel.active, |e| e.at);
        let b = self.cell_box(geo, r, c);
        let open = self.edit.is_some();
        let gone = (self.span(geo, true).0 as f32, self.span(geo, false).0 as f32);
        let hidden = (c >= geo.held.1 && f32::from(b.right()) < geo.num_w + gone.0) || (r >= geo.held.0 && f32::from(b.bottom()) < geo.head_h + gone.1);
        if let Some(painted) = self.render_painted(b, hidden, geo, theme, window, cx) {
            return Some(painted);
        }
        // Its words stand where the cell's do, in the cell's own face, and it
        // is as wide as they are, up to the edge of the view: at the side they
        // are at, or both where they are in the middle.
        let hand = self.hand(r, c, geo, theme, window);
        let words = self.written_seen(cx);
        let stand = hand.stand(&words, b.size, geo.k as f32, window);
        self.field_wraps(open && stand.wraps, window, cx);
        let after = crate::naming::AFTER + hand.words;
        let from = (stand.left - hand.left).min(px(0.)).max((px(geo.num_w) - b.left()).min(px(0.)));
        let most = (self.frame.get().right() - self.frame.get().left() - b.left()).max(b.size.width);
        let end = if stand.wraps { b.size.width } else { (stand.left + stand.wide + hand.left + hand.words).max(b.size.width).min(most) };
        let room = if stand.wraps { stand.wide + crate::naming::AFTER } else { (stand.wide + after).min(most - stand.left.max(from) + crate::naming::AFTER) };
        let (left, wide) = (b.left() + from, end - from);
        Some(
            div()
                .id("sheet-field")
                .absolute()
                .left(left - if open { EDGE } else { px(0.) })
                .top(b.top() - if open { EDGE } else { px(0.) })
                .when(!open, |d| d.w(b.size.width).h(b.size.height).overflow_hidden().opacity(0.))
                .when(open, |d| {
                    d.w(wide + EDGE * 2. - px(1.)).min_h(b.size.height + EDGE * 2. - px(1.)).occlude().bg(hand.ground).border(EDGE).border_color(theme.primary).rounded(px(3.)).shadow(crate::widgets::float_shadow(theme))
                })
                .when(hidden && open, |d| d.opacity(0.))
                .font(hand.font)
                // A right click in the words being written is the field's,
                // and leaves the cell being written in.
                .when(open, |d| d.on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation()))
                .child(div().ml(stand.left.max(from) - from).mt(stand.top).w(room).child(crate::naming::lines(&self.field, hand.words, stand.line, hand.ink).on_secondary_click(self.field_ask(cx))))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{next_of, Rg};

    #[test]
    fn return_and_tab_go_round_what_is_chosen() {
        let g = |r0, c0, r1, c1| Rg { r0, c0, r1, c1 };
        let walk = |blocks: &[Rg], from: (u32, u32), by: i64, across: bool, n: usize| {
            let mut at = from;
            (0..n).map(|_| { at = next_of(blocks, at, by, across, |r, _| r != 7).unwrap(); at }).collect::<Vec<_>>()
        };
        assert_eq!(walk(&[g(1, 1, 2, 2)], (1, 1), 1, false, 4), [(2, 1), (1, 2), (2, 2), (1, 1)]);
        assert_eq!(walk(&[g(1, 1, 2, 2)], (1, 1), 1, true, 4), [(1, 2), (2, 1), (2, 2), (1, 1)]);
        assert_eq!(walk(&[g(1, 1, 2, 2)], (1, 1), -1, true, 2), [(2, 2), (2, 1)]);
        // Over a row that does not show, and from one block to the next.
        assert_eq!(walk(&[g(6, 0, 8, 0), g(3, 3, 3, 3)], (6, 0), 1, false, 3), [(8, 0), (3, 3), (6, 0)]);
        assert_eq!(next_of(&[g(1, 1, 2, 2)], (5, 5), 1, false, |_, _| true), None);
        assert_eq!(next_of(&[g(7, 0, 7, 3)], (7, 0), 1, false, |r, _| r != 7), None);
    }
}
