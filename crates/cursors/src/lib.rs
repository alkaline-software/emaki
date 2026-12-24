//! The studio's cursors: one drawing for each thing a press does, in the hand
//! of its icons (round lines, a body of ink, an edge of white that keeps it
//! seen on any ground). `docs/components.md` of the standards says how a
//! product takes them, and `docs/design.md` which goes where.
//!
//! A cursor is named for what the press does (`Cell`, `Fill`), never for its
//! shape, so a drawing changes in one place. `install`, called once as the
//! product starts, puts them in place of the system's: every `cursor_pointer`
//! and every field of the toolkit's then has the studio's with no change at
//! the call. A product that never calls it, and every system but a Mac, has
//! the system's nearest.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{CursorPicture, CursorStyle, Styled};
use resvg::{tiny_skia, usvg};

/// How wide and high a cursor's drawing is, in points. It is drawn on 32
/// units, and at three quarters of them its hand, its I-beam and its cross
/// are as large as the system's, beside whose arrow they are seen.
const SIDE: f32 = 24.;
const UNITS: f32 = 32.;
/// The sizes it is drawn at. The largest are for a person who has the
/// pointer drawn large (System Settings, Accessibility).
const SCALES: [u32; 4] = [1, 2, 4, 8];

const TABLE: &str = include_str!("../draw/cursors.tsv");

static INSTALLED: AtomicBool = AtomicBool::new(false);

macro_rules! cursors {
    ($($(#[$said:meta])* $cursor:ident [$($name:literal)?] $own:expr, $near:ident;)*) => {
        /// What a press where the pointer is does.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Cursor {
            $($(#[$said])* $cursor,)*
        }

        impl Cursor {
            pub const ALL: &'static [Cursor] = &[$(Cursor::$cursor,)*];

            /// The name of its line in `draw/cursors.tsv` and its drawing.
            /// None for the system's own: its arrow, and what has it in it.
            fn drawn(self) -> Option<(&'static str, &'static str)> {
                match self { $(Cursor::$cursor => None$(.or(Some(($name, include_str!(concat!("../assets/", $name, ".svg"))))))?,)* }
            }

            /// gpui's own name for it, where it has one that means the same.
            fn own(self) -> Option<CursorStyle> {
                match self { $(Cursor::$cursor => $own,)* }
            }

            /// The system's that says it best.
            fn near(self) -> CursorStyle {
                match self { $(Cursor::$cursor => CursorStyle::$near,)* }
            }
        }
    };
}

use CursorStyle as S;
cursors! {
    /// Nothing in particular. The system's: it takes the pointer itself as a
    /// window is moved and past its edge, and a second arrow would turn into
    /// that one there.
    Arrow [] Some(S::Arrow), Arrow;
    /// A button, a link, a switch, a row that opens.
    Press ["press"] Some(S::PointingHand), PointingHand;
    /// Words that can be chosen or written in.
    Text ["text"] Some(S::IBeam), IBeam;
    /// The same where the words go down the page.
    TextDown ["text-down"] Some(S::IBeamCursorForVerticalLayout), IBeamCursorForVerticalLayout;
    /// What can be taken hold of and carried or pushed about.
    Grab ["grab"] Some(S::OpenHand), OpenHand;
    /// It is being carried.
    Grabbing ["grabbing"] Some(S::ClosedHand), ClosedHand;
    /// A picture, a shape, a chart, which a drag moves.
    Move ["move"] None, Arrow;
    /// The drag leaves the first where it was. The system's, with its arrow.
    Copy [] Some(S::DragCopy), DragCopy;
    /// What is carried cannot be let go here.
    Refused ["refused"] Some(S::OperationNotAllowed), OperationNotAllowed;
    /// A cell of a table, which a press chooses.
    Cell ["cell"] None, Arrow;
    /// The handle that fills the cells it is drawn over.
    Fill ["fill"] None, Crosshair;
    /// A column's head, which chooses the whole column.
    Column ["column"] None, Arrow;
    /// A row's number, which chooses the whole row.
    Row ["row"] None, Arrow;
    /// The line between two columns, or two panes side by side.
    ColumnWidth ["column-width"] Some(S::ResizeColumn), ResizeColumn;
    /// The line between two rows, or two panes one over the other.
    RowHeight ["row-height"] Some(S::ResizeRow), ResizeRow;
    /// A cell while a format waits to be put on one.
    PaintCell ["paint-cell"] None, Crosshair;
    /// The margin beside words, where a press chooses the line.
    Line ["line"] None, Arrow;
    /// Words while a format waits to be put on some.
    Paint ["paint"] None, IBeam;
    /// The handle at a thing's left or right.
    Width ["width"] Some(S::ResizeLeftRight), ResizeLeftRight;
    /// The handle at its top or foot.
    Height ["height"] Some(S::ResizeUpDown), ResizeUpDown;
    /// The corner at its upper left or lower right.
    CornerDown ["corner-down"] Some(S::ResizeUpLeftDownRight), ResizeUpLeftDownRight;
    /// The corner at its lower left or upper right.
    CornerUp ["corner-up"] Some(S::ResizeUpRightDownLeft), ResizeUpRightDownLeft;
    /// The handle that turns it.
    Turn ["turn"] None, OpenHand;
    /// A handle that changes its shape and not its size.
    Adjust ["adjust"] None, PointingHand;
    /// A shape is about to be drawn, corner to corner.
    Draw ["draw"] Some(S::Crosshair), Crosshair;
    /// A box for words is.
    DrawText ["draw-text"] None, Crosshair;
    /// The edges of a picture being cropped.
    Crop ["crop"] None, Crosshair;
    /// A color is about to be taken from what is under it.
    Pick ["pick"] None, Crosshair;
}

impl Cursor {
    /// What gpui is told.
    pub fn style(self) -> CursorStyle {
        if let Some(own) = self.own() {
            return own;
        }
        #[cfg(target_os = "macos")]
        if INSTALLED.load(Ordering::Relaxed) {
            return CursorStyle::Custom(self as u16);
        }
        self.near()
    }

    /// The one a style of gpui's is drawn as; none leaves the system's.
    pub fn of(style: CursorStyle) -> Option<Cursor> {
        #[cfg(target_os = "macos")]
        if let CursorStyle::Custom(n) = style {
            return Self::ALL.get(n as usize).copied();
        }
        Self::ALL.iter().copied().find(|c| c.own() == Some(style)).or(match style {
            CursorStyle::ResizeLeft | CursorStyle::ResizeRight => Some(Cursor::Width),
            CursorStyle::ResizeUp | CursorStyle::ResizeDown => Some(Cursor::Height),
            _ => None,
        })
    }

    /// The point of it that presses, from its upper left, in points.
    fn hot(name: &str) -> (f32, f32) {
        let line = TABLE.lines().find(|l| l.split('\t').next() == Some(name));
        let mut at = line.and_then(|l| l.split('\t').nth(1)).unwrap_or("16,16").split(',').map(|n| n.parse().map_or(SIDE / 2., |n: f32| n * SIDE / UNITS));
        (at.next().unwrap_or(SIDE / 2.), at.next().unwrap_or(SIDE / 2.))
    }

    fn picture(self, scales: &[u32]) -> Option<CursorPicture> {
        let (name, svg) = self.drawn()?;
        let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?;
        let images = scales.iter().filter_map(|scale| {
            let pixels = SIDE as u32 * scale;
            let mut drawn = tiny_skia::Pixmap::new(pixels, pixels)?;
            let by = pixels as f32 / UNITS;
            resvg::render(&tree, tiny_skia::Transform::from_scale(by, by), &mut drawn.as_mut());
            Some((pixels, drawn.take()))
        });
        Some(CursorPicture { side: SIDE, hot: Self::hot(name), images: images.collect() })
    }
}

/// A script for a web page shown by the system's own view, which draws the
/// system's cursors over it: run in the page, it puts these in their place. The
/// page's own say is kept: what it asks to look like a hand is this hand, and a
/// picture of its own is let be. Empty where these are not installed; written
/// once, for the first page.
pub fn for_web() -> &'static str {
    static WRITTEN: OnceLock<String> = OnceLock::new();
    if INSTALLED.load(Ordering::Relaxed) { WRITTEN.get_or_init(web_script) } else { "" }
}

fn web_script() -> String {
    let css = |cursor: Cursor, name: &str| {
        let picture = cursor.picture(&SCALES[..2])?;
        let at = |scale: usize| {
            let (pixels, rgba) = picture.images.get(scale)?;
            let map = tiny_skia::PixmapRef::from_bytes(rgba, *pixels, *pixels)?;
            Some(format!("url(data:image/png;base64,{})", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, map.encode_png().ok()?)))
        };
        // A page's cursor is pressed at whole points.
        Some(format!("{name:?}:{:?}", format!("-webkit-image-set({} 1x, {} 2x) {} {}, {name}", at(0)?, at(1)?, picture.hot.0.round(), picture.hot.1.round())))
    };
    let named = [(Cursor::Press, "pointer"), (Cursor::Text, "text"), (Cursor::TextDown, "vertical-text"), (Cursor::Grab, "grab"), (Cursor::Grabbing, "grabbing"), (Cursor::Move, "move"), (Cursor::Refused, "not-allowed"), (Cursor::Cell, "cell"), (Cursor::Draw, "crosshair"), (Cursor::ColumnWidth, "col-resize"), (Cursor::RowHeight, "row-resize"), (Cursor::Width, "ew-resize"), (Cursor::Height, "ns-resize"), (Cursor::CornerDown, "nwse-resize"), (Cursor::CornerUp, "nesw-resize")];
    let table: Vec<String> = named.iter().filter_map(|(cursor, name)| css(*cursor, name)).collect();
    include_str!("web.js").replace("__CURSORS__", &format!("{{{}}}", table.join(",")))
}

impl From<Cursor> for CursorStyle {
    fn from(cursor: Cursor) -> Self {
        cursor.style()
    }
}

/// `div().pointer(Cursor::Cell)`, as `cursor` is for a style of gpui's.
pub trait Pointer: Styled {
    fn pointer(self, cursor: Cursor) -> Self {
        self.cursor(cursor.style())
    }
}

impl<T: Styled> Pointer for T {}

/// Put the studio's cursors in place of the system's, its arrow apart: once, before the first
/// window. On a Mac alone, where they can be drawn.
pub fn install() {
    if cfg!(target_os = "macos") {
        INSTALLED.store(true, Ordering::Relaxed);
        gpui::set_cursor_pictures(|style| Cursor::of(style)?.picture(&SCALES));
    }
}

/// Where a product's sources name a cursor by its shape, a file and a line
/// each: `CursorStyle::ResizeLeftRight` says nothing of what a press does, and
/// a cursor the studio draws anew would leave it behind. A test in the product
/// holds this to be empty. `cursor_pointer`, `cursor_text` and `cursor_default`
/// say what they are for, and stay.
pub fn by_shape(src: impl Into<std::path::PathBuf>) -> Vec<String> {
    fn read(dir: std::path::PathBuf, found: &mut Vec<String>) {
        for path in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.is_dir() {
                read(path, found);
            } else if let Some(text) = path.extension().filter(|e| *e == "rs").and_then(|_| std::fs::read_to_string(&path).ok()) {
                found.extend(text.lines().enumerate().filter(|(_, l)| l.contains("CursorStyle::") && !l.trim_start().starts_with("//")).map(|(n, _)| format!("{}:{}", path.display(), n + 1)));
            }
        }
    }
    let mut found = Vec::new();
    read(src.into(), &mut found);
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table, the drawings and the names here say the same ones.
    #[test]
    fn every_cursor_has_its_line_and_its_drawing() {
        let lines: Vec<&str> = TABLE.lines().skip(1).map(|l| l.split('\t').next().unwrap()).collect();
        assert_eq!(lines, Cursor::ALL.iter().filter_map(|c| c.drawn()).map(|d| d.0).collect::<Vec<_>>());
        for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/assets")).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            assert!(lines.iter().any(|l| name == format!("{l}.svg")), "{name} is left from a line that went");
        }
    }

    /// A press lands on the cursor: its point is on what is drawn, or within
    /// a point of it. And the drawing keeps off the edge of its room, which
    /// would cut it.
    #[test]
    fn a_press_lands_on_what_is_drawn() {
        for cursor in Cursor::ALL {
            let Some(picture) = cursor.picture(&SCALES) else { continue };
            assert_eq!(picture.images.iter().map(|(p, b)| (*p, b.len())).collect::<Vec<_>>(), SCALES.map(|s| (24 * s, (24 * s * 24 * s * 4) as usize)));
            let (pixels, rgba) = &picture.images[2];
            let ink = |x: i32, y: i32| (0..*pixels as i32).contains(&x) && (0..*pixels as i32).contains(&y) && rgba[((y * *pixels as i32 + x) * 4 + 3) as usize] > 128;
            let (x, y) = ((picture.hot.0 * 4.) as i32, (picture.hot.1 * 4.) as i32);
            assert!((-4..=4).any(|dx| (-4..=4).any(|dy| ink(x + dx, y + dy))), "{cursor:?} presses beside itself");
            let last = *pixels as i32 - 1;
            assert!((0..=last).all(|i| !ink(i, 0) && !ink(i, last) && !ink(0, i) && !ink(last, i)), "{cursor:?} is cut by its edge");
        }
    }

    /// Not installed, each is one of the system's; installed, each is its
    /// own, and gpui's names have the studio's drawings.
    #[test]
    fn a_style_is_drawn_as_the_cursor_that_asked_for_it() {
        assert_eq!((Cursor::Cell.style(), Cursor::Fill.style(), Cursor::Press.style()), (CursorStyle::Arrow, CursorStyle::Crosshair, CursorStyle::PointingHand));
        if cfg!(target_os = "macos") {
            install();
            let styles: std::collections::HashSet<_> = Cursor::ALL.iter().map(|c| c.style()).collect();
            assert_eq!(styles.len(), Cursor::ALL.len());
            let web = for_web();
            assert!(!web.contains("__CURSORS__") && web.matches("-webkit-image-set(").count() == 15, "{web}");
            for cursor in Cursor::ALL {
                assert_eq!(Cursor::of(cursor.style()), Some(*cursor));
                assert_eq!(gpui::cursor_picture(cursor.style()).is_none(), matches!(cursor, Cursor::Arrow | Cursor::Copy));
            }
        }
    }
}
