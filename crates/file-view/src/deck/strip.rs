//! What the words or the shape chosen are, for the tools that say so
//! (`tools.rs`), what those tools drop, and the place and the zoom at the
//! right end of the pages' names. What drops is the strips' own `Picker`
//! (`office_ui.rs`).

use deckcraft_color::{ColorTransform, Rgba, SchemeSlot};
use deckcraft_engine::geom::{self, Point as At2};
use deckcraft_engine::ToolKind;
use deckcraft_model::resolve::{self, Ctx};
use deckcraft_model::style::ColorRef;
use deckcraft_model::text::{Align, Anchor, AutoFit, Bullet, Caps, Paragraph, RunProps, Spacing, Strike, TextDir};

use super::view::Way;
use super::*;
use crate::viewer::Press;
use crate::office_ui::{Card, Cell as Cell2, Cells, Colors, Entry, Face, List as Rows, Lit, Row, Swatch};
use crate::menu;
use crate::ribbon::row_on;

/// The most runs of letters looked through for what they share.
const MOST: usize = 600;

/// What the words at the selection are: of one kind, of none, or mixed.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Look {
    /// The family and the size, with none where there are two.
    pub font: Option<String>,
    pub size: Option<f64>,
    pub bold: Lit,
    pub italic: Lit,
    pub underline: Lit,
    pub strike: Lit,
    pub color: Option<Rgba>,
    pub align: Option<Align>,
    pub bullets: Lit,
    pub numbers: Lit,
    /// Over the line, and under it.
    pub over: Lit,
    pub under: Lit,
    pub marker: Option<Rgba>,
    /// Where the words stand in their box, in how many columns, and their
    /// lines' spacing where it is so many lines.
    pub anchor: Option<Anchor>,
    pub columns: u32,
    pub lines: Option<f64>,
    /// The first paragraph's left indent, its first line's, and the space
    /// over and under it, in points.
    pub measures: [f64; 4],
    /// There are words, or a place for them.
    pub words: bool,
    /// The list the lines are in, all in one: whether it is of bullets, and
    /// the sign or how it counts.
    pub list: Option<(bool, String)>,
    /// The number the first line's list begins at.
    pub start: Option<u32>,
    /// The room round the words, in points: left, top, right, bottom.
    pub air: [f64; 4],
    /// How the letters are shown, and how far apart they are, in points.
    pub caps: Option<Caps>,
    pub apart: Option<f64>,
    pub shadow: Lit,
    /// Some of them have a line round them.
    pub edged: bool,
    /// The way the words run in their box, how they fit it, and whether
    /// their lines break at its edge.
    pub way: Option<TextDir>,
    pub fit: Option<AutoFit>,
    pub wraps: bool,
}

/// The way words run, by the engine's word for it.
pub(super) fn text_way(dir: &str) -> TextDir {
    match dir {
        "rotate90" => TextDir::Vertical,
        "rotate270" => TextDir::Vertical270,
        "stacked" => TextDir::Stacked,
        _ => TextDir::Horizontal,
    }
}

/// The one answer all give, if they give one.
fn same<T: PartialEq + Clone>(all: &[T]) -> Option<T> {
    let first = all.first()?;
    all.iter().all(|x| x == first).then(|| first.clone())
}

impl Look {
    pub(super) fn of(pane: &DeckPane) -> Look {
        pane.state().map(|st| Look::at(st, &pane.pending)).unwrap_or_default()
    }

    pub(super) fn at(st: &DocState, pending: &[(&'static str, Value)]) -> Look {
        let Some(ctx) = st.current_slide().and_then(|s| Ctx::for_slide(&st.doc, s)) else { return Look::default() };
        let mut runs: Vec<RunProps> = Vec::new();
        let mut paras: Vec<deckcraft_model::text::ParaProps> = Vec::new();
        let mut take = |shape: &Shape, p: &Paragraph, props: &[RunProps]| {
            paras.push(resolve::para(&ctx, shape, p));
            runs.extend(props.iter().map(|r| resolve::run(&ctx, shape, p, r)));
        };
        let of = |p: &Paragraph| if p.runs.is_empty() { vec![p.end_props.clone()] } else { p.runs.iter().map(|r| r.props.clone()).collect() };
        let default = [RunProps::default()];
        match st.selection.text.as_ref().filter(|t| !t.notes) {
            Some(t) => {
                let (Some(shape), Some(body)) = (st.shape(t.shape), place::body(st, t)) else { return Look::default() };
                let cell = Shape::default();
                let shape = if t.cell.is_some() { &cell } else { shape };
                let (a, b) = t.ordered();
                for (n, p) in body.paragraphs.iter().enumerate().skip(a.0).take(b.0 - a.0 + 1) {
                    let props = if t.is_range() {
                        let (from, to) = (if n == a.0 { a.1 } else { 0 }, if n == b.0 { b.1 } else { usize::MAX });
                        let mut at = 0;
                        let mut some: Vec<RunProps> = p.runs.iter().filter(|r| {
                            let start = at;
                            at += r.char_len();
                            start < to && at > from
                        }).map(|r| r.props.clone()).collect();
                        if some.is_empty() && p.runs.is_empty() {
                            some = of(p);
                        }
                        some
                    } else {
                        vec![edit::props_at(body, a)]
                    };
                    take(shape, p, &props);
                }
                if body.paragraphs.is_empty() {
                    take(shape, &Paragraph::default(), &default);
                }
            }
            None => {
                for shape in st.selected_shapes() {
                    if let ShapeKind::Table(table) = &shape.kind {
                        let cell = Shape::default();
                        let last = (table.n_rows().saturating_sub(1), table.n_cols().saturating_sub(1));
                        let (from, to) = cells::chosen(st).map_or(((0, 0), last), |(_, a, b)| (a, b));
                        for p in cells::within(table, from, to).into_iter().filter_map(|(r, c)| table.cell(r, c)).flat_map(|c| &c.text.paragraphs).take(MOST) {
                            take(&cell, p, &of(p));
                        }
                    } else if let (ShapeKind::Shape, Some(text)) = (&shape.kind, &shape.text) {
                        for p in text.paragraphs.iter().take(MOST) {
                            take(shape, p, &of(p));
                        }
                        if text.paragraphs.is_empty() {
                            take(shape, &Paragraph::default(), &default);
                        }
                    }
                }
            }
        }
        let words = !paras.is_empty();
        if words && runs.is_empty() {
            runs.push(RunProps::default());
        }
        let lit = |f: &dyn Fn(&RunProps) -> bool| Lit::of(runs.iter().map(f));
        let mut look = Look {
            font: same(&runs.iter().map(|r| resolve::font_family(&ctx, r)).collect::<Vec<_>>()),
            size: same(&runs.iter().map(|r| r.size.unwrap_or(18.)).collect::<Vec<_>>()),
            bold: lit(&|r| r.bold == Some(true)),
            italic: lit(&|r| r.italic == Some(true)),
            underline: lit(&|r| r.underline.as_deref().is_some_and(|u| u != "none")),
            strike: lit(&|r| r.strike.is_some_and(|s| s != Strike::None)),
            color: same(&runs.iter().map(|r| resolve::text_color(&ctx, r)).collect::<Vec<_>>()),
            align: same(&paras.iter().map(|p| p.align.unwrap_or(Align::Left)).collect::<Vec<_>>()),
            bullets: Lit::of(paras.iter().map(|p| matches!(p.bullet, Some(Bullet::Char { .. } | Bullet::Picture { .. })))),
            numbers: Lit::of(paras.iter().map(|p| matches!(p.bullet, Some(Bullet::AutoNum { .. })))),
            over: lit(&|r| r.baseline.is_some_and(|b| b > 0.)),
            under: lit(&|r| r.baseline.is_some_and(|b| b < 0.)),
            marker: same(&runs.iter().map(|r| r.highlight.as_ref().map(|c| ctx.color(c, None))).collect::<Vec<_>>()).flatten(),
            anchor: None,
            columns: 1,
            lines: same(&paras.iter().map(|p| match p.line_spacing {
                None => Some(1.),
                Some(Spacing::Pct(v)) => Some((v * 100.).round() / 100.),
                Some(Spacing::Pts(_)) => None,
            }).collect::<Vec<_>>()).flatten(),
            measures: paras.first().map_or([0.; 4], |p| {
                let size = runs.first().and_then(|r| r.size).unwrap_or(18.);
                let room = |s: Option<Spacing>| match s {
                    Some(Spacing::Pts(v)) => v,
                    Some(Spacing::Pct(v)) => v * size,
                    None => 0.,
                };
                [p.margin_left.unwrap_or(0.), p.indent.unwrap_or(0.), room(p.space_before), room(p.space_after)]
            }),
            words,
            list: same(&paras.iter().map(|p| match &p.bullet {
                Some(Bullet::Char { char }) => Some((true, char.clone())),
                Some(Bullet::AutoNum { scheme, .. }) => Some((false, scheme.clone())),
                _ => None,
            }).collect::<Vec<_>>()).flatten(),
            start: paras.iter().find_map(|p| if let Some(Bullet::AutoNum { start_at, .. }) = &p.bullet { Some(*start_at) } else { None }),
            air: [7.2, 3.6, 7.2, 3.6],
            caps: same(&runs.iter().map(|r| r.caps.unwrap_or(Caps::None)).collect::<Vec<_>>()),
            apart: same(&runs.iter().map(|r| r.spacing.unwrap_or(0.)).collect::<Vec<_>>()),
            shadow: lit(&|r| r.shadow.is_some()),
            edged: runs.iter().any(|r| r.outline.as_ref().is_some_and(|l| l.fill.as_ref().is_some_and(|f| !f.is_none()))),
            way: None,
            fit: None,
            wraps: true,
        };
        // The box they stand in; a cell has its own.
        let writing = st.selection.text.as_ref().filter(|t| !t.notes);
        let shape = writing.map(|t| t.shape).or(st.selection.shapes.first().copied()).and_then(|id| st.shape(id));
        match (shape.map(|s| (&s.kind, s)), writing.and_then(|t| t.cell)) {
            (Some((ShapeKind::Table(t), _)), cell) => {
                let (r, c) = cell.or(st.selection.cells.map(|c| c.1)).unwrap_or((0, 0));
                let cell = t.cell(r, c);
                look.anchor = Some(cell.and_then(|c| c.anchor).unwrap_or(Anchor::Top));
                look.way = Some(cell.and_then(|c| c.vertical).unwrap_or(TextDir::Horizontal));
                if let Some([l, r, t, b]) = cell.and_then(|c| c.margins) {
                    look.air = [l, t, r, b];
                }
            }
            (Some((ShapeKind::Shape, shape)), _) => {
                let body = resolve::body(&ctx, shape);
                (look.anchor, look.columns) = (Some(body.anchor.unwrap_or(Anchor::Top)), body.columns.unwrap_or(1).max(1));
                (look.way, look.fit, look.wraps) = (Some(body.vert.unwrap_or(TextDir::Horizontal)), Some(body.autofit.unwrap_or(AutoFit::None)), body.wrap.unwrap_or(true));
                look.air = [body.inset_l.unwrap_or(7.2), body.inset_t.unwrap_or(3.6), body.inset_r.unwrap_or(7.2), body.inset_b.unwrap_or(3.6)];
            }
            _ => {}
        }
        // What the next words typed will have.
        for (id, p) in pending {
            let on = if p["on"] == json!(true) { Lit::On } else { Lit::Off };
            match *id {
                "format.bold" => look.bold = on,
                "format.italic" => look.italic = on,
                "format.underline" => look.underline = on,
                "format.strikethrough" => look.strike = on,
                "format.font" => look.font = p["family"].as_str().map(|f| resolve::font_family(&ctx, &RunProps { font: Some(f.into()), ..Default::default() })),
                "format.size" => look.size = p["size"].as_f64(),
                "format.color" => look.color = color_of(&p["color"]).map(|c| ctx.color(&c, None)),
                _ => {}
            }
        }
        look
    }

    /// The ways words run, for a shape's and a cell's.
    pub(super) fn way_rows(&self) -> Vec<menu::Entry> {
        let way = |dir: &str, icon: &'static str, words: &'static str| row_on("format.direction", json!({ "dir": dir }), icon, t(words), self.way == Some(text_way(dir)));
        vec![way("horizontal", "icons/text-direction-ltr.svg", phrase("Horizontal")), way("rotate90", "icons/arrow-down.svg", phrase("Rotate All Text 90°")), way("rotate270", "icons/arrow-up.svg", phrase("Rotate All Text 270°")), way("stacked", "icons/arrows-vertical.svg", phrase("Stacked|text"))]
    }
}

/// A color as the engine's commands are given one.
pub(super) fn color_of(v: &Value) -> Option<ColorRef> {
    match v {
        Value::String(s) if s.starts_with('#') => Rgba::from_hex(s).map(ColorRef::rgb),
        Value::String(s) => SchemeSlot::from_xml(s).map(ColorRef::scheme),
        Value::Object(o) => {
            let mut c = ColorRef::scheme(SchemeSlot::from_xml(o.get("scheme")?.as_str()?)?);
            c.mods.extend(o.iter().filter_map(|(k, v)| ColorTransform::from_xml(k, v.as_i64().map(|v| v as i32))));
            Some(c)
        }
        _ => None,
    }
}

pub(super) fn hsla(c: Rgba) -> Hsla {
    gpui::Rgba { r: c.r as f32 / 255., g: c.g as f32 / 255., b: c.b as f32 / 255., a: c.a as f32 / 255. }.into()
}

/// The deck's theme as a palette has it: ten colors, each with the five
/// lighter and darker ones Office gives it.
fn theme_colors(ctx: &Ctx) -> Vec<Vec<Swatch>> {
    let slots = ["bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6"];
    slots
        .iter()
        .map(|slot| {
            let base = color_of(&json!(slot)).map(|c| ctx.color(&c, None)).unwrap_or(Rgba::WHITE);
            let light = (base.r.max(base.g).max(base.b) as u32 + base.r.min(base.g).min(base.b) as u32) / 2;
            // Thousandths of a percent of its lightness, and how much is
            // added.
            let steps: [(i32, i32); 5] = if light > 203 {
                [(95000, 0), (85000, 0), (75000, 0), (65000, 0), (50000, 0)]
            } else if light < 51 {
                [(50000, 50000), (65000, 35000), (75000, 25000), (85000, 15000), (95000, 5000)]
            } else {
                [(20000, 80000), (40000, 60000), (60000, 40000), (75000, 0), (50000, 0)]
            };
            let more = steps.iter().map(|(m, o)| if *o == 0 { json!({"scheme": slot, "lumMod": m}) } else { json!({"scheme": slot, "lumMod": m, "lumOff": o}) });
            std::iter::once(json!(slot)).chain(more).filter_map(|v| Some(Swatch { color: hsla(ctx.color(&color_of(&v)?, None)), key: v.to_string().into() })).collect()
        })
        .collect()
}

/// A preset's outline at a size, as lines a window can draw.
pub(super) fn outline(name: &str, w: f64, h: f64) -> Vec<Vec<At2>> {
    let Some(shape) = geom::preset::build(name, w, h, &[]) else { return Vec::new() };
    let mut out: Vec<Vec<At2>> = Vec::new();
    for sub in shape.paths.iter().filter(|p| p.stroke || p.fill != geom::preset::FillMode::None) {
        geom::preset_flatten(&sub.path, &mut |el| match el {
            geom::PathEl::MoveTo(p) => out.push(vec![p]),
            geom::PathEl::LineTo(p) => {
                if let Some(l) = out.last_mut() {
                    l.push(p)
                }
            }
            _ => {}
        });
    }
    out.retain(|l| l.len() > 1);
    out
}

const WIDTHS: [f64; 6] = [0.5, 1., 1.5, 2.25, 3., 6.];

impl DeckPane {
    /// Which slide of how many, for the foot: none of none while it is read.
    pub(crate) fn which_page(&self) -> crate::viewer::PageAt {
        let (all, at) = self.state().map_or((0, 0), |d| (d.doc.slides.len(), d.selection.slide));
        crate::viewer::PageAt { here: at + 1, all }
    }

    /// How large its slides are, for the foot.
    pub(crate) fn size_now(&self) -> crate::viewer::SizeNow {
        crate::viewer::SizeNow { fit: self.fit, percent: self.percent(), fits: Some(phrase("Fit Slide")), wide: true, whole: None }
    }

    /// What the foot has of a deck: the notes, the comments and the show.
    pub(crate) fn foot_presses(&self) -> Vec<Press> {
        // A layout has none of them.
        if self.slide_now().is_none() || self.mastering() {
            return Vec::new();
        }
        let press = |id, icon, words, on| Press { id, icon, words, on };
        vec![
            press("foot-notes", "icons/notes.svg", phrase("Notes"), self.way == Way::Slide && super::more::notes_out()),
            press("foot-comments", "icons/message.svg", phrase("Comments"), false),
            press("foot-show", "icons/play.svg", phrase("Slide Show"), false),
        ]
    }

    /// One of them pressed, `under` where it stands.
    pub(crate) fn foot_press(&mut self, id: &str, under: Option<Bounds<Pixels>>, window: &mut Window, cx: &mut Context<Self>) {
        match id {
            // Seen another way there are none to be out: the press has the slide again, and them.
            "foot-notes" if self.way != Way::Slide => {
                self.way_turn(Way::Slide, cx);
                super::more::notes_turn(true, cx);
            }
            "foot-notes" => super::more::notes_turn(!super::more::notes_out(), cx),
            "foot-comments" => {
                let Some(under) = under else { return };
                let mut rows = vec![crate::menu::Entry::choice("ask:comment", "icons/message-plus.svg", t("New Comment"))];
                let said = self.comment_rows(None);
                if !said.is_empty() {
                    rows.push(crate::menu::Entry::Rule);
                    rows.extend(said);
                }
                self.menus.show_under("deck-foot-comments", under, rows);
            }
            "foot-show" => self.present(true, false, window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// The words on all its slides, those of tables and groups among them and
    /// the notes not. A slide's are counted once for as long as it is as it was.
    pub(crate) fn words_said(&self) -> usize {
        fn body(text: &deckcraft_model::text::TextBody) -> usize {
            wordcraft_doc::count_words(&text.text())
        }
        fn all(shapes: &[Shape]) -> usize {
            let own = |s: &Shape| match &s.kind {
                ShapeKind::Group { children, .. } => all(children),
                ShapeKind::Table(t) => t.rows.iter().flat_map(|r| &r.cells).map(|c| body(&c.text)).sum(),
                _ => 0,
            };
            shapes.iter().map(|s| s.text.as_ref().map_or(0, body) + own(s)).sum()
        }
        let Some(deck) = self.deck() else { return 0 };
        let mut had = self.counted.borrow_mut();
        let was = std::mem::take(&mut *had);
        let mut sum = 0;
        for slide in &deck.slides {
            let key = Arc::as_ptr(slide);
            let n = was.get(&key).map_or_else(|| all(&slide.shapes), |(_, n)| *n);
            sum += n;
            had.insert(key, (slide.clone(), n));
        }
        sum
    }

    /// What the foot says of the slide, or of the file, and its sign.
    pub(crate) fn foot_note(&self) -> Option<(&'static str, &'static str)> {
        if matches!(self.kept, Kept::Apart) {
            return Some(("icons/info-circle.svg", phrase("Saved only under another name")));
        }
        self.state().and_then(|d| d.current_slide()).filter(|s| s.hidden).map(|_| ("icons/eye-off.svg", phrase("Hidden")))
    }

    /// The fill and the outline of the first shape chosen, where each is
    /// one color.
    pub(super) fn shape_colors(&self) -> (Option<Hsla>, Option<Hsla>) {
        let Some(st) = self.state() else { return (None, None) };
        let (Some(shape), Some(ctx)) = (st.selected_shapes().first().copied(), st.current_slide().and_then(|s| Ctx::for_slide(&st.doc, s))) else { return (None, None) };
        let one = |f: &Option<Fill>, ph: Option<Rgba>| match f {
            Some(Fill::Solid { color }) => Some(hsla(ctx.color(color, ph))),
            _ => None,
        };
        let (fill, ph) = resolve::fill(&ctx, shape);
        let (line, line_ph) = resolve::line(&ctx, shape);
        (one(&fill, ph), one(&line.fill, line_ph))
    }

    pub(super) fn hold(&mut self, tool: ToolKind, window: &mut Window, cx: &mut Context<Self>) {
        if self.writing().is_some() {
            self.leave_words(cx);
        }
        self.session.set_tool(tool);
        self.take_side(Side::Stage, window, cx);
        cx.notify();
    }

    pub(super) fn drop(&mut self, what: &'static str, card: Card, window: &mut Window, cx: &mut Context<Self>) {
        let Some(under) = self.anchors.borrow().get(what).copied() else { return };
        self.picker.update(cx, |p, cx| p.open(what, under, card, window, cx));
    }

    pub(super) fn drop_fonts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::font_list::Given;
        let look = Look::of(self);
        let mut theme = Vec::new();
        if let Some(ctx) = self.state().and_then(|st| Ctx::for_slide(&st.doc, st.current_slide()?)) {
            for (key, words) in [("+mj-lt", "Headings"), ("+mn-lt", "Body")] {
                let name = resolve::font_family(&ctx, &RunProps { font: Some(key.into()), ..Default::default() });
                theme.push(Given { key: key.into(), name, what: Some(words) });
            }
        }
        let list = crate::font_list::list(look.font.as_deref(), (look.bold == Lit::On, look.italic == Lit::On), theme, Vec::new());
        let Some(under) = self.anchors.borrow().get("deck-font").copied() else { return };
        self.picker.update(cx, |p, cx| p.open_faces("deck-font", under, list, window, cx));
    }

    pub(super) fn drop_sizes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Look::of(self).size.map(|s| format!("{}", (s * 10.).round() / 10.));
        let rows = deckcraft_engine::cmd::format::SIZES.iter().chain(&[72., 80., 96.]).map(|s| Row::new(format!("{s}"), format!("{s}"))).collect();
        self.drop("deck-size", Card::List(Rows { rows, chosen: now.map(Into::into), width: 84., entry: Entry::Value }), window, cx);
    }

    pub(super) fn drop_colors(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(theme) = self.state().and_then(|st| Some(theme_colors(&Ctx::for_slide(&st.doc, st.current_slide()?)?))) else { return };
        let none = match what {
            "deck-fill" | "deck-cell" => Some(Row::new("none", t("No Fill"))),
            "deck-marker" => Some(Row::new("none", t("No Color"))),
            "deck-ground" => Some(Row::new("none", t("Reset Background"))),
            "deck-line" | "deck-text-line" => Some(Row::new("none", t("No Outline"))),
            _ => None,
        };
        let widths = WIDTHS.iter().map(|w| Row::new(format!("w{w}"), tf("{n} pt", &[("n", w)])));
        // What PowerPoint has under the colors of each.
        let more = match what {
            "deck-line" => widths.chain([Row::new("go:dash", t("Line Style"))]).collect(),
            "deck-text-line" => widths.take(4).collect(),
            "deck-fill" => vec![Row::new("go:mix", t("Gradient")), Row::new("go:picture", t("Picture Fill…")), Row::new("go:clear", t("Transparency"))],
            "deck-ground" => vec![Row::new("go:mix", t("Gradient")), Row::new("go:picture", t("Background Picture…")), Row::new("go:all", t("Apply to All")), Row::new("go:plain", t("Hide Background Graphics"))],
            _ => Vec::new(),
        };
        let now = match what {
            "deck-line" => self.state().and_then(|st| {
                let ctx = Ctx::for_slide(&st.doc, st.current_slide()?)?;
                Some(format!("w{}", resolve::line(&ctx, st.selected_shapes().first()?).0.width?).into())
            }),
            "deck-ground" => self.slide_now().filter(|s| !s.show_master_shapes).map(|_| "go:plain".into()),
            _ => None,
        };
        self.drop(what, Card::Colors(Colors { theme, standard: Colors::standard(), none, chosen: now, more }), window, cx);
    }

    pub(super) fn drop_shapes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_outlines("deck-shape", window, cx);
    }

    /// The shapes again, for the one chosen to be turned into.
    pub(super) fn drop_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_outlines("deck-change", window, cx);
    }

    fn drop_outlines(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let now = match &self.session.tool.kind {
            ToolKind::Shape { preset } => Some(preset.clone().into()),
            _ => None,
        };
        self.drop(what, crate::shapes::gallery(now, what == "deck-shape", window), window, cx);
    }

    pub(super) fn drop_layouts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_layouts_from("deck-layout", window, cx);
    }

    /// PowerPoint's New Slide: a slide of each layout, a copy of this one,
    /// and the slides an outline makes.
    pub(super) fn drop_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_layouts_from("deck-new-kinds", window, cx);
    }

    /// The layouts as they look, drawn once off the main thread; the list
    /// drops when they are.
    fn drop_layouts_from(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(deck) = self.deck().cloned() else { return };
        let layout = deck.slides.get(self.slide()).map(|s| s.layout);
        let m = layout.and_then(|now| deck.masters.iter().position(|m| m.layout(now).is_some())).unwrap_or(0);
        let Some(names) = deck.masters.get(m).map(|m| m.layouts.iter().map(|l| (l.id, l.name.clone())).collect::<Vec<_>>()) else { return };
        let have = names.iter().all(|(id, _)| self.layouts.iter().any(|(x, _)| x == id));
        if !have {
            let task = cx.background_executor().spawn(async move {
                (0..deck.masters[m].layouts.len())
                    .filter_map(|l| {
                        let scale = 220. / deck.slide_size.width.max(1.);
                        let shot = deckcraft_render::render_layout(&deck, m, Some(l), &deckcraft_render::RenderOpts { scale, edit: true, ..Default::default() });
                        Some((deck.masters[m].layouts[l].id, draw::image(shot)?))
                    })
                    .collect::<Vec<_>>()
            });
            cx.spawn_in(window, async move |this, cx| {
                let drawn = task.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.layouts = drawn;
                    this.open_layouts(what, &names, layout, window, cx);
                });
            })
            .detach();
            return;
        }
        self.open_layouts(what, &names, layout, window, cx);
    }

    fn open_layouts(&mut self, what: &'static str, names: &[(deckcraft_model::LayoutId, String)], now: Option<deckcraft_model::LayoutId>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(size) = self.deck().map(|d| d.slide_size) else { return };
        let cells = names.iter().map(|(id, name)| Cell2 { key: id.0.to_string().into(), words: name.clone().into(), face: Face::Picture(self.layouts.iter().find(|(x, _)| x == id).map(|(_, p)| p.clone())) }).collect();
        let wide = 118.;
        let tall = ((wide - 8.) * (size.height / size.width.max(1.)) as f32 + 10.).clamp(40., 120.);
        let (chosen, more) = if what == "deck-layout" {
            (now.map(|id| id.0.to_string().into()), vec![Row::new("reset", t("Reset Slide"))])
        } else {
            let twice = now.map(|_| Row::new("twice", t("Duplicate Slide")));
            (None, twice.into_iter().chain([Row::new("outline", t("Slides from Outline…")), Row::new("reuse", t("Reuse Slides…"))]).collect())
        };
        self.drop(what, Card::Cells(Cells { cells, across: 3, size: (wide, tall), named: true, chosen, more }), window, cx);
    }

    /// A choice of what the strip dropped.
    pub(super) fn picked(&mut self, what: &'static str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let color = |key: &str| if key.starts_with(['{', '"']) { serde_json::from_str(key).unwrap_or(Value::Null) } else { json!(key) };
        if self.picked_more(what, key, window, cx) {
            return;
        }
        match what {
            "deck-fill" | "deck-line" | "deck-ground" if key.starts_with("go:") => match (what, &key[3..]) {
                (_, "dash") => self.drop_rows("deck-dash", what, self.dash_rows(), cx),
                (_, "clear") => self.drop_rows("deck-clear-fill", what, self.clear_rows(), cx),
                (_, "mix") => {
                    let card = if what == "deck-fill" { "deck-mix" } else { "deck-ground-mix" };
                    self.stand_in(card, what);
                    self.drop_mixes(card, window, cx);
                }
                (_, "picture") => self.ask_fill(if what == "deck-fill" { "shape.fill" } else { "design.background" }, cx),
                (_, "all") => self.ground_all(cx),
                _ => {
                    let hide = self.slide_now().is_some_and(|s| s.show_master_shapes);
                    self.run("design.hideBackgroundGraphics", json!({ "hide": hide }), cx);
                }
            },
            "deck-text-line" => match key.strip_prefix('w').and_then(|w| w.parse::<f64>().ok()) {
                Some(width) => self.edge_letters(None, Some(width), cx),
                None if key == "none" => self.format("format.textOutline", json!({}), cx),
                None => self.edge_letters(Some(color(key)), None, cx),
            },
            "deck-font" => {
                let (name, face) = crate::font_list::asked(key);
                crate::office_faces::bring([name], crate::office_faces::For::Deck);
                crate::font_list::chose(key);
                self.format("format.font", json!({ "family": name }), cx);
                let now = Look::of(self);
                for (id, was, on) in face.iter().flat_map(|(bold, italic)| [("format.bold", now.bold, *bold), ("format.italic", now.italic, *italic)]) {
                    if (was == Lit::On) != on {
                        self.toggle(id, cx);
                    }
                }
            }
            "deck-size" => {
                if let Some(size) = key.trim().trim_end_matches("pt").trim().replace(',', ".").parse::<f64>().ok().filter(|s| (1. ..=4000.).contains(s)) {
                    self.format("format.size", json!({"size": size}), cx);
                }
            }
            "deck-color" | "deck-text-fill" => self.format("format.color", json!({"color": color(key)}), cx),
            "deck-fill" | "deck-line" => {
                let id = if what == "deck-fill" { "shape.fill" } else { "shape.line" };
                let params = match key.strip_prefix('w').and_then(|w| w.parse::<f64>().ok()) {
                    Some(width) => json!({"width": width}),
                    None if key == "none" => json!({"none": true}),
                    None => json!({"color": color(key)}),
                };
                self.run(id, params, cx);
            }
            "deck-marker" => self.format("format.highlight", if key == "none" { json!({}) } else { json!({"color": color(key)}) }, cx),
            "deck-ground" => {
                self.run("design.background", if key == "none" { json!({"reset": true}) } else { json!({"color": color(key)}) }, cx);
            }
            "deck-cell" => {
                let mut with = if key == "none" { json!({"none": true}) } else { json!({"color": color(key)}) };
                // The cell written in, or the ones chosen: the whole table
                // where it is chosen itself.
                if let Some((r, c)) = self.writing().and_then(|t| t.cell) {
                    with["cells"] = json!([[r, c]]);
                }
                self.run("table.cellFill", with, cx);
            }
            "deck-scheme" => self.take_scheme(key, cx),
            "deck-pen-color" => self.pen_color(key, cx),
            "deck-reuse" => self.reuse(key, window, cx),
            "deck-zoom-to" => {
                if let Ok(n) = key.parse::<usize>() {
                    self.as_one("Zoom", |s| puts::put_zoom(s, n), cx);
                }
            }
            "deck-symbol" => {
                self.run("insert.symbol", json!({"text": key}), cx);
            }
            "deck-change" => {
                self.run("shape.change", json!({"preset": key}), cx);
            }
            "deck-shape" => self.hold(ToolKind::Shape { preset: key.into() }, window, cx),
            "deck-table" => {
                if let Some((rows, cols)) = key.split_once(',').and_then(|(r, c)| Some((r.parse::<u32>().ok()?, c.parse::<u32>().ok()?))) {
                    self.run("insert.table", json!({"rows": rows, "cols": cols}), cx);
                }
            }
            "deck-new-kinds" => match key.parse::<u32>() {
                Ok(id) => crate::ribbon::Ribbon::command(self, "slide.new", json!({"layout": id}), cx),
                Err(_) if key == "twice" => crate::ribbon::Ribbon::command(self, "slide.duplicate", json!({}), cx),
                Err(_) if key == "reuse" => self.ask_reuse(window, cx),
                Err(_) => self.ask_outline(window, cx),
            },
            "deck-layout" => {
                match key.parse::<u32>() {
                    Ok(id) => self.run("slide.layout", json!({"layout": id}), cx),
                    Err(_) => self.run("slide.reset", json!({}), cx),
                };
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{geom, outline, theme_colors, Align, Ctx, Lit, Look};
    use deckcraft_engine::Session;
    use serde_json::json;

    fn look(s: &Session) -> Look {
        Look::at(s.doc().unwrap(), &[])
    }

    #[test]
    fn the_strip_says_what_the_words_are_and_where_they_differ() {
        let mut s = Session::with_new();
        assert!(!look(&s).words);
        let id = s.execute("insert.textBox", &json!({"rect": [50, 50, 300, 40], "text": "one two"})).unwrap()["id"].as_u64().unwrap();
        s.execute("text.edit", &json!({"id": id})).unwrap();
        s.execute("text.select", &json!({"anchor": [0, 0], "caret": [0, 3]})).unwrap();
        s.execute("format.bold", &json!({"on": true})).unwrap();
        s.execute("format.size", &json!({"size": 30})).unwrap();
        let first = look(&s);
        assert_eq!((first.bold, first.size, first.italic), (Lit::On, Some(30.), Lit::Off));
        s.execute("text.selectAll", &json!({})).unwrap();
        let all = look(&s);
        assert_eq!((all.bold, all.size), (Lit::Some, None));
        assert!(all.font.is_some() && all.align == Some(Align::Left));
        // Chosen and not written in, a shape is all of its words.
        s.execute("text.exit", &json!({})).unwrap();
        assert_eq!(look(&s).bold, Lit::Some);
        // What waits for the next word is shown as so.
        let next = Look::at(s.doc().unwrap(), &[("format.bold", json!({"on": true}))]);
        assert_eq!(next.bold, Lit::On);
    }

    #[test]
    fn a_theme_is_ten_colors_of_six() {
        let s = Session::with_new();
        let st = s.doc().unwrap();
        let ctx = Ctx::for_slide(&st.doc, st.current_slide().unwrap()).unwrap();
        let all = theme_colors(&ctx);
        assert_eq!(all.len(), 10);
        assert!(all.iter().all(|c| c.len() == 6));
    }

    #[test]
    fn every_shape_offered_is_one_the_engine_draws() {
        for (name, _) in crate::shapes::ALL.iter().flat_map(|(_, all)| all.iter()) {
            assert!(geom::preset::info(name).is_some(), "{name}");
            assert!(!outline(name, 40., 30.).is_empty(), "{name}");
        }
    }
}
