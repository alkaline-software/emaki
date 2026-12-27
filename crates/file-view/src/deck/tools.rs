//! What a deck's tools are, page by page: the words, what is put in, the
//! deck's look, what moves, the show, and what is done to the thing chosen.
//! Drawn by `ribbon.rs`, as Word's and Excel's are. Every command offered
//! is in `keep.rs`'s test of what a save keeps.

use deckcraft_engine::ToolKind;
use deckcraft_model::anim::{animation_info, AnimClass, AnimStart, TRANSITIONS};
use deckcraft_model::resolve::Ctx;
use deckcraft_model::text::{Align, Anchor};

use super::strip::Look;
use super::*;
use crate::asking::{self, number, Asks, Dress};
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as Cell2, Cells, Face as Drawn, Lit};
use crate::ribbon::{call, does, menu, named, row, row_on, set, Do, Face, Hue, Kept as KeptPages, Ribbon, Set, Tool};

/// A page of the tools. The last is the thing's that is chosen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    Insert,
    Draw,
    Design,
    Transitions,
    Animations,
    Show,
    Record,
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
    Graphic,
    Equation,
    Diagram,
    Model,
    /// Ink, a file of another program, a zoom.
    Object,
    /// Video or sound.
    Clip,
    /// Nothing, in a layout of a master.
    Master,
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
    /// The words along the chart's axes.
    ChartAxes,
    /// The chart's names and numbers, with this many rows of them.
    ChartData(usize),
    /// The room between a shape's edge and its words.
    Air,
    /// The number a list begins at.
    From,
    Paper,
    Comment,
    /// An answer to the nth thing said of the slide.
    Reply(usize),
    Angle,
    Cell,
    /// Where a clip begins and ends, and how long it comes and goes.
    Trim,
    Fade,
    /// The slides a show is of, by their numbers, and one of the deck's own shows, or a new one.
    Range,
    Show(Option<usize>),
    /// The name of a section, or of a new one.
    Section(Option<usize>),
    LayoutName,
}

/// The cards another animation is chosen from, and what each has.
pub(super) const ADDS: [(&str, AnimClass); 4] = [("deck-add-comes", AnimClass::Entrance), ("deck-add-stress", AnimClass::Emphasis), ("deck-add-goes", AnimClass::Exit), ("deck-add-path", AnimClass::Path)];

const CM: f64 = 28.346_457;

/// Office's sets of colors, by its own names for them: the two darks and
/// lights, the six accents, a link and one followed.
const COLORS: [(&str, [&str; 12]); 20] = [
    (phrase("Office|colors"), ["000000", "FFFFFF", "0E2841", "E8E8E8", "156082", "E97132", "196B24", "0F9ED5", "A02B93", "4EA72E", "467886", "96607D"]),
    (phrase("Office 2013 - 2022|colors"), ["000000", "FFFFFF", "44546A", "E7E6E6", "4472C4", "ED7D31", "A5A5A5", "FFC000", "5B9BD5", "70AD47", "0563C1", "954F72"]),
    (phrase("Grayscale|colors"), ["000000", "FFFFFF", "000000", "F8F8F8", "DDDDDD", "B2B2B2", "969696", "808080", "5F5F5F", "4D4D4D", "5F5F5F", "919191"]),
    (phrase("Blue Warm|colors"), ["000000", "FFFFFF", "242852", "ACCBF9", "4A66AC", "629DD1", "297FD5", "7F8FA9", "5AA2AE", "9D90A0", "9454C3", "3EBBF0"]),
    (phrase("Blue|colors"), ["000000", "FFFFFF", "17406D", "DBEFF9", "0F6FC6", "009DD9", "0BD0D9", "10CF9B", "7CCA62", "A5C249", "F49100", "85DFD0"]),
    (phrase("Blue II|colors"), ["000000", "FFFFFF", "335B74", "DFE3E5", "1CADE4", "2683C6", "27CED7", "42BA97", "3E8853", "62A39F", "6EAC1C", "B26B02"]),
    (phrase("Blue Green|colors"), ["000000", "FFFFFF", "373545", "CEDBE6", "3494BA", "58B6C0", "75BDA7", "7A8C8E", "84ACB6", "2683C6", "6B9F25", "9F6715"]),
    (phrase("Green|colors"), ["000000", "FFFFFF", "455F51", "E3DED1", "549E39", "8AB833", "C0CF3A", "029676", "4AB5C4", "0989B1", "6B9F25", "BA6906"]),
    (phrase("Green Yellow|colors"), ["000000", "FFFFFF", "455F51", "E2DFCC", "99CB38", "63A537", "37A76F", "44C1A3", "4EB3CF", "51C3F9", "EE7B08", "977B2D"]),
    (phrase("Yellow|colors"), ["000000", "FFFFFF", "39302A", "E5DEDB", "FFCA08", "F8931D", "CE8D3E", "EC7016", "E64823", "9C6A6A", "2998E3", "7F723D"]),
    (phrase("Orange|colors"), ["000000", "FFFFFF", "637052", "CCDDEA", "E48312", "BD582C", "865640", "9B8357", "C2BC80", "94A088", "2998E3", "8C8C8C"]),
    (phrase("Orange Red|colors"), ["000000", "FFFFFF", "696464", "E9E5DC", "D34817", "9B2D1F", "A28E6A", "956251", "918485", "855D5D", "CC9900", "96A9A9"]),
    (phrase("Red|colors"), ["000000", "FFFFFF", "323232", "E5C243", "A5300F", "D55816", "E19825", "B19C7D", "7F5F52", "B27D49", "6B9F25", "B26B02"]),
    (phrase("Red Violet|colors"), ["000000", "FFFFFF", "454551", "D8D9DC", "E32D91", "C830CC", "4EA6DC", "4775E7", "8971E1", "D54773", "6B9F25", "8C8C8C"]),
    (phrase("Violet|colors"), ["000000", "FFFFFF", "373545", "DCD8DC", "AD84C6", "8784C7", "5D739A", "6997AF", "84ACB6", "6F8183", "69A020", "8C8C8C"]),
    (phrase("Violet II|colors"), ["000000", "FFFFFF", "632E62", "EAE5EB", "92278F", "9B57D3", "755DD9", "665EB8", "45A5ED", "5982DB", "0066FF", "666699"]),
    (phrase("Median|colors"), ["000000", "FFFFFF", "775F55", "EBDDC3", "94B6D2", "DD8047", "A5AB81", "D8B25C", "7BA79D", "968C8C", "F7B615", "704404"]),
    (phrase("Paper|colors"), ["000000", "FFFFFF", "444D26", "FEFAC9", "A5B592", "F3A447", "E7BC29", "D092A7", "9C85C0", "809EC2", "8E58B6", "7F6F6F"]),
    (phrase("Slipstream|colors"), ["000000", "FFFFFF", "212745", "B4DCFA", "4E67C8", "5ECCF3", "A7EA52", "5DCEAF", "FF8021", "F14124", "56C7AA", "59A8D1"]),
    (phrase("Aspect|colors"), ["000000", "FFFFFF", "323232", "E3DED1", "F07F09", "9F2936", "1B587C", "4E8542", "604878", "C19859", "6B9F25", "B26B02"]),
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

/// The transitions, in the order of PowerPoint's gallery.
pub(super) const MOVES: [(&str, &str); 48] = [
    ("morph", phrase("Morph")),
    ("fade", phrase("Fade")),
    ("push", phrase("Push")),
    ("wipe", phrase("Wipe")),
    ("split", phrase("Split")),
    ("reveal", phrase("Reveal")),
    ("cut", phrase("Cut|transition")),
    ("randomBar", phrase("Random Bars")),
    ("shape", phrase("Shape")),
    ("uncover", phrase("Uncover")),
    ("cover", phrase("Cover")),
    ("flash", phrase("Flash")),
    ("fallOver", phrase("Fall Over")),
    ("drape", phrase("Drape")),
    ("curtains", phrase("Curtains")),
    ("wind", phrase("Wind")),
    ("prestige", phrase("Prestige")),
    ("fracture", phrase("Fracture")),
    ("crush", phrase("Crush")),
    ("peelOff", phrase("Peel Off")),
    ("pageCurlDouble", phrase("Page Curl")),
    ("airplane", phrase("Airplane")),
    ("origami", phrase("Origami")),
    ("dissolve", phrase("Dissolve")),
    ("checker", phrase("Checkerboard")),
    ("blinds", phrase("Blinds")),
    ("clock", phrase("Clock")),
    ("ripple", phrase("Ripple")),
    ("honeycomb", phrase("Honeycomb")),
    ("glitter", phrase("Glitter")),
    ("vortex", phrase("Vortex")),
    ("shred", phrase("Shred")),
    ("switch", phrase("Switch")),
    ("flip", phrase("Flip")),
    ("gallery", phrase("Gallery")),
    ("cube", phrase("Cube")),
    ("doors", phrase("Doors")),
    ("box", phrase("Box")),
    ("comb", phrase("Comb")),
    ("zoom", phrase("Zoom")),
    ("random", phrase("Random")),
    ("pan", phrase("Pan")),
    ("ferris", phrase("Ferris Wheel")),
    ("conveyor", phrase("Conveyor")),
    ("rotate", phrase("Rotate")),
    ("window", phrase("Window|transition")),
    ("orbit", phrase("Orbit")),
    ("flythrough", phrase("Fly Through")),
];

pub(super) const COMES: [(&str, &str); 23] = [
    ("appear", phrase("Appear")),
    ("fade", phrase("Fade")),
    ("fly", phrase("Fly In")),
    ("float", phrase("Float In")),
    ("split", phrase("Split")),
    ("wipe", phrase("Wipe")),
    ("shape", phrase("Shape")),
    ("wheel", phrase("Wheel")),
    ("randomBars", phrase("Random Bars")),
    ("grow", phrase("Grow & Turn")),
    ("zoom", phrase("Zoom")),
    ("swivel", phrase("Swivel")),
    ("bounce", phrase("Bounce")),
    ("blinds", phrase("Blinds")),
    ("box", phrase("Box")),
    ("checkerboard", phrase("Checkerboard")),
    ("diamond", phrase("Diamond")),
    ("dissolve", phrase("Dissolve In")),
    ("peek", phrase("Peek In")),
    ("strips", phrase("Strips")),
    ("expand", phrase("Expand|effect")),
    ("rise", phrase("Rise Up")),
    ("spinner", phrase("Spinner")),
];
pub(super) const STRESSES: [(&str, &str); 13] = [
    ("pulse", phrase("Pulse")),
    ("spin", phrase("Spin")),
    ("growShrink", phrase("Grow/Shrink")),
    ("teeter", phrase("Teeter")),
    ("transparency", phrase("Transparency")),
    ("colorPulse", phrase("Color Pulse")),
    ("darken", phrase("Darken")),
    ("lighten", phrase("Lighten")),
    ("objectColor", phrase("Object Color")),
    ("complementaryColor", phrase("Complementary Color")),
    ("lineColor", phrase("Line Color")),
    ("fillColor", phrase("Fill Color")),
    ("fontColor", phrase("Font Color")),
];
/// Those of them that go to a color of the person's.
pub(super) const INKED: [&str; 4] = ["objectColor", "lineColor", "fillColor", "fontColor"];
pub(super) const GOES: [(&str, &str); 14] = [
    ("disappear", phrase("Disappear")),
    ("fadeOut", phrase("Fade")),
    ("flyOut", phrase("Fly Out")),
    ("floatOut", phrase("Float Out")),
    ("splitOut", phrase("Split")),
    ("wipeOut", phrase("Wipe")),
    ("shapeOut", phrase("Shape")),
    ("wheelOut", phrase("Wheel")),
    ("randomBarsOut", phrase("Random Bars")),
    ("shrinkTurn", phrase("Shrink & Turn")),
    ("zoomOut", phrase("Zoom")),
    ("swivelOut", phrase("Swivel")),
    ("bounceOut", phrase("Bounce")),
    ("dissolveOut", phrase("Dissolve Out")),
];
pub(super) const PATHS: [(&str, &str); 5] = [("lines", phrase("Lines|path")), ("arcs", phrase("Arcs")), ("turns", phrase("Turns")), ("shapes", phrase("Shapes")), ("loops", phrase("Loops"))];

/// What an animation can be, as PowerPoint has its galleries.
pub(super) fn effects_of(class: AnimClass) -> &'static [(&'static str, &'static str)] {
    match class {
        AnimClass::Emphasis => &STRESSES,
        AnimClass::Exit => &GOES,
        AnimClass::Path => &PATHS,
        _ => &COMES,
    }
}

/// The way something comes, of a transition: its letter is the way the
/// slide goes, as the file has it.
fn way(option: &str, slide: bool) -> Option<&'static str> {
    let option = match (slide, option) {
        (true, "l") => "r",
        (true, "r") => "l",
        (true, "u") => "b",
        (true, "d") => "t",
        // The way it goes, as the file has it: from the other corner.
        (true, "lu") => "rb",
        (true, "ru") => "lb",
        (true, "ld") => "rt",
        (true, "rd") => "lt",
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
        "horzIn" => t("Horizontal In"),
        "horzOut" => t("Horizontal Out"),
        "vertIn" => t("Vertical In"),
        "vertOut" => t("Vertical Out"),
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
        "up" => t("Upward"),
        "down" => t("Downward"),
        "left" => t("Left"),
        "right" => t("Right"),
        "circle" | "circleIn" if !slide || option == "circle" => t("Circle"),
        "diamond" => t("Diamond"),
        "plus" => t("Plus"),
        "circleOut" => t("Circle, Out"),
        "boxIn" => t("Box"),
        "boxOut" => t("Box, Out"),
        "diamondIn" => t("Diamond"),
        "diamondOut" => t("Diamond, Out"),
        "plusIn" => t("Plus"),
        "plusOut" => t("Plus, Out"),
        "hexagon" => t("Hexagon"),
        "triangle" => t("Triangle"),
        "square" => t("Square|shape"),
        "trapezoid" => t("Trapezoid"),
        "octagon" => t("Octagon"),
        "parallelogram" => t("Parallelogram"),
        "pentagon" => t("Pentagon"),
        "smoothlyLeft" => t("Smoothly From Left"),
        "smoothlyRight" => t("Smoothly From Right"),
        "blackLeft" => t("Through Black From Left"),
        "blackRight" => t("Through Black From Right"),
        "center" => t("From Center"),
        "wedge" => t("Wedge"),
        "strips" => t("Strips"),
        "particles" => t("Particles"),
        "inBounce" => t("In with Bounce"),
        "outBounce" => t("Out with Bounce"),
        "1" => t("1 Spoke"),
        "2" => t("2 Spokes"),
        "3" => t("3 Spokes"),
        "4" => t("4 Spokes"),
        "8" => t("8 Spokes"),
        "across" => t("Across"),
        "lu" => t("Left Up"),
        "ru" => t("Right Up"),
        "ld" => t("Left Down"),
        "rd" => t("Right Down"),
        _ => return None,
    })
}

/// The ways a transition can go, or an animation of a kind, those there is a
/// word for and the file keeps.
pub(super) fn ways(id: &str, class: Option<AnimClass>) -> Vec<(&'static str, &'static str)> {
    let all: &'static [&'static str] = match class {
        Some(class) => animation_info(id, class).map_or(&[], |i| i.5),
        None => TRANSITIONS.iter().find(|i| i.0 == id).map_or(&[], |i| i.4),
    };
    // Said of these, the file has another transition, or is read back without it.
    let kept = |o: &str| !matches!((id, o), ("shape", "in" | "out") if class.is_none()) && !matches!((id, o), ("growShrink", "horz" | "vert")) && !(class.is_none() && id == "wipe" && o.len() == 2);
    all.iter().filter(|o| kept(o)).filter_map(|o| Some((*o, way(o, class.is_none())?))).collect()
}

/// Seconds as a menu says them.
pub(super) fn secs(ms: u32) -> String {
    tf("{n} s", &[("n", &((ms as f64 / 10.).round() / 100.))])
}

fn neat(v: f64) -> String {
    format!("{}", (v * 100.).round() / 100.)
}

/// A chart's numbers with its series and its categories in each other's
/// places. None where there is a name too few for it, or the numbers are not
/// a table's.
fn turned_data(c: &deckcraft_model::chart::Chart) -> Option<Value> {
    if c.categories.is_empty() || c.series.is_empty() || c.kind == deckcraft_model::chart::ChartType::Scatter || c.series.iter().any(|s| s.values.len() > c.categories.len()) {
        return None;
    }
    let series: Vec<Value> = c.categories.iter().enumerate().map(|(n, name)| json!({"name": name, "values": c.series.iter().map(|s| s.values.get(n).copied().flatten()).collect::<Vec<_>>()})).collect();
    Some(json!({"categories": c.series.iter().map(|s| s.name.clone()).collect::<Vec<_>>(), "series": series}))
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
        let Some(shape) = self.thing_shape() else { return self.mastering().then_some(Here::Master) };
        if let Some(here) = self.thing_here() {
            return Some(here);
        }
        if self.is_ink(shape) {
            return Some(Here::Object);
        }
        Some(match &shape.kind {
            ShapeKind::Table(_) => Here::Table,
            ShapeKind::Chart(_) => Here::Chart,
            ShapeKind::Picture { .. } => Here::Picture,
            ShapeKind::Media(_) => Here::Clip,
            ShapeKind::Opaque { .. } => Here::Object,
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
            let stays = self.pages.on == Tab::Animations;
            let turns = here.map(|h| !stays && matches!(h, Here::Picture | Here::Chart | Here::Clip | Here::Master | Here::Graphic | Here::Equation | Here::Diagram | Here::Model | Here::Object));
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
        let held = &self.session.tool.kind;
        let size = match look.size {
            Some(s) if words => format!("{}", (s * 10.).round() / 10.),
            _ => "–".into(),
        };
        let font = look.font.clone().filter(|_| words).unwrap_or_else(|| "–".into());
        let align = look.align.filter(|_| words);
        let lines = |n: f64| row_on("format.lineSpacing", json!({"lines": n}), "icons/line-height.svg", neat(n), look.lines == Some(n));
        vec![
            set(Hue::Put, vec![
                does("deck-new", "icons/slide-plus.svg", phrase("New Slide"), "slide.new", json!({})).kinds("deck-new-kinds", phrase("Slide Layout"), Do::Call(Self::drop_new)),
                call("deck-layout", "icons/layout-dashboard.svg", phrase("Layout"), Self::drop_layouts).live(any),
                self.section_tool(),
            ]),
            set(Hue::Text, vec![
                call("deck-font", "icons/typography.svg", phrase("Font"), Self::drop_fonts).face(Face::Words(font, 104.)).live(words),
                call("deck-size", "icons/a-large-small.svg", phrase("Font Size"), Self::drop_sizes).face(Face::Words(size, 56.)).live(words),
            ]),
            set(Hue::Text, vec![
                does("deck-bold", "icons/bold.svg", phrase("Bold (⌘B)"), "format.bold", json!({})).part(look.bold).live(words),
                does("deck-italic", "icons/italic.svg", phrase("Italic (⌘I)"), "format.italic", json!({})).part(look.italic).live(words),
                does("deck-underline", "icons/underline.svg", phrase("Underline (⌘U)"), "format.underline", json!({})).part(look.underline).live(words),
                call("deck-color", "icons/text-color.svg", phrase("Font Color"), |this: &mut Self, w, cx| this.drop_colors("deck-color", w, cx)).face(Face::Color(look.color.filter(|_| words).map(strip::hsla))).live(words),
                call("deck-marker", "icons/highlight.svg", phrase("Text Highlight Color"), |this: &mut Self, w, cx| this.drop_colors("deck-marker", w, cx)).face(Face::Color(look.marker.filter(|_| words).map(strip::hsla))).live(words),
            ]),
            set(Hue::Lay, vec![
                does("deck-left", "icons/align-left.svg", phrase("Align Left (⌘L)"), "format.alignLeft", json!({})).lit(align == Some(Align::Left)).live(words),
                does("deck-center", "icons/align-center.svg", phrase("Center (⌘E)"), "format.alignCenter", json!({})).lit(align == Some(Align::Center)).live(words),
                does("deck-right", "icons/align-right.svg", phrase("Align Right (⌘R)"), "format.alignRight", json!({})).lit(align == Some(Align::Right)).live(words),
                does("deck-justify", "icons/align-justified.svg", phrase("Justify"), "format.justify", json!({})).lit(align == Some(Align::Justify)).live(words),
                menu("deck-spacing", "icons/line-height.svg", phrase("Line Spacing"), [1., 1.15, 1.5, 2., 2.5, 3.].into_iter().map(lines).chain([Entry::Rule, Entry::choice("ask:paragraph", "icons/paragraph.svg", t("Paragraph…"))]).collect()).live(words),
            ]),
            set(Hue::Lay, vec![
                does("deck-bullets", "icons/list-bullets.svg", phrase("Bullets"), "format.bullets", json!({"on": look.bullets != Lit::On})).part(look.bullets).live(words).kinds("deck-bullet-kinds", phrase("Bullet Library"), Do::Call(Self::drop_bullets)),
                does("deck-numbers", "icons/list-numbers.svg", phrase("Numbering"), "format.numbering", json!({"on": look.numbers != Lit::On})).part(look.numbers).live(words).kinds("deck-number-kinds", phrase("Numbering Library"), Do::Call(Self::drop_numbers)),
                does("deck-outdent", "icons/indent-decrease.svg", phrase("Decrease Indent"), "format.outdent", json!({})).live(words),
                does("deck-indent", "icons/indent-increase.svg", phrase("Increase Indent"), "format.indent", json!({})).live(words),
            ]),
            set(Hue::Put, vec![
                call("deck-home-picture", "icons/photo.svg", phrase("Insert Picture…"), |this: &mut Self, _, cx| this.ask_picture(cx)).live(any),
                call("deck-home-shape", "icons/shapes.svg", phrase("Shapes"), |this: &mut Self, w, cx| {
                    this.stand_in("deck-shape", "deck-home-shape");
                    this.drop_shapes(w, cx)
                })
                .lit(matches!(held, ToolKind::Shape { .. }))
                .live(any),
                call("deck-home-text", "icons/square-letter-a.svg", phrase("Text Box"), Self::hold_text).lit(*held == ToolKind::TextBox).live(any),
            ]),
        ]
    }

    fn hold_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = if self.session.tool.kind == ToolKind::TextBox { ToolKind::Select } else { ToolKind::TextBox };
        self.hold(next, window, cx);
    }

    /// What `card` drops comes from under `tool`: one card, of two pages.
    pub(super) fn stand_in(&self, card: &'static str, tool: &'static str) {
        crate::office_ui::under_more(&self.anchors, card, tool);
    }

    fn insert_page(&self) -> Vec<Set<Self>> {
        use deckcraft_model::PhType;
        let any = self.slide_now().is_some();
        let words = self.writing().is_some();
        let held = &self.session.tool.kind;
        vec![
            named(Hue::Put, vec![
                call("deck-table", "icons/insert-table.svg", phrase("Insert Table"), |this: &mut Self, w, cx| this.drop("deck-table", Card::Table(7, 9), w, cx)).short(phrase("Table")).live(any),
                call("deck-picture", "icons/photo.svg", phrase("Insert Picture…"), |this: &mut Self, _, cx| this.ask_picture(cx)).short(phrase("Picture")).live(any).kinds("deck-picture-kinds", phrase("Insert Picture From"), Do::Menu(crate::parts::screen::rows())),
                call("deck-shape", "icons/shapes.svg", phrase("Shapes"), Self::drop_shapes).lit(matches!(held, ToolKind::Shape { .. })).live(any),
                    call(
                    "deck-smart", crate::parts::diagram::INSERT.0, crate::parts::diagram::INSERT.1, |this: &mut Self, w, cx| this.drop_layouts_of("deck-smart", false, w, cx))
                .live(any),
                menu("deck-chart", "icons/chart-pie.svg", phrase("Insert Chart"), CHARTS.iter().map(|(kind, icon, words)| row("insert.chart", json!({"type": kind}), icon, t(words))).collect()).short(phrase("Chart")).live(any),
                    call("deck-icons", crate::parts::icons::INSERT.0, crate::parts::icons::INSERT.1, Self::drop_icons).live(any),
                    call("deck-model", crate::parts::model3d::INSERT.0, crate::parts::model3d::INSERT.1, |this: &mut Self, _, cx| this.ask_model(cx)).live(any),
            ]),
            named(Hue::Text, vec![
                call("deck-text", "icons/square-letter-a.svg", phrase("Text Box"), Self::hold_text).lit(*held == ToolKind::TextBox).live(any),
                call("deck-word-art", "icons/letter-a.svg", phrase("WordArt"), Self::drop_art).live(any),
                call("deck-symbol", "icons/omega.svg", phrase("Symbol"), Self::drop_symbols).live(words),
                    call("deck-equation", crate::parts::equation::INSERT.0, crate::parts::equation::INSERT.1, Self::equation_new).live(any),
            ]),
            named(Hue::Plain, vec![
                call("deck-link", "icons/link.svg", phrase("Link (⌘K)"), |this: &mut Self, w, cx| this.ask(Asked::Link, "deck-link", w, cx)).short(phrase("Link")).live(self.thing_shape().is_some()).kinds("deck-link-slide", phrase("Link to a Slide"), Do::Call(Self::drop_slides)),
                menu("deck-action", "icons/hand-finger.svg", phrase("Action Button"), {
                    let mut rows: Vec<Entry> = more::ACTIONS.iter().map(|(kind, icon, words)| row("insert.actionButton", json!({ "kind": kind }), icon, t(words))).collect();
                    if self.thing_shape().is_some() && !self.mastering() {
                        rows.extend([Entry::Rule, Entry::choice("go:act-click", "icons/hand-finger.svg", t("On Mouse Click…")), Entry::choice("go:act-over", "icons/crosshair.svg", t("On Mouse Over…"))]);
                    }
                    rows
                }).live(any),
                call("deck-insert-comment", "icons/message-plus.svg", phrase("New Comment"), |this: &mut Self, w, cx| this.ask(Asked::Comment, "deck-insert-comment", w, cx)).short(phrase("Comment")).live(any),
                call("deck-zoom-to", "icons/zoom-in-area.svg", phrase("Slide Zoom"), Self::drop_zooms).short(phrase("Zoom|slide")).live(any && !self.mastering()),
            ]),
            named(Hue::Data, vec![
                call("deck-foot", "icons/panel-bottom.svg", phrase("Footer"), |this: &mut Self, w, cx| this.ask(Asked::Footer, "deck-foot", w, cx)).lit(self.has_foot(PhType::Footer)).live(any),
                // Among words it is put where the caret is, and else at the foot of the slides, as PowerPoint asks.
                if words {
                    menu("deck-date", "icons/calendar.svg", phrase("Date & Time"), Self::day_rows())
                } else {
                    does("deck-date", "icons/calendar.svg", phrase("Date & Time"), "design.headerFooter", json!({"date": !self.has_foot(PhType::Date)})).lit(self.has_foot(PhType::Date)).live(any)
                },
                if words {
                    does("deck-number", "icons/number-123.svg", phrase("Slide Number"), "insert.slideNumber", json!({}))
                } else {
                    does("deck-number", "icons/number-123.svg", phrase("Slide Number"), "design.headerFooter", json!({"slideNumber": !self.has_foot(PhType::SlideNum)})).lit(self.has_foot(PhType::SlideNum)).live(any)
                },
                call("deck-object", "icons/app-window.svg", phrase("Object"), |this: &mut Self, _, cx| this.ask_object(cx)).live(any),
            ]),
            named(Hue::Look, vec![
                call("deck-video", "icons/video.svg", phrase("Video from File…"), |this: &mut Self, _, cx| this.ask_clip(true, cx)).short(phrase("Video")).live(any),
                call("deck-audio", "icons/music.svg", phrase("Audio from File…"), |this: &mut Self, _, cx| this.ask_clip(false, cx)).short(phrase("Audio")).live(any),
            ]),
        ]
    }

    /// Whether the slide has a number, a date or a footer in its place.
    fn has_foot(&self, kind: deckcraft_model::PhType) -> bool {
        self.slide_now().is_some_and(|s| s.shapes.iter().any(|x| x.ph_type() == Some(kind)))
    }

    fn design_page(&self) -> Vec<Set<Self>> {
        if self.slide_now().is_none() {
            return Vec::new();
        }
        let size = self.deck().map(|d| d.slide_size).unwrap_or_default();
        let is = |w: f64, h: f64| (size.width / size.height.max(1.) - w / h).abs() < 0.01;
        let shape = |preset: &str, words: &str, on: bool| row_on("design.slideSize", json!({ "preset": preset }), "icons/artboard.svg", words.to_string(), on);
        let (long, short) = (size.width.max(size.height), size.width.min(size.height));
        let turned = |wide: bool, icon: &'static str, words: &'static str| {
            let (w, h) = if wide { (long, short) } else { (short, long) };
            row_on("design.slideSize", json!({"w": w, "h": h}), icon, t(words), long > short && (size.width > size.height) == wide)
        };
        let fonts = self.deck().and_then(|d| d.masters.first()).map(|m| (m.theme.fonts.major.latin.clone(), m.theme.fonts.minor.latin.clone())).unwrap_or_default();
        vec![
            named(Hue::Look, vec![
                call("deck-theme", "icons/palette.svg", phrase("Theme"), Self::drop_themes),
                call("deck-scheme", "icons/color-swatch.svg", phrase("Theme Colors"), Self::drop_schemes),
                menu(
                    "deck-faces",
                    "icons/typography.svg",
                    phrase("Theme Fonts"),
                    FACES.iter().map(|(a, b)| row_on("design.fonts", json!({"major": a, "minor": b}), "icons/typography.svg", if a == b { a.to_string() } else { format!("{a} / {b}") }, fonts == (a.to_string(), b.to_string()))).collect(),
                ),
                call("deck-variants", "icons/swatch-book.svg", phrase("Variants"), Self::drop_variants).live(self.slide_now().is_some()),
            ]),
            named(Hue::Put, vec![
                menu(
                    "deck-paper",
                    "icons/dimensions.svg",
                    phrase("Slide Size"),
                    vec![
                        shape("Widescreen (16:9)", "16:9", is(16., 9.)),
                        shape("Standard (4:3)", "4:3", is(4., 3.)),
                        shape("On-screen Show (16:10)", "16:10", is(16., 10.)),
                        shape("A4", "A4", is(780., 540.)),
                        shape("Square", "1:1", is(1., 1.)),
                        Entry::Rule,
                        turned(false, "icons/rectangle-vertical.svg", phrase("Portrait")),
                        turned(true, "icons/rectangle.svg", phrase("Landscape")),
                        Entry::Rule,
                        Entry::choice("ask:paper", "icons/dimensions.svg", t("Custom…")),
                    ],
                ),
                call("deck-ground", "icons/background.svg", phrase("Format Background"), |this: &mut Self, w, cx| this.drop_colors("deck-ground", w, cx)),
                call("deck-grounds", "icons/contrast-2.svg", phrase("Background Styles"), Self::drop_grounds).live(self.slide_now().is_some()),
            ]),
        ]
    }

    /// The last effect the thing chosen has, and its place in the slide's
    /// order of them.
    pub(super) fn moving(&self) -> Option<(usize, &deckcraft_model::anim::Animation)> {
        let id = self.thing_shape()?.id;
        let all = &self.slide_now()?.animations;
        // The one chosen in the pane, of several one thing has.
        let own = self.move_at.and_then(|n| Some((n, all.get(n)?))).filter(|(_, a)| a.shape == id);
        own.or_else(|| all.iter().enumerate().rfind(|(_, a)| a.shape == id))
    }

    fn transitions_page(&self) -> Vec<Set<Self>> {
        let Some(slide) = self.slide_now() else { return Vec::new() };
        let turn = slide.transition.as_ref().filter(|t| t.kind != "none");
        let kind = turn.map_or("none", |t| t.kind.as_str());
        let name = MOVES.iter().find(|(id, _)| *id == kind).map(|(_, w)| t(w).to_string()).unwrap_or_else(|| t("None").into());
        let ways: Vec<Entry> = turn.map(|now| self::ways(&now.kind, None).into_iter().map(|(o, words)| row_on("transition.options", json!({ "option": o }), "icons/arrow-right.svg", words, now.option == o)).collect()).unwrap_or_default();
        let lasts = turn.map_or(0, |t| t.duration_ms);
        // A press goes on, a time does, or both.
        let (press, after) = slide.transition.as_ref().map_or((true, None), |t| (t.advance_on_click, t.advance_after_ms));
        let mut goes_on = vec![row_on("transition.timing", json!({"onClick": !press}), "icons/hand-finger.svg", t("On Mouse Click"), press), Entry::Rule];
        goes_on.extend([0, 1000, 2000, 3000, 5000, 10000, 30000].map(|ms| {
            let on = after == Some(ms);
            row_on("transition.timing", json!({ "after": if on { Value::Null } else { json!(ms) } }), "icons/stopwatch.svg", tf("After {time}", &[("time", &secs(ms))]), on)
        }));
        vec![
            named(Hue::Look, vec![
                call("deck-turn", "icons/movie.svg", phrase("Transition"), Self::drop_moves).face(Face::Words(name, 124.)),
                menu("deck-turn-way", "icons/arrow-right.svg", phrase("Effect Options"), ways.clone()).live(!ways.is_empty()),
                menu("deck-turn-time", "icons/stopwatch.svg", phrase("Duration"), [300, 500, 700, 1000, 1500, 2000, 3000].map(|ms| row_on("transition.timing", json!({ "duration": ms }), "icons/stopwatch.svg", secs(ms), lasts == ms)).into()).live(turn.is_some()),
                menu("deck-turn-sound", "icons/volume.svg", phrase("Sound"), self.sound_rows()).lit(slide.transition.as_ref().is_some_and(|t| t.sound.is_some() || t.sound_stop)),
            ]),
            named(Hue::Lay, vec![
                menu("deck-turn-on", "icons/hand-finger.svg", phrase("Advance Slide"), goes_on),
                does("deck-turn-all", "icons/copy-plus.svg", phrase("Apply to All"), "transition.applyAll", json!({})),
                call("deck-turn-see", "icons/play-circle.svg", phrase("Preview"), |this: &mut Self, _, cx| this.preview(true, cx)).lit(self.preview.is_some()).live(turn.is_some()),
            ]),
        ]
    }

    fn animations_page(&self) -> Vec<Set<Self>> {
        let Some(slide) = self.slide_now() else { return Vec::new() };
        let chosen = self.thing_shape().is_some();
        let has = self.moving();
        let is = |class: AnimClass| has.is_some_and(|(_, a)| a.class == class);
        let own: Vec<Entry> = has.map(|(at, a)| self::ways(&a.effect, Some(a.class)).into_iter().enumerate().map(|(n, (o, words))| row_on("animation.options", json!({"option": o, "index": at}), "icons/arrow-right.svg", words, a.option == o || (n == 0 && a.option.is_empty()))).collect()).unwrap_or_default();
        let last = slide.animations.len().saturating_sub(1);
        let at = has.map(|(at, _)| at);
        let start = |key: &str, icon: &'static str, words: &'static str, is: AnimStart| row_on("animation.timing", json!({"start": key, "index": at}), icon, t(words), has.is_some_and(|(_, a)| a.start == is));
        let mut ways = own;
        if let Some((at, a)) = has.filter(|_| self.thing_shape().is_some_and(|s| s.text.as_ref().is_some_and(|t| !t.is_empty()))) {
            use deckcraft_model::anim::TextBuild;
            if !ways.is_empty() {
                ways.push(Entry::Rule);
            }
            ways.extend([("asOne", phrase("As One Object"), TextBuild::AsOne), ("byParagraph", phrase("By Paragraph"), TextBuild::ByParagraph)].map(|(key, words, is)| row_on("animation.options", json!({"textBuild": key, "index": at}), "icons/list-details.svg", t(words), a.text_build == is)));
        }
        if has.is_some_and(|(_, a)| INKED.contains(&a.effect.as_str())) {
            ways.push(Entry::choice("go:move-ink", "icons/palette.svg", t("Color")));
        }
        let id = self.thing_shape().map_or(0, |s| s.id.0);
        let mut gone = Vec::new();
        if has.is_some() {
            gone.push(row("animation.remove", json!({ "ids": [id] }), "icons/trash.svg", t("Remove Animation")));
        }
        gone.push(row("animation.clear", json!({}), "icons/eraser.svg", t("Remove All on This Slide")));
        let also = |id: &'static str, icon: &'static str, words: &'static str| Entry::choice(id, icon, t(words));
        vec![
            named(Hue::Look, vec![
                call("deck-comes", "icons/sparkles.svg", phrase("Entrance"), |this: &mut Self, w, cx| this.drop_effects("deck-comes", AnimClass::Entrance, w, cx)).lit(is(AnimClass::Entrance)).live(chosen),
                call("deck-stress", "icons/star.svg", phrase("Emphasis"), |this: &mut Self, w, cx| this.drop_effects("deck-stress", AnimClass::Emphasis, w, cx)).lit(is(AnimClass::Emphasis)).live(chosen),
                call("deck-goes", "icons/eye-off.svg", phrase("Exit"), |this: &mut Self, w, cx| this.drop_effects("deck-goes", AnimClass::Exit, w, cx)).lit(is(AnimClass::Exit)).live(chosen),
                call("deck-path", "icons/route.svg", phrase("Motion Path"), |this: &mut Self, w, cx| this.drop_effects("deck-path", AnimClass::Path, w, cx)).lit(is(AnimClass::Path)).live(chosen),
                menu("deck-anim-way", "icons/arrow-right.svg", phrase("Effect Options"), ways.clone()).live(!ways.is_empty()),
                menu(
                    "deck-anim-also",
                    "icons/plus.svg",
                    phrase("Add Animation"),
                    vec![
                        also("add:deck-add-comes", "icons/sparkles.svg", phrase("Entrance")),
                        also("add:deck-add-stress", "icons/star.svg", phrase("Emphasis")),
                        also("add:deck-add-goes", "icons/eye-off.svg", phrase("Exit")),
                        also("add:deck-add-path", "icons/route.svg", phrase("Motion Path")),
                    ],
                )
                .live(chosen),
                does("deck-anim-paint", "icons/brush.svg", phrase("Animation Painter"), "animation.painter", json!({})).lit(self.session.anim_painter.is_some()).live(has.is_some() || self.session.anim_painter.is_some()),
            ]),
            named(Hue::Lay, vec![
                menu(
                    "deck-anim-start",
                    "icons/hand-finger.svg",
                    phrase("Start"),
                    vec![
                        start("onClick", "icons/hand-finger.svg", phrase("On Click"), AnimStart::OnClick),
                        start("withPrevious", "icons/arrows-join.svg", phrase("With Previous"), AnimStart::WithPrevious),
                        start("afterPrevious", "icons/arrow-bar-to-right.svg", phrase("After Previous"), AnimStart::AfterPrevious),
                    ],
                )
                .live(has.is_some()),
                menu("deck-anim-time", "icons/stopwatch.svg", phrase("Duration"), [250, 500, 750, 1000, 1500, 2000, 3000].map(|ms| row_on("animation.timing", json!({"duration": ms, "index": at}), "icons/stopwatch.svg", secs(ms), has.is_some_and(|(_, a)| a.duration_ms == ms))).into()).live(has.is_some()),
                menu("deck-anim-wait", "icons/hourglass.svg", phrase("Delay"), [0, 250, 500, 1000, 2000, 3000, 5000].map(|ms| row_on("animation.timing", json!({"delay": ms, "index": at}), "icons/hourglass.svg", secs(ms), has.is_some_and(|(_, a)| a.delay_ms == ms))).into()).live(has.is_some()),
                menu("deck-anim-trigger", "icons/zap.svg", phrase("Trigger"), self.move_rows("move-trigger")).lit(has.is_some_and(|(_, a)| a.trigger.is_some())).live(has.is_some()),
            ]),
            named(Hue::Plain, vec![
                does("deck-anim-up", "icons/arrow-up.svg", phrase("Move Earlier"), "animation.move", json!({"index": at, "to": at.unwrap_or(0).saturating_sub(1)})).live(at.is_some_and(|a| a > 0)),
                does("deck-anim-down", "icons/arrow-down.svg", phrase("Move Later"), "animation.move", json!({"index": at, "to": at.unwrap_or(0) + 1})).live(at.is_some_and(|a| a < last)),
                menu("deck-anim-gone", "icons/trash.svg", phrase("Remove"), gone).live(!slide.animations.is_empty()),
                call("deck-anim-see", "icons/play-circle.svg", phrase("Preview"), |this: &mut Self, _, cx| this.preview(false, cx)).lit(self.preview.is_some()).live(!slide.animations.is_empty()),
                call("deck-anim-pane", "icons/timeline.svg", phrase("Animation Pane"), |this: &mut Self, _, cx| {
                    this.moves_out = !this.moves_out;
                    cx.notify()
                }).lit(self.moves_out),
            ]),
        ]
    }

    /// Whether the thing chosen is a group that can be taken apart, and how
    /// many are chosen.
    fn grouped(&self) -> (bool, usize) {
        (self.thing_shape().is_some_and(|s| s.is_group()) && !self.is_smart(), self.state().map_or(0, |s| s.selection.shapes.len()))
    }

    fn order_rows() -> Vec<Entry> {
        vec![
            row("arrange.bringToFront", json!({}), "icons/bring-front.svg", t("Bring to Front")),
            row("arrange.bringForward", json!({}), "icons/arrow-up.svg", t("Bring Forward")),
            row("arrange.sendBackward", json!({}), "icons/arrow-down.svg", t("Send Backward")),
            row("arrange.sendToBack", json!({}), "icons/send-back.svg", t("Send to Back")),
        ]
    }

    fn group_rows(&self) -> Vec<Entry> {
        let (grouped, many) = self.grouped();
        let mut rows = Vec::new();
        if many > 1 {
            rows.push(row("arrange.group", json!({}), "icons/group.svg", t("Group")));
        }
        if grouped {
            rows.push(row("arrange.ungroup", json!({}), "icons/ungroup.svg", t("Ungroup")));
        }
        rows
    }

    fn align_rows(&self) -> Vec<Entry> {
        let edge = |key: &str, icon: &'static str, words: &'static str| row("arrange.align", json!({ "edge": key }), icon, t(words));
        let mut rows = vec![
            edge("left", "icons/layout-align-left.svg", phrase("Align Left|objects")),
            edge("center", "icons/layout-align-center.svg", phrase("Align Center|objects")),
            edge("right", "icons/layout-align-right.svg", phrase("Align Right|objects")),
            Entry::Rule,
            edge("top", "icons/layout-align-top.svg", phrase("Align Top|objects")),
            edge("middle", "icons/layout-align-middle.svg", phrase("Align Middle|objects")),
            edge("bottom", "icons/layout-align-bottom.svg", phrase("Align Bottom|objects")),
        ];
        if self.grouped().1 > 2 {
            rows.extend([Entry::Rule, row("arrange.distribute", json!({"dir": "horizontal"}), "icons/spacing-horizontal.svg", t("Distribute Horizontally")), row("arrange.distribute", json!({"dir": "vertical"}), "icons/spacing-vertical.svg", t("Distribute Vertically"))]);
        }
        rows
    }

    fn turn_rows() -> Vec<Entry> {
        vec![
            row("arrange.rotateRight", json!({}), "icons/rotate-clockwise.svg", t("Rotate Right")),
            row("arrange.rotateLeft", json!({}), "icons/rotate.svg", t("Rotate Left")),
            row("arrange.flipVertical", json!({}), "icons/flip-vertical.svg", t("Flip Vertical")),
            row("arrange.flipHorizontal", json!({}), "icons/flip-horizontal.svg", t("Flip Horizontal")),
            Entry::Rule,
            Entry::choice("ask:angle", "icons/angle.svg", t("Rotation…")),
        ]
    }

    /// Whether the thing chosen can be turned: a table and a chart cannot.
    fn turns(&self) -> bool {
        !matches!(self.here(), None | Some(Here::Table | Here::Chart | Here::Clip | Here::Master))
    }

    /// PowerPoint's Arrange on Home: all of `arrange` in one menu.
    pub(super) fn arrange_menu(&self) -> Tool<Self> {
        let mut rows = Vec::new();
        if self.thing_shape().is_some() {
            rows = Self::order_rows();
            let groups = self.group_rows();
            if !groups.is_empty() {
                rows.push(Entry::Rule);
                rows.extend(groups);
            }
            rows.extend([Entry::Rule, Entry::choice("go:align", "icons/layout-align-center.svg", t("Align"))]);
            if self.turns() {
                rows.push(Entry::choice("go:turn", "icons/rotate-clockwise.svg", t("Rotate")));
            }
        }
        menu("deck-home-arrange", "icons/stack-2.svg", phrase("Arrange"), rows).live(self.thing_shape().is_some())
    }

    /// How a thing stands among the others: every kind of thing has these.
    pub(super) fn arrange(&self) -> Set<Self> {
        let groups = self.group_rows();
        let mut tools = vec![menu("deck-stack", "icons/bring-front.svg", phrase("Order"), Self::order_rows()), menu("deck-place", "icons/layout-align-center.svg", phrase("Align"), self.align_rows())];
        let kind = self.here();
        if matches!(kind, Some(Here::Shape | Here::Picture | Here::Graphic | Here::Equation | Here::Object)) {
            let apart = self.grouped().0;
            tools.push(menu("deck-group", if apart { "icons/ungroup.svg" } else { "icons/group.svg" }, phrase("Group"), groups.clone()).live(!groups.is_empty()));
            tools.push(menu("deck-spin", "icons/rotate-clockwise.svg", phrase("Rotate"), Self::turn_rows()));
        }
        named(Hue::Lay, tools)
    }

    /// The size, where a table has its cells', and what it is for one who
    /// does not see it.
    pub(super) fn measures(&self) -> Vec<Tool<Self>> {
        vec![
            call("deck-measure", "icons/dimensions.svg", phrase("Size"), |this: &mut Self, w, cx| this.ask(Asked::Size, "deck-measure", w, cx)),
            self.said_of(),
        ]
    }

    fn said_of(&self) -> Tool<Self> {
        call("deck-alt", "icons/accessibility.svg", phrase("Alt Text"), |this: &mut Self, w, cx| this.ask(Asked::Alt, "deck-alt", w, cx))
    }

    /// The words' own fill, outline and shadow.
    fn letters(&self) -> Set<Self> {
        let look = Look::of(self);
        named(Hue::Text, vec![
            call("deck-text-fill", "icons/text-color.svg", phrase("Text Fill"), |this: &mut Self, w, cx| this.drop_colors("deck-text-fill", w, cx)).face(Face::Color(look.color.filter(|_| look.words).map(strip::hsla))).live(look.words),
            call("deck-text-line", "icons/text-outline.svg", phrase("Text Outline"), |this: &mut Self, w, cx| this.drop_colors("deck-text-line", w, cx)).lit(look.edged).live(look.words),
            does("deck-text-shadow", "icons/shadow.svg", phrase("Text Shadow"), "format.textShadow", json!({"on": look.shadow != Lit::On})).part(look.shadow).live(look.words),
        ])
    }

    /// What drops from Line Style: the dashes, and the arrows of a line.
    pub(super) fn dash_rows(&self) -> Vec<Entry> {
        let Some(shape) = self.thing_shape() else { return Vec::new() };
        let (line, _) = self.state().and_then(|st| Some(deckcraft_model::resolve::line(&Ctx::for_slide(&st.doc, st.current_slide()?)?, shape))).unwrap_or_default();
        let now = match &line.dash {
            Some(deckcraft_model::style::Dash::Preset { name }) => name.as_str(),
            None => "solid",
            _ => "",
        };
        let dash = |key: &str, icon: &'static str, words: &'static str| row_on("shape.line", json!({ "dash": key }), icon, t(words), now == key);
        let mut rows = vec![dash("solid", "icons/minus.svg", phrase("Solid")), dash("sysDot", "icons/line-dots.svg", phrase("Round Dot")), dash("dash", "icons/line-dashes.svg", phrase("Dash")), dash("dashDot", "icons/line-dash-dot.svg", phrase("Dash Dot"))];
        let open = matches!(shape.kind, ShapeKind::Connector { .. }) || matches!(&shape.geom, deckcraft_model::Geom::Preset { name, .. } if deckcraft_engine::geom::preset::is_line_like(name));
        if open {
            rows.extend([
                Entry::Rule,
                row("shape.line", json!({"head": "none", "tail": "none"}), "icons/minus.svg", t("No Arrows")),
                row("shape.line", json!({"head": "none", "tail": "triangle"}), "icons/arrow-right.svg", t("Arrow at the End")),
                row("shape.line", json!({"head": "triangle", "tail": "none"}), "icons/arrow-left.svg", t("Arrow at the Start")),
                row("shape.line", json!({"head": "triangle", "tail": "triangle"}), "icons/arrows-horizontal.svg", t("Arrows at Both Ends")),
            ]);
        }
        rows
    }

    /// The effects there are, those it has ticked: a press on one takes it off.
    pub(super) fn effect_rows(&self) -> Vec<Entry> {
        let has = self.state().zip(self.thing_shape()).and_then(|(st, shape)| deckcraft_model::resolve::effects(&Ctx::for_slide(&st.doc, st.current_slide()?)?, shape).0).unwrap_or_default();
        let effect = |on: bool, with: Value, without: Value, icon: &'static str, words: &'static str| row_on("shape.effects", if on { without } else { with }, icon, t(words), on);
        vec![
            effect(has.outer_shadow.is_some(), json!({"shadow": "outer"}), json!({"shadow": "none"}), "icons/shadow.svg", phrase("Shadow")),
            effect(has.inner_shadow.is_some(), json!({"shadow": "inner"}), json!({"shadow": "none"}), "icons/square-dot.svg", phrase("Inner Shadow")),
            effect(has.reflection.is_some(), json!({"reflection": "half"}), json!({"reflection": "none"}), "icons/flip-vertical.svg", phrase("Reflection")),
            effect(has.glow.is_some(), json!({"glow": {"color": {"scheme": "accent1", "alpha": 40000}, "radius": 8}}), json!({"glow": null}), "icons/sun.svg", phrase("Glow")),
            effect(has.soft_edge.is_some(), json!({"softEdges": 5}), json!({"softEdges": 0}), "icons/blur.svg", phrase("Soft Edges")),
            Entry::Rule,
            row("shape.effects", json!({"reset": true}), "icons/eraser.svg", t("No Effects")),
        ]
    }

    fn shape_page(&self) -> Vec<Set<Self>> {
        let (fill, line) = self.shape_colors();
        let whole = self.thing_shape().is_some_and(|s| matches!(s.kind, ShapeKind::Shape));
        let mut all = vec![
            named(Hue::Look, vec![
                call("deck-quick", "icons/palette.svg", phrase("Shape Style"), Self::drop_looks).short(phrase("Styles")),
                call("deck-fill", "icons/paint-bucket.svg", phrase("Shape Fill"), |this: &mut Self, w, cx| this.drop_colors("deck-fill", w, cx)).short(phrase("Fill")).face(Face::Color(fill)),
                call("deck-line", "icons/pencil.svg", phrase("Shape Outline"), |this: &mut Self, w, cx| this.drop_colors("deck-line", w, cx)).short(phrase("Outline")).face(Face::Color(line)),
                menu("deck-effects", "icons/blend-mode.svg", phrase("Shape Effects"), self.effect_rows()).short(phrase("Effects")),
            ]),
            self.arrange(),
        ];
        let mut shape = self.measures();
        shape.extend([
            call("deck-change", "icons/shapes.svg", phrase("Change Shape"), Self::drop_changes).live(whole),
            menu("deck-merge", "icons/layers-union.svg", phrase("Merge Shapes"), Self::merge_rows()).live(self.grouped().1 > 1),
        ]);
        all.extend([named(Hue::Put, shape), self.letters()]);
        all
    }

    fn picture_page(&self) -> Vec<Set<Self>> {
        let now = match self.thing_shape().map(|s| &s.kind) {
            Some(ShapeKind::Picture { fill }) => (fill.adjust.brightness, fill.adjust.contrast, fill.adjust.grayscale, 1. - fill.alpha.unwrap_or(1.)),
            _ => Default::default(),
        };
        let near = |a: f64, b: f64| (a - b).abs() < 0.005;
        let steps = |key: &'static str, is: f64, icon: &'static str, words: &'static str| {
            [0.4, 0.2, -0.2, -0.4].map(|v: f64| row_on("picture.adjust", json!({ key: if near(is, v) { 0. } else { v } }), icon, tf(words, &[("n", &format!("{:+}%", (v * 100.) as i32))]), near(is, v)))
        };
        let mut looks: Vec<Entry> = steps("brightness", now.0, "icons/sun.svg", phrase("Brightness: {n}")).into();
        looks.push(Entry::Rule);
        looks.extend(steps("contrast", now.1, "icons/contrast-2.svg", phrase("Contrast: {n}")));
        looks.push(Entry::Rule);
        looks.extend(self.sharp_rows());
        let clear = [0, 15, 30, 50, 65, 80, 95].map(|n| row_on("picture.adjust", json!({"transparency": n as f64 / 100.}), "icons/droplet-half.svg", format!("{n}%"), near(now.3, n as f64 / 100.)));
        let (_, line) = self.shape_colors();
        vec![
            named(Hue::Look, vec![
                call("deck-crop", "icons/crop.svg", phrase("Crop"), Self::crop_turn).lit(self.cropping.is_some()).kinds("deck-crop-by", phrase("Crop Options"), Do::Menu(vec![Entry::choice("go:shape", "icons/transform.svg", t("Crop to Shape")), Entry::choice("go:ratio", "icons/rectangle.svg", t("Aspect Ratio")), Entry::choice("ask:crop", "icons/percentage.svg", t("Crop by Numbers…"))])),
                menu("deck-adjust", "icons/brightness-up.svg", phrase("Corrections"), looks),
                does("deck-gray", "icons/circle-half.svg", phrase("Grayscale"), "picture.adjust", json!({"grayscale": !now.2})).lit(now.2),
                menu("deck-clear-picture", "icons/droplet-half.svg", phrase("Transparency"), clear.into()),
                call("deck-line", "icons/pencil.svg", phrase("Picture Border"), |this: &mut Self, w, cx| this.drop_colors("deck-line", w, cx)).short(phrase("Border")).face(Face::Color(line)),
                menu("deck-effects", "icons/blend-mode.svg", phrase("Picture Effects"), self.effect_rows()).short(phrase("Effects")),
                menu("deck-tint", "icons/palette.svg", phrase("Color|picture"), self.color_rows()),
                call("deck-arts", "icons/wand.svg", phrase("Artistic Effects"), Self::drop_arts).lit(self.art_tool_lit()),
                    does("part-cut", "icons/background.svg", phrase("Remove Background"), "cutout.open", json!({})).lit(self.is_cut()),
            ]),
            self.arrange(),
            named(Hue::Put, self.measures()),
            named(Hue::Plain, vec![
                call("deck-swap", "icons/replace.svg", phrase("Change Picture…"), |this: &mut Self, _, cx| this.ask_swap(cx)),
                does("deck-picture-reset", "icons/refresh.svg", phrase("Reset Picture"), "picture.reset", json!({})),
                menu("deck-shrink", "icons/shrink.svg", phrase("Compress Pictures"), Self::shrink_rows()),
            ]),
        ]
    }

    fn table_page(&self) -> Vec<Set<Self>> {
        let Some(ShapeKind::Table(table)) = self.thing_shape().map(|s| &s.kind) else { return Vec::new() };
        let cells = self.cells_chosen();
        let cell = self.writing().and_then(|w| w.cell).or(cells.map(|c| c.1));
        let many = cells.is_some_and(|(_, a, b)| super::cells::within(table, a, b).len() > 1);
        let joined = cell.and_then(|(r, c)| table.cell(r, c)).is_some_and(|c| c.grid_span > 1 || c.row_span > 1);
        let look = Look::of(self);
        let option = |key: &'static str, words: &'static str, on: bool| row_on("table.options", json!({ key: !on }), "icons/table-options.svg", t(words), on);
        let border = |kind: &str, icon: &'static str, words: &'static str| row("borders", json!({ "kind": kind }), icon, t(words));
        let at = |id: &'static str, icon: &'static str, words: &'static str, cmd: &'static str| does(id, icon, words, cmd, json!({}));
        let align = |id: &'static str, icon: &'static str, words: &'static str, cmd: &'static str, is: Align| does(id, icon, words, cmd, json!({})).lit(look.align == Some(is)).live(look.words);
        let stand = |id: &'static str, icon: &'static str, words: &'static str, key: &str, is: Anchor| does(id, icon, words, "format.anchor", json!({ "anchor": key })).lit(look.anchor == Some(is));
        let mut gone = Vec::new();
        if cell.is_some() {
            gone.extend([row("table.deleteRow", json!({}), "icons/row-remove.svg", t("Delete Row")), row("table.deleteColumn", json!({}), "icons/column-remove.svg", t("Delete Column"))]);
        }
        gone.push(Entry::choice("go:delete", "icons/trash.svg", t("Delete Table")));
        vec![
            set(Hue::Look, vec![
                call("deck-table-style", "icons/palette.svg", phrase("Table Style"), Self::drop_table_styles),
                menu(
                    "deck-table-options",
                    "icons/table-options.svg",
                    phrase("Table Style Options"),
                    vec![option("headerRow", phrase("Header Row"), table.first_row), option("totalRow", phrase("Total Row"), table.last_row), option("bandedRows", phrase("Banded Rows"), table.band_row), Entry::Rule, option("firstColumn", phrase("First Column"), table.first_col), option("lastColumn", phrase("Last Column"), table.last_col), option("bandedColumns", phrase("Banded Columns"), table.band_col)],
                ),
                call("deck-cell", "icons/paint-bucket.svg", phrase("Shading"), |this: &mut Self, w, cx| this.drop_colors("deck-cell", w, cx)),
                menu(
                    "deck-cell-edges",
                    "icons/border-all.svg",
                    phrase("Borders"),
                    vec![
                        border("none", "icons/border-none.svg", phrase("No Borders")),
                        border("all", "icons/border-all.svg", phrase("All Borders")),
                        border("outside", "icons/border-outer.svg", phrase("Outside Borders")),
                        border("inside", "icons/border-inner.svg", phrase("Inside Borders")),
                        Entry::Rule,
                        border("top", "icons/border-top.svg", phrase("Top Border")),
                        border("bottom", "icons/border-bottom.svg", phrase("Bottom Border")),
                        border("left", "icons/border-left.svg", phrase("Left Border")),
                        border("right", "icons/border-right.svg", phrase("Right Border")),
                        Entry::Rule,
                        border("down", "icons/border-down.svg", phrase("Diagonal Down Border")),
                        border("up", "icons/border-up.svg", phrase("Diagonal Up Border")),
                    ],
                ),
                menu("deck-pen", "icons/pencil.svg", phrase("Draw Borders"), self.pen_rows()).lit(self.pen.hand.is_some()),
                {
                    let has = self.thing_shape().and_then(|s| s.effects.as_ref()).is_some_and(|e| e.outer_shadow.is_some());
                    does("deck-table-shadow", "icons/shadow.svg", phrase("Shadow"), "shape.effects", json!({"shadow": if has { "none" } else { "outer" }})).lit(has).kinds("deck-table-effects", phrase("Effects|table"), Do::Menu(self.table_effect_rows()))
                },
            ]),
            set(Hue::Put, vec![
                at("deck-row-over", "icons/row-insert-top.svg", phrase("Insert Row Above"), "table.insertRowAbove").live(cell.is_some()),
                at("deck-row-under", "icons/row-insert-bottom.svg", phrase("Insert Row Below"), "table.insertRowBelow").live(cell.is_some()),
                at("deck-col-left", "icons/column-insert-left.svg", phrase("Insert Column Left"), "table.insertColumnLeft").live(cell.is_some()),
                at("deck-col-right", "icons/column-insert-right.svg", phrase("Insert Column Right"), "table.insertColumnRight").live(cell.is_some()),
                menu("deck-table-gone", "icons/trash.svg", phrase("Delete"), gone),
            ]),
            set(Hue::Lay, vec![
                at("deck-join", "icons/merge-cells.svg", phrase("Merge Cells"), "table.merge").live(many),
                at("deck-cut", "icons/split-cells.svg", phrase("Split Cells"), "table.split").live(joined),
                call("deck-cell-size", "icons/dimensions.svg", phrase("Cell Size…"), |this: &mut Self, w, cx| this.ask(Asked::Cell, "deck-cell-size", w, cx)).live(self.cell_now().is_some()),
                at("deck-even-rows", "icons/arrows-vertical.svg", phrase("Distribute Rows"), "table.distributeRows"),
                at("deck-even-cols", "icons/arrows-horizontal.svg", phrase("Distribute Columns"), "table.distributeColumns"),
            ]),
            set(Hue::Lay, vec![
                align("deck-cell-left", "icons/align-left.svg", phrase("Align Left (⌘L)"), "format.alignLeft", Align::Left),
                align("deck-cell-center", "icons/align-center.svg", phrase("Center (⌘E)"), "format.alignCenter", Align::Center),
                align("deck-cell-right", "icons/align-right.svg", phrase("Align Right (⌘R)"), "format.alignRight", Align::Right),
                stand("deck-cell-top", "icons/layout-align-top.svg", phrase("Align Top|objects"), "top", Anchor::Top),
                stand("deck-cell-middle", "icons/layout-align-middle.svg", phrase("Align Middle|objects"), "middle", Anchor::Middle),
                stand("deck-cell-bottom", "icons/layout-align-bottom.svg", phrase("Align Bottom|objects"), "bottom", Anchor::Bottom),
                menu("deck-cell-turn", "icons/text-orientation.svg", phrase("Text Direction"), look.way_rows()),
                call("deck-cell-air", "icons/box-padding.svg", phrase("Cell Margins…"), |this: &mut Self, w, cx| this.ask(Asked::Air, "deck-cell-air", w, cx)),
            ]),
            set(Hue::Text, self.letters().tools.into_iter().map(|tool| Tool { short: None, ..tool }).collect()),
            set(Hue::Plain, self.arrange().tools.into_iter().map(|tool| Tool { short: None, ..tool }).chain([self.said_of()]).collect()),
        ]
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
        vec![
            named(Hue::Data, vec![
                menu("deck-chart-kind", "icons/chart-bar.svg", phrase("Change Chart Type"), CHARTS.iter().map(|(id, icon, words)| row_on("chart.type", json!({ "type": id }), icon, t(words), kind(id))).collect()),
                call("deck-chart-data", "icons/insert-table.svg", phrase("Edit Data"), |this: &mut Self, w, cx| {
                    let rows = this.chart_here().map_or(1, |c| c.series.len());
                    this.ask(Asked::ChartData(rows), "deck-chart-data", w, cx)
                }),
                call("deck-chart-turn", "icons/table-transpose.svg", phrase("Switch Row/Column"), |this: &mut Self, _, cx| {
                    if let Some(with) = this.chart_here().and_then(turned_data) {
                        this.run("chart.data", with, cx);
                    }
                })
                .short(phrase("Switch Row/Column"))
                .live(turned_data(chart).is_some()),
            ]),
            named(Hue::Look, vec![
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
                call("deck-chart-axes", "icons/arrow-ramp-right-2.svg", phrase("Axis Titles…"), |this: &mut Self, w, cx| this.ask(Asked::ChartAxes, "deck-chart-axes", w, cx)).lit(chart.axis_titles != (None, None)).live(!ready::round(chart.kind)),
                menu("deck-chart-ready", "icons/layout-dashboard.svg", phrase("Quick Layout"), self.layout_rows()),
                menu("deck-chart-colors", "icons/palette.svg", phrase("Change Colors"), Self::palette_rows()),
            ]),
            self.arrange(),
            named(Hue::Put, self.measures()),
        ]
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
                Cell2 { key: (*name).into(), words: t(name).into(), face }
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
                if done {
                    // What was done to the one before is done to this one.
                    this.photo_adjust(json!({}), cx);
                }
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

    /// Asked where the menu it was chosen in stood, on the slide, in a list or under a tool.
    pub(super) fn ask_near(&mut self, asked: Asked, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let menu = self.menus.gone.as_ref().filter(|(m, at)| m.what == what && at.elapsed() < Duration::from_millis(400)).map(|(m, _)| m.spot());
        let tool = self.anchors.borrow().get(what).copied();
        if let Some(under) = menu.or(tool) {
            self.ask_at(asked, under, window, cx);
        }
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
            Asked::Alt => one(t("Alt Text"), shape.map(|s| s.descr.clone()).unwrap_or_default()),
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
            Asked::Reply(_) => one(t("Reply"), String::new()),
            Asked::Range | Asked::Show(_) => self.show_fields(&what),
            Asked::LayoutName => one(t("Layout Name"), self.slide_now().map(|s| s.name.clone()).unwrap_or_default()),
            Asked::Section(which) => one(t("Section Name"), self.section_name(*which)),
            Asked::Trim => {
                let Some((_, m)) = self.clip_here() else { return };
                let at = |ms: u32| crate::media::said(ms as u64, true);
                vec![(t("Start Time").into(), at(m.trim_start_ms)), (t("End Time").into(), at(m.duration_ms.saturating_sub(m.trim_end_ms)))]
            }
            Asked::Fade => {
                let Some((_, m)) = self.clip_here() else { return };
                let at = |ms: u32| neat(ms as f64 / 1000.);
                vec![(t("Fade In").into(), at(m.fade_in_ms)), (t("Fade Out").into(), at(m.fade_out_ms))]
            }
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
            Asked::ChartAxes => {
                let (across, up) = self.chart_here().map(|c| c.axis_titles.clone()).unwrap_or_default();
                // In a chart of bars lying down the names go up and the numbers across.
                let (across, up) = if self.chart_here().is_some_and(|c| c.kind.horizontal()) { (up, across) } else { (across, up) };
                vec![(t("Horizontal Axis").into(), across.unwrap_or_default()), (t("Vertical Axis").into(), up.unwrap_or_default())]
            }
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
            Asked::Comment | Asked::Reply(_) => dress.wide = 340.,
            Asked::Paragraph => dress.unit = "pt",
            Asked::Fade => dress.unit = "s",
            Asked::Crop => dress.unit = "%",
            Asked::ChartData(_) => dress.wide = 420.,
            _ => {}
        }
        let comment = matches!(what, Asked::Comment);
        asking::open(self, what, fields, dress, spot, window, cx);
        if let Some(card) = self.asked.as_ref().filter(|_| comment) {
            card.suggests(crate::suggest::Field::new(cx.weak_entity(), Self::near_comment), cx);
        }
    }

    /// The words or the thing chosen go to `with` at a press in the show: an
    /// address, or a slide of this deck.
    pub(super) fn link_to(&mut self, with: Value, cx: &mut Context<Self>) {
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
            let done = s.execute("insert.hyperlink", &with).is_ok();
            if let Some((_, _, at)) = own {
                let _ = s.execute("text.select", &json!({"anchor": [at.0, at.1], "caret": [at.0, at.1]}));
            }
            done
        }, cx);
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
        if crate::ink::chose(self, id, window, cx) {
            return;
        }
        if let Some((cmd, with)) = crate::ribbon::command(id) {
            return self.command(cmd, with, cx);
        }
        if let Some(id) = id.strip_prefix("tool:") {
            return self.press_folded(what, id, window, cx);
        }
        if let Some(n) = id.strip_prefix("bullet-size:").and_then(|n| n.parse::<u32>().ok()) {
            return self.bullet_as(json!({ "size": n }), cx);
        }
        if let Some(card) = id.strip_prefix("add:") {
            let Some((card, class)) = ADDS.iter().find(|(c, _)| *c == card).copied() else { return };
            self.stand_in(card, what);
            return self.drop_effects(card, class, window, cx);
        }
        if let Some(n) = id.strip_prefix("ask:reply:").and_then(|n| n.parse().ok()) {
            return self.ask_near(Asked::Reply(n), what, window, cx);
        }
        if self.section_act(what, id, window, cx) || self.put_act(what, id, cx) || self.photo_act(what, id, window, cx) || self.pen_act(what, id, window, cx) || self.table_effect_act(what, id, window, cx) || self.subtitle_act(what, id, cx) {
            return;
        }
        if let Some(n) = id.strip_prefix("ask:show:").and_then(|n| n.parse().ok()) {
            return self.ask(Asked::Show(Some(n)), what, window, cx);
        }
        if let Some(name) = id.strip_prefix("play-show:").and_then(|n| Some(self.deck()?.custom_shows.get(n.parse::<usize>().ok()?)?.name.clone())) {
            return self.present_as(false, false, false, show::For::Seeing, Some(&name), window, cx);
        }
        if let Some((slide, shape)) = id.strip_prefix("see:").and_then(|id| id.split_once(':')) {
            if let Ok(n) = slide.parse::<usize>() {
                self.go(n, cx);
                self.list_in_view();
            }
            if let Ok(shape) = shape.parse::<u32>() {
                self.run("edit.select", json!({"ids": [shape]}), cx);
            }
            return;
        }
        match id {
            "ask:paper" => self.ask(Asked::Paper, "deck-paper", window, cx),
            "ask:paragraph" => self.ask(Asked::Paragraph, what, window, cx),
            "ask:air" => self.ask(Asked::Air, what, window, cx),
            "ask:comment" => self.ask_near(Asked::Comment, what, window, cx),
            "ask:angle" => self.ask(Asked::Angle, what, window, cx),
            "ask:range" => self.ask(Asked::Range, what, window, cx),
            "ask:show" => self.ask(Asked::Show(None), what, window, cx),
            "ask:sound" => self.ask_sound(cx),
            "go:move-ink" => {
                self.stand_in("deck-move-ink", what);
                self.drop_colors("deck-move-ink", window, cx);
            }
            "ask:poster" => self.ask_poster(cx),
            "ask:crop" => self.ask(Asked::Crop, what, window, cx),
            "paste" => self.paste(false, cx),
            "paste-plain" => self.paste(true, cx),
            "paste-theirs" => self.paste_as(false, true, cx),
            "go:align" => self.drop_rows("deck-home-align", what, self.align_rows(), cx),
            "go:turn" => self.drop_rows("deck-home-turn", what, Self::turn_rows(), cx),
            "go:shape" => {
                self.stand_in("deck-change", what);
                self.drop_changes(window, cx);
            }
            "go:delete" => {
                if let Some(id) = self.thing_shape().map(|s| s.id.0) {
                    self.leave_words(cx);
                    self.run("edit.select", json!({"ids": [id]}), cx);
                    self.run("edit.delete", json!({}), cx);
                }
            }
            _ => {}
        }
    }

    /// Rows dropped in the place of a menu or a card, from under the same
    /// tool: what asks more of them is found where they stood.
    pub(super) fn drop_rows(&mut self, id: &'static str, tool: &'static str, rows: Vec<Entry>, cx: &mut Context<Self>) {
        self.stand_in(id, tool);
        let under = self.anchors.borrow().get(id).copied();
        if let Some(under) = under {
            self.drop_menu(id, under, rows, cx);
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
        out.extend(crate::ink::card(self, cx).0);
        out.extend(self.thing_cards());
        out.extend(asking::render(self, window, cx));
        out
    }

    /// What of it stands over the window, said to the window's router.
    pub(crate) fn name_over(&self, scrollers: &crate::scroll::Scrollers, cx: &App) {
        if self.is_over(cx) {
            scrollers.over();
        }
        self.menus.name(scrollers);
        self.things_name(scrollers, cx);
        self.picker.read(cx).name(scrollers);
    }

    pub fn is_over(&self, cx: &App) -> bool {
        self.menus.open.is_some() || self.asked.is_some() || self.picker.read(cx).out().is_some() || crate::ink::card(self, cx).1 || self.thing_card_out(cx)
    }

    /// A change of the deck's fonts, with the faces its Chinese, Japanese
    /// and Korean letters are drawn in named again (`faces.rs`).
    pub(super) fn redress(&mut self, id: &str, with: Value, cx: &mut Context<Self>) {
        let graphics = self.themed_icons();
        self.as_one("Theme", |s| {
            if s.execute(id, &with).is_err() {
                return false;
            }
            if let Ok(st) = s.doc_mut() {
                let deck = Arc::make_mut(&mut st.doc);
                faces::dress(deck);
                things::redrawn(deck, &graphics);
            }
            true
        }, cx);
    }

    /// The cells chosen, the one written in, or with neither all of the table.
    pub(super) fn cells_meant(&self) -> Option<(deckcraft_model::ShapeId, (usize, usize), (usize, usize))> {
        let shape = self.thing_shape()?;
        let ShapeKind::Table(table) = &shape.kind else { return None };
        let one = self.writing().and_then(|w| w.cell).map(|c| (shape.id, c, c));
        Some(self.cells_chosen().or(one).unwrap_or((shape.id, (0, 0), (table.n_rows().saturating_sub(1), table.n_cols().saturating_sub(1)))))
    }

    fn of_table(&mut self, label: &str, f: impl FnOnce(&mut deckcraft_model::Table, (usize, usize), (usize, usize)), cx: &mut Context<Self>) -> bool {
        let Some((id, from, to)) = self.cells_meant() else { return false };
        self.as_one(label, |s| s.edit(|deck, sel| {
            if let Some(ShapeKind::Table(table)) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)).map(|s| &mut s.kind) {
                f(table, from, to);
            }
            Ok(())
        }).is_ok(), cx)
    }

    /// What is the cell's own and no shape's: how its words stand in it. The
    /// engine's commands for it are a shape's alone.
    pub(super) fn each_cell(&mut self, label: &str, f: impl Fn(&mut deckcraft_model::table::Cell), cx: &mut Context<Self>) -> bool {
        self.of_table(label, |table, from, to| {
            for (r, c) in super::cells::within(table, from, to) {
                if let Some(cell) = table.cell_mut(r, c) {
                    f(cell);
                }
            }
        }, cx)
    }

    /// The slide's own background put on every slide.
    pub(super) fn ground_all(&mut self, cx: &mut Context<Self>) {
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

/// The lines of a block of a table's cells, the pen's, or none. A line is of both cells beside it, and is written in both.
pub(super) fn edged(table: &mut deckcraft_model::Table, from: (usize, usize), to: (usize, usize), kind: &str, pen: &deckcraft_model::Line) {
    let line = if kind == "none" { deckcraft_model::Line::none() } else { pen.clone() };
    let (rows, cols) = (table.n_rows(), table.n_cols());
    for (r, c) in super::cells::within(table, from, to) {
        // The slanting lines are a cell's own, and a second press takes one away.
        if let Some(cell) = table.cell_mut(r, c).filter(|_| matches!(kind, "down" | "up" | "none")) {
            let toggled = |was: &Option<deckcraft_model::Line>| was.as_ref().is_none_or(|l| l.fill.as_ref().is_none_or(|f| f.is_none())).then(|| line.clone());
            match kind {
                "down" => cell.diag_down = toggled(&cell.diag_down),
                "up" => cell.diag_up = toggled(&cell.diag_up),
                _ => (cell.diag_down, cell.diag_up) = (None, None),
            }
        }
        let (down, over) = table.cell(r, c).map_or((1, 1), |c| (c.row_span.max(1) as usize, c.grid_span.max(1) as usize));
        let (last, right) = (r + down - 1, c + over - 1);
        // Whether each side is the block's own: left, right, top, bottom.
        let outer = [c == from.1, right >= to.1, r == from.0, last >= to.0];
        let sides = ["left", "right", "top", "bottom"];
        for side in 0..4 {
            let on = match kind {
                "none" | "all" => true,
                "outside" => outer[side],
                "inside" => !outer[side],
                one => outer[side] && sides[side] == one,
            };
            if !on {
                continue;
            }
            if let Some(cell) = table.cell_mut(r, c) {
                cell.borders[side] = Some(line.clone());
            }
            let beside: Vec<(usize, usize)> = match side {
                0 if c > 0 => (r..=last).map(|r| (r, c - 1)).collect(),
                1 if right + 1 < cols => (r..=last).map(|r| (r, right + 1)).collect(),
                2 if r > 0 => (c..=right).map(|c| (r - 1, c)).collect(),
                3 if last + 1 < rows => (c..=right).map(|c| (last + 1, c)).collect(),
                _ => Vec::new(),
            };
            for (r, c) in beside {
                if let Some(cell) = table.cell_mut(r, c) {
                    cell.borders[side ^ 1] = Some(line.clone());
                }
            }
        }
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
                self.link_to(json!({ "url": url }), cx);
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
                    if self.here() == Some(Here::Table) {
                        let air = [pt(l), pt(r), pt(top), pt(b)];
                        self.each_cell("Cell Margins", |cell| cell.margins = Some(air), cx);
                    } else {
                        self.run("format.margins", json!({"left": pt(l), "top": pt(top), "right": pt(r), "bottom": pt(b)}), cx);
                    }
                }
            }
            Asked::From => {
                if let (Some(n), Some((false, scheme))) = (at(0), Look::of(self).list) {
                    self.format("format.numbering", json!({"on": true, "scheme": scheme, "start": n.max(1.) as u64}), cx);
                }
            }
            Asked::LayoutName => self.layout_named(one, cx),
            Asked::Section(which) => self.section_answered(which, one, cx),
            Asked::Range | Asked::Show(_) => self.show_answered(&what, &typed, cx),
            Asked::Trim | Asked::Fade => self.clip_answered(&what, &typed, cx),
            Asked::Comment | Asked::Reply(_) if one.is_empty() => {}
            Asked::Reply(n) => {
                self.run("comment.reply", json!({"index": n, "text": one}), cx);
            }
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
            Asked::ChartAxes => {
                let mut typed = typed;
                if self.chart_here().is_some_and(|c| c.kind.horizontal()) {
                    typed.reverse();
                }
                self.chart_command("axes.said", &json!({ "titles": typed }), cx);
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
        (Tab::Draw, crate::ink::PAGE.0, crate::ink::PAGE.1),
        (Tab::Design, "icons/palette.svg", phrase("Design")),
        (Tab::Transitions, "icons/gallery-horizontal-end.svg", phrase("Transitions")),
        (Tab::Animations, "icons/sparkles.svg", phrase("Animations")),
        (Tab::Show, "icons/play.svg", phrase("Slide Show")),
        (Tab::Record, "icons/record.svg", phrase("Record")),
        (Tab::Review, "icons/message.svg", phrase("Review")),
        (Tab::View, "icons/eye.svg", phrase("View|page")),
    ];
    const OWN: Tab = Tab::Here;
    const THINGS: &'static [&'static str] = &[phrase("Shape"), phrase("Picture"), phrase("Table"), phrase("Chart"), crate::parts::icons::PAGE.1, phrase("Equation"), phrase("Diagram"), crate::parts::model3d::PAGE.1, phrase("Ink"), phrase("Object"), phrase("Video"), phrase("Audio"), phrase("Slide Master"), phrase("Notes Master"), phrase("Handout Master")];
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
            Here::Graphic => crate::parts::icons::PAGE,
            Here::Equation => ("icons/equation.svg", phrase("Equation")),
            Here::Diagram => ("icons/sitemap.svg", phrase("Diagram")),
            Here::Model => crate::parts::model3d::PAGE,
            Here::Object if self.thing_shape().is_some_and(|s| self.is_ink(s)) => (crate::ink::PAGE.0, phrase("Ink")),
            Here::Object => ("icons/app-window.svg", phrase("Object")),
            Here::Clip if self.clip_here().is_some_and(|(_, m)| m.video) => ("icons/video.svg", phrase("Video")),
            Here::Clip => ("icons/music.svg", phrase("Audio")),
            Here::Master => ("icons/layout-template.svg", self.master_said()),
        })
    }
    fn sets(&self, page: Tab) -> Vec<Set<Self>> {
        match page {
            Tab::Home => and(self.home(), self.home_more()),
            Tab::Insert => self.insert_page(),
            Tab::Draw => crate::ink::sets(self, crate::ink::For::PowerPoint),
            Tab::Design => self.design_page(),
            Tab::Transitions => self.transitions_page(),
            Tab::Animations => self.animations_page(),
            Tab::Show => self.show_page(),
            Tab::Record => self.record_page(),
            Tab::Review => self.review_page(),
            Tab::View => self.view_page(),
            Tab::Here => match self.here() {
                Some(Here::Shape) => self.shape_page(),
                Some(Here::Picture) => self.cut_page().unwrap_or_else(|| self.picture_page()),
                Some(here @ (Here::Graphic | Here::Equation | Here::Diagram | Here::Model | Here::Object)) => self.thing_page(here),
                Some(Here::Table) => self.table_page(),
                Some(Here::Chart) => self.chart_page(),
                Some(Here::Clip) => self.clip_page(),
                Some(Here::Master) => self.master_page(),
                None => Vec::new(),
            },
        }
    }
    fn breaks(&self, page: Tab) -> &'static [&'static str] {
        match page {
            Tab::Home => &["deck-paste"],
            Tab::Insert => &["deck-link"],
            Tab::Animations => &["deck-anim-start"],
            Tab::Here => match self.here() {
                Some(Here::Shape) => &["deck-measure"],
                Some(Here::Picture) => &["deck-stack"],
                Some(Here::Diagram | Here::Equation) => &["deck-stack"],
                Some(Here::Graphic | Here::Model | Here::Object) => &[],
                Some(Here::Table) => &["deck-cell-left"],
                Some(Here::Chart) => &["deck-chart-labels"],
                Some(Here::Clip) => &["deck-stack"],
                Some(Here::Master) => &[],
                None => &[],
            },
            Tab::View => &["deck-outline"],
            Tab::Draw | Tab::Design | Tab::Transitions | Tab::Show | Tab::Record | Tab::Review => &[],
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
        self.from = self.side;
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
            "table.effect" => self.table_effects_off(cx),
            "borders" => {
                let kind = with["kind"].as_str().unwrap_or("none").to_string();
                let line = self.pen.line.clone();
                self.of_table("Borders", |table, from, to| edged(table, from, to, &kind, &line), cx);
            }
            "format.anchor" if self.here() == Some(Here::Table) => {
                let at = match with["anchor"].as_str() {
                    Some("middle") => Anchor::Middle,
                    Some("bottom") => Anchor::Bottom,
                    _ => Anchor::Top,
                };
                self.each_cell("Alignment", |cell| cell.anchor = Some(at), cx);
            }
            "format.direction" if self.here() == Some(Here::Table) => {
                let way = strip::text_way(with["dir"].as_str().unwrap_or_default());
                self.each_cell("Text Direction", |cell| cell.vertical = Some(way), cx);
            }
            _ if self.master_command(cmd, &with, cx) || self.clip_command(cmd, &with, cx) || self.show_command(cmd, &with, cx) || self.subtitle_command(cmd, &with, cx) || self.view_command(cmd, &with, cx) || self.sound_command(cmd, &with, cx) || self.move_command(cmd, &with, cx) || self.put_command(cmd, &with, cx) || self.photo_command(cmd, &with, cx) || self.chart_command(cmd, &with, cx) || self.pen_command(cmd, &with, cx)
                || self.thing_command(cmd, &with, cx) => {}
            "animation.painter" if self.session.anim_painter.take().is_some() => cx.notify(),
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
    fn a_charts_rows_and_columns_change_places_and_back() {
        use deckcraft_model::chart::{Chart, Series};
        let series = |name: &str, values: Vec<Option<f64>>| Series { name: name.into(), values, ..Default::default() };
        let c = Chart { categories: vec!["Q1".into(), "Q2".into(), "Q3".into()], series: vec![series("North", vec![Some(1.), None, Some(3.)]), series("South", vec![Some(4.), Some(5.)])], ..Default::default() };
        let with = super::turned_data(&c).unwrap();
        assert_eq!(with, json!({"categories": ["North", "South"], "series": [{"name": "Q1", "values": [1., 4.]}, {"name": "Q2", "values": [null, 5.]}, {"name": "Q3", "values": [3., null]}]}));
        assert_eq!(super::turned_data(&Chart { categories: Vec::new(), ..c }), None);
    }

    /// A line of a table is of both cells beside it, and one of a joined cell
    /// goes along all of it.
    #[test]
    fn the_lines_of_cells_are_said_by_both() {
        let mut s = deckcraft_engine::Session::with_new();
        let id = s.execute("insert.table", &json!({"rows": 3, "cols": 3})).unwrap()["id"].as_u64().unwrap() as u32;
        s.execute("table.merge", &json!({"id": id, "from": [0, 0], "to": [1, 0]})).unwrap();
        let mut table = match &s.doc().unwrap().shape(deckcraft_model::ShapeId(id)).unwrap().kind {
            deckcraft_model::ShapeKind::Table(t) => t.clone(),
            _ => unreachable!(),
        };
        let said = |t: &deckcraft_model::Table, r: usize, c: usize| t.cell(r, c).unwrap().borders.clone().map(|b| b.map(|l| !l.fill.unwrap().is_none()));
        super::edged(&mut table, (0, 0), (1, 0), "right", &deckcraft_model::Line::solid(deckcraft_model::ColorRef::scheme(deckcraft_color::SchemeSlot::Tx1), 1.));
        assert_eq!(said(&table, 0, 0), [None, Some(true), None, None]);
        assert_eq!((said(&table, 0, 1)[0], said(&table, 1, 1)[0], said(&table, 2, 1)[0]), (Some(true), Some(true), None));
        super::edged(&mut table, (0, 0), (2, 2), "none", &deckcraft_model::Line::solid(deckcraft_model::ColorRef::scheme(deckcraft_color::SchemeSlot::Tx1), 1.));
        super::edged(&mut table, (1, 1), (2, 2), "inside", &deckcraft_model::Line::solid(deckcraft_model::ColorRef::scheme(deckcraft_color::SchemeSlot::Tx1), 1.));
        assert_eq!(said(&table, 1, 1), [Some(false), Some(true), Some(false), Some(true)]);
        assert_eq!(said(&table, 2, 2), [Some(true), Some(false), Some(true), Some(false)]);
    }

    #[test]
    fn a_push_is_named_by_where_it_comes_from() {
        assert_eq!(way("u", true), way("b", false));
        assert_eq!(way("l", true), way("r", false));
        assert_eq!(way("nothing", true), None);
        assert_eq!(super::ways("push", None).len(), 4);
        assert_eq!(super::ways("shape", None).len(), 3);
        assert_eq!(way("lu", true), way("rb", false));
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
                if one(of) && one(name) && !["svg", "pptx"].contains(&name) && !["ground.all", "axes.said", "show.readonly", "cutout.open", "table.effect"].contains(&word) {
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
