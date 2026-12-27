//! How the document is looked at: in pages, one or many side by side, or as one long sheet whose
//! words go to the window's width (Web Layout, Draft, Outline); the grid over a page and round a
//! table's cells; and what is done to an outline.
//!
//! The sheet is the engine's own layout for these, cut into strips that stand on each other with
//! nothing between them (`wordcraft-layout`'s `strips.rs`), so what goes by the page goes by the
//! strip. How wide its words are follows the room, once the room stands still.

use wordcraft_layout::{Placed, ViewMode};
use wordcraft_layout::outline::{levels, BODY};

use super::scale::Laid;
use super::*;
use crate::viewer::Press;
use crate::ribbon::{call, does, menu, named, row_on, set, Hue, Set, Tool};

/// The lines over one page: from where to where.
type Lines = Rc<Vec<((f32, f32), (f32, f32))>>;

/// What is remembered of a page's cells' edges till it is laid out again.
#[derive(Default)]
pub(super) struct Edges(HashMap<usize, Lines>, std::sync::Weak<DocLayout>);

impl WordPane {
    /// Whether it is seen as one long sheet.
    pub(super) fn as_sheet(&self) -> bool {
        !matches!(self.session.view.mode, ViewMode::Print | ViewMode::Read)
    }

    pub(super) fn outlined(&self) -> bool {
        self.session.view.mode == ViewMode::Outline
    }

    pub(super) fn laid_as(&self) -> Laid {
        if self.as_sheet() { Laid::Sheet } else if self.session.view.multi_page { Laid::Many } else { Laid::Column }
    }

    /// The document seen another way, what stands at the view's top staying there.
    pub(super) fn view_as(&mut self, id: &str, cx: &mut Context<Self>) {
        // A header is written in on a page alone.
        if id != "view.printLayout" && self.in_header() {
            self.leave_header(cx);
        }
        self.keeping_top(cx, |this, cx| {
            let _ = this.session.run(id, &json!({}));
            this.width_at.1 = Instant::now() - STILL;
            this.fit_sheet();
            this.zoomed = None;
            cx.notify();
        });
    }

    /// Changes how the document is laid out with the line at the view's top held where it is, or
    /// the caret's where that is in view.
    pub(super) fn keeping_top(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Self, &mut Context<Self>)) {
        let layout = self.session.layout();
        let at = -f32::from(self.scroll.offset().y);
        let tall = f32::from(self.scroll.bounds().size.height);
        let caret = self.session.sel.focus.clone();
        let of_caret = self.line_at(&layout, &caret).map(|(top, _)| top as f32 - at).filter(|y| (0.0..tall).contains(y)).map(|y| (caret, y));
        let scale = self.scale(&layout);
        let held = of_caret.or_else(|| {
            let (first, _) = self.in_view(&layout, &scale);
            let page = layout.pages.get(first)?;
            let down = (at - scale.tops(&layout.pages).get(first)?) / scale.of(page);
            let pos = layout.hit(first, page.body.x, down.max(page.body.y), wordcraft_doc::StoryRef::Body)?;
            let y = self.line_at(&layout, &pos)?.0 as f32 - at;
            Some((pos, y))
        });
        change(self, cx);
        let layout = self.session.layout();
        if let Some((pos, y)) = held.filter(|_| tall > 0.) {
            if let Some((top, _)) = self.line_at(&layout, &pos) {
                self.scroll.set_offset(point(px(0.), px(-(top as f32 - y).max(0.))));
            }
        }
        self.after_with(View::Stays, cx);
    }

    /// The sheet's words as wide as the room, once it stands still.
    pub(super) fn fit_sheet(&mut self) {
        if !self.as_sheet() || (self.width_at.0 > 0. && self.width_at.1.elapsed() < STILL) {
            return;
        }
        let wide = Scale::new(self.fit, self.loose.free, &[], (self.room.get(), self.tall.get()), 0., Laid::Sheet).sheet_width();
        if (wide - self.session.view.web_width).abs() > 0.5 {
            self.session.view.web_width = wide;
        }
    }

    /// Pages side by side, whole; and one under another again, as wide as a page is by itself.
    pub(super) fn turn_many(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let to = !self.session.view.multi_page;
        self.keeping_top(cx, |this, cx| {
            if this.as_sheet() {
                let _ = this.session.run("view.printLayout", &json!({}));
            }
            this.session.view.multi_page = to;
            this.zoom_to(if to { Fit::Whole } else { Fit::Page }, None, cx);
        });
    }

    // -- the tools

    pub(super) fn view_ways(&self) -> Set<Self> {
        let now = self.session.view.mode;
        let way = |id: &'static str, icon: &'static str, words: &'static str, cmd: &'static str, of: ViewMode| does(id, icon, words, cmd, json!({})).lit(now == of).reads();
        named(Hue::Look, vec![
            way("word-view-print", "icons/file-text.svg", phrase("Print Layout"), "view.printLayout", ViewMode::Print),
            way("word-view-web", "icons/globe.svg", phrase("Web Layout"), "view.webLayout", ViewMode::Web),
            way("word-view-outline", "icons/list-tree.svg", phrase("Outline|view"), "view.outline", ViewMode::Outline),
            way("word-view-draft", "icons/pencil-simple.svg", phrase("Draft"), "view.draft", ViewMode::Draft),
            call("word-view-focus", "icons/maximize.svg", phrase("Focus|view"), |this: &mut Self, _, cx| this.turn_alone(cx)).lit(self.is_alone()).reads(),
        ])
    }

    /// The same for the foot, as Word's: focus, and the layouts.
    pub(crate) fn foot_ways(&self) -> Vec<Press> {
        let now = self.session.view.mode;
        let way = |id, icon, words, of: ViewMode| Press { id, icon, words, on: now == of };
        vec![
            way("view.printLayout", "icons/file-text.svg", phrase("Print Layout"), ViewMode::Print),
            way("view.webLayout", "icons/globe.svg", phrase("Web Layout"), ViewMode::Web),
            way("view.outline", "icons/list-tree.svg", phrase("Outline|view"), ViewMode::Outline),
            way("view.draft", "icons/pencil-simple.svg", phrase("Draft"), ViewMode::Draft),
            Press { id: "foot-focus", icon: "icons/maximize.svg", words: phrase("Focus|view"), on: false },
        ]
    }

    pub(crate) fn foot_press(&mut self, id: &str, cx: &mut Context<Self>) {
        match id {
            "foot-focus" => self.turn_alone(cx),
            id => self.act(id, json!({}), cx),
        }
    }

    pub(super) fn grid_tool(&self) -> Tool<Self> {
        does("word-grid", "icons/border-all.svg", phrase("Gridlines"), "view.gridlines", json!({})).lit(self.session.view.gridlines).live(!self.as_sheet()).reads()
    }

    /// Word's Outlining page, there while the document is seen as its outline.
    pub(super) fn outline_page(&self) -> Vec<Set<Self>> {
        let at = self.session.sel.focus.path.0.first().map_or(0, |b| *b as usize);
        let level = levels(&self.session.doc).get(at).copied().unwrap_or(BODY);
        let say = |n: u8| if n == BODY { t("Body Text").to_string() } else { tf("Level {n}", &[("n", &n)]) };
        let to = (1..=9).chain([BODY]).map(|n| row_on("outline.level", json!({"level": if n == BODY { json!("body") } else { json!(n) }}), "icons/list-tree.svg", say(n), n == level)).collect();
        let state = &self.session.view.outline;
        let shown = (1..=9).chain([0]).map(|n: u8| row_on("outline.showLevel", json!({"level": if n == 0 { json!("all") } else { json!(n) }}), "icons/eye.svg", if n == 0 { t("All Levels").to_string() } else { tf("Level {n}", &[("n", &n)]) }, state.show_level == n)).collect();
        vec![
            set(Hue::Lay, vec![
                does("word-ol-first", "icons/arrow-bar-to-left.svg", phrase("Promote to Heading 1"), "outline.promoteToHeading1", json!({})).live(level != 1),
                does("word-ol-up", "icons/arrow-left.svg", phrase("Promote"), "outline.promote", json!({})).live(level != 1),
                menu("word-ol-level", "icons/list-tree.svg", phrase("Outline Level"), to).face(crate::ribbon::Face::Words(say(level), 104.)),
                does("word-ol-down", "icons/arrow-right.svg", phrase("Demote"), "outline.demote", json!({})).live(level != BODY),
                does("word-ol-body", "icons/arrow-bar-to-right.svg", phrase("Demote to Body Text"), "outline.demoteToBody", json!({})).live(level != BODY),
            ]),
            set(Hue::Put, vec![
                does("word-ol-above", "icons/arrow-up.svg", phrase("Move Up"), "outline.moveUp", json!({})),
                does("word-ol-below", "icons/arrow-down.svg", phrase("Move Down"), "outline.moveDown", json!({})),
                does("word-ol-open", "icons/plus.svg", phrase("Expand"), "outline.expand", json!({})).reads(),
                does("word-ol-shut", "icons/minus.svg", phrase("Collapse"), "outline.collapse", json!({})).reads(),
            ]),
            named(Hue::Look, vec![
                menu("word-ol-shown", "icons/eye.svg", phrase("Show Level"), shown).reads(),
                does("word-ol-line", "icons/line-height.svg", phrase("Show First Line Only"), "outline.firstLineOnly", json!({})).short(phrase("First Line Only")).lit(state.first_line_only).reads(),
                does("word-ol-looks", "icons/typography.svg", phrase("Show Text Formatting"), "outline.showFormatting", json!({})).short(phrase("Text Formatting")).lit(!state.hide_formatting).reads(),
            ]),
            named(Hue::Plain, vec![call("word-ol-close", "icons/check.svg", phrase("Close Outline View"), |this: &mut Self, _, cx| this.view_as("view.printLayout", cx)).short(phrase("Close")).reads()]),
        ]
    }

    /// A press on the sign before a paragraph of an outline: what is under it chosen with it, and
    /// at a second press folded or let out. Whether it was on one.
    pub(super) fn outline_press(&mut self, page: usize, x: f32, y: f32, clicks: usize, cx: &mut Context<Self>) -> bool {
        if !self.outlined() {
            return false;
        }
        let Some(block) = self.session.layout().outline_symbol_at(page, x, y) else { return false };
        self.session.page_hint = page;
        let id = if clicks == 2 { "outline.toggle" } else { "outline.selectSubtree" };
        self.run_to(id, json!({ "block": block }), Some(View::Stays), cx);
        true
    }

    // -- lines over the page

    /// The grid drawings are set by, over a page's words: the document's own grid of lines where
    /// its section has one.
    pub(super) fn grid_lines(&self, layout: &DocLayout, ix: usize) -> Option<Lines> {
        if !self.session.view.gridlines || self.as_sheet() {
            return None;
        }
        let page = layout.pages.get(ix)?;
        let sections = self.session.doc.sections();
        let pitch = sections.get(page.section).and_then(|(_, s)| s.grid_line_pitch());
        let settings = &self.session.doc.settings;
        let (across, down) = (if pitch.is_some() { None } else { Some(settings.grid_h.max(4.) * 2.) }, pitch.unwrap_or(settings.grid_v.max(4.) * 2.).max(4.));
        let b = page.body;
        let mut lines: Vec<_> = (0..=(b.h / down) as usize).map(|i| b.y + i as f32 * down).map(|y| ((b.x, y), (b.x + b.w, y))).collect();
        if let Some(step) = across {
            lines.extend((0..=(b.w / step) as usize).map(|i| b.x + i as f32 * step).map(|x| ((x, b.y), (x, b.y + b.h))));
        }
        Some(Rc::new(lines))
    }

    /// The edges of a table's cells that have no line of their own.
    pub(super) fn cell_lines(&self, layout: &Arc<DocLayout>, ix: usize) -> Option<Lines> {
        if !self.session.view.table_gridlines {
            return None;
        }
        let mut kept = self.bare.borrow_mut();
        if kept.1.as_ptr() != Arc::as_ptr(layout) {
            *kept = Edges(HashMap::new(), Arc::downgrade(layout));
        }
        Some(kept.0.entry(ix).or_insert_with(|| Rc::new(layout.pages.get(ix).map(bare_edges).unwrap_or_default())).clone())
    }
}

/// The edges of a page's cells on which no border stands, each once.
fn bare_edges(page: &wordcraft_layout::Page) -> Vec<((f32, f32), (f32, f32))> {
    let near = |a: f32, b: f32| (a - b).abs() < 2.;
    let mut rules: Vec<((f32, f32), (f32, f32))> = Vec::new();
    for item in &page.items {
        if let Placed::Rule { x0, y0, x1, y1, .. } = item {
            rules.push(((x0.min(*x1), y0.min(*y1)), (x0.max(*x1), y0.max(*y1))));
        }
    }
    let mut out: Vec<((f32, f32), (f32, f32))> = Vec::new();
    for item in &page.items {
        let Placed::Cell { rect: r, covered: false, .. } = item else { continue };
        let (l, t, e, f) = (r.x, r.y, r.x + r.w, r.y + r.h);
        for edge in [((l, t), (e, t)), ((l, f), (e, f)), ((l, t), (l, f)), ((e, t), (e, f))] {
            let ((ax, ay), (bx, by)) = edge;
            let level = near(ay, by);
            let middle = ((ax + bx) / 2., (ay + by) / 2.);
            let lined = rules.iter().any(|((x0, y0), (x1, y1))| {
                if level { near(*y0, *y1) && near(*y0, ay) && *x0 <= middle.0 && middle.0 <= *x1 } else { near(*x0, *x1) && near(*x0, ax) && *y0 <= middle.1 && middle.1 <= *y1 }
            });
            let had = out.iter().rev().take(64).any(|((x0, y0), (x1, y1))| near(*x0, ax) && near(*y0, ay) && near(*x1, bx) && near(*y1, by));
            if !lined && !had {
                out.push(edge);
            }
        }
    }
    out
}

/// The lines of a page that are the window's alone: the grid, and the cells of a table with no borders.
pub(super) fn paint_page_lines(grid: &Option<Lines>, cells: &Option<Lines>, zoom: f32, page: Bounds<Pixels>, window: &mut Window) {
    // On white in both appearances.
    for (lines, dashed) in [(grid, false), (cells, true)] {
        if let Some(lines) = lines {
            paint_lines(lines, dashed, zoom, page, gpui::rgba(if dashed { 0x5f8fd0a0 } else { 0x5f8fd038 }).into(), window);
        }
    }
}

/// Lines over a page, thin and in dashes where they stand for a border there is none of.
fn paint_lines(lines: &Lines, dashed: bool, zoom: f32, page: Bounds<Pixels>, ink: Hsla, window: &mut Window) {
    let seen = window.content_mask().bounds;
    for ((x0, y0), (x1, y1)) in lines.iter() {
        let (a, b) = (page.origin + point(px(x0 * zoom), px(y0 * zoom)), page.origin + point(px(x1 * zoom), px(y1 * zoom)));
        if b.y < seen.top() || a.y > seen.bottom() {
            continue;
        }
        let level = f32::from(b.y - a.y).abs() < 1.;
        let long = if level { f32::from(b.x - a.x) } else { f32::from(b.y - a.y) };
        let bar = |from: f32, long: f32, window: &mut Window| {
            let at = if level { Bounds::new(a + point(px(from), px(0.)), size(px(long), px(1.))) } else { Bounds::new(a + point(px(0.), px(from)), size(px(1.), px(long))) };
            window.paint_quad(fill(at, ink));
        };
        if !dashed {
            bar(0., long, window);
            continue;
        }
        let mut from = 0.;
        while from < long {
            bar(from, (long - from).min(3.), window);
            from += 6.;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::own;
    use serde_json::json;

    /// A table with no lines shows where its cells are, one with lines nothing more.
    #[test]
    fn a_table_with_no_borders_shows_its_cells() {
        let mut s = own::session(wordcraft_doc::Document::new());
        s.run("insert.table", &json!({"rows": 2, "cols": 3})).unwrap();
        assert_eq!(super::bare_edges(&s.layout().pages[0]), []);
        s.run("table.borders", &json!({"kind": "none"})).unwrap();
        // Three across the top, the middle and the foot, and four down in each of two rows.
        assert_eq!(super::bare_edges(&s.layout().pages[0]).len(), 9 + 8);
    }

    /// Each way of looking lays the whole of the document out, and none is a change to it.
    #[test]
    fn a_way_of_looking_changes_nothing() {
        let doc = super::super::read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/annual-report.docx")).unwrap();
        let mut s = own::session(doc);
        let (was, end) = (s.doc.clone(), s.doc.end_of(wordcraft_doc::StoryRef::Body));
        for way in ["view.webLayout", "view.draft", "view.outline", "view.printLayout"] {
            s.run(way, &json!({})).unwrap();
            let layout = s.layout();
            assert!(layout.pages.iter().all(|p| p.h < 4000.), "{way}");
            assert!(layout.caret_on(&end, 0).is_some(), "{way}");
            assert!(!s.dirty && s.doc == was, "{way}");
        }
        s.run("view.outline", &json!({})).unwrap();
        s.run("outline.showLevel", &json!({"level": 1})).unwrap();
        assert_eq!(s.layout().pages.len(), 1);
    }
}
