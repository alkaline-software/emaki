//! What a deck's tools are, page by page: the words, what is put in, the
//! deck's look, what moves, the show, and what is done to the thing chosen.
//! Drawn by `ribbon.rs`, as Word's and Excel's are. Every command offered
//! is in `keep.rs`'s test of what a save keeps.

use deckcraft_engine::ToolKind;
use deckcraft_model::anim::{animation_info, AnimClass, AnimStart, TRANSITIONS};
use deckcraft_model::text::{Align, Anchor};

use super::strip::Look;
use super::*;
use crate::asking::{self, number, Asks, Dress};
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as Cell2, Cells, Face as Drawn, Lit};
use crate::ribbon::{call, does, menu, row, row_on, set, under, Face, Hue, Kept as KeptPages, Ribbon, Set};

/// A page of the tools. The last is the thing's that is chosen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    Insert,
    Design,
    Motion,
    Show,
    Review,
    View,
    Here,
}

/// What is chosen that has tools of its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Here {
    Shape,
    Picture,
    Table,
    Chart,
}

/// What a card of fields asks for.
#[derive(Clone, PartialEq, Debug)]
pub enum Asked {
    Link,
    Size,
    Alt,
    Paragraph,
    Footer,
    Crop,
    ChartTitle,
    /// The chart's names and numbers, with this many rows of them.
    ChartData(usize),
    /// The room between a shape's edge and its words.
    Air,
    /// The number a list begins at.
    From,
    Paper,
    Comment,
    Angle,
    Cell,
}

const CM: f64 = 28.346_457;

/// Office's sets of colors, by its own names for them: the two darks and
/// lights, the six accents, a link and one followed.
const COLORS: [(&str, [&str; 12]); 20] = [
    ("Office", ["000000", "FFFFFF", "0E2841", "E8E8E8", "156082", "E97132", "196B24", "0F9ED5", "A02B93", "4EA72E", "467886", "96607D"]),
    ("Office 2013 - 2022", ["000000", "FFFFFF", "44546A", "E7E6E6", "4472C4", "ED7D31", "A5A5A5", "FFC000", "5B9BD5", "70AD47", "0563C1", "954F72"]),
    ("Grayscale", ["000000", "FFFFFF", "000000", "F8F8F8", "DDDDDD", "B2B2B2", "969696", "808080", "5F5F5F", "4D4D4D", "5F5F5F", "919191"]),
    ("Blue Warm", ["000000", "FFFFFF", "242852", "ACCBF9", "4A66AC", "629DD1", "297FD5", "7F8FA9", "5AA2AE", "9D90A0", "9454C3", "3EBBF0"]),
    ("Blue", ["000000", "FFFFFF", "17406D", "DBEFF9", "0F6FC6", "009DD9", "0BD0D9", "10CF9B", "7CCA62", "A5C249", "F49100", "85DFD0"]),
    ("Blue II", ["000000", "FFFFFF", "335B74", "DFE3E5", "1CADE4", "2683C6", "27CED7", "42BA97", "3E8853", "62A39F", "6EAC1C", "B26B02"]),
    ("Blue Green", ["000000", "FFFFFF", "373545", "CEDBE6", "3494BA", "58B6C0", "75BDA7", "7A8C8E", "84ACB6", "2683C6", "6B9F25", "9F6715"]),
    ("Green", ["000000", "FFFFFF", "455F51", "E3DED1", "549E39", "8AB833", "C0CF3A", "029676", "4AB5C4", "0989B1", "6B9F25", "BA6906"]),
    ("Green Yellow", ["000000", "FFFFFF", "455F51", "E2DFCC", "99CB38", "63A537", "37A76F", "44C1A3", "4EB3CF", "51C3F9", "EE7B08", "977B2D"]),
    ("Yellow", ["000000", "FFFFFF", "39302A", "E5DEDB", "FFCA08", "F8931D", "CE8D3E", "EC7016", "E64823", "9C6A6A", "2998E3", "7F723D"]),
    ("Orange", ["000000", "FFFFFF", "637052", "CCDDEA", "E48312", "BD582C", "865640", "9B8357", "C2BC80", "94A088", "2998E3", "8C8C8C"]),
    ("Orange Red", ["000000", "FFFFFF", "696464", "E9E5DC", "D34817", "9B2D1F", "A28E6A", "956251", "918485", "855D5D", "CC9900", "96A9A9"]),
    ("Red", ["000000", "FFFFFF", "323232", "E5C243", "A5300F", "D55816", "E19825", "B19C7D", "7F5F52", "B27D49", "6B9F25", "B26B02"]),
    ("Red Violet", ["000000", "FFFFFF", "454551", "D8D9DC", "E32D91", "C830CC", "4EA6DC", "4775E7", "8971E1", "D54773", "6B9F25", "8C8C8C"]),
    ("Violet", ["000000", "FFFFFF", "373545", "DCD8DC", "AD84C6", "8784C7", "5D739A", "6997AF", "84ACB6", "6F8183", "69A020", "8C8C8C"]),
    ("Violet II", ["000000", "FFFFFF", "632E62", "EAE5EB", "92278F", "9B57D3", "755DD9", "665EB8", "45A5ED", "5982DB", "0066FF", "666699"]),
    ("Median", ["000000", "FFFFFF", "775F55", "EBDDC3", "94B6D2", "DD8047", "A5AB81", "D8B25C", "7BA79D", "968C8C", "F7B615", "704404"]),
    ("Paper", ["000000", "FFFFFF", "444D26", "FEFAC9", "A5B592", "F3A447", "E7BC29", "D092A7", "9C85C0", "809EC2", "8E58B6", "7F6F6F"]),
    ("Slipstream", ["000000", "FFFFFF", "212745", "B4DCFA", "4E67C8", "5ECCF3", "A7EA52", "5DCEAF", "FF8021", "F14124", "56C7AA", "59A8D1"]),
    ("Aspect", ["000000", "FFFFFF", "323232", "E3DED1", "F07F09", "9F2936", "1B587C", "4E8542", "604878", "C19859", "6B9F25", "B26B02"]),
];
const SLOTS: [&str; 12] = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];

/// Office's pairs of families, the titles' and the words'.
const FACES: [(&str, &str); 14] = [
    ("Aptos Display", "Aptos"),
    ("Calibri Light", "Calibri"),
    ("Cambria", "Calibri"),
    ("Arial", "Arial"),
    ("Arial Black", "Arial"),
    ("Arial", "Times New Roman"),
    ("Times New Roman", "Arial"),
    ("Georgia", "Georgia"),
    ("Garamond", "Garamond"),
    ("Garamond", "Trebuchet MS"),
    ("Trebuchet MS", "Trebuchet MS"),
    ("Century Gothic", "Palatino Linotype"),
    ("Gill Sans MT", "Gill Sans MT"),
    ("Tw Cen MT", "Rockwell"),
];

pub(super) const CHARTS: [(&str, &str, &str); 8] = [
    ("column", "icons/chart-bar.svg", phrase("Column")),
    ("stackedColumn", "icons/chart-column-stacked.svg", phrase("Stacked Column")),
    ("bar", "icons/chart-bar-horizontal.svg", phrase("Bar")),
    ("line", "icons/chart-line.svg", phrase("Line")),
    ("area", "icons/chart-area.svg", phrase("Area")),
    ("pie", "icons/chart-pie.svg", phrase("Pie")),
    ("doughnut", "icons/chart-donut.svg", phrase("Doughnut")),
    ("scatter", "icons/chart-dots.svg", phrase("Scatter")),
];

/// The transitions offered, of the engine's: those a plain talk uses.
const MOVES: [(&str, &str); 18] = [
    ("morph", phrase("Morph")),
    ("fade", phrase("Fade")),
    ("push", phrase("Push")),
    ("wipe", phrase("Wipe")),
    ("split", phrase("Split")),
    ("reveal", phrase("Reveal")),
    ("cut", phrase("Cut Straight")),
    ("randomBar", phrase("Random Bars")),
    ("shape", phrase("Shape")),
    ("uncover", phrase("Uncover")),
    ("cover", phrase("Cover")),
    ("flash", phrase("Flash")),
    ("dissolve", phrase("Dissolve")),
    ("clock", phrase("Clock")),
    ("zoom", phrase("Zoom")),
    ("pageCurlDouble", phrase("Page Curl")),
    ("gallery", phrase("Gallery")),
    ("cube", phrase("Cube")),
];

const COMES: [(&str, &str); 9] = [
    ("appear", phrase("Appear")),
    ("fade", phrase("Fade")),
    ("fly", phrase("Fly In")),
    ("float", phrase("Float In")),
    ("split", phrase("Split")),
    ("wipe", phrase("Wipe")),
    ("wheel", phrase("Wheel")),
    ("zoom", phrase("Zoom")),
    ("bounce", phrase("Bounce")),
];
const STRESSES: [(&str, &str); 6] =
    [("pulse", phrase("Pulse")), ("spin", phrase("Spin")), ("growShrink", phrase("Grow or Shrink")), ("teeter", phrase("Teeter")), ("transparency", phrase("Transparency")), ("colorPulse", phrase("Color Pulse"))];
const GOES: [(&str, &str); 7] = [
    ("disappear", phrase("Disappear")),
    ("fadeOut", phrase("Fade")),
    ("flyOut", phrase("Fly Out")),
    ("floatOut", phrase("Float Out")),
    ("splitOut", phrase("Split")),
    ("wipeOut", phrase("Wipe")),
    ("zoomOut", phrase("Zoom")),
];

/// The way something comes, of a transition: its letter is the way the
/// slide goes, as the file has it.
fn way(option: &str, slide: bool) -> Option<&'static str> {
    let option = match (slide, option) {
        (true, "l") => "r",
        (true, "r") => "l",
        (true, "u") => "b",
        (true, "d") => "t",
        (true, o) if ["lu", "ru", "ld", "rd"].contains(&o) => return None,
        (_, o) => o,
    };
    Some(match option {
        "l" => t("From Left"),
        "r" => t("From Right"),
        "t" => t("From Top"),
        "b" => t("From Bottom"),
        "lt" => t("From Top Left"),
        "rt" => t("From Top Right"),
        "lb" => t("From Bottom Left"),
        "rb" => t("From Bottom Right"),
        "u" => t("Upward"),
        "d" => t("Downward"),
        "horz" => t("Horizontal"),
        "vert" => t("Vertical"),
        "horzIn" => t("Horizontal, In"),
        "horzOut" => t("Horizontal, Out"),
        "vertIn" => t("Vertical, In"),
        "vertOut" => t("Vertical, Out"),
        "both" => t("Both Ways"),
        "in" => t("In"),
        "out" => t("Out"),
        "smoothly" => t("Smoothly"),
        "throughBlack" => t("Through Black"),
        "clockwise" => t("Clockwise"),
        "counterClockwise" => t("Counterclockwise"),
        "objects" => t("By Object"),
        "words" => t("By Word"),
        "characters" => t("By Letter"),
        _ => return None,
    })
}

/// Seconds as a menu says them.
pub(super) fn secs(ms: u32) -> String {
    tf("{n} s", &[("n", &((ms as f64 / 10.).round() / 100.))])
}

fn neat(v: f64) -> String {
    format!("{}", (v * 100.).round() / 100.)
}

/// A series as a field has it: its name and each of its numbers whole.
fn row_of(s: &deckcraft_model::chart::Series) -> String {
    format!("{}: {}", s.name, s.values.iter().map(|v| v.map(|v| v.to_string()).unwrap_or_default()).collect::<Vec<_>>().join(", "))
}

fn and<V>(mut first: Vec<Set<V>>, then: Vec<Set<V>>) -> Vec<Set<V>> {
    first.extend(then);
    first
}

impl DeckPane {
    /// The one thing chosen, or the one written in.
    pub(super) fn thing_shape(&self) -> Option<&Shape> {
        let st = self.state()?;
        let id = self.writing().map(|t| t.shape).or(st.selection.shapes.first().copied())?;
        st.shape(id)
    }

    pub(super) fn here(&self) -> Option<Here> {
        Some(match &self.thing_shape()?.kind {
            ShapeKind::Table(_) => Here::Table,
            ShapeKind::Chart(_) => Here::Chart,
            ShapeKind::Picture { .. } => Here::Picture,
            _ => Here::Shape,
        })
    }

    /// The page of tools goes with what is chosen: to a picture's or a
    /// chart's, which nothing on the others is about, and back as it is let
    /// go. What moves is chosen with its own page out, which stays.
    pub(super) fn follow(&mut self) {
        let here = self.here();
        if here != self.was_here {
            self.was_here = here;
            let stays = self.pages.on == Tab::Motion;
            let turns = self.turns_to_own(here.map(|h| !stays && matches!(h, Here::Picture | Here::Chart)));
            self.pages.follow(Tab::Here, turns);
        }
    }

    pub(super) fn slide_now(&self) -> Option<&deckcraft_model::Slide> {
        self.state()?.current_slide()
    }

    fn home(&self) -> Vec<Set<Self>> {
        let look = Look::of(self);
        let any = self.slide_now().is_some();
        let words = look.words;
        let size = match look.size {
            Some(s) if words => format!("{}", (s * 10.).round() / 10.),
            _ => "–".into(),
        };
        let font = look.font.clone().filter(|_| words).unwrap_or_else(|| "–".into());
        let align = look.align.filter(|_| words);
        let anchored = look.anchor.filter(|_| words);
        let lines = |n: f64| row_on("format.lineSpacing", json!({"lines": n}), "icons/line-height.svg", neat(n), look.lines == Some(n));
        let stand = |key: &str, icon: &'static str, words: &'static str, at: Anchor| row_on("format.anchor", json!({"anchor": key}), icon, t(words), anchored == Some(at));
        let columns = |n: u32, icon: &'static str, words: &'static str| row_on("format.columns", json!({"count": n}), icon, t(words), look.columns == n);
        vec![
            set(Hue::Put, vec![
                does("deck-new", "icons/slide-plus.svg", phrase("New Slide"), "slide.new", json!({})),
                call("deck-layout", "icons/layout-dashboard.svg", phrase("Layout"), Self::drop_layouts).live(any),
                does("deck-reset", "icons/refresh.svg", phrase("Reset Slide"), "slide.reset", json!({})).live(any),
            ]),
            set(Hue::Text, vec![
                    call("deck-font", "icons/typography.svg", phrase("Font"), Self::drop_fonts).face(Face::Words(font, 112.)).live(words),
                    call("deck-size", "icons/a-large-small.svg", phrase("Font Size"), Self::drop_sizes).face(Face::Words(size, 58.)).live(words),
                ]),
            set(Hue::Text, vec![
                    does("deck-bold", "icons/bold.svg", phrase("Bold (⌘B)"), "format.bold", json!({})).part(look.bold).live(words),
                    does("deck-italic", "icons/italic.svg", phrase("Italic (⌘I)"), "format.italic", json!({})).part(look.italic).live(words),
                    does("deck-underline", "icons/underline.svg", phrase("Underline (⌘U)"), "format.underline", json!({})).part(look.underline).live(words),
                    call("deck-color", "icons/text-color.svg", phrase("Text Color"), |this: &mut Self, w, cx| this.drop_colors("deck-color", w, cx)).face(Face::Color(look.color.filter(|_| words).map(strip::hsla))).live(words),
                    call("deck-marker", "icons/highlight.svg", phrase("Highlight"), |this: &mut Self, w, cx| this.drop_colors("deck-marker", w, cx)).face(Face::Color(look.marker.filter(|_| words).map(strip::hsla))).live(words),
                    does("deck-strike", "icons/strikethrough.svg", phrase("Strikethrough (⌘⇧X)"), "format.strikethrough", json!({})).part(look.strike).live(words),
                    does("deck-super", "icons/superscript.svg", phrase("Superscript"), "format.superscript", json!({"on": look.over != Lit::On})).part(look.over).live(words),
                    does("deck-sub", "icons/subscript.svg", phrase("Subscript"), "format.subscript", json!({"on": look.under != Lit::On})).part(look.under).live(words),
                    does("deck-paint", "icons/brush.svg", phrase("Format Painter"), "format.painter", json!({})).lit(self.session.painter.is_some()).live(self.thing_shape().is_some()),
                    does("deck-clear", "icons/eraser.svg", phrase("Clear Formatting"), "format.clear", json!({})).live(words),
                ]),
            set(Hue::Lay, vec![
                    does("deck-left", "icons/align-left.svg", phrase("Align left (⌘L)"), "format.alignLeft", json!({})).lit(align == Some(Align::Left)).live(words),
                    does("deck-center", "icons/align-center.svg", phrase("Center (⌘E)"), "format.alignCenter", json!({})).lit(align == Some(Align::Center)).live(words),
                    does("deck-right", "icons/align-right.svg", phrase("Align right (⌘R)"), "format.alignRight", json!({})).lit(align == Some(Align::Right)).live(words),
                    does("deck-justify", "icons/align-justified.svg", phrase("Justify"), "format.justify", json!({})).lit(align == Some(Align::Justify)).live(words),
                    menu("deck-spacing", "icons/line-height.svg", phrase("Line Spacing"), [1., 1.15, 1.5, 2., 2.5, 3.].into_iter().map(lines).chain([Entry::Rule, Entry::choice("ask:paragraph", "icons/line-height.svg", t("Paragraph…"))]).collect()).live(words),
                    menu(
                        "deck-stand",
                        "icons/layout-align-middle.svg",
                        phrase("Text Placement"),
                        vec![
                            stand("top", "icons/layout-align-top.svg", phrase("Top"), Anchor::Top),
                            stand("middle", "icons/layout-align-middle.svg", phrase("Middle"), Anchor::Middle),
                            stand("bottom", "icons/layout-align-bottom.svg", phrase("Bottom"), Anchor::Bottom),
                            Entry::Rule,
                            columns(1, "icons/file-text.svg", phrase("One Column")),
                            columns(2, "icons/columns-2.svg", phrase("Two Columns")),
                            columns(3, "icons/columns-3.svg", phrase("Three Columns")),
                        ],
                    )
                    .live(words),
                ]),
            set(Hue::Lay, vec![
                    does("deck-bullets", "icons/list-bullets.svg", phrase("Bullets"), "format.bullets", json!({"on": look.bullets != Lit::On})).part(look.bullets).live(words).kinds("deck-bullet-kinds", phrase("Kinds of Bullet"), crate::ribbon::Do::Call(Self::drop_bullets)),
                    does("deck-numbers", "icons/list-numbers.svg", phrase("Numbering"), "format.numbering", json!({"on": look.numbers != Lit::On})).part(look.numbers).live(words).kinds("deck-number-kinds", phrase("Kinds of Number"), crate::ribbon::Do::Call(Self::drop_numbers)),
                    does("deck-outdent", "icons/indent-decrease.svg", phrase("Decrease indent"), "format.outdent", json!({})).live(words),
                    does("deck-indent", "icons/indent-increase.svg", phrase("Increase indent"), "format.indent", json!({})).live(words),
                ]),
        ]
    }

    fn insert_page(&self) -> Vec<Set<Self>> {
        let any = self.slide_now().is_some();
        let words = self.writing().is_some();
        let held = &self.session.tool.kind;
        let smart = |kind: &str, icon: &'static str, words: &'static str| row("insert.smartArt", json!({"kind": kind, "items": [t("One"), t("Two"), t("Three")]}), icon, t(words));
        vec![
            set(Hue::Put, vec![
                call("deck-text", "icons/square-letter-a.svg", phrase("Text Box"), |this: &mut Self, w, cx| {
                    let next = if this.session.tool.kind == ToolKind::TextBox { ToolKind::Select } else { ToolKind::TextBox };
                    this.hold(next, w, cx);
                })
                .lit(*held == ToolKind::TextBox)
                .live(any),
                call("deck-shape", "icons/shapes.svg", phrase("Shape"), Self::drop_shapes).lit(matches!(held, ToolKind::Shape { .. })).live(any),
                call("deck-picture", "icons/photo.svg", phrase("Insert Picture…"), |this: &mut Self, _, cx| this.ask_picture(cx)).short(phrase("Picture")).live(any),
                call("deck-table", "icons/insert-table.svg", phrase("Insert Table"), |this: &mut Self, w, cx| this.drop("deck-table", Card::Table(7, 9), w, cx)).short(phrase("Table")).live(any),
                menu("deck-chart", "icons/chart-pie.svg", phrase("Insert Chart"), CHARTS.iter().map(|(kind, icon, words)| row("insert.chart", json!({"type": kind}), icon, t(words))).collect()).short(phrase("Chart")).live(any),
                menu(
                    "deck-smart",
                    "icons/sitemap.svg",
                    phrase("Diagram"),
                    vec![
                        smart("list", "icons/list-details.svg", phrase("List")),
                        smart("process", "icons/arrow-right.svg", phrase("Process")),
                        smart("cycle", "icons/refresh.svg", phrase("Cycle")),
                        smart("hierarchy", "icons/sitemap.svg", phrase("Hierarchy")),
                        smart("pyramid", "icons/pyramid.svg", phrase("Pyramid")),
                        smart("matrix", "icons/layout-grid.svg", phrase("Matrix")),
                    ],
                )
                .live(any),
            ]),
            set(Hue::Text, vec![
                call("deck-link", "icons/link.svg", phrase("Link"), |this: &mut Self, w, cx| this.ask(Asked::Link, "deck-link", w, cx)).live(self.thing_shape().is_some()),
                call("deck-symbol", "icons/omega.svg", phrase("Symbol"), Self::drop_symbols).live(words),
            ]),
            set(Hue::Data, vec![
                does("deck-number", "icons/number-123.svg", phrase("Slide Number"), "design.headerFooter", json!({"slideNumber": !self.has_foot(deckcraft_model::PhType::SlideNum)})).lit(self.has_foot(deckcraft_model::PhType::SlideNum)).live(any),
                does("deck-date", "icons/calendar.svg", phrase("Date"), "design.headerFooter", json!({"date": !self.has_foot(deckcraft_model::PhType::Date)})).lit(self.has_foot(deckcraft_model::PhType::Date)).live(any),
                call("deck-foot", "icons/panel-bottom.svg", phrase("Footer"), |this: &mut Self, w, cx| this.ask(Asked::Footer, "deck-foot", w, cx)).lit(self.has_foot(deckcraft_model::PhType::Footer)).live(any),
            ]),
        ]
    }

    /// Whether the slide has a number, a date or a footer in its place.
    fn has_foot(&self, kind: deckcraft_model::PhType) -> bool {
        self.slide_now().is_some_and(|s| s.shapes.iter().any(|x| x.ph_type() == Some(kind)))
    }

    fn design_page(&self) -> Vec<Set<Self>> {
        let Some(slide) = self.slide_now() else { return Vec::new() };
        let size = self.deck().map(|d| d.slide_size).unwrap_or_default();
        let is = |w: f64, h: f64| (size.width / size.height.max(1.) - w / h).abs() < 0.01;
        let shape = |preset: &str, words: &str, on: bool| row_on("design.slideSize", json!({ "preset": preset }), "icons/artboard.svg", words.to_string(), on);
        let fonts = self.deck().and_then(|d| d.masters.first()).map(|m| (m.theme.fonts.major.latin.clone(), m.theme.fonts.minor.latin.clone())).unwrap_or_default();
        vec![
            set(Hue::Look, vec![
                call("deck-theme", "icons/palette.svg", phrase("Theme"), Self::drop_themes),
                call("deck-scheme", "icons/color-swatch.svg", phrase("Theme Colors"), Self::drop_schemes),
                menu(
                    "deck-faces",
                    "icons/typography.svg",
                    phrase("Theme Fonts"),
                    FACES.iter().map(|(a, b)| row_on("design.fonts", json!({"major": a, "minor": b}), "icons/typography.svg", if a == b { a.to_string() } else { format!("{a} / {b}") }, fonts == (a.to_string(), b.to_string()))).collect(),
                ),
            ]),
            set(Hue::Put, vec![
                call("deck-ground", "icons/paint-bucket.svg", phrase("Background"), |this: &mut Self, w, cx| this.drop_colors("deck-ground", w, cx)),
                does("deck-ground-all", "icons/copy-plus.svg", phrase("Background on Every Slide"), "ground.all", json!({})),
                does("deck-plain", "icons/eye-off.svg", phrase("Hide Background Graphics"), "design.hideBackgroundGraphics", json!({"hide": slide.show_master_shapes})).lit(!slide.show_master_shapes),
            ]),
            set(Hue::Lay, vec![menu("deck-paper", "icons/dimensions.svg", phrase("Slide Size"), vec![shape("Widescreen (16:9)", "16:9", is(16., 9.)), shape("Standard (4:3)", "4:3", is(4., 3.)), shape("On-screen Show (16:10)", "16:10", is(16., 10.)), shape("A4", "A4", is(780., 540.)), shape("Square", "1:1", is(1., 1.)), Entry::Rule, Entry::choice("ask:paper", "icons/dimensions.svg", t("Custom…"))])]),
        ]
    }

    /// The last effect the thing chosen has, and its place in the slide's
    /// order of them.
    pub(super) fn moving(&self) -> Option<(usize, &deckcraft_model::anim::Animation)> {
        let id = self.thing_shape()?.id;
        self.slide_now()?.animations.iter().enumerate().rfind(|(_, a)| a.shape == id)
    }

    fn motion_page(&self) -> Vec<Set<Self>> {
        let Some(slide) = self.slide_now() else { return Vec::new() };
        let turn = slide.transition.as_ref().filter(|t| t.kind != "none");
        let kind = turn.map_or("none", |t| t.kind.as_str());
        let name = MOVES.iter().find(|(id, _)| *id == kind).map(|(_, w)| t(w).to_string()).or_else(|| TRANSITIONS.iter().find(|i| i.0 == kind && kind != "none").map(|i| i.1.to_string())).unwrap_or_else(|| t("None").into());
        let kinds = std::iter::once(row_on("transition.set", json!({"kind": "none"}), "icons/ban.svg", t("None"), turn.is_none())).chain(std::iter::once(Entry::Rule)).chain(MOVES.iter().map(|(id, words)| row_on("transition.set", json!({ "kind": id }), "icons/movie.svg", t(words), kind == *id))).collect();
        let ways: Vec<Entry> = turn.and_then(|now| Some((now, TRANSITIONS.iter().find(|i| i.0 == now.kind)?))).map(|(now, info)| info.4.iter().filter_map(|o| Some(row_on("transition.options", json!({ "option": o }), "icons/arrow-right.svg", way(o, true)?, now.option == *o))).collect()).unwrap_or_default();
        let lasts = turn.map_or(0, |t| t.duration_ms);
        let after = slide.transition.as_ref().and_then(|t| t.advance_after_ms);
        let mut goes_on = vec![row_on("transition.timing", json!({"after": null, "onClick": true}), "icons/hand-finger.svg", t("On Click"), after.is_none()), Entry::Rule];
        goes_on.extend([0, 1000, 2000, 3000, 5000, 10000, 30000].map(|ms| row_on("transition.timing", json!({ "after": ms }), "icons/stopwatch.svg", tf("After {time}", &[("time", &secs(ms))]), after == Some(ms))));

        let chosen = self.thing_shape().is_some();
        let has = self.moving();
        let effects = |list: &[(&str, &'static str)], class: AnimClass| list.iter().map(|(id, words)| row_on("animation.set", json!({"effect": id, "class": class.xml()}), "icons/sparkles.svg", t(words), has.is_some_and(|(_, a)| a.class == class && a.effect == *id))).collect::<Vec<_>>();
        let own: Vec<Entry> = has.and_then(|(at, a)| Some((at, a, animation_info(&a.effect, a.class)?))).map(|(at, a, info)| info.5.iter().filter_map(|o| Some(row_on("animation.options", json!({"option": o, "index": at}), "icons/arrow-right.svg", way(o, false)?, a.option == *o))).collect()).unwrap_or_default();
        let start = |key: &str, icon: &'static str, words: &'static str, is: AnimStart| row_on("animation.timing", json!({ "start": key }), icon, t(words), has.is_some_and(|(_, a)| a.start == is));
        let last = slide.animations.len().saturating_sub(1);
        let at = has.map(|(at, _)| at);
        let mut builds = Vec::new();
        for (key, words, is) in [("asOne", phrase("All at Once"), deckcraft_model::anim::TextBuild::AsOne), ("byParagraph", phrase("By Paragraph"), deckcraft_model::anim::TextBuild::ByParagraph)] {
            if let Some((at, a)) = has {
                builds.push(row_on("animation.options", json!({"textBuild": key, "index": at}), "icons/list-details.svg", t(words), a.text_build == is));
            }
        }
        let mut also = Vec::new();
        for (words, list, class) in [(phrase("Entrance"), &COMES[..], AnimClass::Entrance), (phrase("Emphasis"), &STRESSES[..], AnimClass::Emphasis), (phrase("Exit"), &GOES[..], AnimClass::Exit)] {
            if !also.is_empty() {
                also.push(Entry::Rule);
            }
            also.push(Entry::Note(t(words).into()));
            also.extend(list.iter().map(|(id, words)| row("animation.add", json!({"effect": id, "class": class.xml()}), "icons/sparkles.svg", t(words))));
        }
        let mut all = vec![
            set(Hue::Look, vec![
                menu("deck-turn", "icons/movie.svg", phrase("Transition"), kinds).face(Face::Words(name, 112.)),
                menu("deck-turn-way", "icons/arrow-right.svg", phrase("Transition's Way"), ways.clone()).short(phrase("Direction")).live(!ways.is_empty()),
                menu("deck-turn-time", "icons/stopwatch.svg", phrase("Transition's Length"), [300, 500, 700, 1000, 1500, 2000, 3000].map(|ms| row_on("transition.timing", json!({ "duration": ms }), "icons/stopwatch.svg", secs(ms), lasts == ms)).into()).short(phrase("Length")).live(turn.is_some()),
                menu("deck-turn-on", "icons/hand-finger.svg", phrase("Next Slide"), goes_on),
                does("deck-turn-all", "icons/copy-plus.svg", phrase("Transition on Every Slide"), "transition.applyAll", json!({})).short(phrase("Every Slide")),
            ]),
            set(Hue::Text, vec![
                menu("deck-comes", "icons/sparkles.svg", phrase("Entrance"), effects(&COMES, AnimClass::Entrance)).lit(has.is_some_and(|(_, a)| a.class == AnimClass::Entrance)).live(chosen),
                menu("deck-stress", "icons/star.svg", phrase("Emphasis"), effects(&STRESSES, AnimClass::Emphasis)).lit(has.is_some_and(|(_, a)| a.class == AnimClass::Emphasis)).live(chosen),
                menu("deck-goes", "icons/eye-off.svg", phrase("Exit"), effects(&GOES, AnimClass::Exit)).lit(has.is_some_and(|(_, a)| a.class == AnimClass::Exit)).live(chosen),
                menu("deck-anim-way", "icons/arrow-ramp-right-2.svg", phrase("Animation's Way"), own.iter().cloned().chain((!own.is_empty()).then_some(Entry::Rule)).chain(builds).collect()).short(phrase("Direction")).live(has.is_some()),
            ]),
            under(Hue::Lay, vec![
                menu(
                    "deck-anim-start",
                    "icons/hand-finger.svg",
                    phrase("Begins"),
                    vec![
                        start("onClick", "icons/hand-finger.svg", phrase("On Click"), AnimStart::OnClick),
                        start("withPrevious", "icons/arrows-join.svg", phrase("With the One Before"), AnimStart::WithPrevious),
                        start("afterPrevious", "icons/arrow-bar-to-right.svg", phrase("After the One Before"), AnimStart::AfterPrevious),
                    ],
                )
                .live(has.is_some()),
                menu("deck-anim-time", "icons/stopwatch.svg", phrase("Animation's Length"), [250, 500, 750, 1000, 1500, 2000, 3000].map(|ms| row_on("animation.timing", json!({ "duration": ms }), "icons/stopwatch.svg", secs(ms), has.is_some_and(|(_, a)| a.duration_ms == ms))).into()).live(has.is_some()),
                does("deck-anim-up", "icons/arrow-up.svg", phrase("Earlier"), "animation.move", json!({"index": at, "to": at.unwrap_or(0).saturating_sub(1)})).live(at.is_some_and(|a| a > 0)),
                does("deck-anim-down", "icons/arrow-down.svg", phrase("Later"), "animation.move", json!({"index": at, "to": at.unwrap_or(0) + 1})).live(at.is_some_and(|a| a < last)),
                does("deck-anim-gone", "icons/trash.svg", phrase("Remove Animation"), "animation.remove", json!({ "ids": [self.thing_shape().map_or(0, |s| s.id.0)] })).live(has.is_some()),
            ]),
        ];
        all.extend(self.motion_more(also));
        all
    }

    fn show_page(&self) -> Vec<Set<Self>> {
        let Some(slide) = self.slide_now() else { return Vec::new() };
        vec![
            set(Hue::Put, vec![
                call("deck-present", "icons/play.svg", phrase("Present (F5)"), |this: &mut Self, w, cx| this.present(false, false, w, cx)).short(phrase("Present")),
                call("deck-present-here", "icons/player-skip-forward.svg", phrase("Present from This Slide"), |this: &mut Self, w, cx| this.present(true, false, w, cx)).short(phrase("From This Slide")),
                call("deck-present-both", "icons/device-desktop.svg", phrase("Speaker's View"), |this: &mut Self, w, cx| this.present(true, true, w, cx)),
            ]),
            set(Hue::Plain, vec![does("deck-hide", "icons/eye-off.svg", phrase("Hide Slide"), "slide.hide", json!({"hidden": !slide.hidden})).lit(slide.hidden)]),
        ]
    }

    /// How a thing stands among the others: every kind of thing has these.
    fn arrange(&self) -> Vec<Set<Self>> {
        let many = self.state().map_or(0, |s| s.selection.shapes.len());
        let grouped = self.thing_shape().is_some_and(|s| s.is_group()) && !self.is_smart();
        let edge = |key: &str, icon: &'static str, words: &'static str| row("arrange.align", json!({ "edge": key }), icon, t(words));
        let mut aligns = vec![
            edge("left", "icons/layout-align-left.svg", phrase("Left")),
            edge("center", "icons/layout-align-center.svg", phrase("Center")),
            edge("right", "icons/layout-align-right.svg", phrase("Right")),
            Entry::Rule,
            edge("top", "icons/layout-align-top.svg", phrase("Top")),
            edge("middle", "icons/layout-align-middle.svg", phrase("Middle")),
            edge("bottom", "icons/layout-align-bottom.svg", phrase("Bottom")),
        ];
        if many > 2 {
            aligns.extend([Entry::Rule, row("arrange.distribute", json!({"dir": "horizontal"}), "icons/spacing-horizontal.svg", t("Even Spaces Across")), row("arrange.distribute", json!({"dir": "vertical"}), "icons/spacing-vertical.svg", t("Even Spaces Down"))]);
        }
        let mut stack = vec![
            row("arrange.bringToFront", json!({}), "icons/bring-front.svg", t("Bring to Front")),
            row("arrange.bringForward", json!({}), "icons/arrow-up.svg", t("Bring Forward")),
            row("arrange.sendBackward", json!({}), "icons/arrow-down.svg", t("Send Backward")),
            row("arrange.sendToBack", json!({}), "icons/send-back.svg", t("Send to Back")),
        ];
        if many > 1 {
            stack.extend([Entry::Rule, row("arrange.group", json!({}), "icons/group.svg", t("Group"))]);
        } else if grouped {
            stack.extend([Entry::Rule, row("arrange.ungroup", json!({}), "icons/ungroup.svg", t("Ungroup"))]);
        }
        let table = self.here() == Some(Here::Table);
        let mut tools = vec![menu("deck-place", "icons/layout-align-center.svg", phrase("Align"), aligns), menu("deck-stack", "icons/bring-front.svg", phrase("Order"), stack)];
        if !table && self.here() != Some(Here::Chart) {
            tools.push(menu(
                "deck-spin",
                "icons/rotate-clockwise.svg",
                phrase("Rotate"),
                vec![
                    row("arrange.rotateRight", json!({}), "icons/rotate-clockwise.svg", t("Rotate Right")),
                    row("arrange.rotateLeft", json!({}), "icons/rotate.svg", t("Rotate Left")),
                    row("arrange.flipHorizontal", json!({}), "icons/flip-horizontal.svg", t("Flip Horizontal")),
                    row("arrange.flipVertical", json!({}), "icons/flip-vertical.svg", t("Flip Vertical")),
                ],
            ));
        }
        if !table {
            tools.push(call("deck-measure", "icons/dimensions.svg", phrase("Size"), |this: &mut Self, w, cx| this.ask(Asked::Size, "deck-measure", w, cx)));
        }
        tools.push(call("deck-alt", "icons/accessibility.svg", phrase("Description"), |this: &mut Self, w, cx| this.ask(Asked::Alt, "deck-alt", w, cx)));
        tools.push(does("deck-thing-gone", "icons/trash.svg", phrase("Delete"), "edit.delete", json!({})).live(many > 0));
        vec![set(Hue::Lay, tools)]
    }

    /// The outline and the shadows of a shape or a picture.
    fn dress_set(&self) -> Vec<crate::ribbon::Tool<Self>> {
        let (_, line) = self.shape_colors();
        let shape = self.thing_shape();
        let open = shape.is_some_and(|s| matches!(s.kind, ShapeKind::Connector { .. }) || matches!(&s.geom, deckcraft_model::Geom::Preset { name, .. } if deckcraft_engine::geom::preset::is_line_like(name)));
        let dash = |key: &str, words: &'static str| row("shape.line", json!({ "dash": key }), "icons/minus.svg", t(words));
        let mut dashes = vec![dash("solid", phrase("Solid")), dash("sysDot", phrase("Dots")), dash("dash", phrase("Dashes")), dash("dashDot", phrase("Dash and Dot"))];
        if open {
            dashes.extend([
                Entry::Rule,
                row("shape.line", json!({"head": "none", "tail": "none"}), "icons/minus.svg", t("No Arrows")),
                row("shape.line", json!({"head": "none", "tail": "triangle"}), "icons/arrow-right.svg", t("Arrow at the End")),
                row("shape.line", json!({"head": "triangle", "tail": "none"}), "icons/arrow-left.svg", t("Arrow at the Start")),
                row("shape.line", json!({"head": "triangle", "tail": "triangle"}), "icons/arrows-horizontal.svg", t("Arrows at Both Ends")),
            ]);
        }
        let effect = |with: Value, icon: &'static str, words: &'static str| row("shape.effects", with, icon, t(words));
        let accent = json!({"scheme": "accent1", "alpha": 40000});
        vec![
            call("deck-line", "icons/pencil.svg", phrase("Outline"), |this: &mut Self, w, cx| this.drop_colors("deck-line", w, cx)).face(Face::Color(line)),
            menu("deck-dash", "icons/dash.svg", phrase("Line Style"), dashes),
            menu(
                "deck-effects",
                "icons/blend-mode.svg",
                phrase("Effects"),
                vec![
                    effect(json!({"reset": true}), "icons/eraser.svg", phrase("No Effects")),
                    Entry::Rule,
                    effect(json!({"shadow": "outer"}), "icons/shadow.svg", phrase("Shadow")),
                    effect(json!({"shadow": "inner"}), "icons/square-dot.svg", phrase("Inner Shadow")),
                    effect(json!({"glow": {"color": accent, "radius": 8}}), "icons/sun.svg", phrase("Glow")),
                    effect(json!({"softEdges": 5}), "icons/blur.svg", phrase("Soft Edges")),
                    effect(json!({"reflection": "half"}), "icons/flip-vertical.svg", phrase("Reflection")),
                ],
            ),
        ]
    }

    fn shape_page(&self) -> Vec<Set<Self>> {
        let (fill, _) = self.shape_colors();
        let mut first = vec![call("deck-fill", "icons/paint-bucket.svg", phrase("Fill"), |this: &mut Self, w, cx| this.drop_colors("deck-fill", w, cx)).face(Face::Color(fill))];
        first.extend(self.dress_set());
        first.push(call("deck-change", "icons/shapes.svg", phrase("Change Shape"), Self::drop_changes).live(self.thing_shape().is_some_and(|s| matches!(s.kind, ShapeKind::Shape))));
        let mut all = vec![set(Hue::Look, first)];
        all.extend(self.arrange());
        all.extend(self.shape_more());
        all
    }

    fn picture_page(&self) -> Vec<Set<Self>> {
        let fix = |with: Value, icon: &'static str, words: String| row("picture.adjust", with, icon, words);
        let steps = |key: &'static str, icon: &'static str, up: &'static str, down: &'static str| [0.4, 0.2, -0.2, -0.4].map(|v: f64| fix(json!({ key: v }), icon, format!("{} {}%", t(if v > 0. { up } else { down }), (v.abs() * 100.) as i32)));
        let mut looks: Vec<Entry> = steps("brightness", "icons/sun.svg", phrase("Lighter"), phrase("Darker")).into();
        looks.push(Entry::Rule);
        looks.extend(steps("contrast", "icons/contrast-2.svg", phrase("More Contrast"), phrase("Less Contrast")));
        looks.extend([Entry::Rule, fix(json!({"grayscale": true}), "icons/circle-half.svg", t("Grayscale").into()), fix(json!({"transparency": 0.5}), "icons/blend-mode.svg", t("Half Transparent").into()), Entry::Rule, row("picture.reset", json!({}), "icons/refresh.svg", t("Reset Picture"))]);
        let mut all = vec![
            set(Hue::Put, vec![
                call("deck-crop", "icons/crop.svg", phrase("Crop"), Self::crop_turn).lit(self.cropping.is_some()).kinds("deck-crop-by", phrase("Crop…"), crate::ribbon::Do::Call(|this: &mut Self, w, cx| this.ask(Asked::Crop, "deck-crop-by", w, cx))),
                menu("deck-adjust", "icons/contrast-2.svg", phrase("Adjust"), looks),
                call("deck-swap", "icons/replace.svg", phrase("Change Picture…"), |this: &mut Self, _, cx| this.ask_swap(cx)),
            ]),
            set(Hue::Look, self.dress_set()),
        ];
        all.extend(self.arrange());
        all.extend(self.picture_more());
        all
    }

    fn table_page(&self) -> Vec<Set<Self>> {
        let Some(ShapeKind::Table(table)) = self.thing_shape().map(|s| &s.kind) else { return Vec::new() };
        let cells = self.cells_chosen();
        let cell = self.writing().and_then(|w| w.cell).or(cells.map(|c| c.1));
        let many = cells.is_some_and(|(_, a, b)| super::cells::within(table, a, b).len() > 1);
        let joined = cell.and_then(|(r, c)| table.cell(r, c)).is_some_and(|c| c.grid_span > 1 || c.row_span > 1);
        let option = |key: &'static str, words: &'static str, on: bool| row_on("table.options", json!({ key: !on }), "icons/table-options.svg", t(words), on);
        let kinds = [("medium2", phrase("Filled")), ("light1", phrase("Lines")), ("light2", phrase("Boxed")), ("medium4", phrase("Shaded")), ("dark1", phrase("Dark"))];
        let mut styles = vec![row_on("table.style", json!({"style": "none"}), "icons/border-none.svg", t("No Lines"), table.style == "none"), row_on("table.style", json!({"style": "grid"}), "icons/border-all.svg", t("Plain Lines"), table.style == "grid"), Entry::Rule];
        for (key, words) in kinds {
            for n in 1..=3 {
                let style = format!("{key}-accent{n}");
                styles.push(row_on("table.style", json!({ "style": style }), "icons/insert-table.svg", format!("{} {n}", t(words)), table.style == style));
            }
        }
        let at = |id: &'static str, icon: &'static str, words: &'static str, cmd: &'static str| does(id, icon, words, cmd, json!({}));
        let mut all = vec![
            set(Hue::Put, vec![
                    at("deck-row-over", "icons/row-insert-top.svg", phrase("Insert Row Above"), "table.insertRowAbove").short(phrase("Row Above")).live(cell.is_some()),
                    at("deck-row-under", "icons/row-insert-bottom.svg", phrase("Insert Row Below"), "table.insertRowBelow").short(phrase("Row Below")).live(cell.is_some()),
                    at("deck-col-left", "icons/column-insert-left.svg", phrase("Insert Column Left"), "table.insertColumnLeft").short(phrase("Column Left")).live(cell.is_some()),
                    at("deck-col-right", "icons/column-insert-right.svg", phrase("Insert Column Right"), "table.insertColumnRight").short(phrase("Column Right")).live(cell.is_some()),
                    at("deck-row-gone", "icons/row-remove.svg", phrase("Delete Row"), "table.deleteRow").live(cell.is_some()),
                    at("deck-col-gone", "icons/column-remove.svg", phrase("Delete Column"), "table.deleteColumn").live(cell.is_some()),
                ]),
            set(Hue::Lay, vec![
                    at("deck-join", "icons/merge-cells.svg", phrase("Merge Cells"), "table.merge").live(many),
                    at("deck-cut", "icons/arrows-split.svg", phrase("Split Cell"), "table.split").live(joined),
                    at("deck-even-rows", "icons/arrows-vertical.svg", phrase("Even Rows"), "table.distributeRows"),
                    at("deck-even-cols", "icons/arrows-horizontal.svg", phrase("Even Columns"), "table.distributeColumns"),
                ]),
            set(Hue::Look, vec![
                menu("deck-table-style", "icons/palette.svg", phrase("Table Style"), styles),
                menu(
                    "deck-table-options",
                    "icons/table-options.svg",
                    phrase("Style Options"),
                    vec![option("headerRow", phrase("Header Row"), table.first_row), option("totalRow", phrase("Total Row"), table.last_row), option("bandedRows", phrase("Banded Rows"), table.band_row), option("firstColumn", phrase("First Column"), table.first_col), option("lastColumn", phrase("Last Column"), table.last_col), option("bandedColumns", phrase("Banded Columns"), table.band_col)],
                ),
                call("deck-cell", "icons/paint-bucket.svg", phrase("Shading"), |this: &mut Self, w, cx| this.drop_colors("deck-cell", w, cx)),
            ]),
        ];
        all.extend(self.arrange());
        all.extend(self.table_more());
        all
    }

    pub(super) fn chart_here(&self) -> Option<&deckcraft_model::chart::Chart> {
        match &self.thing_shape()?.kind {
            ShapeKind::Chart(c) => Some(c),
            _ => None,
        }
    }

    fn chart_page(&self) -> Vec<Set<Self>> {
        let Some(chart) = self.chart_here() else { return Vec::new() };
        let kind = |id: &str| deckcraft_engine::cmd::insert::chart_type(id) == chart.kind;
        let legend = |key: Option<&str>, icon: &'static str, words: &'static str| row_on("chart.options", json!({ "legend": key }), icon, t(words), chart.legend.as_deref() == key);
        let mut all = vec![set(Hue::Put, vec![
            menu("deck-chart-kind", "icons/chart-bar.svg", phrase("Chart Type"), CHARTS.iter().map(|(id, icon, words)| row_on("chart.type", json!({ "type": id }), icon, t(words), kind(id))).collect()),
            call("deck-chart-data", "icons/insert-table.svg", phrase("Edit Data"), |this: &mut Self, w, cx| {
                let rows = this.chart_here().map_or(1, |c| c.series.len());
                this.ask(Asked::ChartData(rows), "deck-chart-data", w, cx)
            }),
            call("deck-chart-title", "icons/heading.svg", phrase("Chart Title"), |this: &mut Self, w, cx| this.ask(Asked::ChartTitle, "deck-chart-title", w, cx)).lit(chart.title.is_some()),
            menu(
                "deck-chart-legend",
                "icons/list-details.svg",
                phrase("Legend"),
                vec![
                    legend(None, "icons/ban.svg", phrase("None")),
                    legend(Some("t"), "icons/layout-align-top.svg", phrase("Top")),
                    legend(Some("b"), "icons/layout-align-bottom.svg", phrase("Bottom")),
                    legend(Some("l"), "icons/layout-align-left.svg", phrase("Left")),
                    legend(Some("r"), "icons/layout-align-right.svg", phrase("Right")),
                ],
            ),
            does("deck-chart-labels", "icons/tag.svg", phrase("Data Labels"), "chart.options", json!({"dataLabels": !chart.data_labels})).lit(chart.data_labels),
            does("deck-chart-lines", "icons/border-all.svg", phrase("Gridlines"), "chart.options", json!({"gridlines": !chart.gridlines})).lit(chart.gridlines),
        ])];
        all.extend(self.arrange());
        all
    }

    /// SmartArt, whose shapes are the engine's drawing of it.
    fn is_smart(&self) -> bool {
        let id = self.thing_shape().map(|s| s.id);
        matches!((&self.kept, self.slide_now(), id), (Kept::File(b), Some(slide), Some(id)) if b.smart.contains(&(slide.id, id)))
    }

    // -- what drops from them

    fn drop_schemes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.deck().and_then(|d| d.masters.first()).map(|m| m.theme.colors.colors.map(|c| c.hex().to_uppercase()));
        let cells = COLORS
            .iter()
            .map(|(name, all)| {
                let all = *all;
                let face = Drawn::Draw(Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                    let (n, gap) = (8, 2.);
                    let w = (f32::from(b.size.width) - 12. - gap * (n - 1) as f32) / n as f32;
                    for (i, hex) in all[2..10].iter().enumerate() {
                        let at = b.origin + point(px(6. + i as f32 * (w + gap)), px(6.));
                        let color = u32::from_str_radix(hex, 16).unwrap_or(0);
                        window.paint_quad(gpui::fill(Bounds::new(at, size(px(w), b.size.height - px(12.))), rgb(color)).corner_radii(px(2.)));
                    }
                }));
                Cell2 { key: (*name).into(), words: (*name).into(), face }
            })
            .collect();
        let chosen = now.and_then(|now| COLORS.iter().find(|(_, all)| all[2..10].iter().zip(&now[2..10]).all(|(a, b)| a == b))).map(|(n, _)| (*n).into());
        self.drop("deck-scheme", Card::Cells(Cells { cells, across: 4, size: (112., 34.), named: true, chosen, more: Vec::new() }), window, cx);
    }

    fn drop_symbols(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cells = crate::office_ui::SYMBOLS.chars().map(|c| Cell2 { key: c.to_string().into(), words: c.to_string().into(), face: Drawn::Letter(c.to_string().into()) }).collect();
        self.drop("deck-symbol", Card::Cells(Cells { cells, across: 12, size: (28., 28.), named: false, chosen: None, more: Vec::new() }), window, cx);
    }

    fn ask_swap(&mut self, cx: &mut Context<Self>) {
        let (ask, svg) = (crate::ask::pictures(false, cx), cx.svg_renderer());
        cx.spawn(async move |this, cx| {
            let Some(file) = ask.await.and_then(|files| files.into_iter().next()) else { return };
            let bytes = cx.background_executor().spawn(async move { crate::bring::ready(std::fs::read(&file).ok()?, Some(&file), &svg) }).await;
            let _ = this.update(cx, |this, cx| {
                let done = bytes.is_some_and(|b| this.run("picture.change", json!({"data": deckcraft_engine::cmd::base64_encode(&b)}), cx));
                if !done {
                    cx.emit(DeckEvent::Said(t("This picture could not be read.").into()));
                }
            });
        })
        .detach();
    }

    // -- what is asked in a card

    pub(super) fn ask(&mut self, what: Asked, under: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(spot) = self.anchors.borrow().get(under).copied() else { return };
        self.ask_at(what, spot, window, cx);
    }

    /// ⌘K: a link's address, asked for by what it is for.
    pub(super) fn ask_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(spot) = self.chosen_box().filter(|_| self.thing_shape().is_some()).map(|b| self.in_window(b)) {
            self.ask_at(Asked::Link, spot, window, cx);
        }
    }

    fn ask_at(&mut self, what: Asked, spot: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let one = |words: &'static str, value: String| vec![(SharedString::from(words), value)];
        let shape = self.thing_shape();
        let fields: Vec<(SharedString, String)> = match &what {
            Asked::Link => one("https://", self.link_here().unwrap_or_default()),
            Asked::Alt => one(t("Description"), shape.map(|s| s.descr.clone()).unwrap_or_default()),
            Asked::Footer => {
                let text = self.slide_now().and_then(|s| s.shapes.iter().find(|x| x.ph_type() == Some(deckcraft_model::PhType::Footer))).and_then(|x| x.text.as_ref()).map(|b| b.text());
                one(t("Footer"), text.unwrap_or_default())
            }
            Asked::Size => {
                let x = self.box_here().unwrap_or_default();
                [(t("Width"), x.2), (t("Height"), x.3), (t("Left"), x.0), (t("Top"), x.1)].into_iter().map(|(w, v)| (w.into(), neat(v / CM))).collect()
            }
            Asked::Paragraph => {
                let look = Look::of(self);
                [t("Left Indent"), t("First Line"), t("Space Before"), t("Space After")].into_iter().zip(look.measures).map(|(w, v)| (w.into(), neat(v))).collect()
            }
            Asked::Crop => {
                let crop = match shape.map(|s| &s.kind) {
                    Some(ShapeKind::Picture { fill }) => fill.crop,
                    _ => [0.; 4],
                };
                [t("Left"), t("Top"), t("Right"), t("Bottom")].into_iter().zip(crop).map(|(w, v)| (w.into(), neat(v * 100.))).collect()
            }
            Asked::Air => [t("Left"), t("Top"), t("Right"), t("Bottom")].into_iter().zip(Look::of(self).air).map(|(w, v)| (w.into(), neat(v / CM))).collect(),
            Asked::From => one(t("Start At"), Look::of(self).start.unwrap_or(1).to_string()),
            Asked::Comment => one(t("Comment"), String::new()),
            Asked::Angle => one(t("Rotation"), self.turned().map(neat).unwrap_or_default()),
            Asked::Paper => {
                let size = self.deck().map(|d| d.slide_size).unwrap_or_default();
                vec![(t("Width").into(), neat(size.width / CM)), (t("Height").into(), neat(size.height / CM))]
            }
            Asked::Cell => {
                let (Some((row, column)), Some(ShapeKind::Table(table))) = (self.cell_now(), shape.map(|s| &s.kind)) else { return };
                vec![(t("Column Width").into(), table.cols.get(column).map(|w| neat(w / CM)).unwrap_or_default()), (t("Row Height").into(), table.rows.get(row).map(|r| neat(r.height / CM)).unwrap_or_default())]
            }
            Asked::ChartTitle => one(t("Chart Title"), self.chart_here().and_then(|c| c.title.clone()).unwrap_or_default()),
            Asked::ChartData(rows) => {
                let Some(c) = self.chart_here() else { return };
                let mut all = vec![(SharedString::from(t("Categories")), c.categories.iter().map(|c| asking::quoted(c)).collect::<Vec<_>>().join(", "))];
                // One more than there are, for another.
                all.extend((0..=*rows).map(|i| (tf("Series {n}", &[("n", &(i + 1))]).into(), c.series.get(i).map(row_of).unwrap_or_default())));
                all
            }
        };
        let mut dress = Dress::plain(fields.len() > 1);
        match what {
            Asked::Size | Asked::Air | Asked::Paper | Asked::Cell => dress.unit = "cm",
            Asked::Comment => dress.wide = 340.,
            Asked::Paragraph => dress.unit = "pt",
            Asked::Crop => dress.unit = "%",
            Asked::ChartData(_) => dress.wide = 420.,
            _ => {}
        }
        asking::open(self, what, fields, dress, spot, window, cx);
    }

    /// Where the thing chosen stands: left, top, width and height.
    fn box_here(&self) -> Option<(f64, f64, f64, f64)> {
        let st = self.state()?;
        let ctx = deckcraft_model::resolve::Ctx::for_slide(&st.doc, st.current_slide()?)?;
        let shape = self.thing_shape()?;
        let x = within::on_slide(st, shape.id).unwrap_or_else(|| deckcraft_model::resolve::xfrm(&ctx, shape));
        Some((x.x, x.y, x.w, x.h))
    }

    fn turned(&self) -> Option<f64> {
        let st = self.state()?;
        let ctx = deckcraft_model::resolve::Ctx::for_slide(&st.doc, st.current_slide()?)?;
        Some(deckcraft_model::resolve::xfrm(&ctx, self.thing_shape()?).rot)
    }

    /// The address the words or the thing chosen go to.
    fn link_here(&self) -> Option<String> {
        use deckcraft_model::text::Action;
        let st = self.state()?;
        let link = match self.writing() {
            Some(w) => {
                let (_, _, link) = place::link_at(place::body(st, w)?, w.ordered().0)?;
                Some(link)
            }
            None => self.thing_shape()?.click.clone(),
        };
        match link?.action {
            Action::Url { url } => Some(url),
            _ => None,
        }
    }

    // -- the menus and cards over the slide

    /// A row of one of the tools' menus chosen.
    fn menu_act(&mut self, what: &'static str, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.take_side(Side::Stage, window, cx);
        if let Some((cmd, with)) = crate::ribbon::command(id) {
            return self.command(cmd, with, cx);
        }
        if let Some(id) = id.strip_prefix("tool:") {
            return self.press_folded(what, id, window, cx);
        }
        if let Some(n) = id.strip_prefix("bullet-size:").and_then(|n| n.parse::<u32>().ok()) {
            return self.bullet_as(json!({ "size": n }), cx);
        }
        if id == "ask:paper" {
            return self.ask(Asked::Paper, "deck-paper", window, cx);
        }
        if id == "ask:paragraph" {
            self.ask(Asked::Paragraph, what, window, cx);
        }
    }

    pub fn over(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pick = Rc::new(|this: &mut Self, what: &'static str, id: SharedString, window: &mut Window, cx: &mut Context<Self>| {
            this.menus.close(cx);
            this.menu_act(what, &id, window, cx);
        });
        let close = Rc::new(|this: &mut Self, cx: &mut Context<Self>| {
            this.menus.close(cx);
            cx.notify();
        });
        let mut out = vec![self.picker.clone().into_any_element()];
        out.extend(self.menus.render(pick, close, cx));
        out.extend(asking::render(self, window, cx));
        out
    }

    /// What of it stands over the window, said to the window's router.
    pub(crate) fn name_over(&self, scrollers: &crate::scroll::Scrollers, cx: &App) {
        if self.is_over(cx) {
            scrollers.over();
        }
        self.menus.name(scrollers);
        self.picker.read(cx).name(scrollers);
    }

    pub fn is_over(&self, cx: &App) -> bool {
        self.menus.open.is_some() || self.asked.is_some() || self.picker.read(cx).out().is_some()
    }

    /// A change of the deck's fonts, with the faces its Chinese, Japanese
    /// and Korean letters are drawn in named again (`faces.rs`).
    pub(super) fn redress(&mut self, id: &str, with: Value, cx: &mut Context<Self>) {
        self.as_one("Theme", |s| {
            if s.execute(id, &with).is_err() {
                return false;
            }
            if let Ok(st) = s.doc_mut() {
                faces::dress(Arc::make_mut(&mut st.doc));
            }
            true
        }, cx);
    }

    /// The slide's own background put on every slide.
    fn ground_all(&mut self, cx: &mut Context<Self>) {
        let Some(own) = self.slide_now().map(|s| s.background.clone()) else { return };
        self.as_one("Background", |s| {
            let Ok(st) = s.doc_mut() else { return false };
            if st.doc.slides.iter().all(|s| s.background == own) {
                return false;
            }
            for slide in &mut Arc::make_mut(&mut st.doc).slides {
                if slide.background != own {
                    Arc::make_mut(slide).background = own.clone();
                }
            }
            true
        }, cx);
    }
}

impl Asks for DeckPane {
    type What = Asked;
    fn card(&self) -> &Option<asking::Card<Asked>> {
        &self.asked
    }
    fn card_mut(&mut self) -> &mut Option<asking::Card<Asked>> {
        &mut self.asked
    }
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_side(Side::Stage, window, cx);
    }
    fn answered(&mut self, what: Asked, typed: Vec<String>, cx: &mut Context<Self>) {
        let one = typed.first().cloned().unwrap_or_default();
        let at = |i: usize| typed.get(i).and_then(|t| number(t));
        match what {
            Asked::Link if one.is_empty() => {
                self.as_one("Link", place::unlink, cx);
            }
            Asked::Link => {
                let url = if one.contains(':') { one } else if one.contains('@') { format!("mailto:{one}") } else { format!("https://{one}") };
                self.as_one("Link", |s| {
                    // Within a link it is the whole link's address.
                    let own = s.doc().ok().and_then(|st| {
                        let w = st.selection.text.as_ref().filter(|w| !w.is_range())?;
                        let (from, to, _) = place::link_at(place::body(st, w)?, w.caret)?;
                        Some((from, to, w.caret))
                    });
                    if let Some((from, to, _)) = own {
                        let _ = s.execute("text.select", &json!({"anchor": [from.0, from.1], "caret": [to.0, to.1]}));
                    }
                    let done = s.execute("insert.hyperlink", &json!({ "url": url })).is_ok();
                    if let Some((_, _, at)) = own {
                        let _ = s.execute("text.select", &json!({"anchor": [at.0, at.1], "caret": [at.0, at.1]}));
                    }
                    done
                }, cx);
            }
            Asked::Alt => {
                self.run("shape.altText", json!({ "text": one }), cx);
            }
            Asked::Footer => {
                self.run("design.headerFooter", json!({"footer": !one.is_empty(), "footerText": one}), cx);
            }
            Asked::Size => {
                let Some(was) = self.box_here() else { return };
                let (Some(w), Some(h), Some(x), Some(y)) = (at(0), at(1), at(2), at(3)) else { return };
                let (mut w, mut h, x, y) = ((w * CM).max(1.), (h * CM).max(1.), x * CM, y * CM);
                let near = |a: f64, b: f64| (a - b).abs() < 0.2;
                // One of a picture's two changed takes the other with it.
                if self.here() == Some(Here::Picture) {
                    match (near(w, was.2), near(h, was.3)) {
                        (false, true) => h = w * was.3 / was.2.max(0.1),
                        (true, false) => w = h * was.2 / was.3.max(0.1),
                        _ => {}
                    }
                }
                let Some(id) = self.thing_shape().map(|s| s.id.0) else { return };
                self.run("shape.setBounds", json!({"x": x, "y": y, "w": w, "h": h, "ids": [id]}), cx);
            }
            Asked::Paragraph => {
                if let (Some(left), Some(first), Some(before), Some(after)) = (at(0), at(1), at(2), at(3)) {
                    self.run("format.paragraph", json!({"indentLeft": left.max(0.), "indentFirst": first, "spaceBefore": before.max(0.), "spaceAfter": after.max(0.)}), cx);
                }
            }
            Asked::Crop => {
                if let (Some(l), Some(top), Some(r), Some(b)) = (at(0), at(1), at(2), at(3)) {
                    let part = |v: f64| (v / 100.).clamp(0., 0.95);
                    // The frame is cut with the picture, which would be drawn out over it.
                    let Some((id, x, was)) = self.state().and_then(|st| {
                        let shape = self.thing_shape()?;
                        let ShapeKind::Picture { fill } = &shape.kind else { return None };
                        Some((shape.id, deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape), fill.crop))
                    }) else {
                        return;
                    };
                    let all = crop::whole(&x, was);
                    let to = deckcraft_engine::geom::Rect::new(all.x0 + part(l) * all.width(), all.y0 + part(top) * all.height(), all.x1 - part(r) * all.width(), all.y1 - part(b) * all.height());
                    if to.width() > 0. && to.height() > 0. {
                        self.as_one("Crop", |s| crop::put(s, id, crop::framed(&x, was, to)), cx);
                    }
                }
            }
            Asked::Air => {
                if let (Some(l), Some(top), Some(r), Some(b)) = (at(0), at(1), at(2), at(3)) {
                    let pt = |v: f64| v.max(0.) * CM;
                    self.run("format.margins", json!({"left": pt(l), "top": pt(top), "right": pt(r), "bottom": pt(b)}), cx);
                }
            }
            Asked::From => {
                if let (Some(n), Some((false, scheme))) = (at(0), Look::of(self).list) {
                    self.format("format.numbering", json!({"on": true, "scheme": scheme, "start": n.max(1.) as u64}), cx);
                }
            }
            Asked::Comment if one.is_empty() => {}
            Asked::Comment => {
                // Beside the thing it is about, or at the slide's corner.
                let (x, y) = self.box_here().map_or((10., 10.), |b| (b.0 + b.2, b.1));
                self.run("comment.add", json!({"text": one, "x": x, "y": y}), cx);
            }
            Asked::Angle => {
                if let Some(deg) = at(0) {
                    self.run("shape.rotate", json!({ "deg": deg }), cx);
                }
            }
            Asked::Paper => {
                if let (Some(w), Some(h)) = (at(0), at(1)) {
                    self.run("design.slideSize", json!({"w": w * CM, "h": h * CM}), cx);
                }
            }
            Asked::Cell => {
                let Some((row, column)) = self.cell_now() else { return };
                if let Some(w) = at(0).filter(|v| *v > 0.) {
                    self.run("table.columnWidth", json!({"col": column, "width": w * CM}), cx);
                }
                if let Some(h) = at(1).filter(|v| *v > 0.) {
                    self.run("table.rowHeight", json!({"row": row, "height": h * CM}), cx);
                }
            }
            Asked::ChartTitle => {
                self.run("chart.options", json!({"title": if one.is_empty() { Value::Null } else { json!(one) }}), cx);
            }
            Asked::ChartData(_) => {
                let names = if one.is_empty() { Vec::new() } else { asking::named(&one) };
                let rows: Vec<Value> = typed[1..].iter().filter_map(|t| asking::series(t)).collect();
                // What was not touched is not written again.
                let same = self.chart_here().is_some_and(|c| c.categories == names && c.series.len() == rows.len() && c.series.iter().zip(&rows).all(|(s, r)| r["name"] == json!(s.name) && r["values"] == json!(s.values)));
                if !rows.is_empty() && !same {
                    self.run("chart.data", json!({"categories": names, "series": rows}), cx);
                }
            }
        }
    }
}

impl Ribbon for DeckPane {
    type Page = Tab;
    const PAGES: &'static [(Tab, &'static str, &'static str)] = &[
        (Tab::Home, "icons/pencil.svg", phrase("Home")),
        (Tab::Insert, "icons/insert.svg", phrase("Insert")),
        (Tab::Design, "icons/palette.svg", phrase("Design")),
        (Tab::Motion, "icons/sparkles.svg", phrase("Motion")),
        (Tab::Show, "icons/play.svg", phrase("Slide Show")),
        (Tab::Review, "icons/message.svg", phrase("Review")),
        (Tab::View, "icons/eye.svg", phrase("View")),
    ];
    const OWN: Tab = Tab::Here;
    const THINGS: &'static [&'static str] = &[phrase("Shape"), phrase("Picture"), phrase("Table"), phrase("Chart")];
    const MORE: &'static str = "deck-more";

    fn kept(&self) -> &KeptPages<Tab> {
        &self.pages
    }
    fn kept_mut(&mut self) -> &mut KeptPages<Tab> {
        &mut self.pages
    }
    fn thing(&self) -> Option<(&'static str, &'static str)> {
        Some(match self.here()? {
            Here::Shape => ("icons/shapes.svg", phrase("Shape")),
            Here::Picture => ("icons/photo.svg", phrase("Picture")),
            Here::Table => ("icons/insert-table.svg", phrase("Table")),
            Here::Chart => ("icons/chart-pie.svg", phrase("Chart")),
        })
    }
    fn sets(&self, page: Tab) -> Vec<Set<Self>> {
        match page {
            Tab::Home => and(self.home(), self.home_more()),
            Tab::Insert => and(self.insert_page(), self.insert_more()),
            Tab::Design => and(self.design_page(), self.design_more()),
            Tab::Motion => self.motion_page(),
            Tab::Show => self.show_page(),
            Tab::Review => self.review_page(),
            Tab::View => self.view_page(),
            Tab::Here => match self.here() {
                Some(Here::Shape) => self.shape_page(),
                Some(Here::Picture) => self.picture_page(),
                Some(Here::Table) => self.table_page(),
                Some(Here::Chart) => self.chart_page(),
                None => Vec::new(),
            },
        }
    }
    fn history(&self) -> Set<Self> {
        let (undo, redo) = self.state().map_or((false, false), |d| (!d.history.undo.is_empty(), !d.history.redo.is_empty()));
        set(Hue::Plain, vec![does("deck-undo", "icons/arrow-back-up.svg", phrase("Undo (⌘Z)"), "edit.undo", json!({})).live(undo), does("deck-redo", "icons/arrow-forward-up.svg", phrase("Redo (⌘⇧Z)"), "edit.redo", json!({})).live(redo)])
    }
    fn anchors(&self) -> &crate::widgets::Anchors {
        &self.anchors
    }
    fn writes(&self) -> bool {
        true
    }
    fn ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_picker(window, cx);
        self.take_side(Side::Stage, window, cx);
    }
    fn command(&mut self, cmd: &str, with: Value, cx: &mut Context<Self>) {
        match cmd {
            "format.bold" => self.toggle("format.bold", cx),
            "format.italic" => self.toggle("format.italic", cx),
            "format.underline" => self.toggle("format.underline", cx),
            "format.strikethrough" => self.toggle("format.strikethrough", cx),
            "design.fonts" => self.redress(cmd, with, cx),
            "ground.all" => self.ground_all(cx),
            _ => {
                if let Some(done) = self.on_cells(cmd, cx) {
                    if !done {
                        cx.emit(DeckEvent::Said(t("This could not be done.").into()));
                    }
                    return;
                }
                if !self.run(cmd, with, cx) && cmd.starts_with("table.") {
                    cx.emit(DeckEvent::Said(t("This could not be done.").into()));
                }
                if cmd.starts_with("slide.") {
                    self.list_in_view();
                }
            }
        }
    }
    fn drop_menu(&mut self, id: &'static str, under: Bounds<Pixels>, rows: Vec<Entry>, cx: &mut Context<Self>) {
        self.menus.show_under(id, under, rows);
        cx.notify();
    }
}

impl DeckPane {
    /// A set of colors chosen for the whole deck.
    pub(super) fn take_scheme(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some((_, all)) = COLORS.iter().find(|(n, _)| *n == name) else { return };
        let colors: serde_json::Map<String, Value> = SLOTS.iter().zip(all).map(|(s, c)| (s.to_string(), json!(format!("#{c}")))).collect();
        self.run("design.colors", json!({ "colors": colors }), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{row_of, way, COMES, GOES, MOVES, STRESSES};
    use crate::asking::{named, quoted, series};
    use deckcraft_model::anim::{animation_info, AnimClass, TRANSITIONS};
    use serde_json::json;

    #[test]
    fn every_motion_offered_is_one_the_engine_has() {
        for (id, _) in MOVES {
            assert!(TRANSITIONS.iter().any(|i| i.0 == id), "{id}");
        }
        for (list, class) in [(&COMES[..], AnimClass::Entrance), (&STRESSES[..], AnimClass::Emphasis), (&GOES[..], AnimClass::Exit)] {
            for (id, _) in list {
                assert!(animation_info(id, class).is_some_and(|a| a.0 == *id && a.2 == class), "{id}");
            }
        }
    }

    #[test]
    fn a_charts_data_reads_back_as_it_was() {
        for names in [vec!["Harbor", "Other, mixed", "a \"b\"; c", " d"], vec!["Q1", "Q2"], vec![""]] {
            let field = names.iter().map(|n| quoted(n)).collect::<Vec<_>>().join(", ");
            assert_eq!(named(field.trim()), names, "{field}");
        }
        let s = deckcraft_model::chart::Series { name: "Share".into(), values: vec![Some(0.38125), None, Some(0.0047), Some(-12000000.)], ..Default::default() };
        assert_eq!(series(&row_of(&s)), Some(json!({"name": "Share", "values": s.values})));
    }

    #[test]
    fn a_push_is_named_by_where_it_comes_from() {
        assert_eq!(way("u", true), way("b", false));
        assert_eq!(way("l", true), way("r", false));
        assert_eq!(way("nothing", true), None);
    }

    #[test]
    fn a_row_of_a_chart_is_read_as_it_is_said() {
        assert_eq!(series("Sales 2: 1, 2.5, , 4"), Some(json!({"name": "Sales 2", "values": [1.0, 2.5, null, 4.0]})));
        assert_eq!(series("3, 4"), Some(json!({"name": "", "values": [3.0, 4.0]})));
        assert_eq!(series("  "), None);
    }

    #[test]
    fn every_command_named_is_one_of_the_engines() {
        let mut s = deckcraft_engine::Session::with_new();
        let mut seen = 0;
        for src in [include_str!("tools.rs"), include_str!("strip.rs"), include_str!("more.rs"), include_str!("place.rs"), include_str!("../deck.rs")] {
            for word in src.split("#[cfg(test)]").next().unwrap().split('"') {
                let Some((of, name)) = word.split_once('.') else { continue };
                let one = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphabetic());
                if one(of) && one(name) && !["svg", "pptx"].contains(&name) && word != "ground.all" {
                    let said = s.execute(word, &serde_json::json!({})).err().map(|e| e.to_string()).unwrap_or_default();
                    assert!(!said.to_lowercase().contains("unknown command"), "{word}: {said}");
                    seen += 1;
                }
            }
        }
        let none = s.execute("no.such", &serde_json::json!({})).unwrap_err().to_string().to_lowercase();
        assert!(none.contains("unknown command") && seen > 90, "{none}, {seen}");
    }

    /// A deck with one of everything that has a page of tools, written to
    /// the path in `FILE_VIEW_DECK`, to be looked at in a window.
    #[test]
    fn a_deck_to_look_at() {
        use serde_json::json;
        let Some(to) = std::env::var_os("FILE_VIEW_DECK") else { return };
        let mut s = deckcraft_engine::Session::with_new();
        let mut run = |id: &str, p: serde_json::Value| s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
        run("slide.new", json!({}));
        run("shape.insert", json!({"preset": "roundRect", "rect": [60, 60, 200, 110]}));
        run("insert.picture", json!({"data": deckcraft_engine::cmd::base64_encode(include_bytes!("../../tests/files/picture.png")), "rect": [330, 50, 130, 130]}));
        run("insert.table", json!({"rows": 3, "cols": 3, "rect": [60, 220, 340, 120]}));
        run("insert.chart", json!({"type": "column", "rect": [480, 200, 360, 240]}));
        run("edit.deselect", json!({}));
        std::fs::write(to, deckcraft_pptx::export(&s.doc().unwrap().doc).unwrap()).unwrap();
    }
}
