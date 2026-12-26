//! The Draw page over a plain canvas: two sheets of paper, the tools as a deck
//! has them, and what a host of ink writes (`docs/ink.md`), nothing left out.
//!
//!     cargo run --locked -p file-view --example ink_canvas [-- <file of Office's>]
//!
//! With a document, a workbook or a deck the ink in it is on the first sheet,
//! and `into` puts what is drawn there in a copy of another such file.
//!
//! For a script, `INK_GO` has steps, one after another (`;` between):
//! `tool=<id>` presses a tool of the page, `row=<id>` a menu's row, `zoom=<k>`,
//! `wide=<w>,<h>`, `draw=x,y x,y …` draws through these points of the window,
//! `carry=<ms>;` is how long a stroke takes, `into=<from>|<to>`, `say` prints
//! what is on the pages, and `wait`, `shot`, `key`, `click`, `press`, `move`,
//! `release`, `quit` as in `one_file`.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use file_view::ink::{self, inkml, part, Change, Did, Drawing, For, Frame, Id, Ink, InkHost, Place, Sheet};
use file_view::menu::{Entry, Menus};
use file_view::ribbon::{self, call, set, Hue, Kept as Pages, Ribbon, Set};
use file_view::widgets::Anchors;
use file_view::{Host, Kept, Settings};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Root};
use serde_json::Value;

struct Here(RefCell<Kept>);

impl Host for Here {
    fn kept(&self) -> Kept {
        self.0.borrow().clone()
    }

    fn keep(&self, kept: Kept) {
        *self.0.borrow_mut() = kept;
    }
}

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        Ok(file_view::load(path).or_else(|| icons::load(path)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(icons::list(path).into_iter().map(Into::into).collect())
    }
}

fn home() -> PathBuf {
    std::env::var("INK_HOME").map_or_else(|_| std::env::temp_dir().join("ink-canvas"), PathBuf::from)
}

/// What stands on the pages: the document of this host.
#[derive(Clone, Default, PartialEq)]
struct Doc {
    ink: Vec<Drawing>,
    shapes: Vec<(Place, ink::shape::Shaped)>,
    words: Vec<(Place, ink::words::Words)>,
}

/// A sheet of paper, in points.
const PAPER: (f32, f32) = (440., 520.);
const APART: f32 = 24.;

struct Canvas1 {
    ink: Ink,
    doc: Doc,
    undo: Vec<Doc>,
    redo: Vec<Doc>,
    next: Id,
    scale: f32,
    of: For,
    pages: Pages<()>,
    anchors: Anchors,
    menus: Menus,
    focus: FocusHandle,
    said: SharedString,
    /// How often the whole window was drawn.
    draws: usize,
}

impl Canvas1 {
    fn new(file: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let mut doc = Doc::default();
        if let Some(file) = file {
            doc.ink = ink_of(&file);
        }
        let of = match std::env::var("INK_FOR").as_deref() {
            Ok("word") => For::Word,
            Ok("excel") => For::Excel,
            _ => For::PowerPoint,
        };
        Canvas1 { ink: Ink::default(), next: 1000, doc, undo: Vec::new(), redo: Vec::new(), scale: 1., of, pages: Pages::new(()), anchors: Default::default(), menus: Default::default(), focus: cx.focus_handle(), said: SharedString::default(), draws: 0 }
    }

    fn head(&self) -> f32 {
        ribbon::first_h() + 14.
    }

    fn back(&mut self, redo: bool, cx: &mut Context<Self>) {
        let (from, to) = if redo { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        if let Some(doc) = from.pop() {
            to.push(std::mem::replace(&mut self.doc, doc));
            cx.notify();
        }
    }
}

impl InkHost for Canvas1 {
    fn ink(&self) -> &Ink {
        &self.ink
    }

    fn ink_mut(&mut self) -> &mut Ink {
        &mut self.ink
    }

    fn ink_sheets(&self) -> Vec<Sheet> {
        (0..2)
            .map(|n| {
                let corner = point(px(APART + n as f32 * (PAPER.0 * self.scale + APART)), px(self.head() + APART));
                Sheet { place: n, corner, scale: self.scale, room: Bounds::new(corner, size(px(PAPER.0 * self.scale), px(PAPER.1 * self.scale))) }
            })
            .collect()
    }

    fn ink_drawings(&self, place: Place) -> Vec<Drawing> {
        self.doc.ink.iter().filter(|d| d.place == place).cloned().collect()
    }

    fn ink_step(&mut self, did: Did, all: Vec<Change>, _: &mut Window, cx: &mut Context<Self>) -> Id {
        self.undo.push(self.doc.clone());
        self.redo.clear();
        let mut put = 0;
        for change in all {
            match change {
                Change::Put(mut d) => {
                    self.next += 1;
                    put = self.next;
                    d.id = put;
                    self.doc.ink.push(d);
                }
                Change::Set(d) => {
                    if let Some(was) = self.doc.ink.iter_mut().find(|o| (o.place, o.id) == (d.place, d.id)) {
                        *was = d;
                    }
                }
                Change::Drop(place, id) => self.doc.ink.retain(|d| (d.place, d.id) != (place, id)),
                Change::Shape(place, s) => self.doc.shapes.push((place, s)),
                Change::Words(place, w) => self.doc.words.push((place, w)),
            }
        }
        self.said = format!("{did:?}").into();
        cx.notify();
        put
    }

    fn ink_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    fn ink_said(&mut self, words: SharedString, cx: &mut Context<Self>) {
        self.said = words;
        cx.notify();
    }
}

impl Ribbon for Canvas1 {
    type Page = ();
    const PAGES: &'static [((), &'static str, &'static str)] = &[((), ink::PAGE.0, ink::PAGE.1)];
    const OWN: () = ();
    const THINGS: &'static [&'static str] = &[];
    const PAGED: bool = false;
    const MORE: &'static str = "canvas-more";

    fn kept(&self) -> &Pages<()> {
        &self.pages
    }

    fn kept_mut(&mut self) -> &mut Pages<()> {
        &mut self.pages
    }

    fn thing(&self) -> Option<(&'static str, &'static str)> {
        None
    }

    fn sets(&self, _: ()) -> Vec<Set<Self>> {
        ink::sets(self, self.of)
    }

    fn breaks(&self, _: ()) -> &'static [&'static str] {
        &[]
    }

    fn history(&self) -> Set<Self> {
        let (undo, redo) = (!self.undo.is_empty(), !self.redo.is_empty());
        set(Hue::Plain, vec![call("canvas-undo", "icons/arrow-back-up.svg", "Undo (⌘Z)", |v: &mut Self, _, cx| v.back(false, cx)).live(undo), call("canvas-redo", "icons/arrow-forward-up.svg", "Redo (⌘⇧Z)", |v: &mut Self, _, cx| v.back(true, cx)).live(redo)])
    }

    fn anchors(&self) -> &Anchors {
        &self.anchors
    }

    fn writes(&self) -> bool {
        true
    }

    fn ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menus.close(cx);
        window.focus(&self.focus, cx);
    }

    fn command(&mut self, _: &str, _: Value, _: &mut Context<Self>) {}

    fn drop_menu(&mut self, id: &'static str, under: Bounds<Pixels>, rows: Vec<Entry>, cx: &mut Context<Self>) {
        self.menus.show_under(id, under, rows);
        cx.notify();
    }
}

impl Render for Canvas1 {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.draws += 1;
        file_view::widgets::drawing(window, cx);
        let theme = cx.theme().clone();
        let whole = f32::from(window.viewport_size().width);
        let ends = (ribbon::history(self, cx), 76.);
        let tools = ribbon::bar(self, whole - 16., 0., ends, (div().into_any_element(), 0.), cx);
        let papers = self.ink_sheets().into_iter().map(|s| {
            let k = s.scale;
            let of = s.place;
            let words = self.doc.words.iter().filter(|w| w.0 == of).map(|(_, w)| {
                div().absolute().left(px(w.frame.x0 as f32 * k)).top(px(w.frame.y0 as f32 * k)).text_size(px(w.size as f32 * k)).text_color(rgb(w.color)).child(w.text.clone())
            });
            let shapes: Vec<_> = self.doc.shapes.iter().filter(|x| x.0 == of).map(|x| x.1.clone()).collect();
            div()
                .absolute()
                .left(s.corner.x)
                .top(s.corner.y)
                .w(s.room.size.width)
                .h(s.room.size.height)
                .rounded(px(4.))
                .bg(white())
                .shadow_md()
                .child(div().absolute().left(px(40. * k)).top(px(34. * k)).w(px(360. * k)).text_size(px(14. * k)).text_color(rgb(0x222222)).child("Words on the page, to be marked and written over by hand. 这一行可以用荧光笔划。"))
                .children(words)
                .child(canvas(|_, _, _| (), move |_, _, window, _| shapes.iter().for_each(|x| draw_shape(x, &s, window))).absolute().inset_0())
        });
        // Over the pages, and under what floats: the menu, the pen's card.
        let ink = ink::layer(self, window, cx);
        let card = ink::card(self, cx).0;
        let menu = self.menus.render(Rc::new(|v: &mut Self, _, id: SharedString, window, cx| {
            v.menus.close(cx);
            // A row of the page's own menus, or a tool folded away.
            if !ink::chose(v, &id, window, cx) {
                if let Some(tool) = id.strip_prefix("tool:") {
                    v.press_tool(tool, window, cx);
                }
            }
            cx.notify();
        }), Rc::new(|v: &mut Self, cx| {
            v.menus.close(cx);
            cx.notify();
        }), cx);
        div()
            .id("canvas")
            .key_context("InkCanvas")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|v, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && v.menus.open.is_some() {
                    v.menus.close(cx);
                    return cx.notify();
                }
                if ink::key(v, e, window, cx) {
                    return cx.stop_propagation();
                }
                let k = &e.keystroke;
                if k.modifiers.secondary(cx) {
                    match k.key.as_str() {
                        "z" => v.back(k.modifiers.shift, cx),
                        "=" => v.scale = (v.scale * 1.25).min(6.),
                        "-" => v.scale = (v.scale / 1.25).max(0.2),
                        "0" => v.scale = 1.,
                        _ => return,
                    }
                    cx.notify();
                }
            }))
            .relative()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(v_flex().size_full().child(h_flex().px(px(8.)).pt(px(7.)).child(div().w_full().child(tools))).child(div().h(px(1.)).w_full().mt(px(6.)).bg(theme.border)))
            .children(papers)
            .child(ink)
            .when(!self.said.is_empty(), |d| d.child(div().absolute().bottom(px(6.)).left(px(24.)).text_size(px(12.)).text_color(theme.muted_foreground).child(self.said.clone())))
            .children(card)
            .children(menu)
    }
}

/// A shape as a document would draw it.
fn draw_shape(x: &ink::shape::Shaped, s: &Sheet, window: &mut Window) {
    use ink::shape::Shape;
    let f = x.frame;
    let m = f.middle();
    let (sin, cos) = x.turn.to_radians().sin_cos();
    let at = |p: [f64; 2]| {
        let (a, b) = (p[0] - m[0], p[1] - m[1]);
        s.at([m[0] + a * cos - b * sin, m[1] + a * sin + b * cos])
    };
    let mut path = PathBuilder::stroke(px(x.brush.wide as f32 * s.scale));
    let round = |all: &[[f64; 2]]| all.iter().map(|p| at(*p)).collect::<Vec<_>>();
    match x.shape {
        Shape::Line | Shape::Arrow => {
            path.move_to(s.at(x.ends[0]));
            path.line_to(s.at(x.ends[1]));
            if x.shape == Shape::Arrow {
                let (a, b) = (x.ends[0], x.ends[1]);
                let way = (b[1] - a[1]).atan2(b[0] - a[0]);
                for turn in [2.6, -2.6] {
                    path.move_to(s.at(b));
                    path.line_to(s.at([b[0] + 9. * (way + turn).cos(), b[1] + 9. * (way + turn).sin()]));
                }
            }
        }
        Shape::Rectangle => path.add_polygon(&round(&[[f.x0, f.y0], [f.x1, f.y0], [f.x1, f.y1], [f.x0, f.y1]]), true),
        Shape::Diamond => path.add_polygon(&round(&[[m[0], f.y0], [f.x1, m[1]], [m[0], f.y1], [f.x0, m[1]]]), true),
        Shape::Triangle => path.add_polygon(&round(&[[f.x0 + f.wide() * x.apex, f.y0], [f.x1, f.y1], [f.x0, f.y1]]), true),
        Shape::Ellipse => path.add_polygon(&round(&(0..72).map(|n| n as f64 / 72. * std::f64::consts::TAU).map(|a| [m[0] + f.wide() / 2. * a.cos(), m[1] + f.tall() / 2. * a.sin()]).collect::<Vec<_>>()), true),
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(x.brush.color));
    }
}

// -- a file of Office's ----------------------------------------------------------------

fn parts(file: &Path) -> Vec<(String, Vec<u8>)> {
    use std::io::Read as _;
    let Ok(mut zip) = std::fs::File::open(file).map_err(drop).and_then(|f| zip::ZipArchive::new(f).map_err(drop)) else { return Vec::new() };
    (0..zip.len())
        .filter_map(|n| {
            let mut one = zip.by_index(n).ok()?;
            let mut bytes = Vec::new();
            one.read_to_end(&mut bytes).ok()?;
            Some((one.name().to_string(), bytes))
        })
        .collect()
}

/// The part a relationship of another part names.
fn target(all: &[(String, Vec<u8>)], of: &str, id: &str) -> Option<String> {
    let (folder, name) = of.rsplit_once('/')?;
    let rels = all.iter().find(|p| p.0 == format!("{folder}/_rels/{name}.rels"))?;
    let rels = String::from_utf8_lossy(&rels.1).into_owned();
    let to = rels.split("<Relationship ").find(|r| r.contains(&format!("Id=\"{id}\"")))?.split("Target=\"").nth(1)?.split('"').next()?.to_string();
    let mut way: Vec<&str> = if to.starts_with('/') { Vec::new() } else { folder.split('/').collect() };
    for step in to.split('/').filter(|s| !s.is_empty()) {
        if step == ".." {
            way.pop();
        } else {
            way.push(step);
        }
    }
    Some(way.join("/"))
}

/// The ink of a file. A document's objects say no place on a page, so they stand one under another.
fn ink_of(file: &Path) -> Vec<Drawing> {
    let all = parts(file);
    let (mut out, mut down): (Vec<Drawing>, f64) = (Vec::new(), 90.);
    for (name, bytes) in all.iter().filter(|p| p.0.ends_with(".xml") && !p.0.contains("/ink/")) {
        for held in part::held(&String::from_utf8_lossy(bytes)) {
            let Some(text) = target(&all, name, &held.ink).and_then(|to| all.iter().find(|p| p.0 == to)) else { continue };
            let mut frame = held.frame;
            if name.starts_with("word/") {
                frame = frame.moved([40., down]);
                down += frame.tall() + 30.;
            }
            match inkml::open(&String::from_utf8_lossy(&text.1), Some(frame), out.len() as Id + 1, 0) {
                Some(d) => {
                    eprintln!("{name}: {} in {}, {} strokes, {:?}, {}", held.name, text.0, d.strokes.len(), d.frame(), if inkml::write(&d).as_bytes() == text.1 { "written the same" } else { "WRITTEN OTHERWISE" });
                    out.push(d);
                }
                None => eprintln!("{name}: {} cannot be read", text.0),
            }
        }
    }
    out
}

/// What is drawn on the first sheet, put in a copy of a file: the steps a host takes to save it.
fn into(from: &Path, to: &Path, ink: &[Drawing]) -> Option<()> {
    let mut all = parts(from);
    let has = |all: &[(String, Vec<u8>)], n: &str| all.iter().any(|p| p.0 == n);
    let (root, page) = if has(&all, "word/document.xml") { ("word", "word/document.xml".to_string()) } else if has(&all, "ppt/slides/slide1.xml") { ("ppt", "ppt/slides/slide1.xml".into()) } else { ("xl", "xl/worksheets/sheet1.xml".into()) };
    let text = |all: &[(String, Vec<u8>)], n: &str| all.iter().find(|p| p.0 == n).map(|p| String::from_utf8_lossy(&p.1).into_owned());
    let put = |all: &mut Vec<(String, Vec<u8>)>, n: &str, words: Vec<u8>| match all.iter_mut().find(|p| p.0 == n) {
        Some(p) => p.1 = words,
        None => all.push((n.to_string(), words)),
    };
    let rels_of = |n: &str| n.rsplit_once('/').map(|(f, n)| format!("{f}/_rels/{n}.rels")).unwrap_or_default();
    const RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>";
    let mut types = text(&all, "[Content_Types].xml")?;
    if !types.contains("Extension=\"png\"") {
        types = types.replacen("<Override", "<Default Extension=\"png\" ContentType=\"image/png\"/><Override", 1);
    }
    let over = |types: &mut String, name: &str, kind: &str| *types = types.replacen("</Types>", &format!("<Override PartName=\"/{name}\" ContentType=\"{kind}\"/></Types>"), 1);
    // A sheet's objects are in a part of their own, made where there is none.
    let mut objects = page.clone();
    if root == "xl" {
        objects = "xl/drawings/drawing900.xml".into();
        let mut sheet = text(&all, &page)?;
        if sheet.contains("<drawing ") {
            eprintln!("the first sheet has drawings already");
            return None;
        }
        let rels = text(&all, &rels_of(&page)).unwrap_or(RELS.into());
        put(&mut all, &rels_of(&page), rels.replace("</Relationships>", "<Relationship Id=\"rIdInk\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing\" Target=\"../drawings/drawing900.xml\"/></Relationships>").into_bytes());
        let at = ["<legacyDrawing", "<tableParts", "<extLst", "</worksheet>"].iter().filter_map(|t| sheet.find(t)).min()?;
        sheet.insert_str(at, "<drawing xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"rIdInk\"/>");
        put(&mut all, &page, sheet.into_bytes());
        put(&mut all, &objects, b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"></xdr:wsDr>".to_vec());
        over(&mut types, &objects, "application/vnd.openxmlformats-officedocument.drawing+xml");
    }
    let mut markup = text(&all, &objects)?;
    let mut rels = text(&all, &rels_of(&objects)).unwrap_or(RELS.into());
    for (n, d) in ink.iter().enumerate() {
        let w = part::written(d)?;
        let (part_name, picture) = (format!("{root}/ink/ink{}.xml", 900 + n), format!("{root}/media/ink{}.png", 900 + n));
        let (ink_id, picture_id, name) = (format!("rIdInk{n}"), format!("rIdInkPicture{n}"), format!("Ink {}", n + 1));
        let up = if root == "word" { "" } else { "../" };
        rels = rels.replace("</Relationships>", &format!("<Relationship Id=\"{ink_id}\" Type=\"{}\" Target=\"{up}ink/ink{}.xml\"/><Relationship Id=\"{picture_id}\" Type=\"{}\" Target=\"{up}media/ink{}.png\"/></Relationships>", part::INK_REL, 900 + n, part::PICTURE_REL, 900 + n));
        over(&mut types, &part_name, part::INK_TYPE);
        let names = part::Named { id: 9000 + n as u32, name: &name, ink: &ink_id, picture: &picture_id };
        match root {
            "word" => {
                let run = format!("<w:r><w:rPr><w:noProof/></w:rPr>{}</w:r>", part::word(&w, names, part::Stands { order: 251_659_264 + n as u32 * 1024, ..Default::default() }));
                // In the first paragraph, after what is said of it.
                let p = markup.find("<w:p>").map(|a| a + 5).or_else(|| markup.find("<w:p ").and_then(|a| markup[a..].find('>').map(|b| a + b + 1)))?;
                let p = if markup[p..].starts_with("<w:pPr>") { p + markup[p..].find("</w:pPr>")? + 8 } else { p };
                markup.insert_str(p, &run);
            }
            "ppt" => markup = markup.replacen("</p:spTree>", &format!("{}</p:spTree>", part::slide(&w, names)), 1),
            _ => {
                // The cells of a sheet nobody drew wider: 48 points by 15.
                let cell = |v: f64, side: f64| ((v / side) as i64, ((v % side) * 12700.) as i64);
                let corner = |x: f64, y: f64| {
                    let ((c, co), (r, ro)) = (cell(x, 48.), cell(y, 15.));
                    format!("<xdr:col>{c}</xdr:col><xdr:colOff>{co}</xdr:colOff><xdr:row>{r}</xdr:row><xdr:rowOff>{ro}</xdr:rowOff>")
                };
                let f: Frame = w.frame;
                let one = format!("<xdr:twoCellAnchor editAs=\"oneCell\"><xdr:from>{}</xdr:from><xdr:to>{}</xdr:to>{}<xdr:clientData/></xdr:twoCellAnchor>", corner(f.x0, f.y0), corner(f.x1, f.y1), part::sheet(&w, names));
                markup = markup.replacen("</xdr:wsDr>", &format!("{one}</xdr:wsDr>"), 1);
            }
        }
        put(&mut all, &part_name, w.inkml.into_bytes());
        put(&mut all, &picture, w.picture);
    }
    put(&mut all, &objects, markup.into_bytes());
    put(&mut all, &rels_of(&objects), rels.into_bytes());
    put(&mut all, "[Content_Types].xml", types.into_bytes());
    let mut zip = zip::ZipWriter::new(std::fs::File::create(to).ok()?);
    for (name, bytes) in all.iter().filter(|p| !p.0.ends_with('/')) {
        use std::io::Write as _;
        zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).ok()?;
        zip.write_all(bytes).ok()?;
    }
    zip.finish().ok()?;
    Some(())
}

// -- a script -----------------------------------------------------------------------------

fn go(steps: String, view: Entity<Canvas1>, window: &mut Window, cx: &mut App) {
    file_view::sys::keep_on_top(window);
    window
        .spawn(cx, async move |cx| {
            let mut pace = 4u64;
            for step in steps.split(';').filter(|s| !s.is_empty()).map(str::to_string) {
                let (what, with) = step.split_once('=').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((step.clone(), String::new()));
                match what.as_str() {
                    "wait" => {
                        cx.background_executor().timer(Duration::from_millis(with.parse().unwrap_or(200))).await;
                        continue;
                    }
                    "carry" => {
                        pace = with.parse().unwrap_or(4);
                        continue;
                    }
                    "draw" => {
                        let all: Vec<Vec<f32>> = with.split(' ').map(|p| p.split(',').filter_map(|n| n.parse().ok()).collect()).filter(|p: &Vec<f32>| p.len() == 2).collect();
                        let (first, last) = (all[0].clone(), all[all.len() - 1].clone());
                        let _ = cx.update(|window, cx| file_view::press("press", &first, window, cx));
                        for w in all.windows(2) {
                            let far = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                            let count = (far / 5.).ceil().max(1.) as usize;
                            for k in 1..=count {
                                let t = k as f32 / count as f32;
                                let at = [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
                                cx.background_executor().timer(Duration::from_millis(pace)).await;
                                let _ = cx.update(|window, cx| file_view::press("move", &at, window, cx));
                            }
                        }
                        let _ = cx.update(|window, cx| file_view::press("release", &last, window, cx));
                        continue;
                    }
                    _ => {}
                }
                let view = view.clone();
                let _ = cx.update(|window, cx| match what.as_str() {
                    "quit" => cx.quit(),
                    "shot" => {
                        if let Err(e) = file_view::sys::shoot_window(window, with.as_ref()) {
                            eprintln!("{e}");
                        }
                    }
                    "tool" => view.update(cx, |v, cx| v.press_tool(&with, window, cx)),
                    "row" => drop(view.update(cx, |v, cx| ink::chose(v, &with, window, cx))),
                    "zoom" => view.update(cx, |v, cx| {
                        v.scale = with.parse().unwrap_or(1.);
                        cx.notify();
                    }),
                    "wide" => {
                        let n: Vec<f32> = with.split(',').filter_map(|n| n.parse().ok()).collect();
                        window.resize(size(px(n[0]), px(n[1])));
                    }
                    "dark" => gpui_component::Theme::change(gpui_component::ThemeMode::Dark, Some(window), cx),
                    "into" => {
                        let (from, to) = with.split_once('|').unwrap_or((&with, ""));
                        let ink = view.read(cx).ink_drawings(0);
                        eprintln!("into {to}: {}", into(Path::new(from), Path::new(to), &ink).is_some());
                    }
                    "say" => {
                        let v = view.read(cx);
                        for d in &v.doc.ink {
                            eprintln!("ink {} on {}: {} strokes, {} dots, {:?}", d.id, d.place, d.strokes.len(), d.strokes.iter().map(|s| s.dots.len()).sum::<usize>(), d.frame());
                        }
                        v.doc.shapes.iter().for_each(|s| eprintln!("shape on {}: {:?} {:?} turned {:.0}", s.0, s.1.shape, s.1.frame, s.1.turn));
                        v.doc.words.iter().for_each(|w| eprintln!("words on {}: {:?} at {}", w.0, w.1.text, w.1.size));
                        eprintln!("drawn {} times, steps back {}, tool {:?}, chosen {}, said {:?}", v.draws, v.undo.len(), v.ink.tool(), v.ink.chosen(), v.said);
                    }
                    "key" => {
                        let os = cx.platform_info().os;
                        for stroke in with.split(' ').filter_map(|k| Keystroke::parse_with_os(k, os).ok()) {
                            window.dispatch_keystroke(stroke, cx);
                        }
                    }
                    _ => file_view::press(&what, &with.split(',').filter_map(|n| n.trim().parse().ok()).collect::<Vec<f32>>(), window, cx),
                });
            }
        })
        .detach();
}

fn main() {
    let file = std::env::args().nth(1).map(PathBuf::from);
    file_core::install(file_core::Product { name: "Ink Canvas", version: "0", root: home });
    cursors::install();
    gpui_platform::application().with_assets(Assets).run(move |cx| {
        gpui_component::init(cx);
        file_view::i18n::set(&std::env::var("INK_LANG").unwrap_or_default());
        file_view::install(Rc::new(Here(Default::default())), cx);
        file_view::pane::set(Settings::default(), cx);
        // Away from the middle for a script: a window under another's is not drawn, and other probes have theirs there.
        let room = size(px(1000.), px(680.));
        let bounds = if std::env::var("INK_GO").is_ok() { Bounds::new(point(px(12.), px(44.)), room) } else { Bounds::centered(None, room, cx) };
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), focus: std::env::var("INK_GO").is_err(), ..Default::default() };
        let opened = cx.open_window_sync(options, |window, cx| {
            let view = cx.new(|cx| Canvas1::new(file, cx));
            if let Ok(steps) = std::env::var("INK_GO") {
                go(steps, view.clone(), window, cx);
            } else {
                cx.activate(true);
            }
            cx.new(|cx| Root::new(view, window, cx))
        });
        if let Err(e) = opened {
            eprintln!("the window did not open: {e}");
            cx.quit();
        }
        cx.on_window_closed(|cx, _| cx.quit()).detach();
    });
}
