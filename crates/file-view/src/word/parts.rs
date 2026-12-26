//! The places of a document that are not its body, and the things in it
//! that are not words: its headers and footers, its notes and text boxes,
//! its equations, its pictures and shapes. Where a press goes, what the
//! keys do there, and how each is let go.

use wordcraft_doc::{para::OBJ, InlineObject, PartKind, StoryRef, Table};
use wordcraft_engine::cmd::objects;
use wordcraft_engine::Selection;
use wordcraft_geom::Rect;

use super::tools::Here;
use super::*;

/// How near a press is to an edge to be on it, and to a corner to take it,
/// in points of the window.
const EDGE: f32 = 5.;
/// How far over a drawing the dot that turns it stands.
const OVER: f32 = 20.;
const CORNER: f32 = 9.;
/// The least a thing is drawn down to, in points of the page.
const LEAST: f32 = 8.;

/// A picture or a shape being drawn larger or moved: nothing is changed
/// until it is let go of, and a frame shows where it will be.
#[derive(Clone, Copy)]
pub(super) struct Grab {
    page: usize,
    /// The page it was taken on.
    first: usize,
    was: Rect,
    now: Rect,
    how: Hold,
}

#[derive(Clone, Copy)]
enum Hold {
    /// By a corner: right or left, foot or top, and whether its shape is
    /// kept.
    Corner(bool, bool, bool),
    /// By its middle: how far into it the pointer took it.
    Middle(f32, f32),
    /// By one of a shape's yellow dots: which.
    Dot(usize),
    /// By the dot over it: round its middle.
    Turn(f32, f32),
    /// A text frame by its edge, and by a corner.
    Edge(f32, f32),
    Frame(bool, bool),
}

/// What is drawn over a page and is no part of its picture.
#[derive(Default)]
pub(super) struct Over {
    /// Round what is chosen, with its corners to take where it can be
    /// drawn larger.
    pub(super) frame: Option<(usize, Rect, bool)>,
    /// The ground of the equation written in.
    pub(super) math: Option<(usize, Rect)>,
    /// The edge of the body beside the header or footer written in.
    pub(super) edge: Option<(usize, f32)>,
    /// Under what an input method has not decided on yet.
    pub(super) composing: Vec<(usize, Rect)>,
    /// What a pen is drawing.
    pub(super) drawn: Option<(usize, Rect)>,
    /// Round the drawings chosen beside the first.
    pub(super) others: Vec<(usize, Rect)>,
    /// The yellow dots of a shape, and the one that turns what is chosen.
    pub(super) dots: Vec<(f32, f32)>,
    pub(super) turn: Option<(f32, f32)>,
}

impl Over {
    /// Whether a line under words, from a place to a place of a page, is
    /// under what is being composed: pinyin is no word yet, and is not
    /// marked as one spelled wrong.
    pub(super) fn composes(&self, page: usize, from: (f32, f32), to: (f32, f32)) -> bool {
        self.composing.iter().any(|(p, r)| *p == page && from.0 < r.x + r.w && r.x < to.0 && from.1 >= r.y && from.1 <= r.y + r.h * 1.5)
    }
}

/// A rectangle's size by one of its corners, the corner across staying
/// where it is.
fn drawn_to(was: Rect, right: bool, foot: bool, keeps: bool, x: f32, y: f32) -> Rect {
    let mut w = if right { x - was.x } else { was.x + was.w - x }.max(LEAST);
    let mut h = if foot { y - was.y } else { was.y + was.h - y }.max(LEAST);
    if keeps && was.w > 0. && was.h > 0. {
        let by = (w / was.w).max(h / was.h);
        (w, h) = (was.w * by, was.h * by);
    }
    Rect::new(if right { was.x } else { was.x + was.w - w }, if foot { was.y } else { was.y + was.h - h }, w, h)
}

fn corners(r: &Rect) -> [(f32, f32, bool, bool); 4] {
    [(r.x, r.y, false, false), (r.x + r.w, r.y, true, false), (r.x, r.y + r.h, false, true), (r.x + r.w, r.y + r.h, true, true)]
}

impl WordPane {
    pub(super) fn kind_of(&self, story: StoryRef) -> Option<PartKind> {
        match story {
            StoryRef::Part(id) => self.session.doc.parts.get(&id).map(|p| p.kind),
            StoryRef::Body => None,
        }
    }

    /// The story the caret is in, or for a text box the one it stands in.
    fn host(&mut self) -> StoryRef {
        let story = self.session.sel.focus.story;
        match story {
            StoryRef::Part(id) if self.kind_of(story) == Some(PartKind::TextBox) => self.session.layout().text_box(id, self.session.page_hint).map_or(StoryRef::Body, |o| o.story),
            _ => story,
        }
    }

    /// Whether what is written in is a header or a footer.
    pub(super) fn in_header(&self) -> bool {
        let story = self.session.sel.focus.story;
        let host = match (story, self.kind_of(story)) {
            (StoryRef::Part(id), Some(PartKind::TextBox)) => self.laid.borrow().as_ref().and_then(|l| l.text_box(id, self.session.page_hint)).map_or(story, |o| o.story),
            _ => story,
        };
        matches!(self.kind_of(host), Some(PartKind::Header | PartKind::Footer))
    }

    // -- headers and footers

    /// Into a page's header or footer, made where it has none: the one the
    /// page shows, which on a first or an even page may be its own.
    pub(super) fn enter_header(&mut self, page: usize, header: bool, at: Option<(f32, f32)>, cx: &mut Context<Self>) {
        // A long sheet has no headers: they are on the pages, by the caret.
        let page = if self.as_sheet() {
            self.view_as("view.printLayout", cx);
            self.session.layout().caret_on(&self.session.sel.focus, 0).map_or(0, |c| c.page)
        } else {
            page
        };
        if self.session.sel.focus.story == StoryRef::Body {
            self.body_at = Some(self.session.sel.focus.clone());
        }
        let layout = self.session.layout();
        let Some(p) = layout.pages.get(page) else { return };
        let shown = if header { p.header_story } else { p.footer_story };
        let (before, dirty) = (self.session.doc.clone(), self.session.dirty);
        let part = shown.unwrap_or_else(|| {
            use wordcraft_doc::{Block, Paragraph};
            let starts = page == 0 || layout.pages[page - 1].section != p.section;
            let block = self.session.doc.sections().get(p.section).map_or(0, |(end, _)| *end);
            let even = self.session.doc.settings.even_odd_headers && p.number % 2 == 0;
            let (kind, style) = if header { (PartKind::Header, "Header") } else { (PartKind::Footer, "Footer") };
            let part = self.session.doc.add_part(kind, vec![Arc::new(Block::Para(Paragraph::new().styled(style)))]);
            let section = self.session.doc.section_mut(block);
            let first = section.title_page && starts;
            let set = if header { &mut section.headers } else { &mut section.footers };
            *(if first { &mut set.first } else if even { &mut set.even } else { &mut set.default }) = Some(part);
            self.session.touch();
            part
        });
        if shown.is_none() {
            // Nothing is changed till something is written in it.
            self.session.dirty = dirty;
            self.new_header = Some(kept::NewHeader { before, made: self.session.doc.clone() });
        }
        let story = StoryRef::Part(part);
        self.session.math = None;
        self.session.page_hint = page;
        let pos = at.and_then(|(x, y)| self.session.layout().hit(page, x, y, story)).unwrap_or_else(|| self.session.doc.end_of(story));
        self.session.sel = Selection::caret(pos);
        self.after(cx);
    }

    /// Back in the body, where the caret was before.
    pub(super) fn leave_header(&mut self, cx: &mut Context<Self>) {
        self.drop_new_header();
        let page = self.session.page_hint;
        let was = self.body_at.take().map(|p| self.session.doc.clamp(&p));
        // The page being read stays the page being read.
        let layout = self.session.layout();
        let near = was.filter(|p| layout.caret_on(p, page).is_some_and(|c| c.page == page));
        let to = near.or_else(|| layout.pages.get(page).and_then(|p| layout.hit(page, p.body.x, p.body.y, StoryRef::Body)));
        self.session.sel = Selection::caret(to.unwrap_or_else(|| self.session.doc.start_of(StoryRef::Body)));
        self.after(cx);
    }

    pub(super) fn remove_header(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let footer = self.part_kind() == Some(PartKind::Footer);
        self.leave_header(cx);
        if !self.run(if footer { "insert.removeFooter" } else { "insert.removeHeader" }, json!({}), cx) || !footer {
            return;
        }
        // The engine takes the last section's footers alone.
        let ends: Vec<usize> = self.session.doc.sections().iter().map(|(end, _)| *end).collect();
        for end in ends {
            self.session.doc.section_mut(end).footers = Default::default();
        }
        self.session.touch();
        self.after(cx);
    }

    /// A command of the engine's as a tool or a menu asks for it. The ones
    /// about a section go by the caret's place in the body, so out of a
    /// header they are run from the page's own first line.
    pub(super) fn act(&mut self, id: &str, with: Value, cx: &mut Context<Self>) {
        if self.thing_command(id, &with, cx) {
            return;
        }
        // One whose background was taken out here has its first picture in it.
        if id == "picture.reset" && self.is_cut_here() {
            self.thing_command("cutout.reset", &with, cx);
            return;
        }
        if matches!(id, "view.printLayout" | "view.webLayout" | "view.outline" | "view.draft") {
            return self.view_as(id, cx);
        }
        let page = self.session.page_hint;
        let side = match id {
            "insert.editHeader" => Some(true),
            "insert.editFooter" => Some(false),
            _ => None,
        };
        if let Some(header) = side {
            let at = self.session.layout().caret_on(&self.session.sel.focus, page).map_or(page, |c| c.page);
            return self.enter_header(at, header, None, cx);
        }
        let sections = id.starts_with("layout.") || (id == "insert.pageNumber" && with["position"] != "current");
        if !sections || !self.in_header() {
            let was = self.session.rev();
            // A picture let out of the words stands where it stood in them, as Word leaves it: it went to the column's left edge.
            let stood = if id == "arrange.wrap" && self.wrap_here() == Some("inline") { let layout = self.session.layout(); self.chosen_thing(&layout) } else { None };
            if !self.run(id, with, cx) {
                return;
            }
            if let Some((page, r, _)) = stood.filter(|_| self.wrap_here().is_some_and(|w| w != "inline")) {
                self.session.join_next_undo();
                self.run_to("arrange.bounds", json!({"x": r.x, "y": r.y, "page": page}), Some(View::Stays), cx);
            }
            match id {
                "insert.shape" | "insert.chart" | "insert.smartArt" => self.choose_put(cx),
                // One change settled, the next is chosen, as Word goes on through them.
                "review.accept" | "review.reject" if self.session.rev() != was => {
                    let left = self.session.run("review.changes", &json!({})).is_ok_and(|c| c.as_array().is_some_and(|c| !c.is_empty()));
                    if left {
                        self.run("review.nextChange", json!({}), cx);
                    }
                }
                // All settled, none is chosen.
                "review.acceptAll" | "review.rejectAll" => {
                    self.session.sel = Selection::caret(self.session.sel.ordered().0);
                    self.after_with(View::Stays, cx);
                }
                _ => {}
            }
            return;
        }
        let header = self.part_kind() != Some(PartKind::Footer);
        let layout = self.session.layout();
        let first = layout.pages.get(page).and_then(|p| layout.hit(page, p.body.x, p.body.y, StoryRef::Body)).unwrap_or_else(|| self.session.doc.start_of(StoryRef::Body));
        let back = self.body_at.clone();
        self.session.sel = Selection::caret(first);
        self.run(id, with, cx);
        let last = self.session.layout().pages.len().saturating_sub(1);
        self.enter_header(page.min(last), header, None, cx);
        self.body_at = back;
    }

    // -- where a press goes

    /// The story a press at a point of a page is in: a note's, a text
    /// box's, else the body's, or the header's while one is written in.
    pub(super) fn story_under(&mut self, page: usize, x: f32, y: f32) -> StoryRef {
        let story = self.session.sel.focus.story;
        let host = self.host();
        let layout = self.session.layout();
        if matches!(self.kind_of(host), Some(PartKind::Header | PartKind::Footer)) {
            return layout.header_footer_text_box_at(page, x, y).map_or(host, StoryRef::Part);
        }
        match layout.story_at(page, x, y) {
            Some(s) if matches!(self.kind_of(s), Some(PartKind::Footnote | PartKind::Endnote | PartKind::TextBox)) => s,
            Some(StoryRef::Body) => StoryRef::Body,
            // On no words at all: what is written in goes on being.
            _ if self.kind_of(story) == Some(PartKind::TextBox) => host,
            _ => story,
        }
    }

    /// The header or footer a point is over: outside the body, and on no
    /// note.
    fn margin_at(&mut self, page: usize, x: f32, y: f32) -> Option<bool> {
        if self.as_sheet() {
            return None;
        }
        let layout = self.session.layout();
        let body = layout.pages.get(page)?.body;
        if matches!(layout.story_at(page, x, y), Some(StoryRef::Part(_))) {
            return None;
        }
        (y < body.y || y > body.y + body.h).then_some(y < body.y)
    }

    /// Where a press puts the caret. False where it chose a thing instead.
    pub(super) fn place(&mut self, page: usize, x: f32, y: f32, extend: bool, cx: &mut Context<Self>) -> bool {
        let layout = self.session.layout();
        self.session.page_hint = page;
        let zoom = self.zoom_on(&layout, page);
        let host = self.host();
        // With ⇧ held and a drawing chosen, one more is chosen with it.
        if extend && self.here().is_some_and(Here::drawn) {
            let from = if matches!(self.kind_of(host), Some(PartKind::Header | PartKind::Footer)) { host } else { StoryRef::Body };
            if let Some(o) = layout.object_at_in(page, x, y, EDGE / zoom, from) {
                if self.pick_more(&o.pos(), cx) {
                    return false;
                }
            }
        }
        if !extend {
            let from = if matches!(self.kind_of(host), Some(PartKind::Header | PartKind::Footer)) { host } else { StoryRef::Body };
            if let Some(o) = layout.object_at_in(page, x, y, EDGE / zoom, from) {
                let at = o.pos();
                if self.session.doc.para_at(&at).and_then(|p| p.object_at(at.off)).is_some_and(InlineObject::is_drawing) {
                    self.session.math = None;
                    self.session.sel = Selection { focus: Pos { off: at.off + OBJ.len_utf8(), ..at.clone() }, anchor: at };
                    self.after(cx);
                    return false;
                }
            }
        }
        let story = if extend { self.session.sel.anchor.story } else { self.story_under(page, x, y) };
        if story == StoryRef::Body {
            self.body_at = None;
        }
        if !extend {
            if let Some((at, inner)) = layout.equation_hit(page, x, y, story) {
                self.session.sel = Selection::caret(at);
                self.run("equation.edit", json!({ "pos": inner }), cx);
                return false;
            }
        }
        if self.session.math.is_some() {
            self.run("equation.exit", json!({}), cx);
        }
        let Some(pos) = layout.hit(page, x, y, story) else { return false };
        self.run_to("caret.set", json!({"pos": pos, "extend": extend}), Some(View::Seen), cx);
        true
    }

    /// A second press in the margin goes into the header or footer there,
    /// and one in the body comes back out. Whether it was either.
    pub(super) fn cross(&mut self, page: usize, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        let inside = self.in_header();
        match self.margin_at(page, x, y) {
            // The other of the two, or another page's, is gone to at once.
            Some(header) if !inside || !self.shows_here(page, header) => {
                self.enter_header(page, header, Some((x, y)), cx);
                true
            }
            None if inside => {
                self.drop_new_header();
                self.body_at = None;
                self.session.sel = Selection::caret(self.session.layout().hit(page, x, y, StoryRef::Body).unwrap_or_else(|| self.session.doc.start_of(StoryRef::Body)));
                self.after(cx);
                true
            }
            _ => false,
        }
    }

    /// Whether the header or footer written in is the one a page shows.
    fn shows_here(&mut self, page: usize, header: bool) -> bool {
        let host = self.host();
        let layout = self.session.layout();
        layout.pages.get(page).and_then(|p| if header { p.header_story } else { p.footer_story }).is_some_and(|id| StoryRef::Part(id) == host)
    }

    // -- links

    /// The link on the letter under a point.
    pub(super) fn link_under(&mut self, page: usize, x: f32, y: f32) -> Option<String> {
        self.link_letter(page, x, y).map(|(link, _)| link)
    }

    /// What the label over a link needs: its page, the box of its words on
    /// the line a place in the window is on, and where it goes.
    pub(super) fn link_spot_at(&mut self, at: Point<Pixels>) -> Option<(usize, wordcraft_geom::Rect, gpui::SharedString)> {
        let (page, x, y) = self.page_at(at)?;
        let (link, pos) = self.link_letter(page, x, y)?;
        let layout = self.session.layout();
        let para = self.session.doc.para_at(&pos)?;
        let same = |off: usize| para.props_of_char(off).link.as_ref() == Some(&link);
        let (mut a, mut b) = (pos.off, para.next_boundary(pos.off));
        while a > 0 && same(para.prev_boundary(a)) {
            a = para.prev_boundary(a);
        }
        while b < para.text.len() && same(b) {
            b = para.next_boundary(b);
        }
        let rows = layout.selection_rects(&self.session.doc, &Pos { off: a, ..pos.clone() }, &Pos { off: b, ..pos.clone() }, page);
        let (_, row) = rows.into_iter().find(|(p, r)| *p == page && x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h)?;
        let words = match link.strip_prefix('#') {
            // A place in the document, by its page: its name is often one
            // Word made up (`_Toc1234`).
            Some(name) => {
                let to = self.session.doc.bookmarks().into_iter().find(|(n, _)| n == name)?.1;
                tf("Page {n}", &[("n", &(layout.caret_on(&to, page)?.page + 1))]).into()
            }
            None => crate::links::said(&link),
        };
        Some((page, row, words))
    }

    /// The link under a point of a page, and the letter of it there.
    fn link_letter(&mut self, page: usize, x: f32, y: f32) -> Option<(String, Pos)> {
        let story = self.story_under(page, x, y);
        let layout = self.session.layout();
        let pos = layout.hit(page, x, y, story)?;
        let para = self.session.doc.para_at(&pos)?;
        [(pos.off, para.next_boundary(pos.off)), (para.prev_boundary(pos.off), pos.off)].into_iter().filter(|(a, b)| a < b).find_map(|(a, b)| {
            let link = para.props_of_char(a).link.clone()?;
            let on = layout.selection_rects(&self.session.doc, &Pos { off: a, ..pos.clone() }, &Pos { off: b, ..pos.clone() }, page).iter().any(|(p, r)| *p == page && x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h);
            on.then(|| (link, Pos { off: a, ..pos.clone() }))
        })
    }

    /// The link a plain press at a point follows: the one under it, unless
    /// the caret is in that link already, where a press places the caret.
    pub(super) fn link_to_press(&mut self, page: usize, x: f32, y: f32) -> Option<String> {
        let link = self.link_under(page, x, y)?;
        (self.link_here().as_ref() != Some(&link)).then_some(link)
    }

    /// A place in the document, or a page or an address of the web: a
    /// document opens nothing else on the machine.
    pub(super) fn follow_link(&mut self, link: &str, cx: &mut Context<Self>) {
        if let Some(name) = link.strip_prefix('#') {
            self.run("edit.goto", json!({ "bookmark": name }), cx);
        } else if wordcraft_doc::link::is_web_or_mail_link(link) {
            crate::sys::go(link, cx);
        }
    }

    /// The address of the link the caret or the selection's start is in.
    pub(super) fn link_here(&self) -> Option<String> {
        let at = self.session.sel.ordered().0;
        let para = self.session.doc.para_at(&at)?;
        para.props_of_char(at.off).link.clone().or_else(|| self.session.sel.is_collapsed().then(|| para.props_at(at.off).link.clone()).flatten())
    }

    /// The whole of the link the caret is in chosen, so what is done to it
    /// is done to all of it.
    pub(super) fn take_link(&mut self) {
        let Some(link) = self.link_here().filter(|_| self.session.sel.is_collapsed()) else { return };
        let at = self.session.sel.focus.clone();
        let Some(para) = self.session.doc.para_at(&at) else { return };
        let same = |off: usize| para.props_of_char(off).link.as_deref() == Some(link.as_str());
        let (mut from, mut to) = (at.off, at.off);
        while from > 0 && same(para.prev_boundary(from)) {
            from = para.prev_boundary(from);
        }
        while to < para.text.len() && same(to) {
            to = para.next_boundary(to);
        }
        if from < to {
            self.session.sel = Selection { anchor: Pos { off: from, ..at.clone() }, focus: Pos { off: to, ..at } };
        }
    }

    // -- what the caret is in

    pub(super) fn table_here(&self) -> Option<&Table> {
        let at = &self.session.sel.focus;
        let (table, _, _) = at.path.cell()?;
        self.session.doc.table(at.story, &table)
    }

    pub(super) fn column_here(&self) -> usize {
        self.session.sel.focus.path.cell().map_or(0, |(_, _, column)| column)
    }

    pub(super) fn equation_display(&self) -> bool {
        let Some(m) = &self.session.math else { return false };
        matches!(self.session.doc.para_at(&m.at).and_then(|p| p.object_at(m.at.off)), Some(InlineObject::Equation { display: true, .. }))
    }

    fn drawing(&self) -> Option<&InlineObject> {
        objects::object_selection(&self.session).map(|(_, o)| o)
    }

    pub(super) fn wrap_here(&self) -> Option<&'static str> {
        use wordcraft_doc::para::Wrap;
        Some(match self.drawing()?.frame()?.2.wrap {
            Wrap::Inline => "inline",
            Wrap::Square => "square",
            Wrap::Tight => "tight",
            Wrap::Through => "through",
            Wrap::TopAndBottom => "topAndBottom",
            Wrap::BehindText => "behindText",
            Wrap::InFrontOfText => "inFrontOfText",
        })
    }

    pub(super) fn size_here(&self) -> Option<(f32, f32)> {
        self.drawing()?.frame().map(|(w, h, _)| (w, h))
    }

    /// Whether what is chosen can be another size. A chart another program made is a picture the file keeps as it is.
    pub(super) fn sizes(&self) -> bool {
        !matches!(self.drawing(), Some(InlineObject::Graphic { graphic, .. }) if graphic.kind == wordcraft_doc::graphic::GraphicKind::Chart && graphic.chart.is_none())
    }

    pub(super) fn alt_here(&self) -> String {
        self.drawing().map(|o| o.alt_text().to_string()).unwrap_or_default()
    }

    /// Whether the caret is in a table of contents.
    pub(super) fn in_toc(&self) -> bool {
        self.session.doc.para_at(&self.session.sel.focus).and_then(|p| p.props.style.as_deref()).is_some_and(|s| s.starts_with("TOC"))
    }

    /// Whether the document has a table of contents, and what a
    /// cross-reference can point at: looked up once a change.
    pub(super) fn has_toc(&self) -> bool {
        self.marks().0
    }

    pub(super) fn marks(&self) -> Rc<(bool, Vec<(&'static str, String)>)> {
        let rev = self.session.rev();
        if let Some((of, marks)) = self.marked.borrow().as_ref().filter(|(of, _)| *of == rev) {
            let _ = of;
            return marks.clone();
        }
        let doc = &self.session.doc;
        let (mut toc, mut to) = (false, Vec::new());
        let is_toc = |instr: &str| instr.trim_start().starts_with("TOC") && !instr.contains("\\c");
        for path in doc.para_paths(StoryRef::Body) {
            let Some(p) = doc.para(StoryRef::Body, &path) else { continue };
            toc = toc || p.object_offsets().iter().any(|off| match p.object_at(*off) {
                Some(InlineObject::Field { instr, .. } | InlineObject::FieldStart { instr, .. }) => is_toc(instr),
                _ => false,
            });
            let words = p.plain_text();
            if words.trim().is_empty() {
                continue;
            }
            if p.props.style.as_deref() == Some("Caption") {
                let kind = [("Figure", "figure"), ("Table", "table"), ("Equation", "equation")].into_iter().find(|(label, _)| words.starts_with(label));
                to.extend(kind.map(|(_, kind)| (kind, words)));
            } else if doc.styles.resolve_para(&p.props).outline_level.is_some() {
                to.push(("heading", words.trim().to_string()));
            }
        }
        let marks = Rc::new((toc, to));
        *self.marked.borrow_mut() = Some((rev, marks.clone()));
        marks
    }

    /// Every number and list the document makes of itself, made again: the
    /// contents, the captions, what points at them.
    pub(super) fn update_all(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.run("references.updateFields", json!({}), cx);
        self.run("references.updateFigures", json!({}), cx);
        if self.has_toc() {
            self.run("references.updateToc", json!({}), cx);
        }
    }

    pub(super) fn take_brush(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.run("edit.formatPainter", json!({}), cx);
    }

    // -- an equation's keys

    /// A key while an equation is written in. Whether it was one of its.
    pub(super) fn equation_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let m = e.keystroke.modifiers;
        if self.session.math.is_none() || m.secondary(cx) || m.alt || m.control {
            return false;
        }
        let (id, with) = match e.keystroke.key.as_str() {
            dir @ ("left" | "right" | "up" | "down" | "home" | "end") => ("equation.move", json!({ "dir": dir })),
            "tab" => ("equation.move", json!({"dir": if m.shift { "prev" } else { "next" }})),
            "backspace" => ("equation.backspace", json!({})),
            "delete" => ("equation.delete", json!({})),
            "enter" => ("equation.enter", json!({})),
            _ => return false,
        };
        self.run(id, with, cx);
        true
    }

    /// The place after a note's number, where the text refers to it.
    pub(super) fn note_mark(&self, note: u32) -> Option<Pos> {
        let doc = &self.session.doc;
        doc.para_paths(StoryRef::Body).into_iter().find_map(|path| {
            let p = doc.para(StoryRef::Body, &path)?;
            let off = p.object_offsets().into_iter().find(|off| matches!(p.object_at(*off), Some(InlineObject::NoteRef { id, .. }) if *id == note))?;
            Some(Pos { story: StoryRef::Body, path, off: off + OBJ.len_utf8() })
        })
    }

    /// One thing let go of: an equation, what is chosen, a text box or a
    /// note, a header. Whether there was one.
    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) -> bool {
        if self.session.painter.take().is_some() {
            cx.notify();
            return true;
        }
        if self.pen_down(cx) {
            return true;
        }
        if self.session.math.is_some() {
            return self.run("equation.exit", json!({}), cx);
        }
        if self.hand_drop(cx) {
            return true;
        }
        if !self.session.sel.is_collapsed() {
            self.session.sel = Selection::caret(self.session.sel.focus.clone());
            self.after_with(View::Stays, cx);
            return true;
        }
        let story = self.session.sel.focus.story;
        match (story, self.kind_of(story)) {
            // Out of a text box it is chosen itself.
            (StoryRef::Part(id), Some(PartKind::TextBox)) => {
                let Some(at) = self.session.layout().text_box(id, self.session.page_hint).map(|o| o.pos()) else { return false };
                self.session.sel = Selection { focus: Pos { off: at.off + OBJ.len_utf8(), ..at.clone() }, anchor: at };
                self.after(cx);
                true
            }
            // Out of a note, the caret goes on after its number in the text.
            (StoryRef::Part(id), Some(PartKind::Footnote | PartKind::Endnote)) => {
                match self.note_mark(id) {
                    Some(at) => {
                        self.session.sel = Selection::caret(at);
                        self.after_with(View::Place, cx);
                    }
                    None => self.leave_header(cx),
                }
                true
            }
            (StoryRef::Part(_), Some(_)) => {
                self.leave_header(cx);
                true
            }
            _ => false,
        }
    }

    // -- a thing taken by the pointer

    /// The thing chosen, where it stands, and whether it can be drawn
    /// larger by its corners.
    fn chosen_thing(&self, layout: &DocLayout) -> Option<(usize, Rect, bool)> {
        let (at, _) = objects::object_selection(&self.session)?;
        let o = layout.object(&at, self.session.page_hint)?;
        let b = o.bounds();
        // One turned round is framed as it stands and takes its size in
        // its card.
        let level = self.sizes() && self.session.also_selected.is_empty() && (b.w - o.rect.w).abs() < 0.5 && (b.h - o.rect.h).abs() < 0.5;
        Some((o.page, b, level))
    }

    /// How a press takes the text frame the caret is in: by a corner, or by its edge anywhere else.
    fn frame_hold(&self, layout: &DocLayout, page: usize, x: f32, y: f32) -> Option<(Hold, Rect)> {
        if objects::object_selection(&self.session).is_some() {
            return None;
        }
        let r = self.frame_stands(layout).filter(|s| s.page == page)?.outer;
        let near = CORNER / self.zoom_on(layout, page);
        if let Some((_, _, right, foot)) = corners(&r).into_iter().find(|(cx, cy, ..)| (x - cx).abs() <= near && (y - cy).abs() <= near) {
            return Some((Hold::Frame(right, foot), r));
        }
        let near = near * 0.6;
        let over = x >= r.x - near && x <= r.right() + near && y >= r.y - near && y <= r.bottom() + near;
        let within = x > r.x + near && x < r.right() - near && y > r.y + near && y < r.bottom() - near;
        (over && !within).then_some((Hold::Edge(x - r.x, y - r.y), r))
    }

    /// What a press at a point of the window does.
    pub(super) fn cursor_at(&mut self, at: Point<Pixels>, keys: Modifiers) -> Cursor {
        if let Some(taken) = &self.taken {
            return taken.cursor(true);
        }
        let corner = |right: bool, foot: bool| if right == foot { Cursor::CornerDown } else { Cursor::CornerUp };
        match self.grab.as_ref().map(|g| g.how) {
            Some(Hold::Corner(right, foot, _) | Hold::Frame(right, foot)) => return corner(right, foot),
            Some(Hold::Middle(..) | Hold::Edge(..)) => return Cursor::Move,
            Some(Hold::Dot(_) | Hold::Turn(..)) => return Cursor::Press,
            None if self.dragging => return self.cursor,
            None => {}
        }
        let Some((page, x, y)) = self.page_at(at) else { return Cursor::Arrow };
        if let Some(cursor) = self.pen_cursor() {
            return cursor;
        }
        let layout = self.session.layout();
        let zoom = self.zoom_on(&layout, page);
        if self.dot_at(&layout, page, x, y).is_some() {
            return Cursor::Press;
        }
        if let Some((_, r, true)) = self.chosen_thing(&layout).filter(|c| c.0 == page) {
            let near = CORNER / zoom;
            if let Some((_, _, right, foot)) = corners(&r).into_iter().find(|(cx, cy, ..)| (x - cx).abs() <= near && (y - cy).abs() <= near) {
                return corner(right, foot);
            }
        }
        match self.frame_hold(&layout, page, x, y) {
            Some((Hold::Frame(right, foot), _)) => return corner(right, foot),
            Some(_) => return Cursor::Move,
            None => {}
        }
        if self.carrying() {
            return self.hand_cursor(page, x, y).unwrap_or(Cursor::Arrow);
        }
        if self.bar_at(page, x, y) {
            return Cursor::Press;
        }
        if if crate::scroll::command(&keys) { self.link_under(page, x, y) } else { self.link_to_press(page, x, y) }.is_some() {
            return Cursor::Press;
        }
        let host = self.host();
        let from = if matches!(self.kind_of(host), Some(PartKind::Header | PartKind::Footer)) { host } else { StoryRef::Body };
        // A picture is chosen by a press, and carried off by it where it
        // stands free of the words.
        if let Some(o) = layout.object_at_in(page, x, y, EDGE / zoom, from) {
            let at = o.pos();
            if let Some(o) = self.session.doc.para_at(&at).and_then(|p| p.object_at(at.off)).filter(|o| o.is_drawing()) {
                let free = o.frame().is_some_and(|f| f.2.wrap != wordcraft_doc::para::Wrap::Inline);
                return if free { Cursor::Move } else { Cursor::Arrow };
            }
        }
        if self.session.painter.is_some() {
            return Cursor::Paint;
        }
        if let Some(cursor) = self.hand_cursor(page, x, y) {
            return cursor;
        }
        let story = self.story_under(page, x, y);
        let turned = layout.hit(page, x, y, story).and_then(|pos| {
            let (table, row, column) = pos.path.cell()?;
            Some(self.session.doc.table(pos.story, &table)?.rows.get(row)?.cells.get(column)?.props.text_direction)
        });
        if turned.is_some_and(|t| t != wordcraft_doc::props::TextDirection::Horizontal) { Cursor::TextDown } else { Cursor::Text }
    }

    /// A point of a page in a box whose words are turned with it, where it would be with the box upright.
    pub(super) fn straight(&mut self, page: usize, x: f32, y: f32) -> (f32, f32) {
        let layout = self.session.layout();
        let Some(p) = layout.pages.get(page) else { return (x, y) };
        let here = match self.session.sel.focus.story { StoryRef::Part(id) => Some(id), _ => None };
        let turned = p.items.iter().chain(&p.header).chain(&p.footer).rev().filter_map(|i| match i {
            wordcraft_layout::Placed::Object { rect, spin, text_box: Some(id), .. } if !spin.is_identity() && Some(*id) != here => Some((*rect, *spin)),
            _ => None,
        });
        for (r, spin) in turned {
            let (sin, cos) = (-spin.deg.to_radians()).sin_cos();
            let (mx, my) = (r.x + r.w / 2., r.y + r.h / 2.);
            let (ux, uy) = (mx + (x - mx) * cos - (y - my) * sin, my + (x - mx) * sin + (y - my) * cos);
            // Its edge is what it is taken by.
            if ux > r.x + 5. && ux < r.x + r.w - 5. && uy > r.y + 5. && uy < r.y + r.h - 5. {
                return (ux, uy);
            }
        }
        (x, y)
    }

    /// Whether a point is on a corner of the chosen thing, or on the thing where it stands free of the words.
    pub(super) fn on_corner(&mut self, page: usize, x: f32, y: f32) -> bool {
        let layout = self.session.layout();
        let near = CORNER / self.zoom_on(&layout, page);
        self.dot_at(&layout, page, x, y).is_some() || self.frame_hold(&layout, page, x, y).is_some() || self.chosen_thing(&layout).is_some_and(|(on, r, _)| on == page && x >= r.x - near && x <= r.x + r.w + near && y >= r.y - near && y <= r.y + r.h + near)
    }

    /// Takes the chosen thing where the press is on one of its corners, or
    /// by its middle where it stands free of the words.
    pub(super) fn take(&mut self, page: usize, x: f32, y: f32) -> bool {
        let layout = self.session.layout();
        if let Some((how, r)) = self.dot_at(&layout, page, x, y) {
            self.grab = Some(Grab { page, first: page, was: r, now: r, how });
            self.turned = false;
            return true;
        }
        if let Some((how, r)) = self.frame_hold(&layout, page, x, y) {
            self.grab = Some(Grab { page, first: page, was: r, now: r, how });
            return true;
        }
        let Some((on, r, true)) = self.chosen_thing(&layout) else { return false };
        if on != page {
            return false;
        }
        let near = CORNER / self.zoom_on(&layout, page);
        let keeps = !matches!(self.drawing(), Some(InlineObject::Shape { .. }));
        if let Some((_, _, right, foot)) = corners(&r).into_iter().find(|(cx, cy, ..)| (x - cx).abs() <= near && (y - cy).abs() <= near) {
            self.grab = Some(Grab { page, first: page, was: r, now: r, how: Hold::Corner(right, foot, keeps) });
            return true;
        }
        let inside = x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h;
        if inside && self.wrap_here().is_some_and(|w| w != "inline") {
            self.grab = Some(Grab { page, first: page, was: r, now: r, how: Hold::Middle(x - r.x, y - r.y) });
        }
        false
    }

    pub(super) fn pull(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((page, x, y)) = self.page_at(at) else { return };
        let Some(grab) = self.grab.as_mut() else { return };
        match grab.how {
            Hold::Corner(right, foot, keeps) if page == grab.page => grab.now = drawn_to(grab.was, right, foot, keeps, x, y),
            Hold::Frame(right, foot) if page == grab.page => grab.now = drawn_to(grab.was, right, foot, false, x, y),
            Hold::Corner(..) | Hold::Frame(..) => {}
            Hold::Dot(_) | Hold::Turn(..) if page != grab.page => {}
            // Made so as the hand goes, all of it one step of undo.
            Hold::Dot(i) => {
                let r = grab.was;
                let v = self.dots().get(i).map(|d| d.value_at(wordcraft_layout::kurbo::Point::new(f64::from(x - r.x), f64::from(y - r.y))));
                if let (Some(v), true) = (v, r.w > 0.) {
                    self.goes_on("shape.adjust", json!({"index": i, "value": v}), cx);
                }
            }
            Hold::Turn(cx0, cy0) => {
                let by = (x - cx0).atan2(cy0 - y).to_degrees();
                // Straight up and across are met as the hand nears them.
                let level = (by / 90.).round() * 90.;
                let by = if (by - level).abs() < 3. { level } else { by.round() };
                self.goes_on("arrange.rotation", json!({"degrees": by}), cx);
            }
            Hold::Middle(dx, dy) | Hold::Edge(dx, dy) => {
                // A hand that shakes at a press moves nothing.
                let (nx, ny) = (x - dx, y - dy);
                if page != grab.page || (nx - grab.was.x).hypot(ny - grab.was.y) > 3. {
                    grab.page = page;
                    grab.now = Rect::new(nx, ny, grab.was.w, grab.was.h);
                }
            }
        }
        cx.notify();
    }

    /// A step of a change that goes on under the hand.
    fn goes_on(&mut self, id: &'static str, with: Value, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.turned, true) {
            self.session.join_next_undo();
        }
        self.run_to(id, with, Some(View::Stays), cx);
    }

    /// The dots of what is chosen, on its page: the yellow ones of a shape that lies level, and the one that turns it.
    fn dots_on(&self, layout: &DocLayout) -> Option<(usize, Rect, Vec<(f32, f32)>, Option<(f32, f32)>)> {
        let (at, o) = objects::object_selection(&self.session)?;
        if !self.sizes() || !self.session.also_selected.is_empty() {
            return None;
        }
        let place = layout.object(&at, self.session.page_hint)?;
        let (r, spin) = (place.rect, o.frame()?.2.spin());
        let dots = if spin.is_identity() { self.dots().iter().map(|d| (r.x + d.pos.x as f32, r.y + d.pos.y as f32)).collect() } else { Vec::new() };
        let turns = matches!(o, InlineObject::Image { .. } | InlineObject::Shape { .. } | InlineObject::Group { .. });
        let over = r.h / 2. + OVER / self.zoom_on(layout, place.page);
        let (sin, cos) = spin.deg.to_radians().sin_cos();
        let (mx, my) = (r.x + r.w / 2., r.y + r.h / 2.);
        Some((place.page, r, dots, turns.then_some((mx + over * sin, my - over * cos))))
    }

    fn dot_at(&self, layout: &DocLayout, page: usize, x: f32, y: f32) -> Option<(Hold, Rect)> {
        let (_, r, dots, turn) = self.dots_on(layout).filter(|d| d.0 == page)?;
        let near = CORNER / self.zoom_on(layout, page);
        let on = |(dx, dy): (f32, f32)| (x - dx).abs() <= near && (y - dy).abs() <= near;
        if turn.is_some_and(on) {
            return Some((Hold::Turn(r.x + r.w / 2., r.y + r.h / 2.), r));
        }
        dots.into_iter().position(on).map(|i| (Hold::Dot(i), r))
    }

    /// Let go of: it is made so.
    pub(super) fn drop_thing(&mut self, cx: &mut Context<Self>) {
        let Some(grab) = self.grab.take() else { return };
        let (was, now) = (grab.was, grab.now);
        if was == now {
            return cx.notify();
        }
        if let Hold::Edge(..) | Hold::Frame(..) = grab.how {
            return self.frame_dropped(grab.page, was, now, matches!(grab.how, Hold::Frame(..)), cx);
        }
        let free = self.wrap_here().is_some_and(|w| w != "inline");
        let moved = (was.x, was.y) != (now.x, now.y);
        let with = match grab.how {
            Hold::Corner(..) if free && moved => json!({"width": now.w, "height": now.h, "x": now.x, "y": now.y, "page": grab.page}),
            // What lays a chart and a diagram out again at their new size.
            Hold::Corner(..) => {
                self.run("picture.size", json!({"width": now.w, "height": now.h}), cx);
                return;
            }
            Hold::Middle(..) if self.picks().len() > 1 => {
                if grab.page == grab.first {
                    self.run_to("arrange.moveAll", json!({"dx": now.x - was.x, "dy": now.y - was.y}), Some(View::Stays), cx);
                }
                return cx.notify();
            }
            Hold::Dot(_) | Hold::Turn(..) | Hold::Edge(..) | Hold::Frame(..) => return,
            Hold::Middle(..) => json!({"x": now.x, "y": now.y, "page": grab.page}),
        };
        self.run("arrange.bounds", with, cx);
    }

    /// What is drawn over the pages, and where the caret is, and whether it
    /// is to be seen.
    pub(super) fn over_pages(&self, layout: &DocLayout) -> (Over, Option<(usize, f32, f32, f32)>) {
        let hint = self.session.page_hint;
        let mut over = Over { frame: self.chosen_thing(layout), drawn: self.pen_shows(layout), others: self.others_chosen(layout), ..Default::default() };
        // The frame written in shows its edge and its corners.
        if over.frame.is_none() && self.session.math.is_none() {
            over.frame = self.frame_stands(layout).map(|s| (s.page, s.outer, true));
        }
        if let (Some(grab), Some(frame)) = (&self.grab, over.frame.as_mut()) {
            (frame.0, frame.1) = (grab.page, grab.now);
            // Carried, the rest go with it.
            if let (Hold::Middle(..), true) = (grab.how, grab.page == grab.first) {
                for (_, r) in &mut over.others {
                    (r.x, r.y) = (r.x + grab.now.x - grab.was.x, r.y + grab.now.y - grab.was.y);
                }
            }
        }
        if let (Some(frame), Some((page, _, dots, turn))) = (over.frame, self.dots_on(layout)) {
            // Not while it is carried off or drawn larger.
            if frame.0 == page && !self.grab.as_ref().is_some_and(|g| matches!(g.how, Hold::Corner(..) | Hold::Middle(..)) && g.now != g.was) {
                (over.dots, over.turn) = (dots, turn);
            }
        }
        let mut caret = layout.caret_on(&self.session.sel.focus, hint).map(|c| (c.page, c.x, c.top, c.height));
        if let Some(m) = &self.session.math {
            if let Some((page, x, base, drawn)) = layout.equation_geom(&m.at, hint) {
                over.math = Some((page, Rect::new(x - 2., base - drawn.ascent - 2., drawn.width + 4., drawn.ascent + drawn.descent + 4.)));
                if let Some(slot) = drawn.slot(&m.pos.path, m.pos.off) {
                    caret = Some((page, x + slot.x, base - slot.y - slot.a, slot.a + slot.d));
                }
            }
        }
        if let Some(to) = self.carried_caret(layout) {
            caret = Some(to);
        }
        if self.in_header() {
            let foot = self.part_kind() == Some(PartKind::Footer);
            over.edge = caret.and_then(|(page, ..)| layout.pages.get(page).map(|p| (page, if foot { p.body.y + p.body.h } else { p.body.y })));
        }
        if let Some(n) = self.composing.as_ref().filter(|_| self.session.math.is_none()).map(|(_, _, text)| text.len()) {
            let to = self.session.sel.focus.clone();
            if let Some(off) = to.off.checked_sub(n) {
                over.composing = layout.selection_rects(&self.session.doc, &Pos { off, ..to.clone() }, &to, hint);
            }
        }
        (over, caret)
    }
}

/// Paints what is over one page.
pub(super) fn paint_over(over: &Over, ix: usize, zoom: f32, page: Bounds<Pixels>, accent: Hsla, window: &mut Window) {
    let at = |r: &Rect| Bounds::new(page.origin + point(px(r.x * zoom), px(r.y * zoom)), size(px(r.w * zoom), px(r.h * zoom)));
    if let Some((_, y)) = over.edge.filter(|e| e.0 == ix) {
        window.paint_quad(fill(Bounds::new(page.origin + point(px(0.), px(y * zoom - 0.5)), size(page.size.width, px(1.))), accent.opacity(0.45)));
    }
    for (_, r) in over.composing.iter().filter(|c| c.0 == ix) {
        window.paint_quad(fill(Bounds::new(page.origin + point(px(r.x * zoom), px((r.y + r.h) * zoom - 1.)), size(px(r.w * zoom), px(1.))), gpui::black()));
    }
    if let Some((_, r)) = over.drawn.as_ref().filter(|d| d.0 == ix) {
        let b = at(r);
        window.paint_quad(quad(Bounds::new(b.origin, size(b.size.width.max(px(1.5)), b.size.height.max(px(1.5)))), px(0.), gpui::transparent_black(), px(1.5), accent, BorderStyle::Dashed));
    }
    if let Some((_, r)) = over.math.as_ref().filter(|m| m.0 == ix) {
        window.paint_quad(fill(at(r), accent.opacity(0.09)).corner_radii(px(4.)));
    }
    for (_, r) in over.others.iter().filter(|o| o.0 == ix) {
        window.paint_quad(quad(at(r), px(2.), gpui::transparent_black(), px(1.5), accent, BorderStyle::Solid));
    }
    if let Some((_, r, holds)) = over.frame.as_ref().filter(|f| f.0 == ix) {
        window.paint_quad(quad(at(r), px(2.), gpui::transparent_black(), px(1.5), accent, BorderStyle::Solid));
        for (x, y, ..) in corners(r).into_iter().filter(|_| *holds) {
            let dot = Bounds::centered_at(page.origin + point(px(x * zoom), px(y * zoom)), size(px(9.), px(9.)));
            window.paint_quad(quad(dot, px(4.5), gpui::white(), px(1.5), accent, BorderStyle::Solid));
        }
        let dot = |(x, y): (f32, f32), side: f32, ground: Hsla, edge: Hsla, window: &mut Window| window.paint_quad(quad(Bounds::centered_at(page.origin + point(px(x * zoom), px(y * zoom)), size(px(side), px(side))), px(side / 2.), ground, px(1.5), edge, BorderStyle::Solid));
        if let Some(at) = over.turn {
            dot(at, 9., accent, gpui::white(), window);
        }
        for at in &over.dots {
            dot(*at, 9., gpui::rgb(0xffc928).into(), gpui::rgb(0x9a7200).into(), window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{drawn_to, Rect, LEAST};

    #[test]
    fn a_corner_drawn_leaves_the_one_across_where_it_is() {
        let was = Rect::new(100., 100., 80., 40.);
        // By the foot's right corner, its shape kept.
        assert_eq!(drawn_to(was, true, true, true, 260., 150.), Rect::new(100., 100., 160., 80.));
        // By the top's left one, freely: the right and the foot stay.
        assert_eq!(drawn_to(was, false, false, false, 60., 90.), Rect::new(60., 90., 120., 50.));
        // Past the other side it is as small as it goes.
        let least = drawn_to(was, true, true, false, 0., 0.);
        assert_eq!((least.w, least.h), (LEAST, LEAST));
    }
}
