//! The tools for marking a PDF, in the row over it: they take the place of the reader's own while they are out, behind one button that stands first in both (`pane/bar.rs`). What they act on is the mark chosen, or the next one made.

use file_core::pdf_marks::{Kind, Mark, Rgb};

use super::drops::{Dropped, Lined, Ruled};
use super::hand::{dash_of, family_of, heads_of, Hand, Kit, DASHES, MARKERS};
use super::*;
use crate::i18n::phrase;
use crate::office_ui::{Card, Colors, Entry as Typed, List, Row, Swatch};
use crate::pane::Pane;
use crate::ribbon::{call, set, Act, Face, Hue, Set, Tool};

/// What the marking tools are drawn from.
#[derive(Clone, Default)]
pub(crate) struct Marked {
    /// They are out, in the reader's own tools' place.
    pub(crate) out: bool,
    hand: Option<Hand>,
    pub(crate) undo: bool,
    pub(crate) redo: bool,
    /// A part of a page is chosen, and the signatures are out.
    area: bool,
    signs: bool,
    /// The kind of what is chosen or in the hand, by which some tools do nothing.
    kind: Option<Kind>,
    kit: Kit,
}

const SIZES: [f32; 16] = [8., 9., 10., 11., 12., 14., 16., 18., 20., 24., 28., 36., 48., 64., 72., 96.];
/// The names of the faces every PDF reader has.
const FACES: [&str; 3] = ["Helvetica", "Times", "Courier"];

/// The shapes, each with its icon and its name, by the place the kit has it in.
const SHAPES: [(Hand, &str, &str); 8] = [
    (Hand::Line, "icons/minus.svg", phrase("Straight Line")),
    (Hand::Arrow, "icons/arrow-right.svg", phrase("Arrow")),
    (Hand::Box, "icons/square.svg", phrase("Rectangle")),
    (Hand::Round, "icons/squircle.svg", phrase("Rounded Rectangle")),
    (Hand::Oval, "icons/circle.svg", phrase("Oval")),
    (Hand::Bubble, "icons/speech-bubble.svg", phrase("Speech Bubble")),
    (Hand::Star, "icons/star.svg", phrase("Star")),
    (Hand::Hexagon, "icons/hexagon.svg", phrase("Hexagon")),
];

/// How a text box's lines stand, by the place the kit has it in.
const ALIGNS: [(&str, &str); 3] = [("icons/align-left.svg", phrase("Align Left")), ("icons/align-center.svg", phrase("Align Center")), ("icons/align-right.svg", phrase("Align Right"))];

fn shape_of(n: u8) -> Hand {
    SHAPES[(n as usize).min(SHAPES.len() - 1)].0
}

fn hue(c: Rgb) -> Hsla {
    Rgba { r: c[0], g: c[1], b: c[2], a: 1. }.into()
}

fn key_of(c: Rgb) -> SharedString {
    let [r, g, b] = c.map(|v| (v * 255.).round() as u8);
    format!("#{r:02X}{g:02X}{b:02X}").into()
}

fn rgb_of(key: &str) -> Option<Rgb> {
    let v = u32::from_str_radix(key.strip_prefix('#')?, 16).ok()?;
    Some([v >> 16 & 255, v >> 8 & 255, v & 255].map(|v| v as f32 / 255.))
}

/// One of the reader's.
macro_rules! on {
    ($does:expr) => {
        |p: &mut Pane, window, cx| {
            if let Some(reader) = p.reader.clone() {
                let does: fn(&mut Reader, &mut Window, &mut Context<Reader>) = $does;
                reader.update(cx, |r, cx| does(r, window, cx));
            }
        }
    };
}

/// One that drops a card from under its button.
macro_rules! drops {
    ($id:literal) => {
        |p: &mut Pane, window, cx| {
            let under = p.anchors.borrow().get($id).copied();
            if let (Some(reader), Some(under)) = (p.reader.clone(), under) {
                reader.update(cx, |r, cx| r.drop_card($id, under, window, cx));
            }
        }
    };
}

fn tool(id: &'static str, icon: &'static str, words: &'static str, act: Act<Pane>) -> Tool<Pane> {
    // A PDF is not written in as a text is, and these are its own (`Ribbon::writes`).
    call(id, icon, words, act).reads()
}

/// The button that puts the marking tools out and away.
pub(crate) fn mark_up(out: bool, live: bool) -> Tool<Pane> {
    tool("pdf-mark", "icons/pencil.svg", phrase("Mark Up"), on!(|r, window, cx| r.marks_turn(window, cx))).keys(crate::shortcuts::signs("pdf-mark")).lit(out).live(live)
}

/// The magnifier over the pages, and how it is set under its arrow.
pub(crate) fn magnifier(out: bool) -> Tool<Pane> {
    tool("pdf-magnifier", "icons/zoom-in-area.svg", phrase("Magnifier"), on!(|r, window, cx| r.magnify(window, cx))).keys("`").lit(out).kinds("pdf-glass", phrase("Magnifier Options"), crate::ribbon::Do::Call(drops!("pdf-glass")))
}

/// The row while they are out.
pub(crate) fn sets(n: &Marked, live: bool) -> Vec<Set<Pane>> {
    let held = |tool: Tool<Pane>, hand: Hand| tool.lit(n.hand == Some(hand));
    let is = |kinds: &[Kind]| n.kind.is_none_or(|k| kinds.contains(&k));
    let color = match n.kind {
        Some(Kind::Highlight) => n.kit.marker,
        Some(Kind::Underline | Kind::Strike) => n.kit.under,
        Some(Kind::Note) => n.kit.note,
        Some(Kind::Text) => n.kit.words,
        Some(Kind::Sign) => n.kit.sign,
        Some(Kind::Loupe) => n.kit.rim,
        _ => n.kit.line,
    };
    let shape = n.hand.filter(|h| SHAPES.iter().any(|s| s.0 == *h)).unwrap_or_else(|| shape_of(n.kit.shape));
    let mut all = vec![
        set(Hue::Text, vec![
            held(tool("pdf-highlight", "icons/highlight.svg", phrase("Highlight"), on!(|r, w, cx| r.take(Hand::Highlight, w, cx))), Hand::Highlight)
                .face(Face::Color(Some(hue(n.kit.marker))))
                .keys(crate::shortcuts::signs("pdf-highlight"))
                .kinds("pdf-marker", phrase("Highlight Color"), crate::ribbon::Do::Call(drops!("pdf-marker"))),
            held(tool("pdf-underline", "icons/underline.svg", phrase("Underline"), on!(|r, w, cx| r.take(Hand::Underline, w, cx))), Hand::Underline).keys(crate::shortcuts::signs("pdf-underline")),
            held(tool("pdf-strike", "icons/strikethrough.svg", phrase("Strikethrough"), on!(|r, w, cx| r.take(Hand::Strike, w, cx))), Hand::Strike).keys(crate::shortcuts::signs("pdf-strike")),
        ]),
        // Preview's order from here on.
        set(Hue::Put, vec![
            held(tool("pdf-draw", "icons/paintbrush.svg", phrase("Draw"), on!(|r, w, cx| r.take(Hand::Ink, w, cx))), Hand::Ink),
            tool("pdf-shape", SHAPES.iter().find(|s| s.0 == shape).map_or("icons/shapes.svg", |s| s.1), phrase("Shape"), on!(|r, w, cx| r.take(shape_of(Kit::now().shape), w, cx)))
                .lit(n.hand == Some(shape))
                .kinds("pdf-shapes", phrase("Shapes"), crate::ribbon::Do::Call(drops!("pdf-shapes"))),
            held(tool("pdf-text", "icons/square-letter-a.svg", phrase("Text Box"), on!(|r, w, cx| r.take(Hand::Text, w, cx))), Hand::Text),
            tool("pdf-sign", "icons/signature.svg", phrase("Sign"), drops!("pdf-sign")).lit(n.signs),
            held(tool("pdf-note", "icons/message-plus.svg", phrase("Note"), on!(|r, w, cx| r.take(Hand::Note, w, cx))), Hand::Note),
            held(tool("pdf-loupe", "icons/zoom-in-area.svg", phrase("Loupe"), on!(|r, w, cx| r.take(Hand::Loupe, w, cx))), Hand::Loupe),
        ]),
        set(Hue::Data, vec![tool("pdf-area", "icons/square-dashed.svg", phrase("Select Area"), on!(|r, w, cx| r.area_turn(w, cx))).lit(n.area || n.hand == Some(Hand::Area))]),
        // What does nothing to what is chosen is pale in its place.
        set(Hue::Look, vec![
            tool("pdf-width", "icons/stroke-width.svg", phrase("Line"), drops!("pdf-width")).live(is(&[Kind::Ink, Kind::Line, Kind::Box, Kind::Oval, Kind::Polygon])),
            tool("pdf-ink", "icons/palette.svg", phrase("Color"), drops!("pdf-ink")).face(Face::Color(Some(hue(color)))).live(n.kind != Some(Kind::Other)),
            tool("pdf-fill", "icons/bucket-droplet.svg", phrase("Fill"), drops!("pdf-fill")).face(Face::Color(n.kit.fill.map(hue))).live(is(&[Kind::Box, Kind::Oval, Kind::Polygon, Kind::Text])),
        ]),
        set(Hue::Text, vec![
            tool("pdf-face", "icons/typography.svg", phrase("Font"), drops!("pdf-face")),
            tool("pdf-size", "icons/a-large-small.svg", phrase("Font Size"), drops!("pdf-size")).face(Face::Words(neat(n.kit.size), 58.)),
            tool("pdf-bold", "icons/bold.svg", phrase("Bold"), on!(|r, _, cx| r.dress(|k| k.bold = !k.bold, cx))).lit(n.kit.bold),
            tool("pdf-italic", "icons/italic.svg", phrase("Italic"), on!(|r, _, cx| r.dress(|k| k.italic = !k.italic, cx))).lit(n.kit.italic),
            tool("pdf-align", ALIGNS[n.kit.align.min(2) as usize].0, phrase("Align"), drops!("pdf-align")),
        ]),
    ];
    for tool in &mut all[4].tools {
        tool.live = is(&[Kind::Text]);
    }
    for tool in all.iter_mut().flat_map(|s| &mut s.tools) {
        tool.live &= live;
    }
    // In a product with a head of its own there is no other place for it.
    if crate::host::acts_apart() {
        all.insert(0, set(Hue::Put, vec![mark_up(true, true)]));
    }
    all
}

fn neat(v: f32) -> String {
    if v.fract() == 0. { format!("{v:.0}") } else { format!("{v:.1}") }
}

impl Reader {
    /// The marking tools out or away. Away, the tool in the hand is put away with them.
    pub(crate) fn marks_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.marking.out && self.refuse(cx) {
            return;
        }
        self.put_down(window, cx);
        self.marking.out = !self.marking.out;
        (self.marking.hand, self.marking.area) = (None, None);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// What the tools are drawn from.
    pub(crate) fn marked(&self, cx: &App) -> Marked {
        let mark = self.marking.chosen.and_then(|c| self.marking.mark(c));
        let (undo, redo) = self.can_step();
        Marked { area: self.marking.area.is_some(), signs: self.signer.read(cx).is_out(), out: self.marking.out, hand: self.marking.hand, undo, redo, kind: mark.as_ref().map(|m| m.kind).or(self.marking.hand.map(Hand::kind)), kit: self.kit_here(mark.as_ref()) }
    }

    /// The kit as the mark chosen has it, where one is.
    fn kit_here(&self, mark: Option<&Mark>) -> Kit {
        let mut kit = Kit::now();
        let Some(m) = mark else { return kit };
        let ink = m.ink.unwrap_or([0.; 3]);
        match m.kind {
            Kind::Highlight => kit.marker = ink,
            Kind::Underline | Kind::Strike => kit.under = ink,
            Kind::Note => kit.note = ink,
            Kind::Text => {
                kit.fill = m.fill;
                (kit.words, kit.size, kit.bold, kit.italic, kit.align) = (m.face.ink, m.face.size, m.face.bold, m.face.italic, m.face.align);
                kit.family = (0..3).find(|n| family_of(*n) == m.face.family).unwrap_or(0);
            }
            Kind::Sign => kit.sign = ink,
            Kind::Loupe => kit.rim = ink,
            _ => {
                (kit.line, kit.fill, kit.wide) = (ink, m.fill, m.wide);
                kit.dash = DASHES.iter().position(|d| *d == m.dash).unwrap_or(0) as u8;
                if m.kind == Kind::Line {
                    kit.heads = u8::from(m.heads.1) | u8::from(m.heads.0) << 1;
                }
            }
        }
        kit
    }

    /// Something of how a mark looks changed: of the one chosen, and of the next ones made like it.
    pub(crate) fn dress(&mut self, change: impl Fn(&mut Kit), cx: &mut Context<Self>) {
        let chosen = self.marking.chosen.and_then(|c| Some((c, self.marking.mark(c)?)));
        let mut kit = self.kit_here(chosen.as_ref().map(|c| &c.1));
        change(&mut kit);
        Kit::keep(&change, cx);
        if let Some((named, was)) = chosen.filter(|(_, m)| m.kind != Kind::Other) {
            let mut now = was.clone();
            match was.kind {
                Kind::Highlight => now.ink = Some(kit.marker),
                Kind::Underline | Kind::Strike => now.ink = Some(kit.under),
                Kind::Note => now.ink = Some(kit.note),
                Kind::Text => {
                    now.fill = kit.fill;
                    now.face = kit.face();
                    self.fit_words(&mut now, named.0, true);
                }
                Kind::Sign => now.ink = Some(kit.sign),
                Kind::Loupe => now.ink = Some(kit.rim),
                _ => {
                    (now.ink, now.fill, now.wide, now.dash) = (Some(kit.line), kit.fill.filter(|_| matches!(was.kind, Kind::Box | Kind::Oval | Kind::Polygon)), kit.wide, dash_of(kit.dash));
                    if was.kind == Kind::Line {
                        now.heads = heads_of(kit.heads);
                    }
                    if matches!(was.kind, Kind::Ink | Kind::Line | Kind::Polygon) {
                        now.bound();
                    }
                }
            }
            self.change_mark(named, None, |m| *m = now, cx);
        }
        cx.notify();
    }

    /// The color a tool or a menu gives what is chosen.
    fn recolor(&mut self, what: &str, to: Option<Rgb>, cx: &mut Context<Self>) {
        let kind = self.marking.chosen.and_then(|c| self.marking.mark(c)).map(|m| m.kind).or(self.marking.hand.map(Hand::kind));
        match (what, to) {
            ("pdf-fill", to) => self.dress(|k| k.fill = to, cx),
            (_, None) => {}
            ("pdf-marker", Some(c)) => {
                // Its color alone is asked for: words chosen wait to be marked, and a mark of another kind keeps its own.
                if kind == Some(Kind::Highlight) { self.dress(|k| k.marker = c, cx) } else { Kit::keep(|k| k.marker = c, cx) }
            }
            (_, Some(c)) => match kind {
                Some(Kind::Highlight) => self.dress(|k| k.marker = c, cx),
                Some(Kind::Underline | Kind::Strike) => self.dress(|k| k.under = c, cx),
                Some(Kind::Note) => self.dress(|k| k.note = c, cx),
                Some(Kind::Text) => self.dress(|k| k.words = c, cx),
                Some(Kind::Sign) => self.dress(|k| k.sign = c, cx),
                Some(Kind::Loupe) => self.dress(|k| k.rim = c, cx),
                _ => self.dress(|k| k.line = c, cx),
            },
        }
        cx.notify();
    }

    /// A tool's card dropped from under it, or put away where it is out.
    pub(crate) fn drop_card(&mut self, what: &'static str, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.marked(cx);
        if what == "pdf-shapes" {
            let now = shape_of(n.kit.shape);
            let items = SHAPES.iter().map(|(hand, _, name)| (t(name), MenuDo::Read(ReadDo::Take(*hand), *hand == now))).collect();
            return cx.emit(ReaderEvent::Menu(point(under.left(), under.bottom() + px(4.)), items));
        }
        match what {
            "pdf-glass" => return self.glass_menu(under, cx),
            "pdf-sign" => return self.sign_card(under, window, cx),
            "pdf-align" => {
                let items = ALIGNS.iter().enumerate().map(|(ix, (_, name))| (t(name), MenuDo::Read(ReadDo::Align(ix as u8), ix as u8 == n.kit.align))).collect();
                return cx.emit(ReaderEvent::Menu(point(under.left(), under.bottom() + px(4.)), items));
            }
            "pdf-width" => {
                let ends = self.marking.chosen.and_then(|c| self.marking.mark(c)).is_some_and(|m| m.kind == Kind::Line);
                let now = Lined { wide: n.kit.wide, dash: n.kit.dash, heads: ends.then_some(n.kit.heads) };
                return self.drops.update(cx, |d, cx| d.turn(Dropped::Line(now), under, window, cx));
            }
            _ => {}
        }
        let palette = || [0x4472C4, 0xED7D31, 0xFFC000, 0x70AD47, 0x5B9BD5, 0x7030A0, 0xE64980, 0x808080u32].into_iter().map(shades).collect();
        let marker = what == "pdf-marker" || what == "pdf-ink" && matches!(n.kind, Some(Kind::Highlight | Kind::Note));
        let card = match what {
            _ if marker => {
                let now = if n.kind == Some(Kind::Note) { n.kit.note } else { n.kit.marker };
                Card::Colors(Colors { theme: Vec::new(), standard: MARKERS.iter().map(|(_, c)| Swatch { key: key_of(*c), color: hue(*c) }).collect(), none: None, chosen: Some(key_of(now)), more: Vec::new() })
            }
            "pdf-fill" => Card::Colors(Colors { theme: palette(), standard: Colors::standard(), none: Some(Row::new("none", t("No Color"))), chosen: Some(n.kit.fill.map_or("none".into(), key_of)), more: Vec::new() }),
            "pdf-ink" => {
                let now = match n.kind {
                    Some(Kind::Underline | Kind::Strike) => n.kit.under,
                    Some(Kind::Text) => n.kit.words,
                    Some(Kind::Sign) => n.kit.sign,
                    Some(Kind::Loupe) => n.kit.rim,
                    _ => n.kit.line,
                };
                let mut standard = vec![Swatch { key: "#000000".into(), color: black() }];
                standard.extend(Colors::standard().into_iter().take(9));
                Card::Colors(Colors { theme: palette(), standard, none: None, chosen: Some(key_of(now)), more: Vec::new() })
            }
            "pdf-size" => Card::List(List { rows: SIZES.iter().map(|s| Row::new(neat(*s), neat(*s))).collect(), chosen: Some(neat(n.kit.size).into()), width: 96., entry: Typed::Value }),
            "pdf-face" => Card::List(List { rows: FACES.iter().enumerate().map(|(ix, f)| Row { face: Some(if ix == 1 { "Times New Roman".into() } else { SharedString::from(*f) }), ..Row::new(ix.to_string(), *f) }).collect(), chosen: Some(n.kit.family.to_string().into()), width: 170., entry: Typed::None }),
            _ => return,
        };
        self.picker.update(cx, |p, cx| p.open(what, under, card, window, cx));
    }

    /// Whether the words of a control of the row are written over in it, by what it dropped.
    pub(crate) fn writes_box(&self, id: &str, cx: &App) -> bool {
        self.picker.read(cx).writes(id)
    }

    /// Something of how lines are drawn chosen in their card.
    pub(super) fn rule(&mut self, what: &Ruled, cx: &mut Context<Self>) {
        match *what {
            Ruled::Wide(wide) => self.dress(|k| k.wide = wide, cx),
            Ruled::Dash(dash) => self.dress(|k| k.dash = dash, cx),
            Ruled::Heads(heads) => self.dress(|k| k.heads = heads, cx),
        }
    }

    /// A choice made in one of them.
    pub(super) fn card_chose(&mut self, what: &'static str, key: &str, cx: &mut Context<Self>) {
        match what {
            "pdf-size" => {
                if let Some(size) = key.trim().replace(',', ".").parse::<f32>().ok().filter(|s| s.is_finite()) {
                    self.dress(|k| k.size = size.clamp(4., 400.), cx);
                }
            }
            "pdf-face" => {
                if let Ok(n) = key.parse::<u8>() {
                    self.dress(|k| k.family = n, cx);
                }
            }
            _ => self.recolor(what, rgb_of(key), cx),
        }
    }

    /// What a right click offers of the marks: for one under the pointer, or for the words chosen.
    pub(super) fn marks_menu(&mut self, at: Point<Pixels>, items: &mut Vec<(&'static str, MenuDo)>, cx: &App) {
        let may = self.marking.may().mark;
        let item = |name, what| (name, MenuDo::Read(what, false));
        let on = self.mark_at(at).filter(|_| self.sel.is_none() || !self.marked_words(at));
        if let Some((named, mark)) = on {
            self.marking.chosen = Some(named);
            items.clear();
            items.push(item(t("Copy"), ReadDo::CopyMark));
            if !may || mark.held {
                items.push(item(t("Show Note"), ReadDo::Note));
                return;
            }
            items.insert(0, item(t("Cut"), ReadDo::CutMark));
            items.push(("", MenuDo::Rule));
            items.push(match mark.kind {
                Kind::Text => item(t("Edit Text"), ReadDo::Write),
                _ if mark.words.trim().is_empty() => item(t("Add Note"), ReadDo::Note),
                _ => item(t("Edit Note"), ReadDo::Note),
            });
            if mark.kind == Kind::Highlight {
                items.push(("", MenuDo::Rule));
                items.extend(MARKERS.iter().map(|(name, c)| (t(name), MenuDo::Read(ReadDo::Color(key_of(*c).to_string()), mark.ink.map(key_of) == Some(key_of(*c))))));
            }
            items.push(("", MenuDo::Rule));
            items.push(item(t("Delete"), ReadDo::Delete));
            return;
        }
        if may && self.sel.is_some() {
            items.push(("", MenuDo::Rule));
            items.push(item(t("Highlight"), ReadDo::Mark(Kind::Highlight)));
            items.push(item(t("Underline"), ReadDo::Mark(Kind::Underline)));
            items.push(item(t("Strikethrough"), ReadDo::Mark(Kind::Strike)));
        }
        if may && super::hand::copied(cx).is_some() {
            items.push(("", MenuDo::Rule));
            items.push(item(t("Paste"), ReadDo::Paste(f32::from(at.x) as i32, f32::from(at.y) as i32)));
        }
    }

    /// Whether a point is in the words chosen.
    fn marked_words(&self, at: Point<Pixels>) -> bool {
        self.on_page(at).and_then(|(page, x, y)| Some((page, self.words_of(page)?.on(x, y)?))).is_some_and(|spot| self.sel.is_some_and(|(from, to)| from <= spot && spot < to))
    }

    pub(super) fn marks_do(&mut self, what: ReadDo, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.marking.chosen;
        match (what, chosen) {
            (ReadDo::Mark(kind), _) => self.mark_words(kind, cx),
            (ReadDo::Take(hand), _) => {
                Kit::keep(|k| k.shape = SHAPES.iter().position(|s| s.0 == hand).unwrap_or(0) as u8, cx);
                if self.marking.hand != Some(hand) {
                    self.take(hand, window, cx);
                }
            }
            (ReadDo::Align(n), _) => self.dress(|k| k.align = n, cx),
            (ReadDo::Color(key), Some(_)) => {
                if let Some(c) = rgb_of(&key) {
                    self.dress(|k| k.marker = c, cx);
                }
            }
            (ReadDo::Note, Some(named)) => self.open_card(named, window, cx),
            (ReadDo::Write, Some(named)) => self.write_in(named, window, cx),
            (ReadDo::Delete, Some(named)) => self.cut_mark(named, cx),
            (ReadDo::CopyMark, Some(named)) => self.copy_mark(named, cx),
            (ReadDo::CutMark, Some(named)) => {
                self.copy_mark(named, cx);
                self.cut_mark(named, cx);
            }
            (ReadDo::Paste(x, y), _) => drop(self.paste_mark(Some(point(px(x as f32), px(y as f32))), cx)),
            (ReadDo::Pick(leaf, ix, key, _), _) => {
                if let Some(field) = self.marking.fields.get(&leaf).and_then(|f| f.get(ix)).cloned() {
                    self.fill(&field, file_core::pdf_marks::Filled::Words(key), None, cx);
                }
            }
            _ => {}
        }
    }

    /// What stands over the window for the tools: the card one dropped.
    pub(crate) fn over(&self) -> AnyElement {
        div().absolute().inset_0().child(self.picker.clone()).child(self.signer.clone()).child(self.drops.clone()).into_any_element()
    }

    pub(crate) fn name_over(&self, scrollers: &crate::scroll::Scrollers, cx: &App) {
        self.picker.read(cx).name(scrollers);
        self.signer.read(cx).name(scrollers);
        if self.drops.read(cx).is_out() {
            scrollers.over();
        }
    }
}

/// A color from light to dark.
fn shades(c: u32) -> Vec<Swatch> {
    let base: Hsla = rgb(c).into();
    [0.88, 0.72, base.l, 0.36, 0.22].into_iter().map(|l| Hsla { l, ..base }).map(|c| Swatch { key: key_of({ let c = Rgba::from(c); [c.r, c.g, c.b] }), color: c }).collect()
}

impl ReadDo {
    pub(crate) fn icon(&self) -> &'static str {
        match self {
            ReadDo::Copy | ReadDo::CopyMark | ReadDo::PageCopy(_) => "icons/copy.svg",
            ReadDo::CutMark | ReadDo::PageCut(_) => "icons/scissors.svg",
            ReadDo::Paste(..) | ReadDo::PagePaste(_) => "icons/clipboard.svg",
            ReadDo::PagePrint(_) => "icons/printer.svg",
            ReadDo::Lens(super::glass::Lens::Square(on)) => if *on { "icons/square.svg" } else { "icons/circle.svg" },
            ReadDo::Lens(super::glass::Lens::Zoom(_)) => "icons/zoom-in-area.svg",
            ReadDo::Lens(super::glass::Lens::Wide(_)) => "icons/arrows-maximize.svg",
            ReadDo::SelectAll => "icons/select-all.svg",
            ReadDo::Two => "icons/book-open.svg",
            ReadDo::Turn => "icons/rotate-clockwise.svg",
            ReadDo::Night => "icons/moon.svg",
            ReadDo::Mark(Kind::Underline) => "icons/underline.svg",
            ReadDo::Mark(Kind::Strike) => "icons/strikethrough.svg",
            ReadDo::Mark(_) | ReadDo::Color(_) => "icons/highlight.svg",
            ReadDo::Take(hand) => SHAPES.iter().find(|s| s.0 == *hand).map_or("icons/shapes.svg", |s| s.1),
            ReadDo::Note => "icons/message.svg",
            ReadDo::Write => "icons/pencil.svg",
            ReadDo::Delete | ReadDo::PageGone(_) => "icons/trash.svg",
            ReadDo::Pick(..) => "icons/list-details.svg",
            ReadDo::PageTurn(_, 3) => "icons/rotate.svg",
            ReadDo::PageTurn(..) => "icons/rotate-clockwise.svg",
            ReadDo::PageBlank(_) => "icons/file-plus.svg",
            ReadDo::PageFile(_) => "icons/file-import.svg",
            ReadDo::PageOut(_) => "icons/device-floppy.svg",
            ReadDo::PageWhole(_) => "icons/crop.svg",
            ReadDo::Align(n) => ALIGNS[(*n).min(2) as usize].0,
            ReadDo::Speak(true) => "icons/volume.svg",
            ReadDo::Speak(false) => "icons/volume-x.svg",
        }
    }

    /// Words of the file's own, where a choice is one of those.
    pub(crate) fn said(&self) -> Option<&str> {
        match self {
            ReadDo::Pick(_, _, _, said) => Some(said),
            _ => None,
        }
    }
}
