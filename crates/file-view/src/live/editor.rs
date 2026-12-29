//! The live-preview editor: markdown drawn as it reads, with the marks of
//! whatever the caret is in shown as written, as Obsidian's editor does.
//! One element draws every line itself (`EditorElement`): the text shaped
//! by gpui, the bullets, boxes, bars, plates and rules as quads, and the
//! caret and selection over them. The toolkit's input was not used: it
//! lays every line out in one face at one size, and a heading is larger
//! than the words under it.
//!
//! The text is `lines::Doc`; what each line is comes from
//! `markdown::analyze`, read again whole after every change. A line is
//! laid out when its text, its hidden marks or the width change
//! (`Cache`), so a keystroke lays out the lines it touched and not the
//! text. Typing arrives through gpui's input handler, so an input method
//! composes in place; keys that move or change arrive as actions.
//!
//! From the note editor's `editor.rs`. What a note has and a field does not is cut:
//! pictures, files in frames, cards, the vault. The view around the
//! editor gives it its look (`Look`), draws its placeholder, and may put
//! styles of its own over the words (`set_marks`, `set_issues`).

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use file_core::check::{self, Issue, Kind};
use file_core::doc_edit::{FindOptions, Finder, Reading};
use gpui::*;
use cursors::Cursor;
use gpui_component::highlighter::HighlightTheme;
use gpui_component::input;

use super::layout::{Cache, Haste, Reader, Rhythm, Row, Target, TextRow, Widget, CELL_X};
use super::lines::{list_line, next_marker, quote_line, Doc, ListKind, Pos, Sel};
use super::markdown::{self, Analysis, LineKind, SpanKind};
use super::rhythm;
use crate::ambient::BLINK;
use crate::suggest::Grays as _;
use crate::sublime;

pub use still::{Still, StillElement};

mod blocks;
mod capitals;
mod cells;
mod formatted;
mod ghost;
mod linking;
mod making;
mod many;
mod still;
mod touch;
mod typing;
mod whole;

pub(crate) use capitals::Capitals;
pub use cells::{CellAt, Scope, TableFacts};
pub use linking::LinkAsk;
pub use making::{Block, Here, Listed, Make};
pub(crate) use formatted::Looks;
pub(crate) use typing::address;

actions!(
    live,
    [TakeWord, Enter, NewLine, Tab, Outdent, Backspace, Delete, DeleteWordBack, DeleteLineBack, DeleteWordOn, DeleteLineOn, DeleteParagraphOn, ParagraphStart, ParagraphEnd, SelectParagraphStart, SelectParagraphEnd, Left, Right, Up, Down, SelectLeft, SelectRight, SelectUp, SelectDown, WordLeft, WordRight, SelectWordLeft, SelectWordRight, LineStart, LineEnd, SelectLineStart, SelectLineEnd, DocStart, DocEnd, SelectDocStart, SelectDocEnd, PageUp, PageDown, SelectPageUp, SelectPageDown, Bold, Italic, Underline, Strike, Code, Link, ToggleTask, Escape]
);

/// The key context of the editor's element.
pub const LIVE_CONTEXT: &str = "LiveEditor";

/// Each key as the Mac has it, bound as `secondary-<key>` where ⌘ is
/// meant (Ctrl off a Mac). Copy, Cut, Paste, Select All, Undo and Redo
/// are the toolkit's own actions, so the Edit menu serves a field and
/// the editor alike. Escape is bound and not taken here: it is for the
/// view around the editor to hear (`capture_action`), and goes on to the
/// window when that view does nothing with it.
pub fn key_bindings() -> Vec<KeyBinding> {
    let c = Some(LIVE_CONTEXT);
    let mut keys = vec![
        KeyBinding::new("enter", Enter, c),
        KeyBinding::new("shift-enter", NewLine, c),
        KeyBinding::new("tab", Tab, c),
        KeyBinding::new("shift-tab", Outdent, c),
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("shift-backspace", Backspace, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new("alt-backspace", DeleteWordBack, c),
        KeyBinding::new("secondary-backspace", DeleteLineBack, c),
        KeyBinding::new("alt-delete", DeleteWordOn, c),
        KeyBinding::new("secondary-delete", DeleteLineOn, c),
        KeyBinding::new("left", Left, c),
        KeyBinding::new("right", Right, c),
        KeyBinding::new("up", Up, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new("shift-up", SelectUp, c),
        KeyBinding::new("shift-down", SelectDown, c),
        KeyBinding::new("alt-left", WordLeft, c),
        KeyBinding::new("alt-right", WordRight, c),
        KeyBinding::new("alt-shift-left", SelectWordLeft, c),
        KeyBinding::new("alt-shift-right", SelectWordRight, c),
        KeyBinding::new("secondary-left", LineStart, c),
        KeyBinding::new("secondary-right", LineEnd, c),
        KeyBinding::new("home", LineStart, c),
        KeyBinding::new("end", LineEnd, c),
        KeyBinding::new("secondary-shift-left", SelectLineStart, c),
        KeyBinding::new("secondary-shift-right", SelectLineEnd, c),
        KeyBinding::new("shift-home", SelectLineStart, c),
        KeyBinding::new("shift-end", SelectLineEnd, c),
        KeyBinding::new("secondary-up", DocStart, c),
        KeyBinding::new("secondary-down", DocEnd, c),
        KeyBinding::new("secondary-shift-up", SelectDocStart, c),
        KeyBinding::new("secondary-shift-down", SelectDocEnd, c),
        KeyBinding::new("pageup", PageUp, c),
        KeyBinding::new("pagedown", PageDown, c),
        KeyBinding::new("shift-pageup", SelectPageUp, c),
        KeyBinding::new("shift-pagedown", SelectPageDown, c),
        KeyBinding::new("secondary-b", Bold, c),
        KeyBinding::new("secondary-i", Italic, c),
        KeyBinding::new("secondary-u", Underline, c),
        KeyBinding::new("secondary-shift-x", Strike, c),
        KeyBinding::new("secondary-shift-c", Code, c),
        KeyBinding::new("secondary-enter", ToggleTask, c),
        KeyBinding::new("escape", Escape, c),
        KeyBinding::new("secondary-a", input::SelectAll, c),
        KeyBinding::new("secondary-c", input::Copy, c),
        KeyBinding::new("secondary-x", input::Cut, c),
        KeyBinding::new("secondary-v", input::Paste, c),
        KeyBinding::new("secondary-z", input::Undo, c),
        KeyBinding::new("secondary-shift-z", input::Redo, c),
        // Find with its replace row, as in the toolkit's editor: the view
        // around the editor answers it (a file's rendered editor).
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        KeyBinding::new("cmd-alt-f", input::Replace, c),
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        KeyBinding::new("ctrl-h", input::Replace, c),
    ];
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        keys.extend([
            KeyBinding::new("ctrl-k", DeleteParagraphOn, c),
            KeyBinding::new("alt-up", ParagraphStart, c),
            KeyBinding::new("alt-down", ParagraphEnd, c),
            KeyBinding::new("alt-shift-up", SelectParagraphStart, c),
            KeyBinding::new("alt-shift-down", SelectParagraphEnd, c),
        ]);
    } else {
        // Off a Mac Ctrl goes and erases by the word, up and down by the
        // paragraph, and with Home and End by the text. The last binding of
        // a key is the one that counts.
        keys.extend([
            KeyBinding::new("ctrl-left", WordLeft, c),
            KeyBinding::new("ctrl-right", WordRight, c),
            KeyBinding::new("ctrl-shift-left", SelectWordLeft, c),
            KeyBinding::new("ctrl-shift-right", SelectWordRight, c),
            KeyBinding::new("ctrl-backspace", DeleteWordBack, c),
            KeyBinding::new("ctrl-delete", DeleteWordOn, c),
            KeyBinding::new("ctrl-up", ParagraphStart, c),
            KeyBinding::new("ctrl-down", ParagraphEnd, c),
            KeyBinding::new("ctrl-shift-up", SelectParagraphStart, c),
            KeyBinding::new("ctrl-shift-down", SelectParagraphEnd, c),
            KeyBinding::new("ctrl-home", DocStart, c),
            KeyBinding::new("ctrl-end", DocEnd, c),
            KeyBinding::new("ctrl-shift-home", SelectDocStart, c),
            KeyBinding::new("ctrl-shift-end", SelectDocEnd, c),
        ]);
    }
    if crate::host::link_key() {
        keys.push(KeyBinding::new("secondary-k", Link, c));
    }
    // A suggestion's next word, before what the key does with none.
    keys.push(KeyBinding::new("secondary-right", TakeWord, c));
    keys
}

/// How the text is shown: written in, or read only.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    /// As it reads, with the marks of what the caret is in shown.
    #[default]
    Live,
    /// As it reads only, with nothing to type in.
    Reading,
}

/// A link a right click was on: where it leads, its words, and the
/// whole of it as written.
#[derive(Clone, Debug)]
pub struct MenuLink {
    pub url: String,
    pub words: String,
    pub raw: String,
    /// Its bytes in the text.
    pub at: Range<usize>,
}

/// A spelling or grammar mark a right click was on.
#[derive(Clone, Debug)]
pub struct MenuIssue {
    pub range: Range<usize>,
    pub words: String,
    pub fixes: Vec<String>,
    pub spelling: bool,
    pub rule: String,
}

/// What a right click was on, as the view around the editor needs it to
/// make a menu.
#[derive(Clone, Debug, Default)]
pub struct MenuAt {
    pub link: Option<MenuLink>,
    pub issue: Option<MenuIssue>,
    pub table: Option<(CellAt, Scope, TableFacts)>,
    /// On a line with nothing on it, where a table can stand.
    pub blank: bool,
}

/// A line's own color with nothing of it showing, the fill under a line
/// drawn alone: gpui blends a border into its fill in plain color as it
/// nears the fill, so a fill of clear black darkens the soft inside of a
/// round corner into a second, darker line.
pub fn clear_of(line: Hsla) -> Hsla {
    line.opacity(0.)
}

/// What the editor tells the view around it.
pub enum EditorEvent {
    /// The text changed.
    Changed,
    /// The run button of a block of code was pressed (`set_code_run`): its first line.
    RunCode(usize),
    /// A drag that selects went past the editor's top or its foot.
    /// (A markdown file's field takes in the blocks there.)
    DragPast,
    /// A choice of the system's edit menu that is not the words' own to do, with
    /// the mark the caret is in (`editor/touch.rs`).
    Chose(crate::touch::Choice, Option<MenuIssue>),
    /// The keyboard came to the editor.
    Focused,
    /// The keyboard left it.
    Blurred,
    /// The caret or the selection went elsewhere.
    Moved,
    /// A link was clicked: its address as written.
    OpenLink(String),
    /// A right click, or a press on a table's handle: where, and what it
    /// was on. The view around the editor makes the menu.
    Menu(Point<Pixels>, MenuAt),
}

/// The inks the editor draws in, each from the view around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Colors {
    /// The words.
    pub ink: Hsla,
    /// What is quiet: a mark shown, a bullet, a number, a struck word.
    pub muted: Hsla,
    /// A link's words, and code among words.
    pub link: Hsla,
    /// A done task's box, a quote's bar, the tint behind code among
    /// words, the ring around a table's cell.
    pub accent: Hsla,
    /// The check on a done task's box.
    pub on_accent: Hsla,
    /// The ground of a code block and of a table's head.
    pub plate: Hsla,
    /// A plate's edge, a rule, an indent guide, a table's lines.
    pub border: Hsla,
    pub selection: Hsla,
    pub caret: Hsla,
    /// The wash behind `==words==`.
    pub highlight: Hsla,
    /// The line under a misspelling, and under what grammar marks.
    pub spelling: Hsla,
    pub grammar: Hsla,
    /// What the editor stands on, for a table's handles.
    pub ground: Hsla,
    /// Whether the ground is dark: a tint is stronger on one.
    pub dark: bool,
}

impl Colors {
    /// The toolkit's theme, read for the editor.
    pub fn of(theme: &gpui_component::Theme) -> Colors {
        Colors {
            ink: theme.foreground,
            muted: theme.muted_foreground,
            link: theme.link,
            accent: theme.primary,
            on_accent: theme.primary_foreground,
            plate: theme.muted,
            border: theme.border,
            selection: theme.selection,
            caret: theme.caret,
            highlight: theme.warning,
            spelling: theme.danger,
            grammar: theme.info,
            ground: theme.background,
            dark: theme.mode.is_dark(),
        }
    }
}

impl Default for Colors {
    fn default() -> Self {
        let gray = |l: f32| hsla(0., 0., l, 1.);
        Colors { ink: gray(0.1), muted: gray(0.5), link: hsla(0.6, 0.7, 0.45, 1.), accent: hsla(0.6, 0.7, 0.5, 1.), on_accent: gray(1.), plate: gray(0.95), border: gray(0.88), selection: hsla(0.6, 0.7, 0.5, 0.3), caret: gray(0.1), highlight: hsla(0.13, 0.9, 0.55, 1.), spelling: hsla(0., 0.75, 0.5, 1.), grammar: hsla(0.58, 0.75, 0.5, 1.), ground: gray(1.), dark: false }
    }
}

/// Everything about how the text looks, from the view around the editor:
/// the faces with what stands behind each for the characters it lacks,
/// the sizes, the body's line, the inks, and code's colors.
#[derive(Clone, PartialEq)]
pub struct Look {
    /// The headings' measures where the view around has its own (a
    /// markdown file as it reads), else the note editor's (`rhythm::HEADINGS`).
    pub headings: Option<[super::rhythm::Heading; 6]>,
    /// A table's words, as a share of the body's size, and their line,
    /// and whether its first row is set as the others are, where the view
    /// around has its own. Else the note editor's.
    pub cells: Option<(f32, f32)>,
    pub plain_head: bool,
    /// How heavy strong words are: the note editor's bold, or the semibold the
    /// conversation's view sets them in.
    pub strong: FontWeight,
    pub text_family: SharedString,
    /// The faces behind the words' face (`fonts::cjk_fallbacks`).
    pub text_fallbacks: Option<FontFallbacks>,
    /// Code's face, in a block and among words.
    pub mono_family: SharedString,
    pub mono_fallbacks: Option<FontFallbacks>,
    /// Code's face among words, where it is not `mono_family`: a smaller,
    /// lighter cut of it (`fonts::inline_mono_family`), so code stands no
    /// larger or heavier than the words around it.
    pub inline_family: Option<SharedString>,
    /// The face of a code block's language name, the window's own words.
    pub ui_family: SharedString,
    pub text_px: f32,
    /// How large the rooms round the words are, by their own size: 1, less
    /// where a text is drawn small (`editor/still.rs`), and more where its
    /// words are made larger (`Pane::larger`).
    pub k: f32,
    /// Code's size in a block. Code among words is laid out at the words'
    /// size, in `inline_family` where there is one.
    pub mono_px: f32,
    /// The body's line, in pixels. A heading's and code's go by their
    /// own sizes (`rhythm.rs`).
    pub line_px: f32,
    pub colors: Colors,
    /// The inks a code block's language is colored in.
    pub syntax: Arc<HighlightTheme>,
}

impl Look {
    /// The toolkit's theme as a look: its faces, sizes, inks and code
    /// colors, with the body's line at the rhythm's own share of the
    /// words' size. A view changes what it sets for itself.
    pub fn of(theme: &gpui_component::Theme) -> Look {
        let text_px = f32::from(theme.font_size);
        Look {
            headings: None,
            cells: None,
            plain_head: false,
            strong: FontWeight::BOLD,
            text_family: theme.font_family.clone(),
            text_fallbacks: None,
            mono_family: theme.mono_font_family.clone(),
            mono_fallbacks: None,
            inline_family: None,
            ui_family: theme.font_family.clone(),
            text_px,
            k: 1.,
            mono_px: f32::from(theme.mono_font_size),
            line_px: (text_px * rhythm::LINE).round(),
            colors: Colors::of(theme),
            syntax: theme.highlight_theme.clone(),
        }
    }
}

impl Default for Look {
    fn default() -> Self {
        Self { headings: None, cells: None, plain_head: false, strong: FontWeight::BOLD, text_family: "Inter".into(), text_fallbacks: None, mono_family: "JetBrains Mono".into(), mono_fallbacks: None, inline_family: None, ui_family: "Inter".into(), text_px: 16., k: 1., mono_px: 14., line_px: 26., colors: Colors::default(), syntax: HighlightTheme::default_light() }
    }
}

/// A table's controls and a code block's Copy coming in under the pointer.
const CONTROLS_IN: std::time::Duration = std::time::Duration::from_millis(180);

/// A table's corners, as a code plate's.
const TABLE_R: f32 = 8.;
/// The room at a wide table's foot its bar stands in.
const TABLE_BAR: f32 = 6.;

/// How far a wide table is scrolled, as the toolkit's bar asks for it.
#[derive(Clone)]
struct Slid(Rc<super::layout::Grid>);

impl gpui_component::scroll::ScrollbarHandle for Slid {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        Bounds::default()
    }
    fn offset(&self) -> Point<Pixels> {
        point(px(-self.0.slide.get()), px(0.))
    }
    fn set_offset(&self, to: Point<Pixels>) {
        self.0.slide_to(-f32::from(to.x));
    }
    fn content_size(&self) -> Size<Pixels> {
        size(px(self.0.width), px(0.))
    }
}
/// How far in from a cut side a table's rows fade.
const TABLE_FADE: f32 = 36.;
/// The caret's width.
const CARET_W: f32 = 1.5;

/// Lines of the text the view around the editor draws, as the note editor draws a
/// picture or a file's frame over its row (what a markdown file
/// has that the editor does not draw: a picture, a formula, a callout,
/// the YAML header's band). The first line's row is as tall as what is
/// drawn, measured once at a width and kept; the others have none. A
/// press on it, or a caret moved into it, opens it: its lines show as
/// written, the caret where the press was, until the caret leaves them.
/// A drag that reaches it takes it whole, so it stays drawn.
#[derive(Clone)]
pub struct Piece {
    pub first: usize,
    pub last: usize,
    /// What it draws, for its height: the same key, the same height.
    pub key: u64,
    /// How far it stands out past the editor's left, its right and its
    /// top: a band out to the pane's edges.
    pub out: (f32, f32, f32),
    pub draw: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>,
    /// Where what it draws painted its words, for the letter a press
    /// was on (`take_reach`); none where it draws no words to find.
    pub hits: Option<gpui_component::text::TextHits>,
    /// It is never opened to its source, which is no one's to write: the caret
    /// goes past it.
    pub stop: Option<Stop>,
    /// How tall it is at a width, where that is known before it is drawn: it is
    /// asked at every layout, and one out of sight is not made.
    pub tall: Option<Rc<dyn Fn(f32) -> f32>>,
    /// The key it had before, whose height it is laid out at till its own is measured.
    pub was: Option<u64>,
    /// Of one that is whole: whether it is selected, told before it is drawn,
    /// and the picture copied with its line.
    pub picked: Rc<std::cell::Cell<bool>>,
    pub copies: Option<std::path::PathBuf>,
}

impl Piece {
    /// Lines drawn by `draw`, opened to their source as any other.
    pub fn new(first: usize, last: usize, key: u64, draw: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>) -> Self {
        Piece { first, last, key, out: (0., 0., 0.), draw, hits: None, stop: None, tall: None, was: None, picked: Default::default(), copies: None }
    }
}

/// A piece the caret goes past.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    /// It belongs to what stands over it (what a notebook's code printed), and
    /// is erased with it, or where it is selected.
    Kept,
    /// It parts what stands on its two sides (two cells of a notebook), and
    /// erasing from either joins them.
    Parts,
    /// It is one thing on a line of its own, selected and taken out whole
    /// (`editor/whole.rs`): a picture, a file in a frame, a card.
    Whole,
}

pub struct Editor {
    doc: Doc,
    /// What the view around draws (`Piece`), the heights they were
    /// measured at by key with the width, the one open, and those shut
    /// as the layout reads them: first line, last, height.
    pieces: Vec<Piece>,
    piece_h: std::collections::HashMap<u64, (f32, f32)>,
    open_piece: Option<usize>,
    shut: Vec<(usize, usize, f32)>,
    sel: Sel,
    /// The carets beside it (`editor/many.rs`).
    many: many::Many,
    /// Nobody has gone to where the caret is: a file just come begins at its
    /// first line, and a picture there is not one a person took (`whole.rs`).
    fresh: bool,
    /// A place was gone to just now: what comes to stand over the words, or
    /// goes, moves it no more (`set_pieces`).
    placed: Option<Instant>,
    analysis: Analysis,
    /// The text it is of, for the next reading to begin from; none where that is
    /// of the whole.
    read_text: Option<String>,
    mode: Mode,
    plain: bool,
    /// The text is a notebook's cells (`file_core::notebook`), its code in this
    /// language.
    notebook: Option<String>,
    /// Lines of dashes at the top are a YAML header: a markdown file's,
    /// which a message does not have.
    header: bool,
    /// The language the text is written in when it is not markdown: a
    /// `.typ` or `.tex` file read as its own markup (`dialect.rs`).
    dialect: Option<super::dialect::Dialect>,
    /// The `[[names]]` that are links, where the view around reads them.
    wiki: Option<markdown::Wiki>,
    look: Look,
    focus: FocusHandle,
    /// Counts the text's readings (`reanalyze`), for `version`.
    version: u64,
    /// The text and the caret as the system's keyboard has them: what it typed itself, or was told of (`tell_keyboard`).
    told: (u64, Sel),
    rope: RefCell<Option<(u64, ropey::Rope)>>,
    /// The scroller the view around the editor puts it in.
    pub scroll: ScrollHandle,
    /// How far the caret is kept from the top and foot of what shows: the
    /// height of the scroller's edge fade, where it has one.
    scroll_margin: f32,
    /// How much of the view's foot something over the page covers.
    foot_covered: f32,
    /// Formulas among words are drawn as they read, and how many times some were
    /// set since (`formulas_due`).
    maths: Option<u64>,
    /// How far past its box, each way, a press is still the editor's: the
    /// padding of the room it stands in (`set_press_room`).
    press_room: Edges<Pixels>,
    cache: Rc<RefCell<Cache>>,
    /// An input method's composition: what it has put in so far.
    marked: Option<(Pos, Pos)>,
    blink_at: Instant,
    blinking: bool,
    /// The window it was last drawn in, asked for the blink's next turn.
    window: Option<gpui::AnyWindowHandle>,
    focused: bool,
    /// The window is behind another app's: the caret is not drawn and
    /// does not blink, as a field's does not.
    away: bool,
    /// The window's word when the keyboard comes and goes, asked for at
    /// the first drawing, where there is a window to ask.
    focus_subs: Option<(Subscription, Subscription)>,
    /// A drag under way: how the press began (a caret, a word, a line),
    /// and the range that press selected.
    drag: Option<(Grain, Pos, Pos)>,
    /// What is selected, held by the pointer to go to another place.
    carry: Option<typing::Carry>,
    /// Markdown made HTML, where words are copied and pasted with their looks
    /// (`formatted.rs`).
    looks: Option<formatted::Looks>,
    /// A link pressed, followed at the release unless the press became a
    /// selection, so a selection can begin on a link.
    pressed_link: Option<Target>,
    /// Where the press on a link was as the text is written, till it is let
    /// go or carried off: no caret is put there before that.
    link_from: Option<Point<Pixels>>,
    /// The box of the link under the pointer, in the text, and its address.
    link_over: Option<(Bounds<Pixels>, SharedString)>,
    /// The page moving under a drag held at its edge, for as long as it is
    /// held there.
    edge_scroll: gpui_component::scroll::AutoScroll,
    /// A table changed by its handles or its menu, which take no keyboard:
    /// the keyboard comes to the editor at the next drawing, so ⌘Z after a
    /// row dragged is heard here.
    keys_due: bool,
    /// A shut piece just opened by a press or an arrow, and the point the
    /// caret goes to once its lines are laid out as written: its
    /// first line, the point, how far down the drawing it was, and where
    /// a press was in the window.
    reach: Option<(usize, f32, f32, f32, Option<Point<Pixels>>)>,
    /// What the page is asked to go to, done as it is next put down.
    seek: Seek,
    /// A line held by the eye and how far down the text it stood when it was
    /// last painted: the caret's where that is in sight, else the first one.
    /// What comes to be taller or shorter over it moves the page by as much,
    /// so the words read stay where they are (`hold_eye`).
    eye: Option<(usize, f32)>,
    /// What is held still while the words are made larger or smaller under it
    /// (`hold_at`).
    pin: Option<Held>,
    /// How far the page has gone since the scroller put it down for this
    /// frame: what is painted is moved by it, and the scroller has it at the
    /// next (`prepaint`).
    nudge: Pixels,
    /// Where the page would be, had the text all its lines (`put_down`).
    short: Option<f32>,
    /// This frame's time for the lines out of sight is given (`haste`).
    hasted: bool,
    /// The part of the window the element showed in when last painted,
    /// where a caret out of it is scrolled to, and the scroller's offset
    /// then, which `origin` is of.
    view: Option<(Bounds<Pixels>, Pixels)>,
    /// The column ↑ and ↓ keep to, in pixels from the words' left.
    preferred_x: Option<f32>,
    /// A caret at a wrap of a row that stands at the start of the row
    /// below, where it was put by ↑, ↓ or a press there: the same byte
    /// is the end of the row above, where it is drawn otherwise. Any
    /// other move lets it go.
    lower: Option<Pos>,
    /// Where the element was last painted, for an input method's windows,
    /// and whether it has been.
    origin: Point<Pixels>,
    painted: bool,
    /// The pointer's shape over the page, and where it last was.
    pointer: Cursor,
    pointer_at: (f32, f32),
    read_only: bool,
    /// The phrase a find looks for and how it reads it, every place it is
    /// in what the text reads as (`reading`), and which of them the find
    /// stands on. The one stood on is the selection; the rest are washed.
    /// `find_from` is the byte the find began at, whose first match it
    /// stands on as the phrase changes.
    find_query: String,
    find_options: FindOptions,
    find_invalid: bool,
    find: Rc<Vec<(Pos, Pos)>>,
    find_at: usize,
    find_from: usize,
    /// The find stands on its match. Opened on the words it had, it does not
    /// until a step is asked for: the page stays where it is read.
    find_on: bool,
    /// What was last looked for, for the next of it with the card away.
    find_last: Option<(String, FindOptions)>,
    /// The spelling and grammar marks the view handed over, in order, and
    /// its own styles over the words, both in bytes of `decor_for`, the
    /// text they stand on: they move with the words as it changes.
    issues: Vec<Issue>,
    marks: Vec<(Range<usize>, Mark)>,
    decor_for: String,
    /// The line whose number is being typed over, and the text's numbers
    /// as they were before that.
    numbering: Option<(usize, blocks::Numbers)>,
    /// The change at hand takes items a level in or out.
    shifting: bool,
    /// Whether capitals are given as they are typed, in English or not, and
    /// what was typed last (`editor/capitals.rs`).
    capitals: Option<bool>,
    typed: Capitals,
    /// Where the pointer is in a table, and a drag of its edges or handles.
    hover: Option<cells::Hover>,
    table_drag: Option<cells::TableDrag>,
    /// A table's columns as a drag has them: its first line, and each width.
    hold: Option<(usize, Vec<f32>)>,
    /// Whether a block of code has a copy button at its top right while
    /// the pointer is on it, as the conversation's have (the rendered
    /// editor's, not the composer's); the block under the pointer by its
    /// first line and since when; and the one just copied, and when.
    block_copy: bool,
    code_hover: Option<(usize, Instant)>,
    code_copied: Option<(usize, Instant)>,
    /// Each block of a notebook's code has a run button beside the copy
    /// button: the first lines of those at work, whose button stops them.
    code_run: Option<Vec<usize>>,
    /// What comes next, in gray after the caret (`ghost.rs`).
    ghost: ghost::Suggested,
    /// What a finger has hold of, and the system's menu (`editor/touch.rs`).
    finger: touch::Finger,
}

/// A style the view lays over some words (`Editor::set_marks`): a color,
/// a weight and the rest of a highlight; `mono` sets them in code's face,
/// and `code` as code among words is set, in its face and ink on its
/// plate, as a command or a file the prompt names is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Hash)]
pub struct Mark {
    pub style: HighlightStyle,
    pub mono: bool,
    pub code: bool,
}

impl From<HighlightStyle> for Mark {
    fn from(style: HighlightStyle) -> Self {
        Mark { style, ..Default::default() }
    }
}

/// What is held under the fingers: a row by a place in it, or a line that has
/// no words, each with how far down it.
#[derive(Clone, Copy, Debug)]
enum Pin {
    Row(Pos, f32),
    Line(usize, f32),
}

/// It, where in the window it is held, and in how many of the frames to come: a
/// picture and a header drawn apart say how tall they are a frame after the
/// words are laid out.
struct Held {
    pin: Pin,
    y: Pixels,
    frames: u8,
    since: Instant,
}

const PIN_FRAMES: u8 = 3;
/// A text of more lines than this is laid out in haste at another width or size,
/// and how long a frame gives to the lines out of sight.
const HASTY: usize = 400;
const HASTE: Duration = Duration::from_millis(5);
/// An event of a gesture this long after the last begins another.
const PIN_REST: Duration = Duration::from_millis(260);

/// What the view goes to at the next drawing (`sight.rs`).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Seek {
    Rest,
    /// The caret, as far as brings it in sight.
    Caret,
    /// What is chosen, whose look or words were changed: nowhere while any of
    /// it is in sight.
    Chosen,
    /// A place jumped to, which stands in the upper part.
    Place,
    /// One of the other carets, just put there.
    At(Pos, Pos),
}

/// How long what a note shows takes to come in at most, after a place in it was
/// gone to.
const PLACED: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Grain {
    Char,
    Word,
    Line,
}

impl Grain {
    /// What a press selects by the count the system gives it. A Mac's
    /// count can be 0 (Apple's own samples take `clickCount <= 1` as a
    /// single click), and 0 is a single press: taken for a third, it
    /// selected the whole paragraph under one click.
    fn of_clicks(clicks: usize) -> Grain {
        match clicks {
            0 | 1 => Grain::Char,
            2 => Grain::Word,
            _ => Grain::Line,
        }
    }
}

impl EventEmitter<EditorEvent> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// A caret's place on the page, from the element's top left.
#[derive(Clone, Copy)]
struct CaretAt {
    x: f32,
    /// The line it stands on: what ↑ and ↓ step from and the view keeps in sight.
    y: f32,
    h: f32,
    /// The caret itself, in the middle of that line.
    bar_y: f32,
    bar_h: f32,
}

impl CaretAt {
    fn new(x: f32, y: f32, h: f32, bar_h: f32) -> Self {
        Self { x, y, h, bar_y: y + ((h - bar_h) / 2.).floor(), bar_h }
    }
}

/// What a text reads as, for a find: each line with the marks it hides
/// when no caret is in it (`hidden_on` with no selection), and the lines
/// drawn as no words (a fence, a rule, a setext underline, the header's
/// fences, a table's bar row, a document's own Typst or LaTeX code, a
/// fenced div's `:::` line) left out whole; of a table row its cells, of
/// a line of HTML what is not a tag. With it, each span's open and close
/// marks, for a replace to keep or take with its words. The reader's
/// selection is not read.
fn reading_of(reader: &Reader, markdown: bool, apart: &[usize]) -> (Reading, Vec<(Range<usize>, Range<usize>)>) {
    let reader = Reader { sel: None, others: &[], ..*reader };
    let (doc, analysis) = (reader.doc, reader.analysis);
    let (mut hidden, mut parts) = (Vec::new(), Vec::new());
    for line in 0..doc.line_count().min(analysis.lines.len()) {
        let start = analysis.line_starts.get(line).copied().unwrap_or_else(|| doc.offset_of(Pos::new(line, 0)));
        let text = doc.line(line);
        let info = &analysis.lines[line];
        let whole = apart.contains(&line) || match &info.kind {
            LineKind::FenceOpen(_) | LineKind::FenceClose | LineKind::SetextUnderline | LineKind::Rule | LineKind::FrontMatterEdge | LineKind::Source => true,
            LineKind::TableFirst(t) | LineKind::TableRow(t) => match analysis.tables.get(*t).and_then(|table| table.row_of(line).and_then(|r| table.cells.get(r))) {
                Some(cells) => {
                    let mut at = 0;
                    let mut cells = cells.clone();
                    cells.sort_by_key(|c| c.start);
                    for c in cells.iter().filter(|c| !c.is_empty()) {
                        if c.start > at {
                            // The bar between two cells parts their words.
                            let bar = start + at..start + c.start;
                            if at > 0 { parts.push(bar) } else { hidden.push(bar) }
                        }
                        at = at.max(c.end);
                    }
                    hidden.push(start + at..start + text.len());
                    false
                }
                None => true,
            },
            _ => markdown && text.trim_start().starts_with(":::"),
        };
        if whole {
            hidden.push(start..start + text.len());
            continue;
        }
        if info.kind == LineKind::Html {
            hidden.extend(file_core::doc_edit::html_marks(text).into_iter().map(|r| start + r.start..start + r.end));
        }
        hidden.extend(reader.hidden_on(line).into_iter().map(|r| start + r.start..start + r.end));
    }
    // A picture's marks show, as it is written (`hidden_on`).
    let spans = analysis.spans.iter().filter(|s| !matches!(s.kind, SpanKind::Image(_))).map(|s| (s.open.clone(), s.close.clone())).collect();
    (Reading::parted(&doc.text(), &hidden, &parts), spans)
}

/// Where two texts differ: the start, and the end in each, each on a
/// character's start in both.
fn changed(old: &str, new: &str) -> (usize, usize, usize) {
    let mut start = file_core::doc_edit::alike(old.as_bytes(), new.as_bytes());
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let (old_rest, new_rest) = (&old.as_bytes()[start..], &new.as_bytes()[start..]);
    let mut tail = file_core::doc_edit::alike_back(old_rest, new_rest);
    while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
        tail -= 1;
    }
    (start, old.len() - tail, new.len() - tail)
}

/// Where a line of a text is after a change: moved by the lines put in or
/// taken out over it. None for one the change is in, where it has other
/// lines than it had.
fn carried_line(old: &str, new: &str, line: usize) -> Option<usize> {
    let (start, old_end, new_end) = changed(old, new);
    let count = |s: &str| s.matches('\n').count();
    let first = count(&old[..start]);
    if line <= first {
        return Some(line);
    }
    let (gone, come) = (count(&old[start..old_end]), count(&new[start..new_end]));
    if line > first + gone {
        return Some(line + come - gone);
    }
    // Between two changes made at once, as another device's are: by the line
    // itself, where it is still there.
    let at = old.split_inclusive('\n').take(line).map(str::len).sum::<usize>();
    let edits = file_core::merge::edits(old, new);
    let whole = edits.iter().any(|(r, _)| r.start <= at && r.end > at && old[at..r.end].contains('\n'));
    let now = if whole { None } else { new.get(..file_core::merge::carried(at + 1, &edits).saturating_sub(1)) };
    match now.filter(|now| now.is_empty() || now.ends_with('\n')) {
        Some(now) => Some(count(now)),
        None => (gone == come).then_some(line),
    }
}

/// The view's styles carried over a change of the text, until it sets
/// them again: those before the change stay, those after it move with
/// the words, and those it touched go.
fn carry_marks<T: Copy>(old: &str, new: &str, marks: &[(Range<usize>, T)]) -> Vec<(Range<usize>, T)> {
    let (start, old_end, new_end) = changed(old, new);
    marks
        .iter()
        .filter_map(|(r, style)| {
            if r.end <= start {
                Some((r.clone(), *style))
            } else if r.start >= old_end {
                Some((r.start + new_end - old_end..r.end + new_end - old_end, *style))
            } else {
                None
            }
        })
        .collect()
}

// -- the editor -------------------------------------------------------------

impl Editor {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            doc: Doc::default(),
            pieces: Vec::new(),
            piece_h: std::collections::HashMap::new(),
            open_piece: None,
            shut: Vec::new(),
            sel: Sel::default(),
            many: Default::default(),
            fresh: true,
            placed: None,
            analysis: markdown::analyze(""),
            read_text: None,
            mode: Mode::Live,
            plain: false,
            notebook: None,
            header: false,
            dialect: None,
            wiki: None,
            capitals: None,
            typed: Default::default(),
            look: Look::default(),
            focus: cx.focus_handle(),
            version: 0,
            told: (0, Sel::default()),
            rope: Default::default(),
            scroll: ScrollHandle::new(),
            scroll_margin: 0.,
            foot_covered: 0.,
            maths: None,
            press_room: Edges::default(),
            cache: Rc::new(RefCell::new(Cache::default())),
            marked: None,
            blink_at: Instant::now(),
            blinking: false,
            window: None,
            focused: false,
            away: false,
            focus_subs: None,
            drag: None,
            carry: None,
            looks: None,
            pressed_link: None,
            link_from: None,
            link_over: None,
            edge_scroll: Default::default(),
            keys_due: false,
            reach: None,
            seek: Seek::Rest,
            eye: None,
            pin: None,
            nudge: px(0.),
            short: None,
            hasted: false,
            view: None,
            preferred_x: None,
            lower: None,
            origin: Point::default(),
            painted: false,
            pointer: Cursor::Text,
            pointer_at: (0., 0.),
            read_only: false,
            find_query: String::new(),
            find_options: FindOptions::default(),
            find_invalid: false,
            find: Rc::new(Vec::new()),
            find_at: 0,
            find_from: 0,
            find_on: false,
            find_last: None,
            issues: Vec::new(),
            marks: Vec::new(),
            decor_for: String::new(),
            numbering: None,
            shifting: false,
            hover: None,
            block_copy: false,
            code_hover: None,
            code_copied: None,
            code_run: None,
            ghost: Default::default(),
            finger: Default::default(),
            table_drag: None,
            hold: None,
        }
    }

    /// What a layout goes by, as things stand.
    fn reader(&self) -> Reader<'_> {
        let revealing = self.revealing();
        Reader {
            doc: &self.doc,
            analysis: &self.analysis,
            look: &self.look,
            rhythm: Rhythm::of(&self.look),
            mode: self.mode,
            sel: revealing.then(|| self.sel.range()),
            others: if revealing { self.other_ranges() } else { &[] },
            issues: if self.locked() { &[] } else { &self.issues },
            quiet: None,
            marks: &self.marks,
            hold: self.hold.as_ref(),
            pieces: &self.shut,
            maths: self.maths,
            version: self.version,
        }
    }

    // -- the text -------------------------------------------------------------

    /// Another text: the history, the selection and the scroll start over,
    /// and the view's marks and styles go with the text they stood on.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.doc = Doc::from_text(text);
        self.sel = Sel::default();
        self.one_caret();
        self.fresh = true;
        self.marked = None;
        self.drag = None;
        self.preferred_x = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.eye = None;
        self.reanalyze();
        self.decor_afresh();
        if !self.find_query.is_empty() {
            self.refind();
        }
        cx.notify();
    }

    /// The text as it was changed elsewhere (in the other view of the file,
    /// on the disk), with nobody told and the view where it is: the caret and
    /// what is selected stay by their words, wherever in the text the changes
    /// are. One step of undo, or with `foreign` none: another device's words
    /// are not this hand's to take back, and what it typed before them is.
    pub fn replace_text_quietly(&mut self, text: &str, foreign: bool, cx: &mut Context<Self>) {
        let (old, text) = (self.doc.text(), text.replace("\r\n", "\n").replace('\r', "\n"));
        if old == text {
            return;
        }
        let changes = file_core::merge::edits(&old, &text);
        let before = self.sel;
        // The end of what is selected is by the letter before it, its start by the one after.
        let (start, end) = (self.doc.offset_of(before.start()), self.doc.offset_of(before.end()));
        let end = file_core::merge::carried(end, &changes);
        let start = if before.is_caret() { end } else { file_core::merge::carried(start + 1, &changes).saturating_sub(1).min(end) };
        self.doc.end_step();
        if foreign {
            self.doc.take_foreign(&text);
        } else {
            let mut place = self.doc.places();
            let places = changes.into_iter().map(|(r, with)| (place(r.start), place(r.end), with)).collect();
            drop(place);
            self.doc.replace_many(places, before, before);
        }
        let (start, end) = (self.doc.pos_of(start), self.doc.pos_of(end));
        self.sel = if before.anchor <= before.head { Sel { anchor: start, head: end } } else { Sel { anchor: end, head: start } };
        self.marked = None;
        self.reanalyze();
        self.decor_afresh();
        if !self.find_query.is_empty() {
            self.refind();
            // The one it stood on, which others may have come before.
            if let Some(n) = self.find.iter().position(|(from, _)| *from >= self.sel.start()).filter(|_| self.find_on) {
                self.find_at = n;
            }
        }
        cx.notify();
    }

    pub fn text(&self) -> String {
        self.doc.text()
    }

    /// The text as a rope, made once a reading of it.
    pub fn rope(&self) -> ropey::Rope {
        let mut held = self.rope.borrow_mut();
        if held.as_ref().is_none_or(|(version, _)| *version != self.version) {
            *held = Some((self.version, self.doc.text().into()));
        }
        held.as_ref().map(|(_, rope)| rope.clone()).unwrap_or_default()
    }

    pub fn is_blank(&self) -> bool {
        self.doc.lines().iter().all(|l| l.trim().is_empty())
    }

    pub fn is_empty(&self) -> bool {
        self.doc.line_count() == 1 && self.doc.line(0).is_empty()
    }

    /// Changes made from outside, at byte ranges of the text as it is:
    /// one step of undo. The selection moves with the words it stands
    /// in: past a change before it, and to the end of one made around
    /// it, so a word completed at the caret leaves the caret after it.
    /// A range that begins past the text, over an earlier one or where an
    /// earlier one begins is left out.
    pub fn apply_edits(&mut self, edits: Vec<(Range<usize>, String)>, cx: &mut Context<Self>) {
        let written = self.doc.text();
        let len = written.len();
        let mut edits: Vec<(Range<usize>, String)> = edits.into_iter().filter(|(r, _)| r.start <= r.end && r.start <= len).map(|(r, t)| (r.start..r.end.min(len), t.replace("\r\n", "\n").replace('\r', "\n"))).collect();
        edits.sort_by_key(|(r, _)| (r.start, r.end));
        // Each as places, held to characters' starts, none over another
        // and no two from one place, so the order they are made in is the
        // text's.
        let mut changes: Vec<(Pos, Pos, String)> = Vec::with_capacity(edits.len());
        let mut spans: Vec<(usize, usize, usize)> = Vec::with_capacity(edits.len());
        let mut last: Option<(usize, usize)> = None;
        let mut place = self.doc.places();
        for (r, text) in edits {
            let (from, to) = (written.floor_char_boundary(r.start), written.floor_char_boundary(r.end));
            let (a, b) = (place(from), place(to));
            if last.is_some_and(|(start, end)| from < end || from == start) || (from == to && text.is_empty()) {
                continue;
            }
            last = Some((from, to));
            spans.push((from, to, text.len()));
            changes.push((a, b, text));
        }
        drop(place);
        if changes.is_empty() {
            return;
        }
        // Where a byte of the text as it was stands after the changes: past
        // each change that ends at or before it, and at the end of what a
        // change around it put in.
        let moved = |at: usize| {
            let mut shift = 0isize;
            for &(from, to, put) in &spans {
                if at >= to {
                    shift += put as isize - (to - from) as isize;
                } else if at > from {
                    return (from as isize + shift + put as isize).max(0) as usize;
                } else {
                    break;
                }
            }
            (at as isize + shift).max(0) as usize
        };
        let before = self.sel;
        let (anchor, head) = (moved(self.doc.offset_of(before.anchor)), moved(self.doc.offset_of(before.head)));
        self.doc.end_step();
        self.doc.replace_many(changes, before, before);
        self.doc.end_step();
        self.sel = Sel { anchor: self.doc.pos_of(anchor), head: self.doc.pos_of(head) };
        self.marked = None;
        self.reanalyze();
        if !self.find_query.is_empty() {
            self.refind();
        }
        self.text_changed();
        self.seek = Seek::Caret;
        self.preferred_x = None;
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    // -- the selection ----------------------------------------------------------

    /// The byte of the text the caret is at.
    pub fn caret_byte(&self) -> usize {
        self.doc.offset_of(self.sel.head)
    }

    /// The selection in bytes of the text, in order; empty for a caret.
    pub fn selection_bytes(&self) -> Range<usize> {
        let (a, b) = self.sel.range();
        self.doc.offset_of(a)..self.doc.offset_of(b)
    }

    /// The selection put at bytes of the text, from its start to the
    /// caret at its end, each held to the text and to a character's start;
    /// the view is brought to it. The keyboard stays where it is.
    pub fn set_selection_bytes(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        let (a, b) = (self.doc.pos_of(range.start.min(range.end)), self.doc.pos_of(range.end.max(range.start)));
        self.sel = Sel { anchor: a, head: b };
        self.preferred_x = None;
        self.seek = Seek::Caret;
        self.kick_blink(cx);
        cx.notify();
    }

    /// `set_selection_bytes` for a caret brought from the other view of the
    /// same text: the view stays where it is.
    pub fn carry_selection(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        self.sel = Sel { anchor: self.doc.pos_of(range.start), head: self.doc.pos_of(range.end) };
        self.preferred_x = None;
        cx.notify();
    }

    pub fn has_selection(&self) -> bool {
        let (a, b) = self.sel.range();
        a != b
    }

    pub fn selection_text(&self) -> String {
        let (a, b) = self.sel.range();
        self.doc.slice(a, b)
    }

    /// Where the caret was last drawn, in the window: its bar, whether or
    /// not it shows at this moment of its blink. None before the first
    /// drawing.
    pub fn caret_bounds(&self) -> Option<Bounds<Pixels>> {
        if !self.painted {
            return None;
        }
        let at = self.caret_at(self.sel.head)?;
        Some(Bounds::new(point(self.origin.x + px(at.x), self.origin.y + px(at.bar_y)), size(px(CARET_W), px(at.bar_h))))
    }

    /// The byte of the text under a point of the window, from the last
    /// drawing. (A press on a markdown file as it reads lands the
    /// caret where it was.)
    pub fn offset_at(&self, at: Point<Pixels>) -> Option<usize> {
        if !self.painted {
            return None;
        }
        let local = (f32::from(at.x - self.origin.x), f32::from(at.y - self.origin.y));
        let pos = self.pos_at(local.0, local.1.max(0.), &self.cache.borrow())?;
        Some(self.doc.offset_of(pos))
    }

    /// Whether the caret is on the first row the editor shows, and
    /// whether on its last: an arrow there leaves it.
    pub fn caret_rows(&self) -> (bool, bool) {
        let Some(at) = self.caret_at(self.sel.head) else { return (true, true) };
        let total = self.cache.borrow().total;
        (at.y < 1., at.y + at.h + 1. >= total)
    }

    /// The byte at `x` on the first row, or the last: where an arrow
    /// that came from over or under the editor lands.
    pub fn row_offset(&self, x: Pixels, last: bool) -> Option<usize> {
        if !self.painted {
            return None;
        }
        let total = self.cache.borrow().total;
        let y = if last { (total - 1.).max(0.) } else { 1. };
        let pos = self.pos_at(f32::from(x - self.origin.x), y, &self.cache.borrow())?;
        Some(self.doc.offset_of(pos))
    }

    /// Whether it has been drawn yet.
    pub fn painted(&self) -> bool {
        self.painted
    }

    /// Whether an input method has words in the making here.
    pub fn composing(&self) -> bool {
        self.marked.is_some()
    }

    /// The selection carried a row down or up (⇧↓, ⇧↑), or to the text's
    /// end or start (⇧⌘↓, ⇧⌘↑).
    pub fn select_on(&mut self, down: bool, all: bool, cx: &mut Context<Self>) {
        match (all, down) {
            (false, _) => self.vertical(down, true, cx),
            (true, true) => {
                let end = self.doc.end();
                self.move_to(end, true, cx)
            }
            (true, false) => self.move_to(Pos::default(), true, cx),
        }
    }

    /// A drag that selects begins at the caret, as a press there begins
    /// one: the pointer's moves carry it from here. (A drag that
    /// began on a markdown file's drawing before this field was open.)
    pub fn begin_drag(&mut self) {
        let at = self.sel.head;
        self.sel = Sel { anchor: at, head: at };
        self.drag = Some((Grain::Char, at, at));
    }

    /// All of the text selected, as ⌘A selects it.
    pub fn select_whole(&mut self, cx: &mut Context<Self>) {
        self.sel = Sel { anchor: Pos::default(), head: self.doc.end() };
        cx.notify();
    }

    /// Where a line's row stands in the window, from the last drawing,
    /// and where the text ends. (A markdown file's structure, and
    /// a press under its last line.)
    pub fn line_top(&self, line: usize) -> Option<Pixels> {
        if !self.painted {
            return None;
        }
        Some(self.origin.y + px(*self.cache.borrow().tops.get(line)?))
    }

    /// How far under a line's top the middle of its first row is.
    pub fn line_middle(&self, line: usize) -> Option<Pixels> {
        let at = self.caret_at(Pos::new(line, 0))?;
        Some(px(at.y + at.h / 2. - *self.cache.borrow().tops.get(line)?))
    }

    /// The first line that begins at a place in the window or under it.
    pub fn line_from(&self, y: Pixels) -> Option<usize> {
        let cache = self.cache.borrow();
        let down = f32::from(y - self.origin.y);
        self.painted.then(|| cache.tops.partition_point(|top| *top < down).min(self.doc.line_count().saturating_sub(1)))
    }

    /// The caret's line and its byte in it.
    pub fn caret_place(&self) -> (usize, usize) {
        (self.sel.head.line, self.sel.head.col)
    }

    pub fn foot(&self) -> Option<Pixels> {
        self.painted.then(|| self.origin.y + px(self.cache.borrow().total))
    }

    /// How tall the text is, as it was last laid out.
    pub fn tall(&self) -> f32 {
        self.cache.borrow().total
    }

    /// Whether a drag that selects is under way.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Where a point of the window stands to a drag under way: past the
    /// editor's foot (true), over its top (false), or neither (None).
    pub fn drag_beyond(&self, at: Point<Pixels>) -> Option<bool> {
        self.drag?;
        let y = f32::from(at.y - self.origin.y);
        if y < 0. {
            Some(false)
        } else if y > self.cache.borrow().total {
            Some(true)
        } else {
            None
        }
    }

    /// A drag under way carried to a point of the window, as the pointer
    /// moving there would carry it.
    pub fn drag_to(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let (x, y) = (f32::from(at.x - self.origin.x), f32::from(at.y - self.origin.y));
        self.drag_at(x, y, cx);
    }

    /// A drag's pointer at a point of the window. Held by an edge of what
    /// shows, or past it, it moves the page for as long as it is held.
    fn drag_held(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let delta = self.view.and_then(|(view, _)| gpui_component::scroll::AutoScroll::compute_delta(at.y, view));
        self.edge_scroll.last_drag_position = Some(at);
        self.edge_scroll.set(delta, cx, |delta, e, cx| {
            let (Some(at), true) = (e.edge_scroll.last_drag_position, e.drag.is_some() || e.carry.is_some()) else { return e.edge_scroll.stop() };
            let offset = e.scroll.offset();
            let to = (offset.y - delta).clamp(-e.scroll.max_offset().y.max(px(0.)), px(0.));
            if to != offset.y {
                e.scroll.set_offset(point(offset.x, to));
                e.origin.y += to - offset.y;
                e.drag_in_view(at, cx);
                e.seek = Seek::Rest;
                cx.notify();
            }
        });
        self.drag_in_view(at, cx);
        // The page goes by the edge alone while it moves so.
        if delta.is_some() {
            self.seek = Seek::Rest;
        }
    }

    /// The drag carried to a point, or to the line in sight nearest it.
    fn drag_in_view(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let y = self.view.map_or(at.y, |(view, _)| at.y.clamp(view.top(), (view.bottom() - px(1.)).max(view.top())));
        self.drag_to(point(at.x, y), cx);
    }

    fn drag_at(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        if self.carry.is_some() {
            let place = self.pos_at(x, y.max(0.), &self.cache.borrow());
            if let Some(p) = place {
                self.carry_to(p, cx);
            }
            return;
        }
        if self.many.column.is_some() {
            return self.column_to(x, y, cx);
        }
        let Some((grain, a, b)) = self.drag else { return };
        let Some(p) = self.pos_at(x, y.max(0.), &self.cache.borrow()) else { return };
        let p = if grain == Grain::Word { self.letter_under(x, y.max(0.), p) } else { p };
        let (pa, pb) = self.grain_range(p, grain);
        let (anchor, head) = if pa < a { (b, pa) } else { (a, pb.max(b)) };
        let head = self.held_to(anchor, head);
        if self.sel != (Sel { anchor, head }) {
            self.sel = Sel { anchor, head };
            self.seek = Seek::Caret;
            if anchor != head {
                self.pressed_link = None;
            }
            cx.notify();
        }
    }

    /// Words put before the text and after it, outside the history: the
    /// selection and a drag under way stay on the words they were on.
    /// (A markdown file's field taking in the blocks around it.)
    pub fn grow(&mut self, before: &str, after: &str, cx: &mut Context<Self>) {
        let doc = &self.doc;
        let (anchor, head) = (doc.offset_of(self.sel.anchor), doc.offset_of(self.sel.head));
        let drag = self.drag.map(|(grain, a, b)| (grain, doc.offset_of(a), doc.offset_of(b)));
        let text = format!("{before}{}{after}", doc.text());
        self.doc = Doc::from_text(&text);
        let n = before.len();
        let doc = &self.doc;
        self.sel = Sel { anchor: doc.pos_of(anchor + n), head: doc.pos_of(head + n) };
        self.drag = drag.map(|(grain, a, b)| (grain, doc.pos_of(a + n), doc.pos_of(b + n)));
        self.marked = None;
        self.reanalyze();
        self.decor_afresh();
        if !self.find_query.is_empty() {
            self.refind();
        }
        cx.notify();
    }

    /// A press that is the words' and not in them: under a finger the system's
    /// keyboard comes for it too.
    pub(crate) fn asks_for_keys(&mut self, window: &mut Window) {
        if crate::touch::ON {
            self.call_keys(window);
        }
    }

    /// The caret at the end, and the view with it. A table the text ends in
    /// gets a line under it to write on: there is no other place there.
    pub fn move_to_end(&mut self, cx: &mut Context<Self>) {
        let end = self.doc.end();
        if !self.locked() && (self.analysis.table_at(end.line).is_some() || self.whole_line(end.line)) {
            self.doc.end_step();
            self.replace_range(end, end, "\n\n", cx);
            self.doc.end_step();
        }
        let end = self.doc.end();
        self.move_to(end, false, cx);
    }

    // -- how it shows -------------------------------------------------------------

    /// A change of how the text is shown. The keyboard stays where it is.
    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.mode != mode {
            let was_reading = self.mode == Mode::Reading;
            self.mode = mode;
            self.marked = None;
            self.seek = Seek::Caret;
            if was_reading && self.focused {
                self.kick_blink(cx);
            }
            cx.notify();
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The room beside a cell's words, at the look's scale.
    fn cell_x(&self) -> f32 {
        CELL_X * self.look.k
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        if self.look != look {
            self.look = look;
            cx.notify();
        }
    }

    pub fn look(&self) -> &Look {
        &self.look
    }

    /// A text that takes no change, and still selects, copies and finds.
    /// Give each block of code a copy button under the pointer.
    pub fn set_block_copy(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.block_copy != on {
            self.block_copy = on;
            self.code_hover = None;
            cx.notify();
        }
    }

    /// The block of code drawn on a plate under a point from the
    /// element's top left: its first and last line.
    fn code_block_under(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        if !self.block_copy {
            return None;
        }
        let cache = self.cache.borrow();
        let reader = self.reader();
        self.analysis.code_blocks.iter().filter(|b| b.markup.is_none() && !self.shut.iter().any(|(f, l, _)| *f <= b.first && b.last <= *l)).find_map(|b| {
            let top = *cache.tops.get(b.first)?;
            let bottom = cache.tops.get(b.last)? + cache.entries.get(b.last)?.height;
            let inset = reader.column_of(self.analysis.lines.get(b.first)?);
            (y >= top && y < bottom && x >= inset && x <= cache.width).then_some((b.first, b.last))
        })
    }

    /// Where a block's copy button stands, from the element's top left:
    /// in the plate's top right corner, or where its language's mark is
    /// there, just left of the mark and centered on it.
    fn code_copy_box(&self, first: usize) -> Option<Bounds<Pixels>> {
        let cache = self.cache.borrow();
        let top = *cache.tops.get(first)?;
        let mark = match cache.entries.get(first).map(|e| &*e.row) {
            Some(Row::Pad { lang: Some((l, ..)), .. }) => Some(f32::from(l.width()) + MARK_IN - MARK_BEARING + MARK_ICON + 5.),
            _ => None,
        };
        let (right, y) = match mark {
            Some(w) => (cache.width - w - COPY_GAP, top + MARK_IN - MARK_ICON_PAD + MARK_ICON / 2. - COPY_SIDE / 2.),
            None => (cache.width - COPY_IN, top + COPY_IN),
        };
        Some(Bounds::new(point(px(right - COPY_SIDE), px(y)), size(px(COPY_SIDE), px(COPY_SIDE))))
    }

    /// Give each cell of a notebook's code a run button, with the first lines
    /// of those that are at work or wait; none where nothing can be run.
    pub fn set_code_run(&mut self, busy: Option<Vec<usize>>, cx: &mut Context<Self>) {
        if self.code_run != busy {
            self.code_run = busy;
            cx.notify();
        }
    }

    /// Whether the block that begins at a line is a cell that can be run.
    fn runs_at(&self, first: usize) -> bool {
        let mark = self.doc.line(first).trim_start_matches('`');
        self.code_run.is_some() && mark.starts_with('{') && !mark.starts_with("{raw")
    }

    /// Whether the caret is in such a cell.
    pub fn in_code_cell(&self) -> bool {
        self.analysis.code_block_at(self.sel.head.line).is_some_and(|b| self.runs_at(b.first))
    }

    /// Where a block's run button stands: left of its copy button.
    fn code_run_box(&self, first: usize) -> Option<Bounds<Pixels>> {
        self.runs_at(first).then_some(())?;
        let b = self.code_copy_box(first)?;
        Some(Bounds::new(point(b.origin.x - px(COPY_SIDE + COPY_GAP), b.origin.y), b.size))
    }

    /// Whether a point is on the run button of the block under it.
    fn on_code_run(&self, x: f32, y: f32) -> bool {
        self.code_hover.and_then(|(f, _)| self.code_run_box(f)).is_some_and(|b| b.contains(&point(px(x), px(y))))
    }

    /// Follow the pointer over the blocks of code; whether that changed.
    fn point_at_code(&mut self, x: f32, y: f32) -> bool {
        let under = self.code_block_under(x, y).map(|(f, _)| f);
        if under != self.code_hover.map(|(f, _)| f) {
            self.code_hover = under.map(|f| (f, Instant::now()));
            return true;
        }
        false
    }

    /// Whether a point is on the copy button of the block under it.
    fn on_code_copy(&self, x: f32, y: f32) -> bool {
        self.code_hover.and_then(|(f, _)| self.code_copy_box(f)).is_some_and(|b| b.contains(&point(px(x), px(y))))
    }

    /// A press on a block's copy button: its code, as written, to the
    /// clipboard, its fences and the indent it stands at left out.
    fn press_code_copy(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        if self.on_code_run(x, y) {
            if let Some((first, _)) = self.code_hover {
                cx.emit(EditorEvent::RunCode(first));
            }
            return true;
        }
        if !self.on_code_copy(x, y) {
            return false;
        }
        let Some((first, _)) = self.code_hover else { return false };
        let Some(b) = self.analysis.code_blocks.iter().find(|b| b.first == first) else { return false };
        let fence = self.doc.line(b.first);
        let indent = fence.len() - fence.trim_start().len();
        let last = if b.closed { b.last.saturating_sub(1) } else { b.last };
        let code: Vec<&str> = (b.first + 1..=last).filter(|&l| l < self.doc.line_count()).map(|l| {
            let line = self.doc.line(l);
            let cut = line.len() - line.trim_start().len();
            &line[cut.min(indent)..]
        }).collect();
        cx.write_to_clipboard(ClipboardItem::new_string(code.join("\n")));
        self.code_copied = Some((first, Instant::now()));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        true
    }

    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        if self.read_only != read_only {
            self.read_only = read_only;
            cx.notify();
        }
    }

    /// How far the caret is kept from the top and foot of the scroller
    /// around the editor: the height of its edge fade, where it has one.
    pub fn set_scroll_margin(&mut self, margin: f32) {
        self.scroll_margin = margin.max(0.);
    }

    /// How much of the view's foot something that stands over the page covers:
    /// the caret is kept above it.
    pub fn set_foot_covered(&mut self, covered: f32) {
        if self.foot_covered != covered {
            self.foot_covered = covered;
            if self.focused {
                self.seek = Seek::Caret;
            }
        }
    }

    /// Whether a formula among words (`$…$`) is drawn as it reads while the caret
    /// is not by it.
    pub fn set_maths(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.maths.is_some() != on {
            self.maths = on.then_some(0);
            cx.notify();
        }
    }

    /// The formulas that are to be drawn and were never set, each once. Setting
    /// one takes its time, so it is the view's around to do, off the window's
    /// thread, and `formulas_set` says it is done.
    pub fn formulas_due(&self) -> Vec<String> {
        if self.maths.is_none() {
            return Vec::new();
        }
        let reader = self.reader();
        let mut due = std::collections::BTreeSet::new();
        for s in self.analysis.spans.iter().filter(|s| s.kind == SpanKind::Math) {
            let src = reader.formula_source(s).filter(|_| !reader.by_caret(s));
            due.extend(src.filter(|src| file_core::math::known(src, file_core::math::Dialect::Tex, false).is_none()).map(str::to_string));
        }
        due.into_iter().collect()
    }

    pub fn formulas_set(&mut self, cx: &mut Context<Self>) {
        self.maths = self.maths.map(|n| n + 1);
        cx.notify();
    }

    /// The window it was drawn in is gone, with nobody left to say the keyboard
    /// went too: its caret would blink on for no one.
    pub fn window_gone(&mut self) {
        self.focused = false;
    }

    /// How far past the editor's box a press is still its own: the room
    /// around it where the pointer is the words' pointer. A press there
    /// is taken at the nearest place in the box, so beside a line the
    /// caret goes to that line's end or start, and above the first line
    /// or under the last into that line, under the pointer. What the
    /// scroller around the editor cuts off is out of reach.
    pub fn set_press_room(&mut self, room: Edges<Pixels>) {
        self.press_room = room;
    }

    /// The view's own styles over the words, by bytes of the text as it
    /// is now, drawn over the editor's own: a color, a weight, an italic,
    /// a ground, an underline, a strike, code's face (`Mark`). They move with the words as the
    /// text changes, until they are set again.
    pub fn set_marks(&mut self, marks: Vec<(Range<usize>, Mark)>, cx: &mut Context<Self>) {
        let mut marks: Vec<(Range<usize>, Mark)> = marks.into_iter().filter(|(r, _)| r.start < r.end).collect();
        marks.sort_by_key(|(r, _)| (r.start, r.end));
        if self.marks != marks {
            self.marks = marks;
            cx.notify();
        }
    }

    /// The spelling and grammar marks to draw, by bytes of the text as it
    /// is now: a wavy line under each, in the look's two inks. They move
    /// with the words as the text changes, until they are set again, and
    /// do not show on a text that takes no change.
    pub fn set_issues(&mut self, issues: Vec<Issue>, cx: &mut Context<Self>) {
        let mut issues: Vec<Issue> = issues.into_iter().filter(|i| i.range.start < i.range.end).collect();
        issues.sort_by_key(|i| (i.range.start, i.range.end));
        self.hush(&mut issues);
        if self.issues != issues {
            self.issues = issues;
            cx.notify();
        }
    }

    /// No mark on what an input method is composing: pinyin is no word yet.
    fn hush(&self, issues: &mut Vec<Issue>) {
        if let Some((a, b)) = self.marked {
            let (a, b) = (self.doc.offset_of(a), self.doc.offset_of(b));
            issues.retain(|i| i.range.end <= a || b <= i.range.start);
        }
    }

    /// The marks as they stand now, moved with the words since they were set.
    pub fn issues(&self) -> &[Issue] {
        &self.issues
    }

    /// Where the marks of footnotes stand, of those the text has the notes
    /// of, in bytes of the text and in order.
    pub fn footnotes(&self) -> Vec<Range<usize>> {
        let text = self.doc.text();
        let known = |mark: &str| text.match_indices(mark).any(|(i, _)| text[i + mark.len()..].starts_with(':') && (i == 0 || text[..i].ends_with(['\n', ' '])));
        self.analysis.spans.iter().filter(|s| s.kind == SpanKind::Footnote).filter(|s| text.get(s.range.clone()).is_some_and(known)).map(|s| s.range.clone()).collect()
    }

    /// What of the text is prose, for a check of its writing: the whole
    /// text with all that is not prose blanked byte for byte (code, marks,
    /// addresses, a table's bars), so a place in it is a place in the
    /// text, and its runs, one to a block.
    pub fn prose(&self) -> (String, Vec<markdown::Prose>) {
        markdown::prose(&self.doc.text(), &self.analysis)
    }

    /// Whether a byte is in words (`in_words`).
    fn words_at(&self, at: usize) -> bool {
        let pos = self.doc.pos_of(at);
        in_words(&self.analysis, pos.line, &self.doc.slice(Pos::new(pos.line, 0), pos), at)
    }

    /// A text the marks and styles were not made on: they go.
    fn decor_afresh(&mut self) {
        self.issues.clear();
        self.marks.clear();
        self.numbering = None;
        let new = self.doc.text();
        self.eye_on(&new);
        self.decor_for = new;
    }

    /// The line the eye is on, by where it is in the text as it is now. One a
    /// change joined to another or parted holds nothing.
    fn eye_on(&mut self, new: &str) {
        let Some((line, y)) = self.eye else { return };
        self.eye = carried_line(&self.decor_for, new, line).map(|line| (line, y));
    }

    /// One change of the text: the marks and styles move with the words.
    fn text_changed(&mut self) {
        let new = self.doc.text();
        // Several carets touched as many places: what stands between them stays.
        if let Some((_, made)) = self.many.made.take().filter(|(revision, _)| *revision == self.doc.revision) {
            self.issues = many::carried_over(&self.issues.drain(..).map(|i| (i.range.clone(), i)).collect::<Vec<_>>(), &made).into_iter().map(|(range, i)| Issue { range, ..i }).collect();
            self.marks = many::carried_over(&self.marks, &made);
            self.eye_on(&new);
            self.decor_for = new;
            return;
        }
        if !self.issues.is_empty() {
            let mut issues = check::carry(&self.decor_for, &new, &self.issues);
            self.hush(&mut issues);
            self.issues = issues;
        }
        if !self.marks.is_empty() {
            self.marks = carry_marks(&self.decor_for, &new, &self.marks);
        }
        self.eye_on(&new);
        self.decor_for = new;
    }

    /// The mark at a place, as its menu needs it.
    pub fn issue_at(&self, offset: usize) -> Option<MenuIssue> {
        if self.locked() {
            return None;
        }
        let i = self.issues.iter().find(|i| i.range.start <= offset && offset <= i.range.end)?;
        let words = self.decor_for.get(i.range.clone())?.to_string();
        Some(MenuIssue { range: i.range.clone(), words, fixes: i.fixes.clone(), spelling: i.kind == Kind::Spelling, rule: i.rule.clone() })
    }

    /// A correction where the marked words were, one step of undo. The
    /// range was read when the menu opened: it must still be whole
    /// characters of the text there is now.
    pub fn fix_issue(&mut self, range: Range<usize>, with: &str, cx: &mut Context<Self>) {
        if self.locked() || self.doc.text().get(range.clone()).is_none() {
            return;
        }
        let (a, b) = (self.doc.pos_of(range.start), self.doc.pos_of(range.end));
        self.doc.end_step();
        self.replace_range(a, b, with, cx);
        self.doc.end_step();
    }

    // -- find ---------------------------------------------------------------

    /// A find begins here: from the selection's start, or the caret. The
    /// selection as it reads, when it is on one line, for the find's field.
    pub fn begin_find(&mut self) -> Option<String> {
        self.find_from = self.selection_bytes().start;
        self.find_on = false;
        let (a, b) = self.sel.range();
        if a == b || a.line != b.line {
            return None;
        }
        let reader = Reader { sel: None, others: &[], ..self.reader() };
        Some(markdown::visible_part(self.doc.line(a.line), a.col, b.col, &reader.hidden_on(a.line))).filter(|s| !s.trim().is_empty())
    }

    /// Every place the phrase is in what the text reads as, read as
    /// `options` say, and the find on the first from where it began,
    /// which becomes the selection and is brought into view. A find opened
    /// on what it last looked for goes nowhere yet.
    pub fn find_with(&mut self, query: &str, options: FindOptions, cx: &mut Context<Self>) {
        let again = !self.find_on && self.sel.is_caret() && self.find_last.as_ref().is_some_and(|(q, o)| q == query && *o == options);
        self.find_query = query.to_string();
        self.find_options = options;
        if !query.is_empty() {
            self.find_last = Some((query.to_string(), options));
        }
        self.refind();
        let from = self.find_from;
        self.find_at = self.find.iter().position(|(_, b)| self.doc.offset_of(*b) >= from).unwrap_or(0);
        if self.find.is_empty() || again {
            cx.notify();
        } else {
            self.find_go(cx);
        }
    }

    /// The match after the selection of what was last looked for, or the one
    /// before it, round the ends, with the find's card out or away. False
    /// where nothing was.
    fn find_beside(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        let Some((query, options)) = self.find_last.clone() else { return false };
        let out = !self.find_query.is_empty();
        (self.find_query, self.find_options) = (query, options);
        self.refind();
        let (a, b) = self.sel.range();
        let at = if forward { self.find.iter().position(|m| m.0 >= b && *m != (a, b)) } else { self.find.iter().rposition(|m| m.1 <= a && *m != (a, b)) };
        self.find_at = at.unwrap_or(if forward { 0 } else { self.find.len().saturating_sub(1) });
        self.find_go(cx);
        if !out {
            self.end_find(cx);
        }
        true
    }

    /// What is selected on one line, or the word the caret is in, is what a
    /// find looks for next. Whether there is any.
    fn seek_selected(&mut self) -> bool {
        let (mut a, mut b) = self.sel.range();
        if a == b {
            let word = self.doc.word_at(a);
            (a, b) = (Pos::new(a.line, word.start), Pos::new(a.line, word.end));
        }
        if a.line != b.line {
            return false;
        }
        let reader = Reader { sel: None, others: &[], ..self.reader() };
        let words = markdown::visible_part(self.doc.line(a.line), a.col, b.col, &reader.hidden_on(a.line));
        if words.trim().is_empty() {
            return false;
        }
        self.find_last = Some((words, FindOptions { regex: false, ..self.find_options }));
        true
    }

    /// The find is over: the match it stood on stays selected, and a
    /// piece it was in stays open as written, as the keyboard comes back.
    pub fn end_find(&mut self, cx: &mut Context<Self>) {
        if let Some(first) = self.find_piece() {
            self.open_piece = Some(first);
        }
        self.find_query.clear();
        self.find_invalid = false;
        self.find = Rc::new(Vec::new());
        self.find_at = 0;
        cx.notify();
    }

    /// What the text reads as, as a find reads it (`reading_of`).
    fn reading(&self) -> (Reading, Vec<(Range<usize>, Range<usize>)>) {
        let reader = self.reader();
        reading_of(&reader, self.dialect.is_none() && !self.plain, &self.whole_lines())
    }

    /// The matches found again, as the text is now.
    fn refind(&mut self) {
        let finder = Finder::new(&self.find_query, self.find_options);
        self.find_invalid = finder.invalid();
        let found: Vec<(Pos, Pos)> = if self.find_query.is_empty() || self.find_invalid {
            Vec::new()
        } else {
            let (reading, _) = self.reading();
            let mut place = self.doc.places();
            finder.find(&reading).into_iter().map(|f| (place(f.source.start), place(f.source.end))).collect()
        };
        self.find = Rc::new(found);
        if self.find_at >= self.find.len() {
            self.find_at = 0;
        }
    }

    /// The piece the match the find stands on is in, which is open as
    /// written while it is: the reading view's drawing of it has no
    /// place to show the match.
    fn find_piece(&self) -> Option<usize> {
        if !self.find_on {
            return None;
        }
        let &(a, b) = self.find.get(self.find_at)?;
        self.pieces.iter().find(|p| p.stop.is_none() && p.first <= a.line && b.line <= p.last).map(|p| p.first)
    }

    fn find_go(&mut self, cx: &mut Context<Self>) {
        let Some(&(a, b)) = self.find.get(self.find_at) else { return };
        self.find_on = true;
        self.sel = Sel { anchor: a, head: b };
        if let Some(first) = self.find_piece() {
            self.open_piece = Some(first);
        }
        self.preferred_x = None;
        self.seek = Seek::Place;
        self.kick_blink(cx);
        cx.notify();
    }

    /// The next match, or the one before, round the ends.
    pub fn find_step(&mut self, delta: i64, cx: &mut Context<Self>) {
        let n = self.find.len() as i64;
        if n == 0 {
            return;
        }
        // The first step from the caret is to the match it was on already.
        let delta = if self.find_on { delta } else { delta.min(0) };
        self.find_at = (self.find_at as i64 + delta).rem_euclid(n) as usize;
        self.find_go(cx);
    }

    /// The line of each match, in order.
    pub fn found_lines(&self) -> Vec<usize> {
        self.find.iter().map(|(a, _)| a.line).collect()
    }

    /// The find on a match by its place among them.
    pub fn find_to(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.find_at = ix.min(self.find.len().saturating_sub(1));
        self.find_go(cx);
    }

    /// The page to a line, which stands in its upper part: a frame a find is in.
    pub fn go_to_line(&mut self, line: usize, cx: &mut Context<Self>) {
        self.find_on = false;
        self.sel = Sel::caret(Pos::new(line.min(self.doc.line_count() - 1), 0));
        self.fresh = false;
        self.hold_whole();
        self.seek = Seek::Place;
        cx.notify();
    }

    /// How many matches, which of them the find stands on from 1 (0 while it
    /// stands on none), and whether the phrase is a regular expression that
    /// does not parse.
    pub fn find_state(&self) -> (usize, usize, bool) {
        (self.find.len(), if self.find_on && !self.find.is_empty() { self.find_at + 1 } else { 0 }, self.find_invalid)
    }

    /// What was last looked for.
    pub fn sought(&self) -> Option<String> {
        self.find_last.as_ref().map(|(words, _)| words.clone())
    }

    /// The matches of a phrase shown, with the page and the caret where they
    /// are: a find gone on with from the other side of the file.
    pub fn find_quietly(&mut self, query: &str, options: FindOptions, cx: &mut Context<Self>) {
        self.find_from = self.selection_bytes().start;
        self.find_on = false;
        (self.find_query, self.find_options) = (query.to_string(), options);
        if !query.is_empty() {
            self.find_last = Some((query.to_string(), options));
        }
        self.refind();
        let (from, sel) = (self.find_from, self.sel.range());
        self.find_at = self.find.iter().position(|(_, b)| self.doc.offset_of(*b) >= from).unwrap_or(0);
        self.find_on = self.find.get(self.find_at) == Some(&sel);
        cx.notify();
    }

    /// The match the find stands on written over with `with` (its groups
    /// filled, for a regular expression), the marks around it kept as
    /// `doc_edit::replace_edits` says: one step of undo. The find goes on
    /// to the next match after what was put in, round the end.
    pub fn replace_found(&mut self, with: &str, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let (reading, spans) = self.reading();
        let finder = Finder::new(&self.find_query, self.find_options);
        let Some(found) = finder.find(&reading).into_iter().nth(self.find_at) else { return };
        let put = finder.replacement(&reading, &found, with);
        let edits = file_core::doc_edit::replace_edits(&reading, &spans, &found, &put);
        let Some(after) = edits.first().map(|(r, w)| r.start + w.len()) else { return };
        self.apply_edits(edits, cx);
        self.find_from = after;
        let from = self.find_from;
        self.find_at = self.find.iter().position(|(a, _)| self.doc.offset_of(*a) >= from).unwrap_or(0);
        self.find_go(cx);
    }

    /// Every match written over, one step of undo.
    pub fn replace_all_found(&mut self, with: &str, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let (reading, spans) = self.reading();
        let finder = Finder::new(&self.find_query, self.find_options);
        let edits: Vec<(Range<usize>, String)> = finder.find(&reading).iter().flat_map(|found| file_core::doc_edit::replace_edits(&reading, &spans, found, &finder.replacement(&reading, found, with))).collect();
        if edits.is_empty() {
            return;
        }
        self.apply_edits(edits, cx);
        self.find_at = 0;
        cx.notify();
    }

    /// The text is read, not written.
    pub fn reads(&self) -> bool {
        self.mode == Mode::Reading
    }

    /// Whether the text takes no change: one that is read only, or one
    /// shown as it reads. Nothing else about it is less: it selects,
    /// copies and finds as any text does, so the lock is on what changes
    /// the text, each change checking it, and never on the pointer or
    /// the keyboard. A task's box is the one thing ticked through it
    /// (`toggle_task_on`).
    pub fn locked(&self) -> bool {
        self.read_only || self.mode == Mode::Reading
    }

    /// Whether the marks around the caret are shown: only while the
    /// keyboard is in the editor, and never as the text reads.
    fn revealing(&self) -> bool {
        self.focused && self.mode != Mode::Reading
    }

    /// It is drawn in another window from here on, whose word on the keyboard
    /// it goes by: asked for again at the next draw.
    pub(crate) fn move_window(&mut self, cx: &mut Context<Self>) {
        self.focus_subs = None;
        self.window = None;
        cx.notify();
    }

    /// The keyboard came or went: the marks around the caret show only
    /// while it is here, the caret begins to blink as it arrives, and the
    /// view around is told.
    fn set_focused(&mut self, now: bool, notify: bool, cx: &mut Context<Self>) {
        if self.focused == now {
            return;
        }
        self.focused = now;
        if now {
            // The keyboard back with the caret in a piece: it opens again,
            // as it was when the keyboard left.
            if self.sel.is_caret() {
                let line = self.sel.head.line;
                if let Some(first) = self.pieces.iter().find(|p| p.stop.is_none() && p.first <= line && line <= p.last).map(|p| p.first) {
                    self.open_piece = Some(first);
                }
            }
            self.kick_blink(cx);
            cx.emit(EditorEvent::Focused);
        } else {
            self.loud();
            cx.emit(EditorEvent::Blurred);
        }
        if notify {
            cx.notify();
        }
    }

    /// The link at a point of the page, as its menu needs it.
    fn link_at(&self, x: f32, y: f32) -> Option<MenuLink> {
        let Some(Hit::Link(Target::Link(url))) = self.hit(x, y) else { return None };
        let p = self.pos_at(x, y, &self.cache.borrow())?;
        let at = self.doc.offset_of(p);
        let span = self.analysis.line_spans.get(p.line)?.iter().map(|&ix| &self.analysis.spans[ix]).find(|s| matches!(s.kind, SpanKind::Link(_)) && s.range.start <= at && at <= s.range.end);
        let slice = |a: usize, b: usize| self.doc.slice(self.doc.pos_of(a), self.doc.pos_of(b));
        let (words, raw, at) = span.map(|s| (slice(s.open.end, s.close.start), slice(s.range.start, s.range.end), s.range.clone())).unwrap_or((String::new(), String::new(), at..at));
        Some(MenuLink { url, words, raw, at })
    }

    /// Whether the caret or the selection is in the link at a point of
    /// the page: it is being written, so a press there puts the caret, and
    /// ⌘ and a press follow it.
    fn writing_link(&self, x: f32, y: f32) -> bool {
        let Some(p) = self.pos_at(x, y, &self.cache.borrow()) else { return false };
        let at = self.doc.offset_of(p);
        let (a, b) = self.sel.range();
        let (ga, gb) = (self.doc.offset_of(a), self.doc.offset_of(b));
        self.analysis.line_spans.get(p.line).is_some_and(|spans| {
            spans.iter().map(|&ix| &self.analysis.spans[ix]).any(|s| matches!(s.kind, SpanKind::Link(_)) && s.range.start <= at && at <= s.range.end && ga <= s.range.end && gb >= s.range.start)
        })
    }

    /// A right click off a link: a press inside the selection leaves it,
    /// one on a word selects the word, as a Mac's text does, and one on
    /// nothing puts the caret there, for a paste.
    fn select_for_menu(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(p) = self.pos_at(x, y, &self.cache.borrow()) else { return };
        let (a, b) = self.sel.range();
        if a != b && a <= p && p <= b {
            return;
        }
        if self.stop_at(p.line).is_some() {
            self.sel = Sel::caret(if self.whole_line(p.line) { self.beside_whole(p.line, y) } else { self.past_stop(p, true) });
            self.kick_blink(cx);
            return;
        }
        let (from, to) = self.grain_range(self.letter_under(x, y, p), Grain::Word);
        self.sel = if from != to && !self.doc.slice(from, to).trim().is_empty() { Sel { anchor: from, head: to } } else { Sel::caret(p) };
        self.preferred_x = None;
        self.kick_blink(cx);
    }

    fn follow(&mut self, target: Target, cx: &mut Context<Self>) {
        match target {
            Target::Link(url) => cx.emit(EditorEvent::OpenLink(url)),
        }
    }

    /// What ⌘C takes: the text's own words, or as the text reads the
    /// words that show and nothing that does not.
    pub fn copied_text(&self) -> String {
        if self.mode == Mode::Reading {
            self.shown_text()
        } else {
            self.selection_text()
        }
    }

    /// The selection as it reads: each line by the rule that hides its
    /// marks in the drawing (`hidden_on`), with the lines drawn as no
    /// words (a fence, a rule, a heading's underline, a table's bar row)
    /// left out, and a table's rows as their cells, a tab between them,
    /// whole, since a table is selected a line at a time.
    fn shown_text(&self) -> String {
        let (a, b) = self.sel.range();
        if a == b {
            return String::new();
        }
        let mut lines = Vec::new();
        for line in a.line..=b.line {
            let text = self.doc.line(line);
            let from = if line == a.line { a.col } else { 0 };
            let to = if line == b.line { b.col } else { text.len() };
            match &self.analysis.lines[line].kind {
                LineKind::FenceOpen(_) | LineKind::FenceClose | LineKind::SetextUnderline | LineKind::Rule => {}
                LineKind::TableFirst(t) | LineKind::TableRow(t) if a.line != b.line || self.cell_of(a).is_none() => {
                    let table = &self.analysis.tables[*t];
                    if let Some(cells) = table.row_of(line).and_then(|r| table.cells.get(r)) {
                        // A row is one line where it is put, so a cell's lines are one.
                        let (hidden, breaks) = (self.hidden_on(line), self.breaks_on(line));
                        let cell = |c: &Range<usize>| breaks.read(c.start, c.end, |a, b| markdown::visible_part(text, a, b, &hidden)).replace('\n', " ").trim().to_string();
                        lines.push(cells.iter().map(cell).collect::<Vec<_>>().join("\t"));
                    }
                }
                _ => {
                    let hidden = self.hidden_on(line);
                    lines.push(self.breaks_on(line).read(from, to, |a, b| markdown::visible_part(text, a, b, &hidden)));
                }
            }
        }
        lines.join("\n")
    }

    /// The text as plain lines, nothing of markdown read in it, or as
    /// markdown again. (The composer with live markdown off.)
    pub fn set_plain(&mut self, plain: bool, cx: &mut Context<Self>) {
        if self.plain != plain {
            self.plain = plain;
            self.read_text = None;
            self.reanalyze();
            self.decor_afresh();
            cx.notify();
        }
    }

    /// The runs of a Typst or LaTeX document's own code, to be drawn
    /// folded (`dialect::folds`).
    pub fn folds(&self) -> Vec<super::dialect::Fold> {
        // Markdown with no raw block of either has none.
        if self.dialect.is_none() && !self.analysis.code_blocks.iter().any(|b| b.markup.is_some()) {
            return Vec::new();
        }
        super::dialect::folds(&self.doc.text(), &self.analysis)
    }

    /// The language the text is read in: markdown, or Typst's or LaTeX's
    /// markup.
    pub fn set_dialect(&mut self, dialect: Option<super::dialect::Dialect>, cx: &mut Context<Self>) {
        if self.dialect != dialect {
            self.dialect = dialect;
            self.read_text = None;
            self.reanalyze();
            cx.notify();
        }
    }

    /// Which `[[wikilinks]]` are links from now on. `names` are those the text
    /// has, whether or not it is known where they lead.
    pub fn set_wiki(&mut self, wiki: Option<markdown::Wiki>, cx: &mut Context<Self>) {
        if self.wiki != wiki {
            self.wiki = wiki;
            self.read_text = None;
            self.reanalyze();
            cx.notify();
        }
    }

    pub fn wiki(&self) -> Option<&markdown::Wiki> {
        self.wiki.as_ref()
    }

    pub fn names(&self) -> &[String] {
        &self.analysis.names
    }

    pub fn set_notebook(&mut self, lang: Option<String>) {
        self.notebook = lang;
    }

    /// Whether lines of dashes at the top are read as a YAML header.
    pub fn set_header(&mut self, header: bool, cx: &mut Context<Self>) {
        if self.header != header {
            self.header = header;
            self.read_text = None;
            self.reanalyze();
            cx.notify();
        }
    }

    /// The text read as it is now: of markdown what is round the changes since
    /// it was last read, where it can be read by itself (`again.rs`).
    fn reanalyze(&mut self) {
        let text = self.doc.text();
        let read = self.read_text.take();
        self.analysis = match (self.plain, self.dialect) {
            (true, _) => markdown::plain(&text),
            (false, Some(d)) => super::dialect::analyze(&text, d),
            (false, None) => {
                let (header, wiki) = (self.header, self.wiki.as_ref());
                let again = read.and_then(|was| {
                    let edits = match self.many.made.as_ref().filter(|(revision, _)| *revision == self.doc.revision) {
                        _ if was == text => return Some(std::mem::take(&mut self.analysis)),
                        Some((_, made)) => made.clone(),
                        None => {
                            let (start, old_end, new_end) = changed(&was, &text);
                            vec![(start..old_end, new_end - start)]
                        }
                    };
                    super::again::read_again(std::mem::take(&mut self.analysis), &was, &text, &edits, header, wiki).ok()
                });
                again.unwrap_or_else(|| markdown::analyze_among(&text, header, wiki))
            }
        };
        self.read_text = (!self.plain && self.dialect.is_none()).then_some(text);
        self.version += 1;
    }

    /// A count that moves whenever the text may have changed, by any way.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// After every change: the text read again, numbered lists put
    /// right, the caret shown, the view around told.
    fn after_edit(&mut self, cx: &mut Context<Self>) {
        // A word an input method was composing is not where it was once
        // the text changed under it: kept, its place was read past a
        // line's end at the next key, and the app quit.
        self.marked = None;
        let now = self.doc.text();
        let (start, old_end, new_end) = changed(&self.decor_for, &now);
        // The numbers as they were before a number began to be typed over
        // go on being what the lists are put right by, or the items under
        // one whose number is out for a moment would have lost their place.
        let line = self.doc.pos_of(start).line;
        let on_line = line == self.doc.pos_of(new_end).line && !self.decor_for[start..old_end].contains('\n');
        self.numbering = self.numbering.take().filter(|(l, was)| on_line && *l == line && was.as_long_as(&self.doc));
        if blocks::reshaped(&self.decor_for, &self.doc, start, old_end, new_end) {
            let changed = match self.many.made.as_ref().filter(|(revision, _)| *revision == self.doc.revision) {
                Some((_, made)) => blocks::lines_changed_at(&self.decor_for, &now, &self.analysis.line_starts, made),
                None => vec![blocks::lines_changed(&self.decor_for, &now)],
            };
            let was = self.numbering.take().map_or_else(|| blocks::Numbers::of(&self.decor_for, &self.analysis), |(_, was)| was);
            self.reanalyze();
            self.renumber(&was, &changed);
            self.numbering = on_line.then_some((line, was));
        } else {
            self.reanalyze();
        }
        self.shifting = false;
        (self.fresh, self.placed) = (false, None);
        self.hold_whole();
        self.gray_gone();
        if !self.find_query.is_empty() {
            self.refind();
        }
        let old = self.capitals.map(|_| self.decor_for.clone());
        self.text_changed();
        self.seek = self.seek_after();
        self.preferred_x = None;
        self.kick_blink(cx);
        cx.emit(EditorEvent::Changed);
        cx.notify();
        if let Some(old) = old {
            self.give_capital(&old, cx);
        }
    }

    /// What the view goes to after a change: the caret, or nowhere while any of
    /// what is chosen is in sight.
    fn seek_after(&self) -> Seek {
        if self.sel.is_caret() { Seek::Caret } else { Seek::Chosen }
    }

    fn after_move(&mut self, cx: &mut Context<Self>) {
        if self.many.among {
            return;
        }
        (self.fresh, self.placed) = (false, None);
        self.hold_whole();
        self.seek = Seek::Caret;
        cx.emit(EditorEvent::Moved);
        self.kick_blink(cx);
        cx.notify();
    }

    /// The numbers under a change put right (`blocks::renumbered`), one
    /// step of undo with it.
    fn renumber(&mut self, was: &blocks::Numbers, changed: &[blocks::Changed]) {
        let changes = blocks::renumbered(was, &self.doc, &self.analysis, changed, self.shifting);
        if changes.is_empty() {
            return;
        }
        let (others, moved) = (self.others().to_vec(), changes.clone());
        // The caret stays with its line, moved by what its own number grew.
        let mut sel = self.sel;
        for (from, to, text) in &changes {
            for p in [&mut sel.anchor, &mut sel.head] {
                if p.line == from.line && p.col >= to.col {
                    p.col = p.col + text.len() - (to.col - from.col);
                }
            }
        }
        self.doc.replace_with_last(changes, sel);
        self.sel = sel;
        self.others_moved(others, &moved);
        self.reanalyze();
    }

    fn kick_blink(&mut self, cx: &mut Context<Self>) {
        self.blink_at = Instant::now();
        if self.blinking {
            return;
        }
        self.blinking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                // The caret alone is painted again: drawn for it, a window
                // at rest was laid out whole twice a second.
                let editor = this.clone();
                let go_on = this
                    .update(cx, |e, cx| {
                        let step = e.window.and_then(|w| w.update(cx, |_, window, _| window.request_live_step(move |moved, _, cx| if !moved { let _ = editor.update(cx, |_, cx| cx.notify()); })).ok());
                        if step.is_none() {
                            cx.notify();
                        }
                        e.focused && !e.away && e.mode != Mode::Reading
                    })
                    .unwrap_or(false);
                if !go_on {
                    let _ = this.update(cx, |e, _| e.blinking = false);
                    break;
                }
            }
        })
        .detach();
    }

    /// Whether there is a caret to draw, lit or not at this moment of its
    /// blink.
    fn caret_here(&self) -> bool {
        crate::viewer::lit() || !self.away && self.revealing()
    }

    // -- edits --------------------------------------------------------------

    /// `text` in place of the selection.
    fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if !text.is_empty() {
            self.under_whole(cx);
        }
        let (a, b) = self.sel.range();
        let text = self.set_apart(a, self.cell_words(text, a, b));
        if self.asks_at(&[(a, b, text.clone())], None) {
            return;
        }
        let end = self.doc.replace(a, b, &text, self.sel);
        self.sel = Sel::caret(end);
        self.after_edit(cx);
    }

    /// Words for a place, with a line's end before them where they would be
    /// read as more of the table over it (`blocks::under_table`).
    fn set_apart(&self, at: Pos, words: String) -> String {
        if self.dialect.is_none() && !self.plain && blocks::under_table(&self.doc, &self.analysis, at, &words) { format!("\n{words}") } else { words }
    }

    fn replace_range(&mut self, a: Pos, b: Pos, text: &str, cx: &mut Context<Self>) -> Pos {
        if self.asks_at(&[(a, b, text.to_string())], None) {
            return a;
        }
        let end = self.doc.replace(a, b, text, self.sel);
        self.sel = Sel::caret(end);
        self.after_edit(cx);
        end
    }

    /// ↩: the next item of a list, the next line of a quote or of code, or out
    /// of one that has nothing in it.
    pub fn go_on(&mut self, cx: &mut Context<Self>) {
        self.change_each(false, |e, _, cx| e.go_on_one(cx), cx);
    }

    fn go_on_one(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if self.whole_enter(cx) {
            return;
        }
        if self.many.among && self.in_cell() {
            return;
        }
        // A piece selected whole opens.
        if let Some(first) = self.pieces.iter().filter(|p| p.stop.is_none() && Some(p.first) != self.open_piece).find(|p| !self.many.among && self.sel.range() == self.piece_ends(p)).map(|p| p.first) {
            self.open_piece_at(first, cx);
            return;
        }
        if self.in_cell() {
            self.cell_down(cx);
            return;
        }
        if !self.sel.is_caret() {
            self.insert("\n", cx);
            return;
        }
        if self.tex_enter(cx) {
            return;
        }
        let at = self.sel.head;
        let text = self.doc.line(at.line).to_string();
        // A dash or a number a line of code begins with is the code's.
        if self.code_enter(cx) {
            return;
        }
        let (quote_depth, body_start) = quote_line(&text).unwrap_or((0, 0));
        // A line in a list item or a fenced block: the new line takes the
        // indent the block takes, which is not drawn, so it stays in the
        // block and its words start where the line's do. A quote in an item
        // goes on as the quote it is.
        if let Some(lead) = self.analysis.lines.get(at.line).filter(|i| i.list.is_none() && i.kind != LineKind::Blank && !i.lead.is_empty() && at.col >= i.lead.end && (quote_depth == 0 || i.lead.end >= body_start)).map(|i| i.lead.end) {
            self.insert(&format!("\n{}", &text[..lead]), cx);
            self.doc.end_step();
            return;
        }
        let quote_prefix = if quote_depth > 0 { blocks::prefix(&self.doc, &self.analysis, at.line) } else { String::new() };
        if let Some(item) = list_line(&text[body_start..]) {
            let marker_end = body_start + item.indent.len() + item.marker.len();
            if at.col >= marker_end {
                if item.body.trim().is_empty() && at.col == text.len() {
                    // An empty item ends the list: its marker goes.
                    self.replace_range(Pos::new(at.line, 0), Pos::new(at.line, text.len()), &quote_prefix, cx);
                } else {
                    // The next number, or the one every item has.
                    let next = if blocks::one_number(&self.doc, &self.analysis, at.line) { item.marker.clone() } else { next_marker(&item) };
                    let line = format!("\n{quote_prefix}{}{next}", item.indent);
                    self.insert(&line, cx);
                }
                self.doc.end_step();
                return;
            }
        } else if quote_depth > 0 && at.col >= body_start {
            if text[body_start..].trim().is_empty() && at.col == text.len() {
                // Out of the quote, past an empty line: right under it the
                // words typed are still its own. One in an item leaves for
                // the item.
                let under = at.line > 0 && self.analysis.lines.get(at.line - 1).is_some_and(|i| i.quote_depth > 0);
                let lead = self.analysis.lines.get(at.line).map_or(0, |i| i.lead.end).min(text.len() - text.trim_start_matches(' ').len());
                let left = if under { format!("\n{}", &text[..lead]) } else { String::new() };
                self.replace_range(Pos::new(at.line, 0), Pos::new(at.line, text.len()), &left, cx);
            } else {
                self.insert(&format!("\n{quote_prefix}"), cx);
            }
            self.doc.end_step();
            return;
        }
        self.insert("\n", cx);
        self.doc.end_step();
    }

    fn new_line(&mut self, cx: &mut Context<Self>) {
        self.insert("\n", cx);
        self.doc.end_step();
    }

    /// The lines the selection touches: a last line it only reaches the
    /// start of, as a triple click does, has nothing of it selected.
    fn selected_lines(&self) -> Range<usize> {
        let (a, b) = self.sel.range();
        a.line..if b.col == 0 && b.line > a.line { b.line } else { b.line + 1 }
    }

    fn tab(&mut self, cx: &mut Context<Self>) {
        if self.locked() || self.take_ghost(true, cx) {
            return;
        }
        if self.in_cell() {
            // Of several carets, one in a table's cell has nowhere of its own to go.
            if self.many.among {
                return;
            }
            self.cell_next(cx);
            return;
        }
        if self.code_tab(true, cx) {
            return;
        }
        if !self.selected_lines().any(|l| self.analysis.lines.get(l).is_some_and(|i| i.list.is_some())) {
            // Over lines of words it is no tab: that took their place, and an
            // indent would make code of them.
            let (a, b) = self.sel.range();
            if a.line == b.line {
                self.insert("\t", cx);
            }
            return;
        }
        // LaTeX's items are in by the environments round them.
        if self.dialect != Some(super::dialect::Dialect::Latex) {
            self.shift_items(true, cx);
        }
    }

    fn outdent(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if self.in_cell() {
            if self.many.among {
                return;
            }
            self.cell_prev(cx);
            return;
        }
        if self.code_tab(false, cx) {
            return;
        }
        self.shift_items(false, cx);
    }

    /// The list items the selection touches a level in or out.
    fn shift_items(&mut self, further: bool, cx: &mut Context<Self>) {
        let changes = blocks::shifted(&self.doc, &self.analysis, self.selected_lines(), further);
        self.shifting = !changes.is_empty();
        self.change(changes, cx);
    }

    /// Changes at the lines' starts as one step of undo, the selection kept
    /// on its words.
    fn change(&mut self, changes: blocks::Changes, cx: &mut Context<Self>) {
        if changes.is_empty() {
            return;
        }
        if self.many.among {
            let own: Vec<(Range<usize>, usize)> = changes.iter().map(|(a, b, put)| (self.doc.offset_of(*a)..self.doc.offset_of(*b), put.len())).collect();
            let moved = |at: usize| own.iter().fold(at as isize, |to, (r, len)| if r.end <= at { to + *len as isize - r.len() as isize } else { to - at.saturating_sub(r.start) as isize }).max(0) as usize;
            let (a, b) = self.sel.range();
            let select = moved(self.doc.offset_of(a))..moved(self.doc.offset_of(b));
            self.asks_at(&changes, Some((select, self.sel.head < self.sel.anchor)));
            return;
        }
        let before = self.sel;
        let moved = |p: Pos| {
            let mut col = p.col as isize;
            for (from, to, put) in changes.iter().filter(|(from, ..)| from.line == p.line) {
                if to.col <= p.col {
                    col += put.len() as isize - (to.col - from.col) as isize;
                } else if from.col < p.col {
                    col -= (p.col - from.col) as isize;
                }
            }
            Pos::new(p.line, col.max(0) as usize)
        };
        let after = Sel { anchor: moved(before.anchor), head: moved(before.head) };
        self.doc.replace_many(changes, before, after);
        self.sel = after;
        self.after_edit(cx);
    }

    fn backspace(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if self.whole_erase(false, cx) {
            return;
        }
        if !self.sel.is_caret() {
            self.insert("", cx);
            return;
        }
        let at = self.sel.head;
        if self.tex_erase(cx) {
            return;
        }
        if let Some(from) = self.back_stop(at) {
            if from != at {
                self.replace_range(from, at, "", cx);
            }
            return;
        }
        // Where a line's words begin past the indent its list item or its
        // fence takes, which is not drawn: the line joins the one before,
        // as a line with no indent does, and no space no one sees goes.
        if at.line > 0 && self.analysis.lines.get(at.line).is_some_and(|i| i.list.is_none() && !i.lead.is_empty() && i.lead.end == at.col) {
            let prev = Pos::new(at.line - 1, self.doc.line(at.line - 1).len());
            self.replace_range(prev, at, "", cx);
            return;
        }
        // What a notebook's code printed is not written in; two cells become one
        // as what parts them goes.
        if let Some((lines, stop)) = (at.col == 0 && at.line > 0).then(|| self.stop_at(at.line - 1)).flatten() {
            match stop {
                Stop::Parts => {
                    self.replace_range(Pos::new(lines.start, 0), at, "", cx);
                    self.doc.end_step();
                    return;
                }
                Stop::Kept if !self.doc.line(at.line).is_empty() || at.line + 1 == self.doc.line_count() => {
                    self.move_to(Pos::new(lines.start, 0), false, cx);
                    return;
                }
                Stop::Kept | Stop::Whole => {}
            }
        }
        // Words under a table are no row of it: the caret goes into its last
        // cell, and the empty line that parts them stays.
        let parted = at.col == 0 && at.line > 1 && !self.doc.line(at.line).trim().is_empty() && self.doc.line(at.line - 1).trim().is_empty() && self.analysis.table_at(at.line - 2).is_some();
        if parted {
            let end = Pos::new(at.line - 2, self.doc.line(at.line - 2).len());
            self.move_to(end, false, cx);
            return;
        }
        let text = self.doc.line(at.line);
        // Where the words of a quote's line or of a heading begin, their marks go
        // whole: the quote's line joins the one over it in the quote.
        if self.analysis.lines.get(at.line).is_some_and(|i| i.list.is_none() && matches!(i.kind, LineKind::Text | LineKind::Blank | LineKind::Heading(_))) {
            if let Some((from, to)) = blocks::marks_gone(&self.doc, &self.analysis, at) {
                self.replace_range(from, to, "", cx);
                self.doc.end_step();
                return;
            }
        }
        // Right after a list marker with nothing typed yet, or where an
        // item's words begin with the marker drawn in the margin: the
        // marker goes, and not a character of it no one sees.
        if let Some(item) = list_line(text) {
            let marker_end = item.indent.len() + item.marker.len();
            if at.col == marker_end && (item.body.is_empty() || self.floor(at.line) == marker_end) {
                self.replace_range(Pos::new(at.line, item.indent.len()), Pos::new(at.line, marker_end), "", cx);
                self.doc.end_step();
                return;
            }
        }
        let from = self.doc.prev_grapheme(at);
        if from != at {
            self.replace_range(from, at, "", cx);
        }
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if self.whole_erase(true, cx) {
            return;
        }
        if !self.sel.is_caret() {
            self.insert("", cx);
            return;
        }
        let at = self.sel.head;
        if let Some((lines, stop)) = (at.col == self.doc.line(at.line).len()).then(|| self.stop_at(at.line + 1)).flatten() {
            if let (Stop::Parts, true) = (stop, lines.end < self.doc.line_count()) {
                self.replace_range(Pos::new(lines.start, 0), Pos::new(lines.end, 0), "", cx);
                self.sel = Sel::caret(at);
                self.doc.end_step();
            }
            return;
        }
        let to = self.forward_stop(at).unwrap_or_else(|| self.over_line(at, self.doc.next_grapheme(at)));
        if to != at {
            self.replace_range(at, to, "", cx);
        }
    }

    /// Where erasing on from `at` to `to` stops: past the marks of the line
    /// it goes over to (`blocks::joined`).
    fn over_line(&self, at: Pos, to: Pos) -> Pos {
        if to.line > at.line { blocks::joined(&self.doc, &self.analysis, at) } else { to }
    }

    /// ⌥⌦: to the end of the word after the caret.
    fn delete_word_on(&mut self, cx: &mut Context<Self>) {
        self.delete_on(|e, at| e.word_after(at), cx);
    }

    /// To the line's end, and at the end over it: the end of the row that is seen for ⌘⌦, and of the paragraph for ⌃K, as in the system's own text.
    fn delete_line_on(&mut self, seen: bool, cx: &mut Context<Self>) {
        self.delete_on(
            move |e, at| {
                let (_, end) = if seen { e.drawn_row(at) } else { e.row_span(at) };
                if at < end { end } else { e.forward_stop(at).unwrap_or_else(|| e.doc.next_grapheme(at)) }
            },
            cx,
        );
    }

    fn delete_on(&mut self, to: impl Fn(&Self, Pos) -> Pos, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if self.whole_erase(true, cx) {
            return;
        }
        if !self.sel.is_caret() {
            self.insert("", cx);
            self.doc.end_step();
            return;
        }
        let at = self.sel.head;
        let to = self.in_this_cell(at, self.over_line(at, to(self, at)));
        if to != at {
            self.replace_range(at, to, "", cx);
        }
        self.doc.end_step();
    }

    /// Whether the caret is where an item's own words begin, or in the
    /// indent of a line in it: what stands before is not drawn, and is
    /// erased as ⌫ erases it, whichever key asks.
    fn at_floor(&self, at: Pos) -> bool {
        let floor = self.floor(at.line);
        floor > 0 && at.col <= floor && self.cell_of(at).is_none()
    }

    fn delete_word_back(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if self.sel.is_caret() && self.at_floor(self.sel.head) {
            self.backspace(cx);
            self.doc.end_step();
            return;
        }
        if self.whole_erase(false, cx) {
            return;
        }
        if !self.sel.is_caret() {
            self.insert("", cx);
            return;
        }
        let at = self.sel.head;
        let from = self.in_this_cell(at, self.word_before(at));
        let from = if from.line == at.line { self.past_marker(from) } else { from };
        if from != at {
            self.replace_range(from, at, "", cx);
        }
        self.doc.end_step();
    }

    fn delete_line_back(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if self.sel.is_caret() && self.at_floor(self.sel.head) {
            self.backspace(cx);
            self.doc.end_step();
            return;
        }
        if self.whole_erase(false, cx) {
            return;
        }
        if !self.sel.is_caret() {
            self.insert("", cx);
            self.doc.end_step();
            return;
        }
        let at = self.sel.head;
        // Of a section, its words and not the command they are in.
        let words = self.tex_section(at).map(|(_, words)| words.start);
        if words == Some(at.col) {
            self.backspace(cx);
            return;
        }
        // The line that is seen, where the words wrap and where a `<br>` breaks them; at its beginning, what stands before it.
        let (row, _) = self.drawn_row(at);
        let from = match self.back_stop(at) {
            Some(to) if at == row => to,
            _ if at > row => self.past_marker(row.max(Pos::new(at.line, words.unwrap_or(0)))),
            _ => self.doc.prev_grapheme(at),
        };
        let from = self.in_this_cell(at, from);
        if from != at {
            self.replace_range(from, at, "", cx);
            self.doc.end_step();
        }
    }

    /// ⌘A takes a cell first, its words being a text of their own; again,
    /// the whole.
    fn select_all(&mut self, _: &input::SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        let cell = self.cell_of(self.sel.head).map(|at| self.cell_span(at));
        self.sel = match cell {
            Some((a, b)) if self.sel.range() != (a, b) => Sel { anchor: a, head: b },
            _ => Sel { anchor: Pos::default(), head: self.doc.end() },
        };
        cx.notify();
    }

    fn copy(&mut self, _: &input::Copy, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_many() {
            self.copy_each(cx);
            return;
        }
        let text = self.copied_text();
        if !text.is_empty() {
            self.to_clipboard(text, cx);
        }
    }

    /// Words to the clipboard, and of a picture selected whole its pixels with
    /// them: a paste here reads the line, another app takes the picture.
    fn to_clipboard(&self, text: String, cx: &mut Context<Self>) {
        let line = self.picked();
        let picture = self.pieces.iter().find(|p| p.stop.is_some() && Some(p.first) == line).and_then(|p| p.copies.clone()).and_then(|file| crate::pictures::for_clipboard(&file));
        let words = ClipboardEntry::String(Self::owned(text.clone()));
        let alone = picture.is_none();
        cx.write_to_clipboard(ClipboardItem { entries: std::iter::once(words).chain(picture.map(ClipboardEntry::Image)).collect() });
        // A picture by itself is taken as one.
        if alone {
            self.copy_looks(&text, cx);
        }
    }

    fn cut(&mut self, _: &input::Cut, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_many() {
            if self.copy_each(cx) {
                self.change_each(false, |e, _, cx| e.insert("", cx), cx);
            }
            return;
        }
        let text = self.copied_text();
        if !text.is_empty() {
            self.to_clipboard(text, cx);
            if let Some(line) = self.picked() {
                self.take_out(line, cx);
            } else if !self.locked() {
                self.insert("", cx);
                self.doc.end_step();
            }
        }
    }

    /// The clipboard's words in place of the selection. Files and a
    /// picture on the clipboard are the view's to take, before this
    /// (`capture_action`).
    fn paste(&mut self, _: &input::Paste, _: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let Some(item) = cx.read_from_clipboard() else { return };
        if self.is_many() {
            return self.paste_each(&item, cx);
        }
        if let Some(text) = item.text() {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            if self.link_pasted(&text, cx) || self.paste_looks(&item, &text, cx) || self.paste_as(&text, cx) {
                return;
            }
            let text = self.set_among(&text);
            self.doc.end_step();
            self.insert(&text, cx);
            self.doc.end_step();
        }
    }

    /// Lines put in a quote, or in a block of code in an item, are that block's:
    /// at the margin they were outside it.
    fn set_among(&self, text: &str) -> String {
        let at = self.sel.start();
        let within = self.analysis.lines.get(at.line).is_some_and(|i| i.list.is_none() && (i.quote_depth > 0 || i.kind == LineKind::Code)) && !self.in_cell() && at.col > 0;
        if within { text.replace('\n', &format!("\n{}", blocks::prefix(&self.doc, &self.analysis, at.line))) } else { text.to_string() }
    }

    /// Undo and Redo as a tool asks for them.
    fn history_back(&mut self, cx: &mut Context<Self>) {
        if let Some(sel) = self.doc.undo() {
            self.went_in_history(sel, self.doc.others_there(true), cx);
        }
    }

    fn history_on(&mut self, cx: &mut Context<Self>) {
        if let Some(sel) = self.doc.redo() {
            self.went_in_history(sel, self.doc.others_there(false), cx);
        }
    }

    fn undo(&mut self, _: &input::Undo, _: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        self.history_back(cx);
    }

    fn redo(&mut self, _: &input::Redo, _: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        self.history_on(cx);
    }

    /// What an input method's words go in place of, and the selection to
    /// come back to. The letters it was composing are taken out first, with
    /// their step, so a word composed is one step of undo from the text it
    /// was typed in: once ⌘Z took back a word and left its letters.
    fn input_range(&mut self, range_utf16: Option<Range<usize>>) -> (Pos, Pos, Sel) {
        let asked = range_utf16.map(|r| (self.doc.pos_of_utf16(r.start), self.doc.pos_of_utf16(r.end)));
        match self.marked {
            Some(marked) if asked.is_none_or(|a| a == marked) => {
                if let Some((a, b, before)) = self.doc.unmake() {
                    self.sel = before;
                    return (a, b, before);
                }
                (marked.0, marked.1, self.sel)
            }
            _ => {
                let (a, b) = asked.unwrap_or_else(|| self.sel.range());
                (a, b, self.sel)
            }
        }
    }

    /// A step taken back or made again: the text read, the selection the
    /// step kept, the view around told.
    fn went_in_history(&mut self, sel: Sel, others: Vec<Sel>, cx: &mut Context<Self>) {
        self.sel = Sel { anchor: self.doc.clamp(sel.anchor), head: self.doc.clamp(sel.head) };
        self.marked = None;
        self.numbering = None;
        self.reanalyze();
        self.sel = self.settled_sel();
        self.others_went(others);
        if !self.find_query.is_empty() {
            self.refind();
        }
        self.text_changed();
        self.seek = self.seek_after();
        self.preferred_x = None;
        self.kick_blink(cx);
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    /// ⌘B, ⌘I, ⇧⌘C, ⌘U and ⇧⌘X act on a selection alone: a span of the
    /// kind around it is unwrapped, else it is wrapped. The spans are the
    /// markdown's whether or not it is drawn as it reads, so a key pressed
    /// again takes off what it put on, with live markdown off too. With
    /// nothing selected the key is not the editor's (false), and goes on
    /// to the window.
    fn toggle_wrap(&mut self, open: &str, close: &str, kind: SpanKind, cx: &mut Context<Self>) -> bool {
        if self.sel.anchor == self.sel.head {
            return false;
        }
        if self.picked().is_some() {
            return true;
        }
        if self.locked() {
            return true;
        }
        // In Typst or LaTeX, that language's marks.
        let (open, close) = match self.dialect {
            Some(d) => match d.wrap(&kind) {
                Some(marks) => marks,
                None => return true,
            },
            None => (open, close),
        };
        let (a, b) = self.sel.range();
        let read;
        let spans = if self.plain {
            read = markdown::analyze(&self.doc.text()).spans;
            &read
        } else {
            &self.analysis.spans
        };
        let runs = blocks::runs(&self.doc, &self.analysis, a, b, self.dialect.is_some());
        if runs.is_empty() {
            return true;
        }
        let (changes, words) = blocks::marked(&self.doc, spans, &runs, &kind, (open, close));
        if self.asks_at(&changes, Some((words.clone(), self.sel.head < self.sel.anchor))) {
            return true;
        }
        let before = self.sel;
        self.doc.replace_many(changes, before, before);
        let (from, to) = (self.doc.pos_of(words.start), self.doc.pos_of(words.end));
        self.sel = if before.head < before.anchor { Sel { anchor: to, head: from } } else { Sel { anchor: from, head: to } };
        self.doc.end_with(self.sel);
        self.after_edit(cx);
        true
    }

    fn bold(&mut self, _: &Bold, _: &mut Window, cx: &mut Context<Self>) {
        if !self.wrap_each("**", "**", SpanKind::Strong, cx) {
            cx.propagate();
        }
    }

    fn italic(&mut self, _: &Italic, _: &mut Window, cx: &mut Context<Self>) {
        if !self.wrap_each("*", "*", SpanKind::Em, cx) {
            cx.propagate();
        }
    }

    /// ⇧⌘C, as Slack has it: words made code, and code made words again.
    fn code(&mut self, _: &Code, _: &mut Window, cx: &mut Context<Self>) {
        if !self.wrap_each("`", "`", SpanKind::Code, cx) {
            cx.propagate();
        }
    }

    /// `toggle_wrap` at every caret.
    fn wrap_each(&mut self, open: &str, close: &str, kind: SpanKind, cx: &mut Context<Self>) -> bool {
        if !self.is_many() {
            return self.toggle_wrap(open, close, kind, cx);
        }
        self.change_each(false, |e, _, cx| _ = e.toggle_wrap(open, close, kind.clone(), cx), cx);
        true
    }

    /// ⌘U: words underlined with `<u>`, or underlined no more. False with
    /// nothing selected, for the caller to let the key go on.
    pub fn underline(&mut self, cx: &mut Context<Self>) -> bool {
        self.wrap_each("<u>", "</u>", SpanKind::Underline, cx)
    }

    /// ⇧⌘X: words struck through with `~~`, or struck no more. False with
    /// nothing selected.
    pub fn strike(&mut self, cx: &mut Context<Self>) -> bool {
        self.wrap_each("~~", "~~", SpanKind::Strike, cx)
    }

    /// ⌘↩: a task's box ticked or cleared; a bullet made a task; a plain
    /// line made a task.
    fn toggle_task(&mut self, _: &ToggleTask, _: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let line = self.sel.head.line;
        // A row of a table and a line of code are no list's, and Typst and
        // LaTeX have no box.
        let words = self.analysis.lines.get(line).is_some_and(|i| matches!(i.kind, LineKind::Text | LineKind::Blank));
        if self.dialect.is_some() || !words {
            return;
        }
        self.toggle_task_on(line, cx);
    }

    /// A task's box ticked. It is the one change a text that reads lets
    /// in, by a press on the box alone, as a box on a page is there to be
    /// ticked; ⌘↩ is the keyboard's and is locked (`toggle_task`).
    fn toggle_task_on(&mut self, line: usize, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let before = self.sel;
        // The box that is drawn, wherever markdown found it.
        if let Some((done, at)) = blocks::task_box(&self.doc, &self.analysis, line) {
            let with = if done { " " } else { "x" };
            self.doc.replace_many(vec![(Pos::new(line, at.start), Pos::new(line, at.end), with.to_string())], before, before);
            return self.after_edit(cx);
        }
        let text = self.doc.line(line).to_string();
        let (_, body_start) = quote_line(&text).unwrap_or((0, 0));
        match list_line(&text[body_start..]) {
            Some(item) => {
                let start = body_start + item.indent.len();
                match item.kind {
                    ListKind::Bullet => {
                        let at = Pos::new(line, start + item.marker.len());
                        let mut after = before;
                        for p in [&mut after.anchor, &mut after.head] {
                            if p.line == line && p.col >= at.col {
                                p.col += 4;
                            }
                        }
                        self.doc.replace_many(vec![(at, at, "[ ] ".to_string())], before, after);
                        self.sel = after;
                    }
                    ListKind::Ordered(_) | ListKind::Task(_) => return,
                }
            }
            None => {
                let at = Pos::new(line, body_start);
                let mut after = before;
                for p in [&mut after.anchor, &mut after.head] {
                    if p.line == line && p.col >= at.col {
                        p.col += 6;
                    }
                }
                self.doc.replace_many(vec![(at, at, "- [ ] ".to_string())], before, after);
                self.sel = after;
            }
        }
        self.after_edit(cx);
    }

    // -- moves ----------------------------------------------------------------

    fn move_to(&mut self, p: Pos, select: bool, cx: &mut Context<Self>) {
        self.lower = None;
        let p = self.settled(self.doc.clamp(p), select);
        let p = if select { p } else { self.past_stop(p, p >= self.sel.head) };
        let p = if self.many.among && !select { self.past_whole(p, self.sel.head) } else { p };
        // A piece the caret is moved into opens, as a press opens it;
        // a caret the text was set with leaves it shut.
        if !select && !self.many.among {
            if let Some(first) = self.shut_piece_at(p.line).filter(|piece| piece.stop.is_none()).map(|piece| piece.first) {
                self.open_piece = Some(first);
            }
        }
        self.sel = if select { Sel { anchor: self.sel.anchor, head: p } } else { Sel::caret(p) };
        self.after_move(cx);
    }

    fn left(&mut self, select: bool, cx: &mut Context<Self>) {
        let out = if select { None } else { self.leave_whole(true) };
        let p = out.unwrap_or_else(|| if !select && !self.sel.is_caret() { self.sel.start() } else { self.step_back(self.sel.head) });
        self.preferred_x = None;
        self.move_to(p, select, cx);
    }

    fn right(&mut self, select: bool, cx: &mut Context<Self>) {
        let out = if select { None } else { self.leave_whole(false) };
        let p = out.unwrap_or_else(|| if !select && !self.sel.is_caret() { self.sel.end() } else { self.step_on(self.sel.head) });
        self.preferred_x = None;
        self.move_to(p, select, cx);
    }

    /// ⌥←: a list's marker is not a word, so from where an item's words
    /// begin it is the line before.
    fn word_left(&mut self, select: bool, cx: &mut Context<Self>) {
        let at = self.sel.head;
        let floor = self.floor(at.line);
        let p = if at.col <= floor {
            self.doc.word_left(Pos::new(at.line, 0))
        } else {
            let q = self.word_before(at);
            if q.line == at.line && q.col < floor { Pos::new(at.line, floor) } else { q }
        };
        self.preferred_x = None;
        self.move_to(p, select, cx);
    }

    fn word_right(&mut self, select: bool, cx: &mut Context<Self>) {
        let p = self.past_marker(self.word_after(self.past_marker(self.sel.head)));
        self.preferred_x = None;
        self.move_to(p, select, cx);
    }

    /// Home: the start of the words, before the line's marks; pressed
    /// there, the line's very start, unless that is inside a list's
    /// marker, which never shows.
    fn line_start(&mut self, select: bool, cx: &mut Context<Self>) {
        let at = self.sel.head;
        let text = self.doc.line(at.line);
        let (_, qs) = quote_line(text).unwrap_or((0, 0));
        let content = list_line(&text[qs..]).map_or(qs, |i| qs + i.indent.len() + i.marker.len()).max(self.floor(at.line));
        let p = if at.col > content || self.floor(at.line) > 0 { content } else { 0 };
        // Pressed again at a wrapped row's beginning, the whole line's.
        let ((from, _), (first, _)) = (self.drawn_row(at), self.row_span(at));
        let from = if at == from { first } else { from };
        self.preferred_x = None;
        self.move_to(if from.col > 0 || self.cell_of(at).is_some() { from } else { Pos::new(at.line, p) }, select, cx);
        // Where a row wraps, its beginning is the end of the one over it.
        if from > first {
            self.lower = Some(self.sel.head);
        }
    }

    fn line_end(&mut self, select: bool, cx: &mut Context<Self>) {
        let ((_, to), (_, last)) = (self.drawn_row(self.sel.head), self.row_span(self.sel.head));
        let to = if self.sel.head == to { last } else { to };
        self.preferred_x = None;
        self.move_to(to, select, cx);
    }

    /// ⌥↑ and ⌥↓: the start of the paragraph's words or its end, and from
    /// there those of the next one that way, as a Mac's text goes.
    fn paragraph(&mut self, down: bool, select: bool, cx: &mut Context<Self>) {
        let at = self.sel.head;
        if let Some(to) = self.drawn_paragraph(at, down) {
            self.preferred_x = None;
            return self.move_to(to, select, cx);
        }
        let edge = |l: usize| Pos::new(l, if down { self.doc.line(l).len() } else { self.floor(l) });
        let here = edge(at.line);
        let blank = |l: &usize| self.doc.line(*l).trim().is_empty();
        let next = match down {
            true if at < here => Some(at.line),
            false if at > here => Some(at.line),
            true => (at.line + 1..self.doc.line_count()).find(|l| !blank(l)),
            false => (0..at.line).rev().find(|l| !blank(l)),
        };
        let to = next.map_or(if down { self.doc.end() } else { Pos::default() }, edge);
        self.preferred_x = None;
        self.move_to(to, select, cx);
    }

    /// ↑ and ↓: a wrapped row up or down in the same line, or the same
    /// cell, else the line before or after, at the column the first press
    /// began in.
    fn vertical(&mut self, down: bool, select: bool, cx: &mut Context<Self>) {
        let head = self.sel.head;
        let Some(at) = self.caret_at(head) else { return };
        let x = *self.preferred_x.get_or_insert(at.x);
        let cache = self.cache.borrow();
        let Some((top, bottom)) = self.flow_span(head, &cache) else { return };
        let target_y = if down { at.y + at.h + 1. } else { at.y - 1. };
        let mut asked = target_y;
        let target = if target_y >= top && target_y < bottom {
            self.pos_at(x, target_y, &cache)
        } else {
            // The next line that has height: a table's separator has none.
            let step = |l: usize| if down { Some(l + 1).filter(|n| *n < self.doc.line_count()) } else { l.checked_sub(1) };
            let mut next = step(head.line);
            while let Some(l) = next.filter(|l| cache.entries.get(*l).is_some_and(|e| e.height <= 0.) || !select && self.stop_at(*l).is_some_and(|(_, s)| s != Stop::Whole || self.many.among)) {
                next = step(l);
            }
            match next.map(|line| (line, cache.tops.get(line), cache.entries.get(line))) {
                // A shut piece: it opens, the caret at its top going down,
                // at its foot going up, under the column it came from.
                Some((line, _, _)) if !select && self.whole_line(line) => Some(Pos::new(line, 0)),
                // Of several carets one that comes to it is at its first line, or
                // at its last from under it.
                Some((line, _, _)) if !select && self.many.among && self.shut_piece_at(line).is_some() => self.shut_piece_at(line).map(|p| Pos::new(if down { p.first } else { p.last }, 0)),
                Some((line, Some(top), Some(entry))) if !select && self.shut.iter().any(|(f, _, _)| *f == line) => {
                    let y = if down { top + 1. } else { top + entry.height - 1. };
                    drop(cache);
                    self.open_piece_toward(line, x, y.max(0.), None, cx);
                    return;
                }
                // Selecting, a shut piece is taken or left whole, its far end
                // the way one goes: at a place in it the selection was put
                // back where it was, and ⇧↑ stood still.
                Some((line, _, _)) if select && self.shut_piece_at(line).is_some() => self.shut_piece_at(line).map(|p| self.piece_ends(p)).map(|(from, to)| if down { to } else { from }),
                Some((_, Some(top), Some(entry))) => {
                    let y = if down { top + 1. } else { top + entry.height - 1. };
                    asked = y.max(0.);
                    self.pos_at(x, asked, &cache)
                }
                // A line the layout has not met yet: its start.
                Some((line, _, _)) => Some(Pos::new(line, 0)),
                None if down => Some(self.doc.end()),
                None => Some(Pos::default()),
            }
        };
        drop(cache);
        if let Some(p) = target {
            self.move_to(p, select, cx);
            // The row asked for is where the caret stands, the lower of
            // two where it is a row's wrap: drawn at the end of the row
            // above, ↓ again asked for the row it was on and stood still.
            self.lower = self.lower_for(self.sel.head, asked);
        }
    }

    /// The caret at `p` belongs to the row below the one it is drawn in
    /// when it was put at `y`, under that row: `p` is a wrap.
    fn lower_for(&self, p: Pos, y: f32) -> Option<Pos> {
        let at = self.caret_at_as(p, false)?;
        (at.y + at.h <= y).then_some(p)
    }

    /// A page down or up: the page goes by its room less a line, and the caret
    /// with it, so it stands as far down the room as it stood.
    fn page(&mut self, down: bool, select: bool, cx: &mut Context<Self>) {
        let head = self.sel.head;
        let Some(at) = self.caret_at(head) else { return };
        let room = f32::from(self.view.map_or(self.scroll.bounds(), |(view, _)| view).size.height);
        let by = (room - self.scroll_margin - at.h).max(at.h) * if down { 1. } else { -1. };
        let x = *self.preferred_x.get_or_insert(at.x);
        let total = self.cache.borrow().total;
        let y = at.y + at.h / 2. + by;
        // Past either end it is the end.
        let target = if y < 0. {
            Some(Pos::default())
        } else if y >= total {
            Some(self.doc.end())
        } else {
            self.pos_at(x, y, &self.cache.borrow())
        };
        if let Some(p) = target {
            self.move_to(p, select, cx);
            self.preferred_x = Some(x);
            // Of several, the page follows the main one.
            if self.many.among {
                return;
            }
            let offset = self.scroll.offset();
            self.scroll.set_offset(point(offset.x, px((f32::from(offset.y) - by).clamp(-self.most(), 0.))));
        }
    }

    // -- the layout ---------------------------------------------------------

    fn hidden_on(&self, line: usize) -> Vec<Range<usize>> {
        self.reader().hidden_on(line)
    }

    /// The whole text laid out at `width`.
    fn relayout(&mut self, width: f32, window: &mut Window) {
        self.ghost_lifted();
        self.settle_pieces(width);
        let haste = self.haste();
        let mut cache = self.cache.borrow_mut();
        self.reader().lay_out_in(&mut cache, width, haste, window);
        drop(cache);
        self.lay_ghost(width, window);
    }

    /// The lines in a view, the text's top where it was last put down.
    fn lines_seen(&self, view: Bounds<Pixels>) -> Range<usize> {
        let cache = self.cache.borrow();
        let (top, foot) = (f32::from(view.top() - self.origin.y) - 1., f32::from(view.bottom() - self.origin.y) + 1.);
        cache.tops.partition_point(|y| *y <= top).saturating_sub(1)..cache.tops.partition_point(|y| *y <= foot)
    }

    /// Whether another width or size is laid out in haste (`Haste`): a long text
    /// that has been drawn is, by what was in sight.
    fn haste(&mut self) -> Option<Haste> {
        let (view, _) = self.view.filter(|_| self.painted && self.doc.line_count() > HASTY)?;
        // It is laid out more than once a frame, and the time is one.
        let budget = if std::mem::replace(&mut self.hasted, true) { Duration::ZERO } else { HASTE };
        Some(Haste { near: self.lines_seen(view), budget })
    }

    /// The page put down, every line in sight laid out: one that was not may come
    /// to be another height, so the page is put down again. Whether it moved.
    fn put_down_whole(&mut self, bounds: Bounds<Pixels>, view: Bounds<Pixels>, window: &mut Window) -> (Bounds<Pixels>, bool) {
        let (mut at, mut moved) = (bounds, false);
        self.hasted = false;
        let held = self.pin.as_ref().map(|p| p.frames);
        for _ in 0..4 {
            let seek = self.seek;
            if let (Some(pin), Some(frames)) = (&mut self.pin, held) {
                pin.frames = frames;
            }
            at.origin.y = self.put_down(at, view);
            moved |= self.nudge != px(0.);
            self.origin = at.origin;
            self.view = Some((view, self.scroll.offset().y));
            self.eye = self.eye_now(view);
            let seen = self.lines_seen(view);
            if !self.reader().lay_seen(&mut self.cache.borrow_mut(), seen, window) {
                break;
            }
            self.seek = seek;
        }
        (at, moved)
    }

    // -- what the view around draws ------------------------------------

    /// The lines the view around draws, as it reads the text now: set
    /// again whenever the text changes.
    pub fn set_pieces(&mut self, pieces: Vec<Piece>, cx: &mut Context<Self>) {
        if self.open_piece.is_some_and(|f| !pieces.iter().any(|p| p.first == f)) {
            self.open_piece = None;
        }
        // A piece that comes to be round the caret (a formula's last mark
        // typed, a line joined to one, an undo in one) is written in: shut,
        // the caret was in it unseen, and so was what was typed.
        let line = self.sel.head.line;
        if let Some(p) = pieces.iter().find(|p| p.stop.is_none() && self.focused && self.sel.is_caret() && p.first <= line && line <= p.last) {
            self.open_piece = Some(p.first);
        }
        self.pieces = pieces;
        self.pieces.sort_by_key(|p| p.first);
        self.hold_whole();
        if self.placed.is_some_and(|at| at.elapsed() < PLACED) {
            self.seek = Seek::Place;
        }
        cx.notify();
    }

    /// One piece in the place of the one that begins at its line, the text and
    /// every other as they were.
    pub fn set_piece(&mut self, piece: Piece, cx: &mut Context<Self>) {
        if let Ok(at) = self.pieces.binary_search_by_key(&piece.first, |p| p.first) {
            self.pieces[at] = piece;
            cx.notify();
        }
    }

    /// Each piece's key and lines, and the kinds and words of the marks in them.
    pub fn piece_issues(&self) -> Vec<(u64, String, Vec<(Kind, String)>)> {
        let text = self.doc.text();
        let of = |p: &Piece| {
            // By the reading's own places and the marks' order: added up from the
            // text's start for each, two thousand pieces took the most of a key.
            let r = *self.analysis.line_starts.get(p.first)?..self.analysis.line_starts.get(p.last)? + self.doc.line(p.last).len();
            let near = &self.issues[self.issues.partition_point(|i| i.range.end <= r.start)..self.issues.partition_point(|i| i.range.start < r.end)];
            let mut said: Vec<(Kind, String)> = near.iter().filter(|i| r.start <= i.range.start && i.range.end <= r.end).filter_map(|i| Some((i.kind, text.get(i.range.clone())?.to_string()))).collect();
            said.dedup();
            Some((p.key, text.get(r)?.to_string(), said))
        };
        self.pieces.iter().filter(|p| p.last < self.doc.line_count()).filter_map(of).collect()
    }

    /// The bytes a piece covers, start and end.
    fn piece_ends(&self, p: &Piece) -> (Pos, Pos) {
        (Pos::new(p.first, 0), Pos::new(p.last, self.doc.line(p.last).len()))
    }

    /// Before a layout: an open piece the caret has left shuts; the
    /// selection takes a shut piece whole, its end in one carried past
    /// it; and the shut pieces are read with their heights.
    fn settle_pieces(&mut self, width: f32) {
        let n = self.doc.line_count();
        self.pieces.retain(|p| p.first <= p.last && p.last < n);
        let head = self.sel.head;
        // Esc, or the keyboard gone elsewhere: the file reads whole, the
        // piece the caret was in shut. The piece a find stands in
        // stays open, its keyboard in the find's field.
        if !self.focused {
            self.open_piece = self.find_piece();
        }
        if let Some(f) = self.open_piece {
            let inside = self.pieces.iter().any(|p| p.first == f && p.first <= head.line && head.line <= p.last);
            if !inside {
                self.open_piece = None;
            }
        }
        // One that another caret is in is as it is written, too.
        let open: Vec<bool> = self.pieces.iter().map(|p| Some(p.first) == self.open_piece || self.focused && p.stop.is_none() && self.others_in(p)).collect();
        let shut: Vec<(Pos, Pos)> = self.pieces.iter().zip(&open).filter(|(_, open)| !**open).map(|(p, _)| self.piece_ends(p)).collect();
        let inside = |at: Pos, (a, b): (Pos, Pos)| a < at && at < b;
        let whole = |mut sel: Sel| {
            for &(a, b) in &shut {
                let (anchor, head) = (sel.anchor, sel.head);
                if anchor == head {
                    break;
                }
                let anchor = if inside(anchor, (a, b)) { if head >= anchor { a } else { b } } else { anchor };
                let head = if inside(head, (a, b)) { if head >= anchor { b } else { a } } else { head };
                sel = Sel { anchor, head };
            }
            sel
        };
        let (main, others) = (whole(self.sel), self.others().to_vec());
        let kept: Vec<many::Caret> = others.iter().map(|c| many::Caret { sel: whole(c.sel), ..*c }).collect();
        if main != self.sel || kept != others {
            self.sel = main;
            if !kept.is_empty() {
                self.beside(kept);
            }
        }
        let line = self.look.line_px;
        self.shut = self.pieces.iter().zip(&open).filter(|(_, open)| !**open).map(|(p, _)| {
            if let Some(tall) = &p.tall {
                return (p.first, p.last, tall(width));
            }
            let h = [Some(p.key), p.was].into_iter().flatten().find_map(|key| self.piece_h.get(&key).filter(|(w, _)| (*w - width).abs() < 0.5)).map_or((p.last - p.first + 1) as f32 * line, |(_, h)| *h);
            (p.first, p.last, h)
        }).collect();
    }

    /// Each shut piece laid out at the editor's width less what it stands
    /// out by; those in sight placed over their rows. A height that
    /// changed is kept and the text laid out again.
    fn lay_out_pieces(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> (Vec<AnyElement>, Vec<Bounds<Pixels>>) {
        let view = window.content_mask().bounds;
        let width = f32::from(bounds.size.width);
        let (sa, sb) = self.sel.range();
        let mut out = Vec::new();
        let mut held = Vec::new();
        let mut changed = false;
        let shut = self.shut.clone();
        for (first, _, _) in shut {
            let Some(piece) = self.pieces.binary_search_by_key(&first, |p| p.first).ok().map(|ix| self.pieces[ix].clone()) else { continue };
            let Some(top) = self.cache.borrow().tops.get(first).copied() else { continue };
            let w = width + piece.out.0 + piece.out.1;
            let said = piece.tall.as_ref().map(|t| t(width));
            let known = said.or_else(|| self.piece_h.get(&piece.key).filter(|(at, _)| (*at - width).abs() < 0.5).map(|(_, h)| *h));
            let y = bounds.origin.y + px(top - piece.out.2);
            let h = known.unwrap_or(0.);
            let seen = y + px(h + piece.out.2) >= view.top() && y <= view.bottom();
            if known.is_some() && !seen {
                continue;
            }
            let (a, b) = self.piece_ends(&piece);
            let taken = sa <= a && b <= sb && sa != sb || self.other_ranges().iter().any(|(sa, sb)| *sa <= a && b <= *sb && sa != sb);
            piece.picked.set(taken && !self.fresh && piece.stop == Some(Stop::Whole));
            let mut el = (piece.draw)(window, cx);
            let laid = el.layout_as_root(size(AvailableSpace::Definite(px(w)), AvailableSpace::MinContent), window, cx);
            let tall = (f32::from(laid.height) - piece.out.2).max(1.);
            if said.is_none() && known.is_none_or(|h| (h - tall).abs() > 0.5) {
                if std::env::var_os("FILE_VIEW_PIECE_DEBUG").is_some() {
                    eprintln!("files: piece {}..{} at {} measured {} (was {:?}) top {}", piece.first, piece.last, width, tall, known, top);
                }
                self.piece_h.insert(piece.key, (width, tall));
                changed = true;
            }
            if !seen {
                continue;
            }
            el.prepaint_at(point(bounds.origin.x - px(piece.out.0), y), window, cx);
            out.push(el);
            if taken && piece.stop != Some(Stop::Whole) {
                held.push(Bounds::new(point(bounds.origin.x - px(piece.out.0), y), size(px(w), px(tall))));
            }
        }
        // The next frame: a view said to have changed while the window is
        // drawn is not drawn again, and a picture that came in stood over
        // the words under it.
        if changed {
            // What is being written stays in sight as what is over it takes its
            // room: at the text's top nothing else holds the page (`eye_now`).
            if self.focused && !self.fresh && self.sel.is_caret() && self.seek == Seek::Rest && self.caret_shift(bounds.top(), view, self.scroll.offset().y) == 0. {
                self.seek = Seek::Caret;
            }
            window.request_animation_frame();
        }
        (out, held)
    }

    /// The piece the caret goes past that a line is in.
    fn stop_at(&self, line: usize) -> Option<(Range<usize>, Stop)> {
        self.pieces.iter().find(|p| p.first <= line && line <= p.last).and_then(|p| Some((p.first..p.last + 1, p.stop?)))
    }

    /// A place out of a piece the caret goes past: on under it, or back over
    /// it, in what is written there.
    fn past_stop(&self, p: Pos, on: bool) -> Pos {
        let Some((lines, stop)) = self.stop_at(p.line).filter(|(_, s)| *s != Stop::Whole) else { return p };
        let over = lines.start.checked_sub(1).map(|l| match self.analysis.lines.get(l).map(|i| &i.kind) {
            // Of a block of code its last line, and not its fence.
            Some(LineKind::FenceClose) if stop == Stop::Kept && l > 1 => l - 1,
            _ => l,
        });
        let under = Some(lines.end).filter(|l| *l < self.doc.line_count());
        match (over, under) {
            (_, Some(l)) if on => Pos::new(l, 0),
            (Some(l), _) => Pos::new(l, self.doc.line(l).len()),
            (None, Some(l)) => Pos::new(l, 0),
            (None, None) => p,
        }
    }

    /// The shut piece a line is the first of.
    fn shut_piece_at(&self, line: usize) -> Option<&Piece> {
        self.shut.iter().find(|(f, l, _)| *f <= line && line <= *l).and_then(|(f, _, _)| self.pieces.iter().find(|p| p.first == *f))
    }

    /// A shut piece opened: its lines show as written, the caret at
    /// their start.
    fn open_piece_at(&mut self, first: usize, cx: &mut Context<Self>) {
        self.open_piece = Some(first);
        self.sel = Sel::caret(Pos::new(first, 0));
        self.seek = Seek::Caret;
        cx.notify();
    }

    /// A shut piece opened by a press or an arrow at a point of the page:
    /// the caret goes where that point falls once its lines are laid out
    /// as written (`take_reach`), the place pressed the place written in.
    /// `at` is a press's place in the window.
    fn open_piece_toward(&mut self, first: usize, x: f32, y: f32, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        // How far down the drawing the point is, for a line as far down
        // the lines as written.
        let down = {
            let cache = self.cache.borrow();
            let top = cache.tops.get(first).copied().unwrap_or(0.);
            let h = self.shut.iter().find(|(f, _, _)| *f == first).map_or(1., |(_, _, h)| *h).max(1.);
            ((y - top) / h).clamp(0., 0.999)
        };
        self.open_piece = Some(first);
        self.sel = Sel::caret(Pos::new(first, 0));
        self.reach = Some((first, x, y, down, at));
        self.preferred_x = Some(x);
        cx.notify();
    }

    /// Where in the text the letter under a point of the window is written,
    /// in a piece that draws its own words. None where it is on none.
    fn drawn_place(&self, piece: &Piece, at: Point<Pixels>) -> Option<Pos> {
        let drawn = piece.hits.as_ref()?.at(at)?;
        let lines: Vec<&str> = (piece.first..=piece.last.min(self.doc.line_count().saturating_sub(1))).map(|l| self.doc.line(l)).collect();
        let mut off = drawn_in_source(&lines.join("\n"), &drawn.text, drawn.index, &drawn.before)?;
        for (n, line) in lines.iter().enumerate() {
            if off <= line.len() {
                return Some(self.doc.clamp(Pos::new(piece.first + n, off)));
            }
            off -= line.len() + 1;
        }
        None
    }

    /// The caret put where a piece just opened was pressed, its lines now
    /// laid out. A press goes to the letter it was on: the words around it
    /// in the drawing are found in the lines as written
    /// (`drawn_in_source`), and the page scrolls so that letter stays under
    /// the pointer. An HTML block's lines are many more than it draws, so
    /// a line as far down the lines as the press was down the drawing
    /// landed in its tags, and the opened block, taller, carried the words
    /// away from the pointer. Where no words are found (a picture, an
    /// icon), and for an arrow, the guess (`reach_guess`). Whether the
    /// page scrolled.
    fn take_reach(&mut self, bounds: Bounds<Pixels>) -> bool {
        let Some((first, x, y, down, at)) = self.reach.take() else { return false };
        let Some(piece) = self.pieces.iter().find(|p| p.first == first).cloned() else { return false };
        let by_words = at.and_then(|at| self.drawn_place(&piece, at));
        let Some(p) = by_words.or_else(|| self.reach_guess(first, piece.last, x, y, down)) else { return false };
        self.sel = Sel::caret(p);
        if let Some((grain, _, _)) = self.drag {
            self.drag = Some((grain, p, p));
        }
        let (Some(at), true) = (at, by_words.is_some()) else { return false };
        let Some(caret) = self.caret_at(p) else { return false };
        let dy = f32::from(at.y) - (f32::from(bounds.top()) + caret.y + caret.h / 2.);
        let offset = self.scroll.offset();
        // The most it scrolls, by the layout just made: the scroller's own
        // is the last frame's, before the block opened taller.
        let most = (self.cache.borrow().total - f32::from(self.scroll.bounds().size.height)).max(0.);
        let to = (f32::from(offset.y) + dy).clamp(-most, 0.);
        if (to - f32::from(offset.y)).abs() <= 0.5 {
            return false;
        }
        self.scroll.set_offset(point(offset.x, px(to)));
        true
    }

    /// The caret's place in a piece just opened when its words do not say
    /// it. One line (a paragraph with a formula) takes the point itself,
    /// its words where they were. More take the line as far down the lines
    /// as the point was down the drawing, leaving out a fence line, which
    /// the drawing does not show (a callout's `:::`, a header's `---`), and
    /// the place along it under the point.
    fn reach_guess(&self, first: usize, last: usize, x: f32, y: f32, down: f32) -> Option<Pos> {
        let fence = |l: usize| {
            let t = self.doc.line(l).trim_start();
            t.starts_with(":::") || t.starts_with("---") || t.starts_with("```") || t.starts_with("~~~")
        };
        let (a, b) = if last > first + 1 && fence(first) && fence(last) { (first + 1, last - 1) } else { (first, last) };
        let line = (a + (down * (b - a + 1) as f32) as usize).min(b);
        let p = {
            let cache = self.cache.borrow();
            let (Some(top), Some(entry)) = (cache.tops.get(line).copied(), cache.entries.get(line)) else { return None };
            let y = if a == b { y.clamp(top, top + (entry.height - 1.).max(0.)) } else { top + 1. };
            self.pos_at(x, y, &cache)?
        };
        let p = if p.line == line { p } else { Pos::new(line, 0) };
        Some(self.past_marker(p))
    }

    // -- places on the page -------------------------------------------------

    /// Where the caret at `p` stands, from the element's top left.
    fn caret_at(&self, p: Pos) -> Option<CaretAt> {
        self.caret_at_as(p, self.lower == Some(p))
    }

    /// Where the caret at `p` is drawn; `lower`, at the start of the row
    /// below when `p` is a row's wrap (`Flow::caret_lower`).
    fn caret_at_as(&self, p: Pos, lower: bool) -> Option<CaretAt> {
        let cache = self.cache.borrow();
        let entry = cache.entries.get(p.line)?;
        let top = *cache.tops.get(p.line)?;
        Some(match &*entry.row {
            Row::Text(r) => {
                let (x, y) = if lower { r.flow.caret_lower(p.col) } else { r.flow.caret(p.col) };
                CaretAt::new(r.inset + x, top + r.top_pad + y, r.flow.line_h, r.flow.caret_h)
            }
            Row::Table(t) => {
                let c = t.column_of(p.col);
                let flow = t.cells.get(c)?;
                let (x, y) = flow.caret(p.col);
                CaretAt::new(t.left() + t.grid.xs.get(c)? + self.cell_x() + x, top + t.cell_y + y, flow.line_h, flow.caret_h)
            }
            Row::Rule { inset, line_h } => CaretAt::new(*inset, top, *line_h, Rhythm::caret(self.look.text_px, *line_h)),
            Row::Pad { h, .. } => CaretAt::new(0., top, *h, Rhythm::caret(self.look.text_px, *h)),
            Row::Hidden => {
                let line = entry.height.max(Rhythm::of(&self.look).line);
                CaretAt::new(0., top, line, Rhythm::caret(self.look.text_px, line))
            }
        })
    }

    /// The row the caret at `p` is on as it is drawn, where its line wraps and where a `<br>` breaks it: what ⌘←, ⌘→, ⌘⌫ and ⌘⌦ go by, as they do in the system's own text, in a field and in Word.
    fn drawn_row(&self, p: Pos) -> (Pos, Pos) {
        let (from, to) = self.row_span(p);
        let cache = self.cache.borrow();
        let row = cache.entries.get(p.line).and_then(|entry| match &*entry.row {
            Row::Text(r) => r.flow.row_of(p.col, self.lower == Some(p)),
            Row::Table(t) => t.cells.get(t.column_of(p.col))?.row_of(p.col, false),
            _ => None,
        });
        match row {
            // A layout from before the last change says nothing of this text.
            Some((row, of)) if of.end == to.col && from.col <= of.start && row.start <= p.col && p.col <= row.end => (Pos::new(p.line, row.start.max(from.col)), Pos::new(p.line, row.end)),
            _ => (from, to),
        }
    }

    /// The top and the foot of the words a place stands in, from the
    /// element's top: its row, or its cell.
    fn flow_span(&self, p: Pos, cache: &Cache) -> Option<(f32, f32)> {
        let entry = cache.entries.get(p.line)?;
        let top = *cache.tops.get(p.line)?;
        Some(match &*entry.row {
            Row::Table(t) => {
                let flow = t.cells.get(t.column_of(p.col))?;
                (top + t.cell_y, top + t.cell_y + flow.height)
            }
            _ => (top, top + entry.height),
        })
    }

    /// The line under `y`: a line of no height is passed by for the one
    /// that has it.
    fn line_at(&self, y: f32, cache: &Cache) -> usize {
        let line = cache.tops.partition_point(|t| *t <= y).saturating_sub(1).min(cache.entries.len().saturating_sub(1));
        let mut line = line;
        while line > 0 && cache.entries[line].height <= 0. {
            line -= 1;
        }
        line
    }

    /// The place in the text at a point of the page, from the element's
    /// top left: the row under `y`, the character nearest `x` in it.
    fn pos_at(&self, x: f32, y: f32, cache: &Cache) -> Option<Pos> {
        if cache.entries.is_empty() || cache.tops.len() < cache.entries.len() {
            return None;
        }
        let line = self.line_at(y, cache);
        // The layout may be a text's that has since lost lines.
        if line >= self.doc.line_count() || line >= self.analysis.line_spans.len() {
            return Some(self.doc.end());
        }
        let entry = &cache.entries[line];
        let text_len = self.doc.line(line).len();
        let top = cache.tops[line];
        let p = match &*entry.row {
            Row::Text(r) => {
                let mut col = r.flow.col_at(x - r.inset, y - top - r.top_pad);
                // A click at a hidden span's right edge stands past the span.
                let start = self.analysis.line_starts[line];
                let hidden_col = r.flow.paras.iter().find(|p| p.from <= col && col <= p.to).is_some_and(|p| p.shown.is_hidden(col));
                for &six in &self.analysis.line_spans[line] {
                    let s = &self.analysis.spans[six];
                    if s.close.start >= start && s.close.start - start == col && s.close.end > s.close.start && hidden_col {
                        col = s.close.end - start;
                    }
                }
                Pos::new(line, col.min(text_len))
            }
            Row::Table(t) => {
                // Beside the table, the column at that edge of what shows.
                let x = t.within(x) - t.left();
                let c = t.column_at(x);
                let flow = t.cells.get(c)?;
                // In a row with no cell written there, the end of its last.
                self.into_cell(Pos::new(line, flow.col_at(x - t.grid.xs.get(c)? - self.cell_x(), y - top - t.cell_y).min(text_len)))
            }
            // A piece's row: a place inside it, which takes it whole.
            Row::Pad { .. } if self.shut.iter().any(|(f, _, _)| *f == line) => Pos::new(line, self.doc.line(line).chars().next().map_or(0, |c| c.len_utf8())),
            _ => Pos::new(line, 0),
        };
        Some(self.doc.clamp(p))
    }

    /// The letter a point of the page is on, where `p` is the caret's
    /// place nearest it (`pos_at`). Past the middle of a letter that is
    /// the letter's end, which with no space after the word is the next
    /// word's first letter: asked for Chinese and Japanese alone.
    fn letter_under(&self, x: f32, y: f32, p: Pos) -> Pos {
        let Some(c) = self.doc.line(p.line)[..p.col].chars().next_back().filter(|c| gpui_base::words::unspaced(*c)) else { return p };
        let cache = self.cache.borrow();
        let (Some(entry), Some(top)) = (cache.entries.get(p.line), cache.tops.get(p.line)) else { return p };
        let (cx, cy) = match &*entry.row {
            Row::Text(r) => {
                let (cx, cy) = r.flow.caret(p.col);
                (cx + r.inset, cy + r.top_pad)
            }
            Row::Table(t) => {
                let column = t.column_at(t.within(x) - t.left());
                let (Some(flow), Some(at)) = (t.cells.get(column), t.grid.xs.get(column)) else { return p };
                let (cx, cy) = flow.caret(p.col);
                // Where the cell is drawn now, scrolled or not.
                (cx + at + self.cell_x() + x - (t.within(x) - t.left()), cy + t.cell_y)
            }
            _ => return p,
        };
        // Right of the point, or at the start of the row under it.
        if cx > x || top + cy > y { Pos::new(p.line, p.col - c.len_utf8()) } else { p }
    }

    /// What a press lands on besides words: a task's box, a link.
    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        let cache = self.cache.borrow();
        if cache.entries.is_empty() || cache.tops.len() < cache.entries.len() {
            return None;
        }
        let line = self.line_at(y, &cache);
        let entry = cache.entries.get(line)?;
        let top = cache.tops[line];
        match &*entry.row {
            Row::Text(r) => {
                for w in &r.widgets {
                    if let Widget::Task { bounds, .. } = w {
                        let b = Bounds::new(point(bounds.origin.x - px(3.), bounds.origin.y + px(top) - px(3.)), bounds.size + size(px(6.), px(6.)));
                        if b.contains(&point(px(x), px(y))) {
                            return Some(Hit::Task(line));
                        }
                    }
                }
                r.flow.link_at(x - r.inset, y - top - r.top_pad).map(Hit::Link)
            }
            Row::Table(t) => {
                let x = t.within(x) - t.left();
                let c = t.column_at(x);
                t.cells.get(c)?.link_at(x - t.grid.xs.get(c)? - self.cell_x(), y - top - t.cell_y).map(Hit::Link)
            }
            _ => None,
        }
    }

    /// The box of the words of the link under a point, and its address.
    fn link_spot(&self, x: f32, y: f32) -> Option<(Bounds<Pixels>, SharedString)> {
        let Some(Hit::Link(Target::Link(url))) = self.hit(x, y) else { return None };
        let cache = self.cache.borrow();
        let line = self.line_at(y, &cache);
        let top = *cache.tops.get(line)?;
        let (flow, left, top) = match &*cache.entries.get(line)?.row {
            Row::Text(r) => (&r.flow, r.inset, top + r.top_pad),
            Row::Table(t) => {
                let c = t.column_at(t.within(x) - t.left());
                (&**t.cells.get(c)?, x - (t.within(x) - t.left()) + t.grid.xs.get(c)? + self.cell_x(), top + t.cell_y)
            }
            _ => return None,
        };
        let at = flow.link_box(x - left, y - top)?;
        Some((at + point(px(left), px(top)), crate::links::said(&url)))
    }

    /// The page moved by what came or went over the line the eye is on, so
    /// that line stands where it stood: the marks shown by ⌘A wrap a line, a
    /// picture comes in, a code block over it opens.
    fn hold_eye(&self) -> f32 {
        let cache = self.cache.borrow();
        self.eye.and_then(|(line, was)| Some(cache.tops.get(line)? - was)).unwrap_or(0.)
    }

    /// The words at a point of the window stay at it through the next layout,
    /// which is at another size: a pinch grows what is under the fingers. Asked
    /// before the look is another.
    pub fn hold_at(&mut self, at: Point<Pixels>) {
        if !self.painted {
            return;
        }
        // One gesture holds on to what it began on: found anew at each event, it
        // would lose a little of the way each time.
        if let Some(p) = self.pin.as_mut().filter(|p| p.since.elapsed() < PIN_REST && (p.y - at.y).abs() < px(3.)) {
            (p.frames, p.since) = (PIN_FRAMES, Instant::now());
            return;
        }
        let (x, y) = (f32::from(at.x - self.origin.x), f32::from(at.y - self.origin.y));
        let cache = self.cache.borrow();
        let Some(line) = cache.tops.partition_point(|top| *top <= y).checked_sub(1) else { return };
        let (Some(top), Some(tall)) = (cache.tops.get(line).copied(), cache.entries.get(line).map(|e| e.height)) else { return };
        let row = self.pos_at(x, y, &cache).filter(|p| p.line == line).and_then(|p| Some((p, self.caret_at(p)?))).filter(|(_, c)| c.h > 0. && c.y <= y && y <= c.y + c.h);
        let pin = match row {
            Some((p, c)) => Pin::Row(p, (y - c.y) / c.h),
            // A picture, a frame, the room between two blocks; past the last
            // line as far under it as it was.
            None if tall > 0. && y <= top + tall => Pin::Line(line, (y - top) / tall),
            None => Pin::Line(line, 1.),
        };
        drop(cache);
        self.pin = Some(Held { pin, y: at.y, frames: PIN_FRAMES, since: Instant::now() });
    }

    /// Where what is held is now, down from the text's top.
    fn pin_at(&self, pin: &Pin) -> Option<f32> {
        match pin {
            Pin::Row(p, by) => self.caret_at(*p).map(|c| c.y + c.h * by),
            Pin::Line(line, by) => {
                let cache = self.cache.borrow();
                Some(cache.tops.get(*line)? + cache.entries.get(*line)?.height * by)
            }
        }
    }

    /// The line the eye is on, once the page has been put down: the caret's
    /// where it is in sight, else the first one whole in it.
    fn eye_now(&self, view: Bounds<Pixels>) -> Option<(usize, f32)> {
        let cache = self.cache.borrow();
        let (top, foot) = (f32::from(view.top() - self.origin.y), f32::from(view.bottom() - self.origin.y));
        // At the file's very top nothing is over what is read.
        if top <= 0. {
            return None;
        }
        let head = self.sel.head.line;
        let at = |line: usize| cache.tops.get(line).copied();
        let line = match at(head) {
            Some(y) if y >= top && y < foot => head,
            _ => cache.tops.partition_point(|y| *y < top).min(cache.tops.len().checked_sub(1)?),
        };
        Some((line, at(line)?))
    }

    /// How far the page goes for what is asked of it (`Seek`), with the
    /// editor's top at `top` and the scroller at `offset`. Down the text is
    /// below zero, as a scroller's offset is.
    fn seek_shift(&self, seek: Seek, top: Pixels, view: Bounds<Pixels>, offset: Pixels) -> f32 {
        match seek {
            Seek::Rest => 0.,
            Seek::Caret => self.caret_shift(top, view, offset),
            Seek::Chosen | Seek::Place | Seek::At(..) => {
                let (a, b) = if let Seek::At(a, b) = seek { (a, b) } else { self.sel.range() };
                let (Some(from), Some(to)) = (self.caret_at(a), self.caret_at(b)) else { return 0. };
                // As places down what is scrolled, which the editor may not begin.
                let at = -f64::from(f32::from(offset));
                let (over, room) = (f64::from(f32::from(top - view.top())) + at, f64::from(f32::from(view.size.height)));
                let (from, to) = (over + f64::from(from.y), over + f64::from(to.y + to.h));
                if seek == Seek::Chosen && crate::sight::seen(from, to, at, room) {
                    return 0.;
                }
                crate::sight::jump(from, to, at, room).map_or(0., |to| self.held_shift((at - to) as f32, offset))
            }
        }
    }

    /// `dy` held to the ends of what is scrolled.
    fn held_shift(&self, dy: f32, offset: Pixels) -> f32 {
        let offset = f32::from(offset);
        let y = (offset + dy).clamp(-self.most(), 0.);
        if (y - offset).abs() > 0.5 { y - offset } else { 0. }
    }

    /// The most the page scrolls: the scroller has measured this frame's text by
    /// the time the text is put down.
    fn most(&self) -> f32 {
        f32::from(self.scroll.max_offset().y).max(0.)
    }

    /// How far the scroller moves to bring the caret into a view, with
    /// the editor's top at `top` while the scroller is at `offset`: none
    /// when it is in sight.
    fn caret_shift(&self, top: Pixels, view: Bounds<Pixels>, offset: Pixels) -> f32 {
        let Some((y, h)) = self.caret_at(self.sel.head).map(|at| (at.y, at.h)) else { return 0. };
        let caret_top = f32::from(top) + y;
        let caret_bottom = caret_top + h;
        let (vt, vb) = (f32::from(view.top()), f32::from(view.bottom()) - self.foot_covered);
        // No more margin than leaves the caret's line room between the two.
        let margin = self.scroll_margin.min(((vb - vt - h) / 2.).max(0.));
        let mut dy = 0.;
        if caret_top < vt + margin {
            dy = vt + margin - caret_top;
        } else if caret_bottom > vb - margin {
            dy = (vb - margin) - caret_bottom;
        }
        self.held_shift(dy, offset)
    }

    /// The page put down for this frame: what grew over the eye's line, then
    /// what is asked of it. Where the editor's top is then.
    fn put_down(&mut self, bounds: Bounds<Pixels>, view: Bounds<Pixels>) -> Pixels {
        self.origin = bounds.origin;
        let from = self.scroll.offset();
        let rough = self.cache.borrow().rough > 0;
        // Lines still to be laid out (`Haste`) may leave less text than there is, and
        // the page at its foot short of where it was: it goes on to there as they
        // are, unless the person has scrolled.
        let left = self.view.map_or(0., |(_, y)| f32::from(y));
        let still = [left, left.clamp(-self.most(), 0.)].iter().any(|y| (y - f32::from(from.y)).abs() < 0.5);
        let owed = if still && (rough || self.short.is_some()) { self.short.unwrap_or(left) - f32::from(from.y) } else { 0. };
        let mut to = f32::from(from.y);
        // What is under the fingers stays there, whatever the eye was on.
        let pinned = self.pin.as_ref().filter(|p| p.frames > 0).and_then(|p| Some(f32::from(p.y - bounds.top()) - self.pin_at(&p.pin)?));
        if let Some(p) = &mut self.pin {
            p.frames = p.frames.saturating_sub(1);
        }
        let mut held = pinned.unwrap_or_else(|| owed - self.hold_eye());
        // A card come out over the text, or gone: the words stay in the window
        // where they were, but at the text's very start.
        if let Some((was, _)) = self.view.filter(|(was, _)| (was.bottom() - view.bottom()).abs() < px(0.5) && from.y < px(0.)) {
            held -= f32::from(view.top() - was.top());
        }
        self.short = None;
        if held.abs() > 0.01 {
            let wanted = to + held;
            to = wanted.clamp(-self.most(), 0.);
            self.short = (rough && (wanted - to).abs() > 0.5).then_some(wanted);
        }
        let top = |to: f32| bounds.top() + px(to) - from.y;
        let seek = std::mem::replace(&mut self.seek, Seek::Rest);
        let sought = self.seek_shift(seek, top(to), view, px(to));
        if sought != 0. {
            self.short = None;
        }
        to += sought;
        if (to - f32::from(from.y)).abs() > 0.01 {
            self.scroll.set_offset(point(from.x, px(to)));
        }
        self.nudge = self.scroll.offset().y - from.y;
        bounds.top() + self.nudge
    }
}

/// Whether a byte of a line is in words, as against code, a formula, an
/// address, or a mark still being written that will be one of them. `before` is
/// the line up to there.
fn in_words(a: &markdown::Analysis, line: usize, before: &str, at: usize) -> bool {
    use markdown::SpanKind::*;
    // A fence with no end runs to the text's, its last empty line with it.
    if a.lines.get(line).is_some_and(|l| l.is_code()) || a.code_blocks.iter().any(|b| !b.closed && line >= b.first) {
        return false;
    }
    let around = |r: &Range<usize>| r.start < at && at < r.end;
    if a.spans.iter().any(|s| match s.kind {
        Code | Math | Footnote | Image(_) | Quiet | Source => around(&s.range),
        Link(_) => around(&s.close),
        _ => false,
    }) {
        return false;
    }
    let open = |mark: &str, end: &str| before.rfind(mark).is_some_and(|i| !before[i + mark.len()..].contains(end));
    !(open("[[", "]]") || open("](", ")") || before.matches('`').count() % 2 == 1)
}

enum Hit {
    Task(usize),
    Link(Target),
}

// -- the input method -------------------------------------------------------

impl Editor {
    /// An iPhone's keyboard told that the words or the caret changed under it
    /// (a paste, an undo, a tap elsewhere), or it goes on from what it had: the
    /// next word's suggestions were the letters typed after those of before.
    fn tell_keyboard(&mut self, window: &Window) {
        let now = (self.version, self.sel);
        let was = std::mem::replace(&mut self.told, now);
        if !cfg!(target_os = "ios") || was == now {
            return;
        }
        if was.0 == now.0 {
            window.notify_text_selection_changed(&self.focus);
        } else {
            window.notify_text_input_changed(&self.focus);
        }
    }

    /// Words from the system's keyboard, in place of a range or at the caret.
    fn typed(&mut self, range_utf16: Option<Range<usize>>, text: &str, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if self.is_many() {
            return self.type_at_each(range_utf16, text, cx);
        }
        if self.marked.is_none() && range_utf16.is_none() && self.picked().is_none() && self.surround(text, cx) {
            return;
        }
        let range_utf16 = if !text.is_empty() && self.under_whole(cx) { None } else { range_utf16 };
        let (a, b, before) = self.input_range(range_utf16);
        self.marked = None;
        let text = self.set_apart(a, self.cell_words(text, a, b));
        let rest = self.gray_rest(&text).filter(|_| a == b && a == self.sel.head);
        let end = self.doc.replace(a, b, &text, before);
        self.sel = Sel::caret(end);
        self.after_edit(cx);
        self.gray_after(rest, cx);
    }

    /// Letters an input method has not decided on.
    fn compose(&mut self, range_utf16: Option<Range<usize>>, new_text: &str, new_selected_range: Option<Range<usize>>, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let range_utf16 = if !new_text.is_empty() && self.under_whole(cx) { None } else { range_utf16 };
        // Letters being composed are a step of their own.
        if self.marked.is_none() {
            self.doc.end_step();
        }
        let others = self.others_wait();
        let (a, b, before) = self.input_range(range_utf16);
        let new_text = self.set_apart(a, new_text.to_string());
        let end = self.doc.replace(a, b, &new_text, before);
        let put = (a, b);
        // What is composed begins after a line's end put before it.
        let a = if new_text.starts_with('\n') { Pos::new(a.line + 1, 0) } else { a };
        let start_u = self.doc.utf16_of(a);
        self.marked = (a != end).then_some((a, end));
        self.sel = match new_selected_range {
            Some(r) => Sel { anchor: self.doc.pos_of_utf16(start_u + r.start), head: self.doc.pos_of_utf16(start_u + r.end) },
            None => Sel::caret(end),
        };
        self.others_stand_by(others, put, &new_text);
        self.reanalyze();
        self.gray_gone();
        if !self.find_query.is_empty() {
            self.refind();
        }
        self.text_changed();
        self.seek = Seek::Caret;
        self.kick_blink(cx);
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }
}

impl EntityInputHandler for Editor {
    /// False, so a key goes to the bindings before an input method. gpui
    /// on a Mac hands every printable key, ⌥ chords among them, to an
    /// active Chinese, Japanese or Korean input method first while the
    /// handler says it takes text, and the method swallows the ⌃ and ⌥
    /// chords the window binds. Nothing of typing changes: a key no
    /// binding takes still reaches the method and composes, and this is
    /// read nowhere else on a Mac. An iPhone and an iPad read it for another
    /// thing: their keyboard comes out for a handler that says it takes text,
    /// so for no text that takes no change.
    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.wants_keys()
    }

    /// What a touch keyboard does for the words: it corrects them and offers
    /// others, as it does everywhere else on the phone, where the caret is in
    /// words. In code, an address and a name being linked it leaves the letters
    /// as they come. A sentence's capital is the keyboard's too, given by its
    /// shift as everywhere else on the phone: changed after the letter is in, as
    /// at other keyboards (`capitals.rs`), the word it began was never
    /// corrected. The editor's own is left for where the keyboard sees no
    /// sentence, a list's item. Quotes and dashes stay as typed, since
    /// markdown's marks are made of them.
    fn text_input_configuration(&mut self, window: &mut Window, _: &mut Context<Self>) -> TextInputConfiguration {
        self.tell_keyboard(window);
        let words = cfg!(target_os = "ios") && !self.locked() && self.dialect.is_none() && self.words_at(self.doc.offset_of(self.sel.head));
        let autocapitalize = if words && self.capitals.is_some() { gpui::Autocapitalize::Sentences } else { gpui::Autocapitalize::None };
        TextInputConfiguration { autocorrect: words, autocapitalize, suggestions: words, plain_marks: true, ..Default::default() }
    }

    fn text_for_range(&mut self, range_utf16: Range<usize>, adjusted_range: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let a = self.doc.pos_of_utf16(range_utf16.start);
        let b = self.doc.pos_of_utf16(range_utf16.end);
        *adjusted_range = Some(self.doc.utf16_of(a)..self.doc.utf16_of(b));
        Some(self.doc.slice(a, b))
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let (a, b) = self.sel.range();
        Some(UTF16Selection { range: self.doc.utf16_of(a)..self.doc.utf16_of(b), reversed: self.sel.head < self.sel.anchor })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.map(|(a, b)| self.doc.utf16_of(a)..self.doc.utf16_of(b))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.settle_composed(cx) {
            return;
        }
        self.marked = None;
    }

    fn replace_text_in_range(&mut self, range_utf16: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.typed(range_utf16, text, cx);
        self.told = (self.version, self.sel);
    }

    fn replace_and_mark_text_in_range(&mut self, range_utf16: Option<Range<usize>>, new_text: &str, new_selected_range: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        self.compose(range_utf16, new_text, new_selected_range, cx);
        self.told = (self.version, self.sel);
    }

    fn bounds_for_range(&mut self, range_utf16: Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let at = self.caret_at(self.doc.pos_of_utf16(range_utf16.start))?;
        // A caret scrolled out of sight is brought back at the next frame,
        // after AppKit has asked: the candidates stand where it will be,
        // reckoned from the frame `origin` is of, since a scroll asked for
        // since has not moved it yet. Asked where it is, a place off the
        // screen, the system put them in the screen's corner.
        let dy = self.view.map(|(view, offset)| self.caret_shift(self.origin.y, view, offset)).unwrap_or(0.);
        Some(Bounds::new(point(self.origin.x + px(at.x), self.origin.y + px(at.y + dy)), size(px(2.), px(at.h))))
    }

    fn character_index_for_point(&mut self, point: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let local = (f32::from(point.x - self.origin.x), f32::from(point.y - self.origin.y));
        let p = self.pos_at(local.0, local.1, &self.cache.borrow())?;
        Some(self.doc.utf16_of(p))
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.doc.utf16_len())
    }
}

// -- the view ---------------------------------------------------------------

impl Editor {
    /// What answers a key of the editor's own. A field standing in one of its
    /// pieces (a picture's new name, a page's number) is inside it, and what it
    /// lets by is no key of the text's: ⏎ in a name began a line under it.
    fn own<A: 'static>(&self, cx: &Context<Self>, does: impl Fn(&mut Self, &A, &mut Window, &mut Context<Self>) + 'static) -> Box<dyn Fn(&A, &mut Window, &mut App)> {
        let (focus, this) = (self.focus.clone(), cx.weak_entity());
        Box::new(move |action, window, cx| {
            if focus.is_focused(window) {
                let _ = this.update(cx, |this, cx| does(this, action, window, cx));
            } else {
                cx.propagate();
            }
        })
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The window says when the keyboard comes and goes, so a view kept
        // between frames hears it too.
        if self.focus_subs.is_none() {
            let came = cx.on_focus(&self.focus, window, |this, _, cx| this.set_focused(true, true, cx));
            let went = cx.on_blur(&self.focus, window, |this, _, cx| this.set_focused(false, true, cx));
            self.focus_subs = Some((came, went));
        }
        div()
            .id("live-editor")
            .key_context(LIVE_CONTEXT)
            .track_focus(&self.focus)
            .w_full()
            .on_action(self.own(cx, |this, _: &Enter, _, cx| {
                this.go_on(cx);
                this.ask_next(cx);
            }))
            .on_action(self.own(cx, |this, _: &NewLine, _, cx| {
                this.change_each(false, |e, _, cx| e.new_line(cx), cx);
                this.ask_next(cx);
            }))
            .on_action(self.own(cx, |this, _: &TakeWord, _, cx| if !this.take_ghost(false, cx) { cx.propagate() }))
            .on_action(self.own(cx, |this, _: &Escape, _, cx| {
                // The suggestion, then the carets beside the main one.
                if this.drop_ghost(cx) {
                    return;
                }
                if this.one_caret() { cx.notify() } else { cx.propagate() }
            }))
            .on_action(self.own(cx, |this, _: &Tab, _, cx| this.change_each(false, |e, _, cx| e.tab(cx), cx)))
            .on_action(self.own(cx, |this, _: &Outdent, _, cx| this.change_each(false, |e, _, cx| e.outdent(cx), cx)))
            .on_action(self.own(cx, |this, _: &Backspace, _, cx| this.change_each(true, |e, _, cx| e.backspace(cx), cx)))
            .on_action(self.own(cx, |this, _: &Delete, _, cx| this.change_each(true, |e, _, cx| e.delete(cx), cx)))
            .on_action(self.own(cx, |this, _: &DeleteWordBack, _, cx| this.change_each(false, |e, _, cx| e.delete_word_back(cx), cx)))
            .on_action(self.own(cx, |this, _: &DeleteLineBack, _, cx| this.change_each(false, |e, _, cx| e.delete_line_back(cx), cx)))
            .on_action(self.own(cx, |this, _: &DeleteWordOn, _, cx| this.change_each(false, |e, _, cx| e.delete_word_on(cx), cx)))
            .on_action(self.own(cx, |this, _: &DeleteLineOn, _, cx| this.change_each(false, |e, _, cx| e.delete_line_on(true, cx), cx)))
            .on_action(self.own(cx, |this, _: &DeleteParagraphOn, _, cx| this.change_each(false, |e, _, cx| e.delete_line_on(false, cx), cx)))
            .on_action(self.own(cx, |this, _: &Left, _, cx| this.at_each(|e, cx| e.left(false, cx), cx)))
            .on_action(self.own(cx, |this, _: &Right, _, cx| this.at_each(|e, cx| e.right(false, cx), cx)))
            .on_action(self.own(cx, |this, _: &Up, _, cx| this.at_each(|e, cx| e.vertical(false, false, cx), cx)))
            .on_action(self.own(cx, |this, _: &Down, _, cx| this.at_each(|e, cx| e.vertical(true, false, cx), cx)))
            .on_action(self.own(cx, |this, _: &SelectLeft, _, cx| this.at_each(|e, cx| e.left(true, cx), cx)))
            .on_action(self.own(cx, |this, _: &SelectRight, _, cx| this.at_each(|e, cx| e.right(true, cx), cx)))
            .on_action(self.own(cx, |this, _: &SelectUp, _, cx| this.at_each(|e, cx| e.vertical(false, true, cx), cx)))
            .on_action(self.own(cx, |this, _: &SelectDown, _, cx| this.at_each(|e, cx| e.vertical(true, true, cx), cx)))
            .on_action(self.own(cx, |this, _: &WordLeft, _, cx| this.at_each(|e, cx| e.word_left(false, cx), cx)))
            .on_action(self.own(cx, |this, _: &WordRight, _, cx| this.at_each(|e, cx| e.word_right(false, cx), cx)))
            .on_action(self.own(cx, |this, _: &SelectWordLeft, _, cx| this.at_each(|e, cx| e.word_left(true, cx), cx)))
            .on_action(self.own(cx, |this, _: &SelectWordRight, _, cx| this.at_each(|e, cx| e.word_right(true, cx), cx)))
            .on_action(self.own(cx, |this, _: &ParagraphStart, _, cx| this.at_each(|e, cx| e.paragraph(false, false, cx), cx)))
            .on_action(self.own(cx, |this, _: &ParagraphEnd, _, cx| this.at_each(|e, cx| e.paragraph(true, false, cx), cx)))
            .on_action(self.own(cx, |this, _: &SelectParagraphStart, _, cx| this.at_each(|e, cx| e.paragraph(false, true, cx), cx)))
            .on_action(self.own(cx, |this, _: &SelectParagraphEnd, _, cx| this.at_each(|e, cx| e.paragraph(true, true, cx), cx)))
            .on_action(self.own(cx, |this, _: &LineStart, _, cx| this.at_each(|e, cx| e.line_start(false, cx), cx)))
            .on_action(self.own(cx, |this, _: &LineEnd, _, cx| this.at_each(|e, cx| e.line_end(false, cx), cx)))
            .on_action(self.own(cx, |this, _: &SelectLineStart, _, cx| this.at_each(|e, cx| e.line_start(true, cx), cx)))
            .on_action(self.own(cx, |this, _: &SelectLineEnd, _, cx| this.at_each(|e, cx| e.line_end(true, cx), cx)))
            .on_action(self.own(cx, |this, _: &DocStart, _, cx| this.at_each(|e, cx| e.move_to(Pos::default(), false, cx), cx)))
            .on_action(self.own(cx, |this, _: &DocEnd, _, cx| {
                let end = this.doc.end();
                this.at_each(|e, cx| e.move_to(end, false, cx), cx)
            }))
            .on_action(self.own(cx, |this, _: &SelectDocStart, _, cx| this.at_each(|e, cx| e.move_to(Pos::default(), true, cx), cx)))
            .on_action(self.own(cx, |this, _: &SelectDocEnd, _, cx| {
                let end = this.doc.end();
                this.at_each(|e, cx| e.move_to(end, true, cx), cx)
            }))
            .on_action(self.own(cx, |this, _: &PageUp, _, cx| this.at_each(|e, cx| e.page(false, false, cx), cx)))
            .on_action(self.own(cx, |this, _: &PageDown, _, cx| this.at_each(|e, cx| e.page(true, false, cx), cx)))
            .on_action(self.own(cx, |this, _: &SelectPageUp, _, cx| this.at_each(|e, cx| e.page(false, true, cx), cx)))
            .on_action(self.own(cx, |this, _: &SelectPageDown, _, cx| this.at_each(|e, cx| e.page(true, true, cx), cx)))
            .on_action(self.own(cx, Self::bold))
            .on_action(self.own(cx, Self::italic))
            // As Slack and the composer have them.
            .on_action(self.own(cx, |this, _: &Underline, _, cx| this.make(Make::Underline, cx)))
            .on_action(self.own(cx, |this, _: &Strike, _, cx| this.make(Make::Strike, cx)))
            .on_action(self.own(cx, |this, _: &Link, _, cx| this.make(Make::Link, cx)))
            .on_action(self.own(cx, Self::code))
            .on_action(self.own(cx, Self::toggle_task))
            .on_action(self.own(cx, Self::select_all))
            .on_action(self.own(cx, Self::copy))
            .on_action(self.own(cx, Self::cut))
            .on_action(self.own(cx, Self::paste))
            .on_action(self.own(cx, Self::undo))
            .on_action(self.own(cx, Self::redo))
            // The editor of the text as it is written has the same (`sublime.rs`).
            .on_action(self.own(cx, |this, _: &sublime::SwapLineUp, _, cx| this.move_block(true, cx)))
            .on_action(self.own(cx, |this, _: &sublime::SwapLineDown, _, cx| this.move_block(false, cx)))
            .on_action(self.own(cx, |this, _: &sublime::DuplicateLine, _, cx| this.change_each(false, |e, _, cx| e.duplicate_line(cx), cx)))
            .on_action(self.own(cx, |this, _: &sublime::DeleteLine, _, cx| this.change_each(false, |e, _, cx| e.delete_line(cx), cx)))
            .on_action(self.own(cx, |this, _: &sublime::JoinLines, _, cx| this.change_each(false, |e, _, cx| if !e.in_cell() { e.lines_do(sublime::join_lines, cx) }, cx)))
            .on_action(self.own(cx, |this, _: &sublime::UpperCase, _, cx| this.change_each(false, |e, _, cx| e.lines_do(|t, s| sublime::change_case(t, s, true), cx), cx)))
            .on_action(self.own(cx, |this, _: &sublime::LowerCase, _, cx| this.change_each(false, |e, _, cx| e.lines_do(|t, s| sublime::change_case(t, s, false), cx), cx)))
            .on_action(self.own(cx, |this, _: &sublime::UseSelectionForFind, _, _| {
                this.seek_selected();
            }))
            .on_action(self.own(cx, |this, _: &sublime::FindUnderExpand, _, cx| this.select_next(false, cx)))
            .on_action(self.own(cx, |this, _: &sublime::SkipNext, _, cx| this.select_next(true, cx)))
            .on_action(self.own(cx, |this, _: &sublime::AllMatches, _, cx| this.select_alike(cx)))
            .on_action(self.own(cx, |this, _: &sublime::CaretAbove, _, cx| this.caret_beside(false, cx)))
            .on_action(self.own(cx, |this, _: &sublime::CaretBelow, _, cx| this.caret_beside(true, cx)))
            .on_action(self.own(cx, |this, _: &sublime::FindNext, _, cx| if !this.find_beside(true, cx) { cx.propagate() }))
            .on_action(self.own(cx, |this, _: &sublime::FindPrevious, _, cx| if !this.find_beside(false, cx) { cx.propagate() }))
            .child(EditorElement { editor: cx.entity().clone() })
            .children(self.link_over.clone().map(|(at, words)| crate::links::label(SharedString::from(format!("live-link-{:?}", at.origin)), at, words)))
            .into_any_element()
    }
}

// -- the element ------------------------------------------------------------

/// The element that lays the text out and paints it, one child of the
/// scroller the view around it draws. It is as tall as the text.
struct EditorElement {
    editor: Entity<Editor>,
}

struct Prepainted {
    hitbox: Hitbox,
    /// The hitbox with room each side for a table's handles, which stand
    /// out in the margin.
    wide: Hitbox,
    /// The box with the room around it where a press is still the
    /// editor's (`Editor::set_press_room`).
    near: Hitbox,
    /// The pieces in sight, laid out over their rows, and those the
    /// selection holds whole, to be washed in its color.
    pieces: Vec<AnyElement>,
    held: Vec<Bounds<Pixels>>,
}

/// How much of a table's handles to paint, and where.
struct Controls {
    table: cells::TableBox,
    row: (f32, f32),
    col: usize,
    /// Where the strip under the table that adds a row is, down: its top and
    /// its foot. None where there is no room for one.
    under: Option<(f32, f32)>,
    /// Which handle or edge the pointer is on.
    on: Option<cells::Control>,
    opacity: f32,
}

/// What paint takes out of the editor before it draws, since drawing
/// needs the app the editor is read through.
/// What the rows are drawn by: the inks, the scale of the rooms (`Look::k`),
/// and what lies over the words.
#[derive(Default)]
struct Over {
    inks: Colors,
    k: f32,
    sel: Sel,
    /// What the carets beside the main one have selected, in the text's order.
    others: Vec<(Pos, Pos)>,
    marked: Option<(Pos, Pos)>,
    find: Rc<Vec<(Pos, Pos)>>,
}

struct PaintInfo {
    focus: FocusHandle,
    pointer: Cursor,
    over: Over,
    cache: Rc<RefCell<Cache>>,
    /// Each code block's first and last line, and where its plate begins.
    blocks: Vec<(usize, usize, f32)>,
    /// Each table's first and last line.
    tables: Vec<(usize, usize)>,
    /// Every caret there is to draw.
    carets: Vec<Bounds<Pixels>>,
    /// The cell the caret is in, from the element's top left, and what
    /// shows of its table, which it is drawn inside.
    cell: Option<(Bounds<Pixels>, Bounds<Pixels>)>,
    /// What shows of each table that is cut at a side, from the element's
    /// top left, with whether more lies past its left and its right.
    cuts: Vec<(Bounds<Pixels>, bool, bool)>,
    controls: Option<Controls>,
    /// Where a dragged row or column would go: a line, from the element's top left.
    drop_line: Option<Bounds<Pixels>>,
    /// The copy button of the block of code under the pointer, from the
    /// element's top left: where, how far in it has faded, whether the
    /// pointer is on it, and whether it has just copied.
    code_copy: Option<(Bounds<Pixels>, f32, bool, bool)>,
    /// Its run button, the same way, and whether the block is at work.
    code_run: Option<(Bounds<Pixels>, f32, bool, bool)>,
    /// What comes next, and the line it stands in.
    ghost: Option<(usize, Rc<gpui_base::input::Ghost>)>,
}

/// Words, with what stands behind and over them: chips, what a find
/// found, the selection, and an input method's underline.
fn paint_flow(flow: &super::layout::Flow, origin: Point<Pixels>, line: usize, past_end: bool, info: &Over, window: &mut Window, cx: &mut App) {
    let inks = &info.inks;
    let clear = transparent_black();
    let lh = flow.line_h;
    for (b, color) in flow.chips(origin) {
        let b = Bounds::new(point(b.origin.x - px(flow.pad), b.origin.y + px(lh * 0.08)), size(b.size.width + px(flow.pad * 2.), px(lh * 0.84)));
        window.paint_quad(quad(b, px(4. * info.k), color, px(0.), clear, BorderStyle::default()));
    }
    // The find's matches on this line, and the one it stands on, which is
    // what is selected and has no selection's color over its own.
    let (sa, sb) = info.sel.range();
    let here = sa != sb && info.others.is_empty() && info.find.contains(&(sa, sb));
    let mut found = Vec::new();
    if !info.find.is_empty() {
        for &(fa, fb) in info.find.iter().filter(|(a, b)| a.line <= line && line <= b.line) {
            let from = if fa.line == line { fa.col } else { 0 };
            let to = if fb.line == line { fb.col } else { usize::MAX };
            let ground = rgba(if (fa, fb) == (sa, sb) { crate::sight::HERE } else { crate::sight::FOUND });
            found.push((from, to));
            for b in flow.boxes(from, to, origin) {
                window.paint_quad(quad(b, px(2.), ground, px(0.), clear, BorderStyle::default()));
            }
        }
    }
    // The selection, as far as it lies on this line, and those of the other
    // carets.
    let near = &info.others[info.others.partition_point(|(_, b)| b.line < line)..];
    let chosen = std::iter::once((sa, sb)).filter(|_| !here).chain(near.iter().take_while(|(a, _)| a.line <= line).copied());
    for (sa, sb) in chosen.filter(|(a, b)| a != b && a.line <= line && line <= b.line) {
        let from = if sa.line == line { sa.col } else { 0 };
        let to = if sb.line == line { sb.col } else { usize::MAX };
        let mut boxes = flow.boxes(from, to, origin);
        if past_end && sb.line > line {
            // The line's end is selected too: a little past the last word.
            if let Some(last) = boxes.last_mut() {
                last.size.width += px(6.);
            } else {
                boxes.push(Bounds::new(origin, size(px(6.), px(lh))));
            }
        }
        for b in boxes {
            window.paint_quad(fill(b, inks.selection));
        }
    }
    let mut marked_boxes = Vec::new();
    if let Some((ma, mb)) = info.marked.filter(|(ma, _)| ma.line == line) {
        let to = if mb.line == line { mb.col } else { usize::MAX };
        marked_boxes = flow.boxes(ma.col, to, origin);
    }
    flow.paint(origin, &found, inks.ink, window, cx);
    // An input method's composition, underlined.
    for b in marked_boxes {
        window.paint_quad(fill(Bounds::new(point(b.origin.x, b.origin.y + px(lh) - px(2.)), size(b.size.width, px(1.))), inks.ink));
    }
}

/// A block of code's copy button: how far in from the plate's top and
/// right, its side, its icon's, and how long its tick stays.
const COPY_IN: f32 = 6.;
const COPY_SIDE: f32 = 22.;
const COPY_ICON: f32 = 13.;
/// Between the copy button and a language's mark.
const COPY_GAP: f32 = 8.;
const COPIED_FOR: Duration = Duration::from_millis(1500);

/// A code block's language mark: how far in from the plate's top and
/// right it sits, its icon's size, and its name's (`layout.rs` shapes the
/// name at `MARK_PX`).
const MARK_IN: f32 = 9.;
const MARK_ICON: f32 = 13.;
/// The room the icons leave inside their box, and a letter after its ink.
const MARK_ICON_PAD: f32 = 1.5;
const MARK_BEARING: f32 = 0.5;
pub const MARK_PX: f32 = 11.5;

/// The ground and the outline of a table, the head's tint inside it. The
/// lines between its cells are each row's.
/// A table's plate under its rows: the head's shade, and the frame's
/// line, unless that is drawn over the rows (`line`: a table wider than
/// its room, whose rows scroll under its frame).
#[allow(clippy::too_many_arguments)]
fn paint_plate(left: f32, top: f32, width: f32, height: f32, head: f32, line: bool, inks: &Colors, k: f32, window: &mut Window) {
    let r = px(TABLE_R * k);
    let corners = Corners { top_left: r, top_right: r, bottom_left: px(0.), bottom_right: px(0.) };
    window.paint_quad(quad(Bounds::new(point(px(left), px(top)), size(px(width), px(head))), corners, inks.plate.opacity(0.7), px(0.), transparent_black(), BorderStyle::default()));
    if line {
        window.paint_quad(quad(Bounds::new(point(px(left), px(top)), size(px(width), px(height))), r, clear_of(inks.border), px(1.), inks.border, BorderStyle::default()));
    }
}

/// The sides of a table wider than its room, going out into the page where more
/// of it lies past them, and its frame over that.
fn paint_cut(frame: Bounds<Pixels>, left: bool, right: bool, inks: &Colors, k: f32, window: &mut Window) {
    let w = px(TABLE_FADE * k).min(frame.size.width / 2.);
    let clear = inks.ground.opacity(0.);
    if left {
        window.paint_quad(fill(Bounds::new(frame.origin, size(w, frame.size.height)), linear_gradient(90., linear_color_stop(inks.ground, 0.), linear_color_stop(clear, 1.))));
    }
    if right {
        window.paint_quad(fill(Bounds::new(point(frame.right() - w, frame.origin.y), size(w, frame.size.height)), linear_gradient(90., linear_color_stop(clear, 0.), linear_color_stop(inks.ground, 1.))));
    }
    let r = px(TABLE_R * k);
    window.with_content_mask(Some(ContentMask { bounds: frame }), |window| {
        window.paint_quad(quad(frame.dilate(r), r * 2., clear_of(inks.ground), r, inks.ground, BorderStyle::default()));
    });
    window.paint_quad(quad(frame, r, clear_of(inks.border), px(1.), inks.border, BorderStyle::default()));
}

/// The plate behind a block of code.
fn paint_code_plate(b: Bounds<Pixels>, inks: &Colors, k: f32, window: &mut Window) {
    window.paint_quad(quad(b, px(8. * k), inks.plate, px(1.), inks.border, BorderStyle::default()));
}

/// One row at a place on the page.
#[allow(clippy::too_many_arguments)]
fn paint_row(row: &Row, ox: f32, oy: f32, height: f32, full_w: Pixels, line: usize, info: &Over, window: &mut Window, cx: &mut App) {
    let inks = &info.inks;
    match row {
        Row::Text(r) => paint_text(r, ox, oy, height, line, info, window, cx),
        Row::Pad { lang, .. } => {
            if let Some((l, icon, color)) = lang {
                let k = info.k;
                // The mark sits in the plate's corner as far from its top as
                // from its right, measured to what shows: the icon's top and
                // the name's last letter. The name's capitals are centered on
                // the icon, and its descenders stay in the fence's row.
                let name_w = f32::from(l.width());
                let x = f32::from(full_w) - name_w - (MARK_IN - MARK_BEARING) * k;
                let icon_top = oy + (MARK_IN - MARK_ICON_PAD) * k;
                let cap = 0.727 * MARK_PX * k;
                let baseline = icon_top + MARK_ICON * k / 2. + cap / 2.;
                let tall = l.ascent + l.descent;
                let _ = l.paint(point(px(ox + x), px(baseline) - l.ascent), tall, TextAlign::Left, None, window, cx);
                let ib = Bounds::new(point(px(ox + x - (MARK_ICON + 5.) * k), px(icon_top)), size(px(MARK_ICON * k), px(MARK_ICON * k)));
                let _ = window.paint_svg(ib, icon.clone(), None, TransformationMatrix::unit(), *color, cx);
            }
        }
        Row::Hidden => {}
        Row::Rule { inset, line_h } => {
            let b = Bounds::new(point(px(ox + inset), px(oy + line_h / 2. - 1.)), size(full_w - px(*inset), px(2.)));
            window.paint_quad(fill(b, inks.border));
        }
        Row::Table(t) => {
            // What shows of a table wider than its room, its columns
            // scrolled under that: nothing of it is drawn past its frame.
            let frame = Bounds::new(point(px(ox + t.inset), px(oy)), size(px(t.grid.shown()), px(t.height)));
            let left = ox + t.left();
            window.with_content_mask(Some(ContentMask { bounds: frame }), |window| {
                if !t.head {
                    window.paint_quad(fill(Bounds::new(frame.origin, size(frame.size.width, px(1.))), inks.border));
                }
                for (c, flow) in t.cells.iter().enumerate() {
                    let (Some(at), Some(w)) = (t.grid.xs.get(c), t.grid.cols.get(c)) else { continue };
                    let x = left + at;
                    // A column scrolled out of sight is not drawn: of a
                    // table of thirty, most are.
                    if px(x + w) < frame.left() || px(x) > frame.right() {
                        continue;
                    }
                    if c > 0 {
                        window.paint_quad(fill(Bounds::new(point(px(x), px(oy)), size(px(1.), px(t.height))), inks.border));
                    }
                    paint_flow(flow, point(px(x + CELL_X * info.k), px(oy + t.cell_y)), line, false, info, window, cx);
                }
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_text(r: &TextRow, ox: f32, oy: f32, height: f32, line: usize, info: &Over, window: &mut Window, cx: &mut App) {
    let inks = &info.inks;
    let clear = transparent_black();
    let text_origin = point(px(ox + r.inset), px(oy + r.top_pad));
    paint_flow(&r.flow, text_origin, line, true, info, window, cx);
    let lh = px(r.flow.line_h);
    for w in &r.widgets {
        match w {
            Widget::Bullet { x, y, w } => {
                // On the device's pixels, as the conversation puts its
                // hairline: between two, it blurs into a gray band.
                let scale = window.scale_factor();
                let snap = |v: f32| (v * scale).round() / scale;
                window.paint_quad(fill(Bounds::new(point(px(snap(ox + x)), px(snap(oy + y))), size(px(snap(*w)), px(1.))), inks.muted));
            }
            Widget::Number { line: shaped, x, y } => {
                let _ = shaped.paint(point(px(ox + x), px(oy + y)), lh, TextAlign::Left, None, window, cx);
            }
            Widget::Task { bounds: b, done } => {
                let b = Bounds::new(point(px(ox) + b.origin.x, px(oy) + b.origin.y), b.size);
                if *done {
                    window.paint_quad(quad(b, px(4. * info.k), inks.accent, px(0.), clear, BorderStyle::default()));
                    let inner = Bounds::new(point(b.origin.x + b.size.width * 0.15, b.origin.y + b.size.height * 0.15), size(b.size.width * 0.7, b.size.height * 0.7));
                    let _ = window.paint_svg(inner, "icons/check.svg".into(), None, TransformationMatrix::unit(), inks.on_accent, cx);
                } else {
                    window.paint_quad(quad(b, px(4. * info.k), clear_of(inks.muted), px(1.5 * info.k), inks.muted.opacity(0.7), BorderStyle::default()));
                }
            }
            Widget::Guide { x } => window.paint_quad(fill(Bounds::new(point(px(ox + x), px(oy)), size(px(1.), px(height))), inks.border)),
            Widget::Bar { x, color } => window.paint_quad(fill(Bounds::new(point(px(ox + x), px(oy)), size(px(if color.is_some() { 3. } else { 2. }), px(height))), color.map_or(inks.accent.opacity(0.7), |c| Hsla::from(gpui::rgb((c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32))))),
        }
    }
}

/// A table's handles and the strips that add to it, over the page.
fn paint_controls(c: &Controls, ox: f32, oy: f32, inks: &Colors, window: &mut Window, cx: &mut App) {
    use cells::{Control, ADD, ADD_GAP, GRIP_LONG, GRIP_SHORT};
    let k = c.opacity;
    let b = &c.table;
    let clear = transparent_black();
    // A handle: its dots, two rows of three along its long side.
    let grip = |bounds: Bounds<Pixels>, upright: bool, on: bool, window: &mut Window| {
        let ground = if on { inks.accent } else { inks.ground };
        let ink = if on { inks.on_accent } else { inks.muted };
        window.paint_quad(quad(bounds, px(4.), ground.opacity(k), px(1.), (if on { inks.accent } else { inks.border }).opacity(k), BorderStyle::default()));
        let (cx0, cy0) = (bounds.origin.x + bounds.size.width / 2., bounds.origin.y + bounds.size.height / 2.);
        for long in [-4.5, 0., 4.5] {
            for short in [-2., 2.] {
                let (dx, dy) = if upright { (short, long) } else { (long, short) };
                let dot = Bounds::new(point(cx0 + px(dx - 1.), cy0 + px(dy - 1.)), size(px(2.), px(2.)));
                window.paint_quad(quad(dot, px(1.), ink.opacity(k), px(0.), clear, BorderStyle::default()));
            }
        }
    };
    let strip = |bounds: Bounds<Pixels>, on: bool, window: &mut Window, cx: &mut App| {
        let ground = if on { inks.accent.opacity(0.14 * k) } else { inks.plate.opacity(0.6 * k) };
        window.paint_quad(quad(bounds, px(4.), ground, px(0.), clear, BorderStyle::default()));
        let side = px(12.).min(bounds.size.height);
        let at = point(bounds.origin.x + (bounds.size.width - side) / 2., bounds.origin.y + (bounds.size.height - side) / 2.);
        let ink = if on { inks.accent } else { inks.muted };
        let _ = window.paint_svg(Bounds::new(at, size(side, side)), "icons/plus.svg".into(), None, TransformationMatrix::unit(), ink.opacity(k), cx);
    };
    let (left, top, right, bottom) = (ox + b.left, oy + b.top, ox + b.right, oy + b.bottom);
    strip(Bounds::new(point(px(right + ADD_GAP), px(top)), size(px(ADD), px(bottom - top))), c.on == Some(Control::AddColumn), window, cx);
    if let Some((from, to)) = c.under {
        strip(Bounds::new(point(px(left), px(oy + from)), size(px(right - left), px(to - from))), c.on == Some(Control::AddRow), window, cx);
    }
    let row_mid = oy + (c.row.0 + c.row.1) / 2.;
    grip(Bounds::new(point(px(left - GRIP_SHORT / 2.), px(row_mid - GRIP_LONG / 2.)), size(px(GRIP_SHORT), px(GRIP_LONG))), true, matches!(c.on, Some(Control::RowGrip(_))), window);
    if let Some(mid) = b.column_mid(c.col).map(|mid| ox + mid) {
        grip(Bounds::new(point(px(mid - GRIP_LONG / 2.), px(top - GRIP_SHORT / 2.)), size(px(GRIP_LONG), px(GRIP_SHORT))), false, matches!(c.on, Some(Control::ColumnGrip(_))), window);
    }
    if let Some(Control::Edge(col)) = c.on {
        if let Some(x) = b.edge(col) {
            window.paint_quad(fill(Bounds::new(point(px(ox + x - 1.), px(top)), size(px(2.), px(bottom - top))), inks.accent));
        }
    }
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepainted;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        // Whether the keyboard is in the editor, known before the layout,
        // since the marks around the caret show only while it is; and the
        // caret begins to blink as the keyboard arrives.
        self.editor.update(cx, |e, cx| {
            let now = e.focus.is_focused(window);
            e.window = Some(window.window_handle());
            // The window coming back to the front: the caret shows and
            // blinks again. Behind another app's it stops, so the window
            // is not drawn twice a second for it there.
            let away = !window.is_window_active();
            let back = e.away && !away;
            e.away = away;
            e.set_focused(now, false, cx);
            if back && e.focused {
                e.kick_blink(cx);
            }
            if std::mem::take(&mut e.keys_due) && !now {
                let focus = e.focus.clone();
                window.defer(cx, move |window, cx| window.focus(&focus, cx));
            }
        });
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let editor = self.editor.clone();
        // The height is the text's at the width it is given.
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(w) => Some(w),
                _ => None,
            });
            // Asked with no width (the layout measuring what the editor
            // would take, before it gives it a width): the last layout's
            // answer. Laid out at a stand-in width, a long file was laid out
            // whole at it and again at its own, several times a frame.
            if width.is_none() {
                let c = editor.read(cx).cache.borrow();
                if !c.entries.is_empty() {
                    return size(px(c.width), px(c.total.max(1.)));
                }
            }
            let width = f32::from(width.unwrap_or(px(600.))).max(80.);
            let total = editor.update(cx, |e, _| {
                e.relayout(width, window);
                e.cache.borrow().total
            });
            size(px(width), px(total.max(1.)))
        });
        (id, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Prepainted {
        // Where the page goes at this frame. The scroller read its offset before
        // its child was laid out, so what is painted is moved with it here,
        // and the next frame, which is asked for, has it from the scroller: a
        // notify made while a frame is drawn asks for none.
        let view = window.content_mask().bounds;
        let (bounds, moved) = self.editor.update(cx, |e, _| {
            let reached = e.take_reach(bounds);
            // The table first: it moves the caret the page then goes to.
            let slid = e.seek != Seek::Rest && e.slide_to_caret();
            let (bounds, moved) = e.put_down_whole(bounds, view, window);
            e.painted = true;
            (bounds, moved || reached || slid || e.pin.as_ref().is_some_and(|p| p.frames > 0) || e.cache.borrow().rough > 0)
        });
        if moved {
            window.request_animation_frame();
        }
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let far = px(cells::ADD + cells::ADD_GAP + 4.);
        let wide = window.insert_hitbox(Bounds::new(point(bounds.origin.x - far, bounds.origin.y), size(bounds.size.width + far * 2., bounds.size.height + far)), HitboxBehavior::Normal);
        let reach = self.editor.read(cx).press_room;
        let near = window.insert_hitbox(Bounds::new(point(bounds.origin.x - reach.left, bounds.origin.y - reach.top), size(bounds.size.width + reach.left + reach.right, bounds.size.height + reach.top + reach.bottom)), HitboxBehavior::Normal);
        // Each piece over its row, after the editor's own hitboxes, so a
        // press on a piece's fold or link is the piece's. Every piece is
        // measured at a width once, in sight or not, so nothing moves
        // when one comes into sight.
        let (mut pieces, held) = self.editor.update(cx, |e, cx| e.lay_out_pieces(bounds, window, cx));
        // The bar of each table in sight that is wider than its room, in the
        // air under its last row's words.
        let wide_tables: Vec<_> = {
            let e = self.editor.read(cx);
            let c = e.cache.borrow();
            e.analysis.tables.iter().map(|t| (t.first, t.last)).filter_map(|(first, last)| {
                let (top, foot, Row::Table(t)) = (c.tops.get(first)?, c.tops.get(last)? + c.entries.get(last)?.height, &*c.entries.get(first)?.row) else { return None };
                let at = Bounds::new(point(bounds.origin.x + px(t.inset), bounds.origin.y + px(foot - TABLE_BAR - 1.)), size(px(t.grid.shown()), px(TABLE_BAR)));
                (t.grid.slack() > 0. && *top < foot && at.intersects(&view)).then(|| (first, at, Slid(t.grid.clone())))
            }).collect()
        };
        for (first, at, slid) in wide_tables {
            let mut bar = div().relative().size_full().child(gpui_component::scroll::Scrollbar::horizontal(&slid).id(("live-table-bar", first)).viewport_from_layout().slim()).into_any_element();
            bar.prepaint_as_root(at.origin, at.size.map(AvailableSpace::Definite), window, cx);
            pieces.push(bar);
        }
        Prepainted { hitbox, wide, near, pieces, held }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), prepaint: &mut Prepainted, window: &mut Window, cx: &mut App) {
        let editor = self.editor.clone();
        // Where the page was put down (`put_down`).
        let bounds = Bounds::new(editor.read(cx).origin, bounds.size);
        let (ox, oy) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
        let info = editor.read(cx).paint_info();
        let inks = info.over.inks;
        window.handle_input(&info.focus, ElementInputHandler::new(bounds, editor.clone()), cx);
        // The words' pointer over the room a press is taken in, and over
        // the box whatever the pointer is on there.
        window.set_cursor_style(Cursor::Text.style(), &prepaint.near);
        window.set_cursor_style(info.pointer.style(), if info.controls.is_some() { &prepaint.wide } else { &prepaint.hitbox });

        let cache = info.cache.borrow();
        let view = window.content_mask().bounds;
        let visible = |top: f32, h: f32| oy + top + h >= f32::from(view.top()) - 1. && oy + top <= f32::from(view.bottom()) + 1.;
        let first = cache.tops.partition_point(|t| *t <= f32::from(view.top()) - oy).saturating_sub(1);

        // The plates behind code blocks and tables, before anything on them.
        for &(first_line, last_line, inset) in &info.blocks {
            let (Some(top), Some(last), Some(last_top)) = (cache.tops.get(first_line), cache.entries.get(last_line), cache.tops.get(last_line)) else { continue };
            let bottom = last_top + last.height;
            if !visible(*top, bottom - top) {
                continue;
            }
            let b = Bounds::new(point(px(ox + inset), px(oy + top)), size(bounds.size.width - px(inset), px(bottom - top)));
            paint_code_plate(b, &inks, 1., window);
        }
        for &(first_line, last_line) in &info.tables {
            let (Some(top), Some(last), Some(last_top), Some(head)) = (cache.tops.get(first_line), cache.entries.get(last_line), cache.tops.get(last_line), cache.entries.get(first_line)) else { continue };
            let bottom = last_top + last.height;
            if let (Row::Table(t), true) = (&*head.row, visible(*top, bottom - top)) {
                paint_plate(ox + t.inset, oy + top, t.grid.shown(), bottom - top, head.height, t.grid.slack() <= 0., &inks, 1., window);
                // A stroke of the wheel across a table wider than its room
                // is the table's.
                if t.grid.slack() > 0. {
                    let room = Bounds::new(point(px(ox + t.inset), px(oy + top)), size(px(t.grid.shown()), px(bottom - top))).intersect(&view);
                    let to = editor.downgrade();
                    let wheel = move |e: &ScrollEvent, _: &mut Window, cx: &mut App| {
                        let dx = f32::from(e.delta.pixel_delta(px(20.)).x);
                        let _ = to.update(cx, |ed, cx| ed.slide_table(first_line, dx, cx));
                    };
                    gpui_component::scroll::name_side(&prepaint.hitbox, room, Rc::new(wheel), window, cx);
                }
            }
        }

        for line in first..cache.entries.len().min(cache.tops.len()) {
            let entry = &cache.entries[line];
            let top = cache.tops[line];
            if oy + top > f32::from(view.bottom()) + 1. {
                break;
            }
            if entry.height <= 0. || !visible(top, entry.height) {
                continue;
            }
            let mut row = |at: Point<Pixels>, window: &mut Window, cx: &mut App| paint_row(&entry.row, f32::from(at.x), f32::from(at.y), entry.height, bounds.size.width, line, &info.over, window, cx);
            let at = point(px(ox), px(oy + top));
            match &info.ghost {
                // No further down than the line goes: a quote's bar is as tall as it.
                Some((l, ghost)) if *l == line => ghost.paint(at, Bounds::from_corners(view.origin, point(view.right(), view.bottom().min(at.y + px(entry.height)))), window, cx, &mut row),
                _ => row(at, window, cx),
            }
        }
        drop(cache);
        // Where more of a table lies past a side, its rows fade into the
        // page there. The fade is a box, as what scrolls under it is, and
        // the frame's corners are round: so the four corners are painted
        // in the page's ground outside the frame's curve (one quad's
        // border, as wide as the corner is round, kept to the frame),
        // and the frame's line is drawn again over all of it. The fade
        // set inside the line stood square in the curve, and words
        // scrolled under the edge showed over the line.
        let at = |b: Bounds<Pixels>| Bounds::new(point(px(ox) + b.origin.x, px(oy) + b.origin.y), b.size);
        for &(frame, left, right) in &info.cuts {
            paint_cut(at(frame), left, right, &inks, 1., window);
        }
        if let Some((b, frame)) = info.cell {
            let (b, frame) = (at(b), at(frame));
            // A cell reaches a point past its row, onto the line of the
            // row under it; the last row has none, and ends with the table.
            let foot = frame.bottom() - px(1.);
            let b = Bounds::from_corners(b.origin, point(b.right(), b.bottom().min(foot)));
            // A corner of the cell that is a corner of its table is as
            // round as the table's.
            let near = |a: Pixels, b: Pixels| (a - b).abs() < px(0.5);
            let (l, t, r, f) = (near(b.left(), frame.left()), near(b.top(), frame.top()), near(b.right(), frame.right()), near(b.bottom(), foot));
            let round = |is: bool| if is { px(TABLE_R) } else { px(3.) };
            let corners = Corners { top_left: round(l && t), top_right: round(r && t), bottom_left: round(l && f), bottom_right: round(r && f) };
            window.with_content_mask(Some(ContentMask { bounds: frame }), |window| {
                window.paint_quad(quad(b, corners, clear_of(inks.accent), px(1.5), inks.accent, BorderStyle::default()));
            });
        }
        if let Some(c) = &info.controls {
            window.with_content_mask(None, |window| paint_controls(c, ox, oy, &inks, window, cx));
            if c.opacity < 1. {
                window.request_animation_frame();
            }
        }
        // A block of code's copy button, over its language's mark: a
        // tile of the plate's ground with an edge, the copy icon, a tick
        // once it has copied; and beside it a cell's run button.
        let copy = info.code_copy.map(|(b, k, on, copied)| (b, k, on, if copied { ("icons/check.svg", true) } else { ("icons/copy.svg", false) }));
        let runs = info.code_run.map(|(b, k, on, busy)| (b, k, on, (if busy { "icons/stop.svg" } else { "icons/play.svg" }, false)));
        for (b, k, on, (icon, done)) in [copy, runs].into_iter().flatten() {
            let b = Bounds::new(point(px(ox) + b.origin.x, px(oy) + b.origin.y), b.size);
            let ground = inks.ground.blend(inks.plate);
            window.paint_quad(quad(b, px(6.), ground.blend(inks.ink.opacity(if on { 0.06 } else { 0. })).opacity(k), px(1.), inks.border.opacity(k), BorderStyle::default()));
            let side = px(COPY_ICON);
            let ib = Bounds::new(point(b.origin.x + (b.size.width - side) / 2., b.origin.y + (b.size.height - side) / 2.), size(side, side));
            let ink = if done { inks.accent } else if on { inks.ink } else { inks.muted };
            let _ = window.paint_svg(ib, SharedString::from(icon), None, TransformationMatrix::unit(), ink.opacity(k), cx);
            if k < 1. {
                window.request_animation_frame();
            }
        }
        if let Some(b) = info.drop_line {
            window.paint_quad(fill(Bounds::new(point(px(ox) + b.origin.x, px(oy) + b.origin.y), b.size), inks.accent));
        }
        if !info.carets.is_empty() {
            // Painted with nearly nothing while they are out: a step of the blink
            // puts each quad in the place of another (`Window::paint_live`).
            let (at, ink, bars) = (self.editor.read(cx).blink_at, inks.caret, info.carets);
            window.paint_live(cx, move |window, _| {
                let lit = crate::viewer::lit() || (at.elapsed().as_millis() / BLINK.as_millis()).is_multiple_of(2);
                for b in &bars {
                    window.paint_quad(fill(*b, if lit { ink } else { ink.opacity(1. / 1024.) }));
                }
            });
        }
        for piece in &mut prepaint.pieces {
            piece.paint(window, cx);
        }
        for b in &prepaint.held {
            window.paint_quad(fill(*b, inks.selection));
        }
        if crate::touch::ON {
            if let Some(bars) = editor.read(cx).handle_bars() {
                touch::paint_handles(bars, inks.caret, window);
            }
            editor.update(cx, |e, cx| e.settle_menu(window, cx));
            touch::listen(editor.clone(), bounds, prepaint.hitbox.clone(), prepaint.wide.clone(), window);
        }

        // The pointer: a press places the caret or takes a widget, a drag
        // selects, a press on a link follows it.
        let (hitbox, wide, near) = (prepaint.hitbox.clone(), prepaint.wide.clone(), prepaint.near.clone());
        let ed = editor.clone();
        window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                return;
            }
            // Beside the box, in the room around it: the editor's too.
            let beside = !hitbox.is_hovered(window) && near.is_hovered(window);
            if !wide.is_hovered(window) && !beside {
                return;
            }
            let (x, y) = (f32::from(ev.position.x - bounds.origin.x), f32::from(ev.position.y - bounds.origin.y));
            let taken = (hitbox.is_hovered(window) && ed.update(cx, |e, cx| e.press_code_copy(x, y, cx))) || (wide.is_hovered(window) && ed.update(cx, |e, cx| e.press_control(x, y, ev.position, cx)));
            if taken {
                crate::widgets::swallow_click(window, cx);
                return;
            }
            if !hitbox.is_hovered(window) && !beside {
                return;
            }
            // A press beside the box is one at the nearest place in it:
            // level with the pointer at the box's side, or under it in
            // the first line or the last.
            let (x, y) = if beside { (x.clamp(0., (f32::from(bounds.size.width) - 1.).max(0.)), y.clamp(0., (f32::from(bounds.size.height) - 1.).max(0.))) } else { (x, y) };
            // The press is the editor's: the view around it hears a press
            // off the words only.
            ed.update(cx, |e, cx| {
                // As the text reads a press selects as anywhere else, for
                // ⌘C and the find to work on, and a link waits for the
                // release, so a selection can begin on one.
                let reading = e.mode == Mode::Reading;
                let (before, was_focused) = (e.sel, e.focus.is_focused(window));
                // Under a finger the keyboard comes with the words: a link that is
                // followed and a box that is ticked ask for none.
                let acts = crate::touch::ON && !beside && match e.hit(x, y) {
                    Some(Hit::Task(_)) => !e.read_only,
                    Some(Hit::Link(_)) => ev.click_count <= 1 && !e.writing_link(x, y),
                    None => false,
                };
                if !was_focused && !acts {
                    window.focus(&e.focus, cx);
                }
                // The system puts its keyboard away with the words still its
                // owner: a press in them asks for it again.
                if crate::touch::ON && !acts {
                    e.call_keys(window);
                }
                // With ⌥ a caret there, or the one there gone, and dragged from
                // there a column; with ⌥⇧ a column from the first.
                if ev.modifiers.alt && !ev.modifiers.secondary(cx) && !reading && ev.click_count <= 1 && !e.take_up(x, y, ev.position) {
                    (e.link_from, e.pressed_link) = (None, None);
                    if let Some(p) = e.caret_place_at(x, y, ev.position) {
                        if ev.modifiers.shift {
                            e.one_caret();
                            e.sel = Sel::caret(p);
                            e.told(cx);
                        } else {
                            e.toggle_caret(p, cx);
                        }
                        e.begin_column(x, y, p);
                    }
                    return;
                }
                e.one_caret();
                // Beside the box nothing is pressed but the words' place:
                // no link is followed and no box ticked from the margin.
                match if beside { None } else { e.hit(x, y) } {
                    Some(Hit::Task(line)) if !e.read_only => {
                        e.toggle_task_on(line, cx);
                        e.doc.end_step();
                    }
                    Some(Hit::Link(target)) if !reading && (ev.modifiers.secondary(cx) || (ev.click_count <= 1 && !e.writing_link(x, y))) => {
                        e.pressed_link = Some(target);
                        e.link_from = Some(ev.position);
                    }
                    hit => {
                        e.link_from = None;
                        e.pressed_link = match hit {
                            Some(Hit::Link(target)) if reading && (ev.modifiers.secondary(cx) || ev.click_count <= 1) => Some(target),
                            _ => None,
                        };
                        if !ev.modifiers.shift && e.write_cell_at(x, y, cx) {
                            e.drag = Some((Grain::Char, e.sel.head, e.sel.head));
                            return;
                        }
                        let Some(p) = e.pos_at(x, y, &e.cache.borrow()) else { return };
                        // A press on a piece opens it, the caret where the
                        // press was; ⇧ and a press take it whole.
                        let p = if ev.modifiers.shift { p } else { e.past_stop(p, true) };
                        if e.whole_line(p.line) && !ev.modifiers.shift {
                            let p = e.beside_whole(p.line, y);
                            e.sel = Sel::caret(p);
                            e.hold_whole();
                            e.drag = Some((Grain::Char, p, p));
                            e.preferred_x = None;
                            e.kick_blink(cx);
                            cx.emit(EditorEvent::Moved);
                            cx.notify();
                            return;
                        }
                        if !ev.modifiers.shift {
                            if let Some(first) = e.shut_piece_at(p.line).map(|piece| piece.first) {
                                e.open_piece_toward(first, x, y, Some(ev.position), cx);
                                e.drag = Some((Grain::Char, e.sel.head, e.sel.head));
                                e.kick_blink(cx);
                                return;
                            }
                        }
                        // On what is selected, it is taken up; let go where it
                        // was, the press is a caret there.
                        if !crate::touch::ON && !ev.modifiers.shift && ev.click_count <= 1 && !beside && e.take_up(x, y, ev.position) {
                            return;
                        }
                        let grain = Grain::of_clicks(ev.click_count);
                        let p = if crate::touch::ON && ev.click_count > 1 { e.first_tap(p, before) } else { p };
                        let (a, b) = if crate::touch::ON && grain == Grain::Word { e.word_near(p) } else { e.grain_range(if grain == Grain::Word { e.letter_under(x, y, p) } else { p }, grain) };
                        if ev.modifiers.shift && grain == Grain::Char {
                            e.sel.head = e.held_to(e.sel.anchor, p);
                        } else {
                            e.sel = Sel { anchor: a, head: b };
                        }
                        e.drag = Some((grain, a, b));
                        e.preferred_x = None;
                        // A press at the start of a wrapped row is there,
                        // not at the end of the row above.
                        e.lower = if e.sel.is_caret() { e.lower_for(e.sel.head, y) } else { None };
                        if crate::touch::ON {
                            e.tapped(ev.click_count, before, was_focused);
                        }
                        cx.emit(EditorEvent::Moved);
                        e.kick_blink(cx);
                        cx.notify();
                    }
                }
            });
            crate::widgets::swallow_click(window, cx);
        });
        let (hitbox, wide, ed) = (prepaint.hitbox.clone(), prepaint.wide.clone(), editor.clone());
        window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || ev.button != MouseButton::Right || !wide.is_hovered(window) {
                return;
            }
            let (x, y) = (f32::from(ev.position.x - bounds.origin.x), f32::from(ev.position.y - bounds.origin.y));
            let on_control = ed.read(cx).control_at(x, y).is_some_and(|c| matches!(c, cells::Control::RowGrip(_) | cells::Control::ColumnGrip(_)));
            if !on_control && !hitbox.is_hovered(window) {
                return;
            }
            cx.stop_propagation();
            ed.update(cx, |e, cx| {
                let at = e.right_press(x, y, ev.position, window, cx);
                cx.emit(EditorEvent::Menu(ev.position, at));
                cx.notify();
            });
        });
        let ed = editor.clone();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let (x, y) = (f32::from(ev.position.x - bounds.origin.x), f32::from(ev.position.y - bounds.origin.y));
            ed.update(cx, |e, cx| {
                if ev.pressed_button == Some(MouseButton::Left) && e.drag_control(x, y, ev.modifiers.alt, cx) {
                    // The handle held: a row or a column in the hand.
                    if e.pointer == Cursor::Grab {
                        e.pointer = Cursor::Grabbing;
                        cx.notify();
                    }
                    return;
                }
                // Carried off a link, a press is what it is anywhere else.
                if let Some(from) = e.link_from.filter(|from| ev.pressed_button == Some(MouseButton::Left) && !crate::links::stayed(*from, ev.position)) {
                    e.link_from = None;
                    e.pressed_link = None;
                    let place = e.pos_at(f32::from(from.x - bounds.origin.x), f32::from(from.y - bounds.origin.y), &e.cache.borrow());
                    if let Some(p) = place {
                        e.sel = Sel::caret(p);
                        e.drag = Some((Grain::Char, p, p));
                        e.kick_blink(cx);
                        cx.notify();
                    }
                }
                if let (Some(carry), Some(MouseButton::Left)) = (&e.carry, ev.pressed_button) {
                    if carry.to.is_some() || !crate::links::stayed(carry.from, ev.position) {
                        e.drag_held(ev.position, cx);
                    }
                    return;
                }
                if let (Some(_), Some(MouseButton::Left)) = (e.drag, ev.pressed_button) {
                    e.drag_held(ev.position, cx);
                    if y < 0. || y > e.cache.borrow().total {
                        cx.emit(EditorEvent::DragPast);
                    }
                } else {
                    e.pointer_at = (x, y);
                    e.point_at_table(x, y, cx);
                    let inside = window.mouse_position().x >= bounds.origin.x;
                    let in_box = x >= 0. && y >= 0. && x <= f32::from(bounds.size.width) && y <= f32::from(bounds.size.height);
                    let on = |e: &Editor| (e.on_code_copy(x, y), e.on_code_run(x, y));
                    let was_on = on(e);
                    if e.point_at_code(if in_box { x } else { -1. }, y) || (e.code_hover.is_some() && was_on != on(e)) {
                        cx.notify();
                    }
                    let pointer = if e.on_code_copy(x, y) || e.on_code_run(x, y) { Some(Cursor::Press) } else { None };
                    let pointer = pointer.unwrap_or_else(|| match e.control_at(x, y) {
                        Some(cells::Control::Edge(_)) => Cursor::ColumnWidth,
                        Some(cells::Control::RowGrip(_) | cells::Control::ColumnGrip(_)) => Cursor::Grab,
                        Some(_) => Cursor::Press,
                        None => match e.hit(x, y) {
                            Some(Hit::Link(_)) if inside && (e.mode == Mode::Reading || ev.modifiers.secondary(cx) || !e.writing_link(x, y)) => Cursor::Press,
                            Some(Hit::Task(_)) if inside && !e.read_only => Cursor::Press,
                            _ => Cursor::Text,
                        },
                    });
                    if pointer != e.pointer {
                        e.pointer = pointer;
                        cx.notify();
                    }
                    let over = if in_box && inside && ev.pressed_button.is_none() { e.link_spot(x, y) } else { None };
                    if over != e.link_over {
                        e.link_over = over;
                        cx.notify();
                    }
                }
            });
        });
        let ed = editor;
        window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                ed.update(cx, |e, cx| {
                    e.edge_scroll.stop();
                    if ev.button == MouseButton::Left && e.put_carried(ev.position, ev.modifiers.alt, cx) {
                        return;
                    }
                    if e.drop_control(cx) {
                        return;
                    }
                    e.link_from = None;
                    if let Some(target) = e.pressed_link.take() {
                        e.follow(target, cx);
                    }
                    // A line half out of sight takes a press on its half in
                    // sight. It is brought in here, not at the press, so
                    // the words do not move under a drag about to begin.
                    // A piece a press opened puts the caret where the
                    // press was, in sight already.
                    e.many.column = None;
                    if e.drag.take().is_some() && e.reach.is_none() && !e.is_many() {
                        e.seek = Seek::Caret;
                        cx.notify();
                    }
                });
            }
        });
    }
}

impl Editor {
    /// What the drawing needs, read once.
    fn paint_info(&self) -> PaintInfo {
        let (sa, _) = self.sel.range();
        let origin = self.origin;
        let shift = |b: Bounds<Pixels>| Bounds::new(point(origin.x + b.origin.x, origin.y + b.origin.y), b.size);
        // A caret in a table's column that is scrolled out of sight is not drawn.
        let caret = (self.sel.is_caret() && self.caret_here()).then(|| self.caret_at(sa)).flatten().filter(|c| self.table_shows(sa.line, c.x)).map(|c| shift(Bounds::new(point(px(c.x), px(c.bar_y)), size(px(CARET_W), px(c.bar_h)))));
        // What is carried by the pointer shows where it would go.
        let caret = match self.carry.as_ref().and_then(|c| self.caret_at(c.to?)) {
            Some(c) => Some(shift(Bounds::new(point(px(c.x), px(c.bar_y)), size(px(CARET_W), px(c.bar_h))))),
            None => caret,
        };
        let others = if self.caret_here() && self.carry.is_none() { self.other_bars() } else { Vec::new() };
        let carets = caret.into_iter().chain(others.into_iter().map(shift)).collect();
        let on = self.hover.and_then(|_| self.control_at(self.pointer_at.0, self.pointer_at.1));
        let cache = self.cache.borrow();
        let cuts = self
            .analysis
            .tables
            .iter()
            .filter_map(|t| cells::table_box(t, &cache))
            .filter(|b| b.grid.slack() > 0.)
            .map(|b| {
                let slid = b.grid.slide.get();
                (Bounds::new(point(px(b.left), px(b.top)), size(px(b.right - b.left), px(b.bottom - b.top))), slid > 1., b.grid.slack() - slid > 1.)
            })
            .collect();
        let span = |line: usize| Some((*cache.tops.get(line)?, cache.entries.get(line)?.height));
        let cell = self.revealing().then(|| self.cell_of(self.sel.head)).flatten().and_then(|at| {
            let t = self.table(at.table)?;
            let b = cells::table_box(t, &cache)?;
            let (top, height) = span(t.line_of(at.row))?;
            let (x, w) = (*b.grid.xs.get(at.col)?, *b.grid.cols.get(at.col)?);
            // With what shows of the table, which it is drawn inside.
            let frame = Bounds::new(point(px(b.left), px(b.top)), size(px(b.right - b.left), px(b.bottom - b.top + 1.)));
            Some((Bounds::new(point(px(b.origin + x), px(top)), size(px(w), px(height + 1.))), frame))
        });
        let controls = self.hover.and_then(|h| {
            let t = self.table(h.first)?;
            let table = cells::table_box(t, &cache)?;
            let (top, height) = span(t.line_of(h.row))?;
            let opacity = crate::widgets::run(h.since, CONTROLS_IN).0;
            Some(Controls { under: self.strip_under(t, &table, &cache), table, row: (top, top + height), col: h.col, on, opacity })
        });
        let drop_line = self.table_drag.as_ref().and_then(|d| match d {
            cells::TableDrag::Row { first, row, to, moved: true, .. } => {
                let t = self.table(*first)?;
                let b = cells::table_box(t, &cache)?;
                let (top, height) = span(t.line_of(*to))?;
                let y = if to > row { top + height } else { top };
                Some(Bounds::new(point(px(b.left), px(y - 1.)), size(px(b.right - b.left), px(2.))))
            }
            cells::TableDrag::Column { first, col, to, moved: true, .. } => {
                let b = cells::table_box(self.table(*first)?, &cache)?;
                let x = b.origin + b.grid.xs.get(*to)? + if to > col { *b.grid.cols.get(*to)? } else { 0. };
                (x >= b.left - 1. && x <= b.right + 1.).then(|| Bounds::new(point(px(x - 1.), px(b.top)), size(px(2.), px(b.bottom - b.top))))
            }
            _ => None,
        });
        let reader = self.reader();
        PaintInfo {
            focus: self.focus.clone(),
            pointer: self.pointer,
            over: Over { inks: self.look.colors, k: self.look.k, sel: self.sel, others: self.other_ranges().iter().filter(|(a, b)| a != b).copied().collect(), marked: self.marked, find: self.find.clone() },
            cache: self.cache.clone(),
            // A block a piece covers, shut, is the piece (a raw block of
            // HTML read as the page it makes): no plate of code behind it,
            // whose edge the piece's words stood against.
            blocks: self.analysis.code_blocks.iter().filter(|b| b.markup.is_none() && !self.shut.iter().any(|(f, l, _)| *f <= b.first && b.last <= *l)).filter_map(|b| Some((b.first, b.last, reader.column_of(self.analysis.lines.get(b.first)?)))).collect(),
            tables: self.analysis.tables.iter().map(|t| (t.first, t.last)).collect(),
            carets,
            cell,
            cuts,
            controls,
            drop_line,
            ghost: self.drawn_ghost(),
            code_copy: self.code_hover.and_then(|(first, since)| {
                let b = self.code_copy_box(first)?;
                let on = b.contains(&point(px(self.pointer_at.0), px(self.pointer_at.1)));
                let copied = self.code_copied.is_some_and(|(f, at)| f == first && at.elapsed() < COPIED_FOR);
                Some((b, crate::widgets::run(since, CONTROLS_IN).0, on, copied))
            }),
            code_run: self.code_hover.and_then(|(first, since)| {
                let b = self.code_run_box(first)?;
                let on = b.contains(&point(px(self.pointer_at.0), px(self.pointer_at.1)));
                Some((b, crate::widgets::run(since, CONTROLS_IN).0, on, self.code_run.as_ref().is_some_and(|busy| busy.contains(&first))))
            }),
        }
    }

    /// Whether `x`, from the element's left, is in what shows of the
    /// table `line` is a row of. True on any other line.
    fn table_shows(&self, line: usize, x: f32) -> bool {
        let cache = self.cache.borrow();
        match cache.entries.get(line).map(|e| &*e.row) {
            Some(Row::Table(t)) => x >= t.inset - 1. && x <= t.inset + t.grid.shown() + 1.,
            _ => true,
        }
    }

    /// A table wider than its room is scrolled so the caret's cell shows
    /// whole, or the caret itself in a cell wider than the room. Whether
    /// it moved.
    fn slide_to_caret(&self) -> bool {
        let head = self.sel.head;
        let cache = self.cache.borrow();
        let Some(Row::Table(t)) = cache.entries.get(head.line).map(|e| &*e.row) else { return false };
        if t.grid.slack() <= 0. {
            return false;
        }
        let c = t.column_of(head.col);
        let (Some(flow), Some(at), Some(w)) = (t.cells.get(c), t.grid.xs.get(c), t.grid.cols.get(c)) else { return false };
        let (slid, room) = (t.grid.slide.get(), t.grid.shown());
        // What has to show, from the table's own left whatever its
        // scroll: the cell, or in one wider than the room the caret with
        // the cell's padding beside it.
        let (from, to) = if *w <= room {
            (*at, at + w)
        } else {
            let x = at + self.cell_x() + flow.caret(head.col).0;
            let air = self.cell_x().min(room / 4.);
            (x - air, x + air)
        };
        t.grid.slide_to(if from < slid { from } else if to > slid + room { to - room } else { slid })
    }

    /// A table, by its first line, scrolled by a sideways stroke of the
    /// wheel over it.
    fn slide_table(&mut self, first: usize, dx: f32, cx: &mut Context<Self>) {
        let moved = match self.cache.borrow().entries.get(first).map(|e| &*e.row) {
            Some(Row::Table(t)) => t.grid.slide_to(t.grid.slide.get() - dx),
            _ => false,
        };
        if moved {
            cx.notify();
        }
    }

    /// A right click: what it was on, with the selection put as a Mac's
    /// text puts it.
    fn right_press(&mut self, x: f32, y: f32, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> MenuAt {
        if let Some(control) = self.control_at(x, y) {
            let hover = self.hover;
            let scope = match control {
                cells::Control::RowGrip(_) => Some(Scope::Row),
                cells::Control::ColumnGrip(_) => Some(Scope::Column),
                _ => None,
            };
            if let (Some(scope), Some(h)) = (scope, hover) {
                let cell = CellAt { table: h.first, row: h.row, col: h.col };
                return MenuAt { table: self.table_facts(cell).map(|f| (cell, scope, f)), ..Default::default() };
            }
        }
        // On a link nothing moves: the keyboard taken here would wake the
        // marks on the caret's line.
        let link = self.link_at(x, y);
        if link.is_some() {
            return MenuAt { link, ..Default::default() };
        }
        if !self.focus.is_focused(window) {
            window.focus(&self.focus, cx);
        }
        let place = self.pos_at(x, y, &self.cache.borrow());
        // A piece is opened at the word the press was on, as a left press opens it.
        let within = place.and_then(|p| self.shut_piece_at(p.line).cloned()).and_then(|piece| Some((piece.first, self.drawn_place(&piece, at)?)));
        let place = within.map(|(_, p)| p).or(place);
        let issue = place.and_then(|p| self.issue_at(self.doc.offset_of(p)));
        if issue.is_some() {
            if let Some(p) = place {
                self.sel = Sel::caret(p);
                self.kick_blink(cx);
            }
        } else if let Some((_, p)) = within {
            let (a, b) = self.sel.range();
            if self.sel.is_caret() || p < a || b < p {
                let (a, b) = self.grain_range(p, Grain::Word);
                self.sel = Sel { anchor: a, head: b };
                self.kick_blink(cx);
            }
        } else {
            self.select_for_menu(x, y, cx);
        }
        if let Some((first, _)) = within.filter(|_| !self.locked()) {
            self.open_piece = Some(first);
        }
        let table = place.and_then(|p| self.cell_of(p)).and_then(|c| Some((c, Scope::Cell, self.table_facts(c)?)));
        let blank = !self.locked() && self.doc.line(self.sel.head.line).trim().is_empty() && table.is_none();
        MenuAt { link: None, issue, table, blank }
    }

    /// A place, past the hidden marks it stands before.
    fn past_hidden(&self, p: Pos) -> Pos {
        let mut hidden = self.hidden_on(p.line);
        hidden.sort_by_key(|r| r.start);
        // A break is no mark before a word: the word is the one that ends there.
        let breaks = self.breaks_on(p.line);
        hidden.retain(|r| !breaks.at(r.start));
        let col = hidden.iter().fold(p.col, |col, r| if r.start <= col && col < r.end { r.end } else { col });
        self.doc.clamp(Pos { line: p.line, col })
    }

    /// What a press selects at `p`: the place, the word, the line.
    fn grain_range(&self, p: Pos, grain: Grain) -> (Pos, Pos) {
        // A press on a word's first letter maps to the end of what stands
        // before it, which may be a hidden mark. The word is what shows.
        let p = if grain == Grain::Word { self.past_hidden(p) } else { p };
        match grain {
            // Not inside a list's marker, which shows nothing to stand in.
            Grain::Char => {
                let p = self.past_marker(p);
                (p, p)
            }
            Grain::Word => {
                let w = self.doc.word_at(p);
                if w.start == w.end {
                    (p, self.doc.next_grapheme(p))
                } else {
                    (Pos::new(p.line, w.start), Pos::new(p.line, w.end))
                }
            }
            Grain::Line => match self.cell_of(p) {
                Some(_) => self.row_span(p),
                None if !self.breaks_on(p.line).0.is_empty() => self.row_span(p),
                None => (Pos::new(p.line, 0), if p.line + 1 < self.doc.line_count() { Pos::new(p.line + 1, 0) } else { self.doc.end() }),
            },
        }
    }
}

/// A piece's lines as they read: tags, comments, scripts and styles left
/// out, the entities read as their letters and a run of white space as
/// one space; and for each byte of that, the byte of `source` it came
/// from, with the end of `source` after the last.
fn reads_as(source: &str) -> (String, Vec<usize>) {
    let (mut out, mut from) = (String::new(), Vec::new());
    let push = |out: &mut String, from: &mut Vec<usize>, c: char, at: usize| {
        out.push(c);
        from.extend(std::iter::repeat_n(at, c.len_utf8()));
    };
    let mut i = 0;
    let mut space = false;
    while let Some(c) = source[i..].chars().next() {
        let rest = &source[i..];
        if rest.starts_with("<!--") {
            i += rest.find("-->").map_or(rest.len(), |e| e + 3);
            continue;
        }
        let lower = rest.get(..8).unwrap_or(rest).to_ascii_lowercase();
        if let Some(tag) = ["<script", "<style"].into_iter().find(|t| lower.starts_with(t)) {
            let close = format!("</{}", &tag[1..]);
            i += rest.to_ascii_lowercase().find(&close).and_then(|e| rest[e..].find('>').map(|g| e + g + 1)).unwrap_or(rest.len());
            continue;
        }
        if c == '<' && rest[1..].starts_with(|n: char| n.is_ascii_alphabetic() || n == '/' || n == '!') {
            i += rest.find('>').map_or(rest.len(), |e| e + 1);
            continue;
        }
        if c.is_whitespace() {
            if !space && !out.is_empty() {
                push(&mut out, &mut from, ' ', i);
            }
            space = true;
            i += c.len_utf8();
            continue;
        }
        space = false;
        if c == '&' {
            if let Some(end) = rest.get(..rest.len().min(10)).and_then(|r| r.find(';')) {
                let name = &rest[1..end];
                let letter = match name {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    _ => name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")).and_then(|h| u32::from_str_radix(h, 16).ok()).or_else(|| name.strip_prefix('#').and_then(|d| d.parse().ok())).and_then(char::from_u32),
                };
                if let Some(letter) = letter {
                    push(&mut out, &mut from, letter, i);
                    i += end + 1;
                    continue;
                }
            }
        }
        push(&mut out, &mut from, c, i);
        i += c.len_utf8();
    }
    from.push(source.len());
    (out, from)
}

/// A run of drawn words with the room the view sets around code and
/// formulas taken out and white space read as one space; and the byte
/// that `index` of the run is in it.
fn plain_drawn(text: &str, index: usize) -> (String, usize) {
    let mut out = String::new();
    let mut at = None;
    let mut space = false;
    for (i, c) in text.char_indices() {
        if i >= index && at.is_none() {
            at = Some(out.len());
        }
        // The room the view sets around code, and the word joiner that
        // stands in its margin at a line's edge or opens a formula's room.
        if matches!(c, '\u{202F}' | '\u{2060}') {
            continue;
        }
        if c.is_whitespace() {
            if !space {
                out.push(' ');
            }
            space = true;
            continue;
        }
        space = false;
        out.push(c);
    }
    let at = at.unwrap_or(out.len());
    (out, at)
}

/// Where the letter at `index` of a drawn run of words is in the lines
/// it was drawn from, as a byte of `source`: the words around it, fewer
/// and fewer until they are found, as many times before it in the
/// drawing as in the lines (`before` is every run drawn before, a line
/// each). None when they are not there at all.
fn drawn_in_source(source: &str, text: &str, index: usize, before: &str) -> Option<usize> {
    let (reads, from) = reads_as(source);
    let (run, at) = plain_drawn(text, index);
    let (prior, _) = plain_drawn(before, before.len());
    let chars_back = |n: usize| run[..at].char_indices().rev().nth(n.saturating_sub(1)).map_or(0, |(i, _)| i);
    let chars_on = |n: usize| run[at..].char_indices().nth(n).map_or(run.len(), |(i, _)| at + i);
    let word = (run[..at].rfind(' ').map_or(0, |i| i + 1), run[at..].find(' ').map_or(run.len(), |i| at + i));
    let mut tries: Vec<(usize, usize)> = [24, 12, 6].into_iter().map(|n| (chars_back(n), chars_on(n))).collect();
    tries.push(word);
    for (a, b) in tries {
        let needle = &run[a..b];
        if needle.trim().chars().count() < 2 {
            continue;
        }
        // How many times the words come before this place in the drawing.
        let drawn_before = format!("{prior}\n{}", &run[..b]);
        let n = drawn_before.match_indices(needle).count().saturating_sub(1);
        let found: Vec<usize> = reads.match_indices(needle).map(|(i, _)| i).collect();
        if let Some(start) = found.get(n).or(found.first()) {
            return from.get(start + (at - a)).copied();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{carried_line, carry_marks, changed, drawn_in_source, reading_of, Grain, Mark};
    use crate::live::layout::{Reader, Rhythm};
    use crate::live::lines::Doc;
    use crate::live::markdown;
    use file_core::doc_edit::{replace_edits, FindOptions, Finder};

    #[test]
    fn a_letter_drawn_is_found_where_it_is_written() {
        let html = "<div class=\"masthead\">\n <!-- Not an <h1>: a note -->\n <p class=\"name\">Pingfan Hu</p>\n <ul>\n  <li><span class=\"glyph\" aria-hidden=\"true\"></span>Greater Melbourne, Australia</li>\n  <li>R &amp; D in Melbourne</li>\n </ul>\n</div>";
        // The "l" of "Melbourne", pressed in the first item's run.
        let run = "Greater Melbourne, Australia";
        let at = drawn_in_source(html, run, run.find("lbourne").unwrap(), "Pingfan Hu").unwrap();
        assert_eq!(&html[at..at + 7], "lbourne");
        assert!(html[..at].ends_with("Greater Me"));
        // The second "Melbourne", after an entity, is the second one written.
        let run2 = "R & D in Melbourne";
        let at2 = drawn_in_source(html, run2, run2.find("bourne").unwrap(), "Pingfan Hu\nGreater Melbourne, Australia").unwrap();
        assert!(html[..at2].ends_with("R &amp; D in Mel"), "{}", &html[..at2]);
        // Words a comment holds are not words drawn.
        assert!(drawn_in_source(html, "Not an", 2, "").is_none());
        // Code's room in a drawn run is no letter of the source.
        let md = "Run `cargo build` now.";
        let drawn = "Run \u{202F}\u{202F}\u{202F}cargo build\u{202F}\u{202F}\u{202F} now.";
        let at3 = drawn_in_source(md, drawn, drawn.find("build").unwrap(), "").unwrap();
        assert_eq!(&md[at3..at3 + 5], "build");
    }

    #[test]
    fn a_touch_keyboard_corrects_words_and_leaves_code_and_addresses() {
        // The caret stands at the bar.
        let words = |marked: &str| {
            let at = marked.find('¦').unwrap();
            let text = marked.replacen('¦', "", 1);
            let line = text[..at].matches('\n').count();
            let from = text[..at].rfind('\n').map_or(0, |i| i + 1);
            super::in_words(&markdown::analyze_with(&text, true), line, &text[from..at], at)
        };
        for yes in ["teh¦", "# A headng¦\n", "- one tw¦", "Some **bol¦d** words", "See [the pag¦e](https://a.example) now", "After `code` wor¦ds", "Done [[Plan]] an¦d", "| a cel¦l | b |\n|---|---|\n| c | d |"] {
            assert!(words(yes), "{yes}");
        }
        for no in ["```r\nx <- lenght¦(y)\n```\n", "Run `carg¦o build` now", "Run `carg¦", "```r\nx\n¦", "```r\n¦\n```\n", "```r\n¦", "[the page](https://a.exa¦mple)", "[the page](https://a.exa¦", "See [[Pla¦", "---\ntitel: A¦\n---\n", "So $x_¦1$ is"] {
            assert!(!words(no), "{no}");
        }
    }

    /// The matches of `query` in `text` as the editor reads it with no
    /// caret in it, each as the bytes of the text it stands on, and the
    /// text with the `nth` written over with `with`.
    fn found(text: &str, query: &str, options: FindOptions, nth: usize, with: &str) -> (Vec<String>, String) {
        let doc = Doc::from_text(text);
        let analysis = markdown::analyze_with(text, true);
        let look = super::Look::default();
        let reader = Reader { doc: &doc, analysis: &analysis, look: &look, rhythm: Rhythm::of(&look), maths: None, mode: Default::default(), sel: Some((super::Pos::new(0, 0), super::Pos::new(0, 3))), others: &[], issues: &[], quiet: None, marks: &[], hold: None, pieces: &[], version: 0 };
        let (reading, spans) = reading_of(&reader, true, &[]);
        let finder = Finder::new(query, options);
        let all = finder.find(&reading);
        let words = all.iter().map(|f| text[f.source.clone()].to_string()).collect();
        let mut out = text.to_string();
        if let Some(f) = all.get(nth) {
            for (r, w) in replace_edits(&reading, &spans, f, with).into_iter().rev() {
                out.replace_range(r, &w);
            }
        }
        (words, out)
    }

    #[test]
    fn a_find_reads_the_file_as_it_is_drawn() {
        let o = FindOptions::default();
        let text = "---\ntitle: A\n---\n\n# Head **bold**\n\nSome **bold** and a [link](https://bold.example).\n\n```r\nbold <- 1\n```\n\n| a | b |\n|---|---|\n| bold | x |\n";
        let (words, _) = found(text, "bold", o, 0, "");
        // The heading's, the paragraph's, the code's and the cell's; not
        // the address, whatever the caret is on.
        assert_eq!(words, vec!["bold", "bold", "bold", "bold"]);
        // Marks, fences and a table's bars are not read.
        assert!(found(text, "**", o, 0, "").0.is_empty());
        assert!(found(text, "```", o, 0, "").0.is_empty());
        assert!(found(text, "|", o, 0, "").0.is_empty());
        assert!(found(text, "---", o, 0, "").0.is_empty());
        assert_eq!(found(text, "head bold", o, 0, "").0, vec!["Head **bold"]);
        // Whatever the case, unless asked; whole words.
        assert_eq!(found("A cat. CAT, **cat**alog", "cat", o, 0, "").0.len(), 3);
        assert_eq!(found("A cat. CAT, **cat**alog", "cat", FindOptions { case_insensitive: false, ..o }, 0, "").0.len(), 2);
        assert_eq!(found("A cat. CAT, **cat**alog", "cat", FindOptions { whole_word: true, ..o }, 0, "").0, vec!["cat", "CAT"]);
        // A table's cells are apart: a word in one is whole, and none goes from one into the next.
        let whole = FindOptions { whole_word: true, ..o };
        assert_eq!(found("| a | b |\n|---|---|\n| foo | 2 |\n| 3 | **foo** |\n", "foo", whole, 1, "x").1, "| a | b |\n|---|---|\n| foo | 2 |\n| 3 | **x** |\n");
        assert!(found("| a | b |\n|---|---|\n| foo | 2 |\n", "foo2", o, 0, "").0.is_empty());
        assert_eq!(found("| a | b |\n|---|---|\n| foo | 2 |\n", "o\\s*|2", FindOptions { regex: true, ..o }, 0, "").0, vec!["o", "o", "2"]);
        // A replace keeps the marks around its words.
        assert_eq!(found("Some **bold** and [link](https://x.example).", "link", o, 0, "page").1, "Some **bold** and [page](https://x.example).");
        assert_eq!(found("Some **bold** words", "some bold", o, 0, "One").1, "One words");
    }

    #[test]
    fn a_change_is_told_on_characters_starts() {
        assert_eq!(changed("one two", "one new two"), (4, 4, 8));
        assert_eq!(changed("abc", "abc"), (3, 3, 3));
        // 费 and 贺 share their first two bytes: the change is the whole character.
        assert_eq!(changed("a费b", "a贺b"), (1, 4, 4));
        assert_eq!(changed("", "x"), (0, 0, 1));
    }

    #[test]
    fn the_line_read_is_carried_over_a_change() {
        let old = "a\nb\nc\nd";
        // Lines over it, put in and taken out; under it.
        assert_eq!(carried_line(old, "a\nx\ny\nb\nc\nd", 2), Some(4));
        assert_eq!(carried_line(old, "a\nc\nd", 3), Some(2));
        assert_eq!(carried_line(old, "a\nb\nc\nd\ne", 2), Some(2));
        // Its own words, or every line's: the same line.
        assert_eq!(carried_line(old, "a\nb\ncc\nd", 2), Some(2));
        assert_eq!(carried_line(old, "*a*\n*b*\n*c*\n*d*", 2), Some(2));
        // Joined to the one over it, no line stands for it.
        assert_eq!(carried_line(old, "a\nbc\nd", 2), None);
        // Between two changes, by the line itself.
        assert_eq!(carried_line(old, "0\na\nb\nc\nc2\nd!", 2), Some(3));
    }

    #[test]
    fn a_style_moves_with_its_words() {
        let style = Mark::default();
        let marks = vec![(0..3, style), (4..7, style), (8..12, style)];
        // "one two /cmd" with "new " typed before "two".
        let carried = carry_marks("one two /cmd", "one new two /cmd", &marks);
        assert_eq!(carried.iter().map(|(r, _)| r.clone()).collect::<Vec<_>>(), vec![0..3, 8..11, 12..16]);
        // A change inside a mark takes it.
        let carried = carry_marks("one two /cmd", "one tXwo /cmd", &marks);
        assert_eq!(carried.iter().map(|(r, _)| r.clone()).collect::<Vec<_>>(), vec![0..3, 9..13]);
    }

    /// A press the system counts as 0 is one press: it places the caret
    /// and never takes the paragraph, as a third press does.
    #[test]
    fn a_press_counted_zero_is_one_press() {
        assert_eq!(Grain::of_clicks(0), Grain::Char);
        assert_eq!(Grain::of_clicks(1), Grain::Char);
        assert_eq!(Grain::of_clicks(2), Grain::Word);
        assert_eq!(Grain::of_clicks(3), Grain::Line);
        assert_eq!(Grain::of_clicks(4), Grain::Line);
    }
}
