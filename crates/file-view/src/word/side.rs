//! What the panel beside a document has in it (`panel.rs`): its pages small,
//! and its headings, the paragraphs whose style has a level in the outline.
//!
//! Both are made off the main thread from a copy of the document, whose
//! blocks are shared and not copied, and made again once the typing rests:
//! a document of hundreds of pages is walked and drawn beside the words
//! being written and never before them.

use super::*;
use crate::panel::{heads_by_level, Beside, Panel, Paneled, Thumb};
use crate::reader::places;
use wordcraft_doc::{Pos, StoryRef};

/// How long the document stands unchanged before what is beside it is made
/// again.
const RESTS: Duration = Duration::from_millis(350);
/// How many small pages are kept.
const THUMBS: usize = 60;
/// How long the pages take to a place chosen beside them.
const GLIDE: Duration = Duration::from_millis(240);

/// How a page is drawn, beside what is in it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Look {
    /// The body pale, while a header or a footer is written in.
    pub(super) body_pale: bool,
    /// The headers and footers, while the text between them is written in.
    pub(super) margins_pale: bool,
    /// What was changed marked as such.
    pub(super) changes: bool,
    /// A red bar beside what was changed, where the changes are not marked.
    pub(super) simple: bool,
    /// The marks of what is between the words: spaces, tabs, paragraphs.
    pub(super) marks: bool,
    /// The ink over the words left to the window (`ink.rs`), and the box written in, whose words stand upright meanwhile.
    pub(super) apart: bool,
    pub(super) upright: Option<u32>,
}

impl Look {
    pub(super) fn how(self) -> wordcraft_render::RenderOptions {
        let mut how = wordcraft_render::RenderOptions::default();
        how.display.dim_header = self.margins_pale;
        how.display.dim_body = self.body_pale;
        how.display.markup = self.changes;
        how.display.simple = self.simple && !self.changes;
        how.display.marks = self.marks;
        how.display.placeholders = true;
        how.display.ink_apart = self.apart;
        how
    }
}

/// A small page, as wide as it was drawn for.
struct Small {
    rev: u64,
    px_w: u32,
    image: Arc<RenderImage>,
}

/// How the small pages are drawn: as the document reads.
const SMALL: Look = Look { body_pale: false, margins_pale: false, changes: true, simple: false, marks: false, apart: false, upright: None };

pub(super) struct Side {
    pub(super) panel: Panel,
    /// Where each heading is, and the document they are of.
    heads: Vec<Pos>,
    of: Option<u64>,
    reading: bool,
    /// Each heading's page and how far down it, in the layout they were
    /// looked up in.
    spots: Vec<Option<(usize, f32)>>,
    laid: std::sync::Weak<DocLayout>,
    thumbs: HashMap<usize, Small>,
    drawing: bool,
    /// The change last seen, and when.
    changed: (u64, Instant),
    /// The pages on their way to a place: from where, to where, since when,
    /// and where they were last put.
    glide: Option<(f32, f32, Instant, f32)>,
}

impl Side {
    pub(super) fn new(filter: Entity<gpui_component::input::InputState>) -> Self {
        Side { panel: Panel::new(Some(filter)), heads: Vec::new(), of: None, reading: false, spots: Vec::new(), laid: Default::default(), thumbs: HashMap::new(), drawing: false, changed: (0, Instant::now()), glide: None }
    }

    /// The small pages are to be drawn again, though the document says it is the same.
    pub(super) fn stale(&mut self) {
        self.thumbs.values_mut().for_each(|t| t.rev = !t.rev);
    }

    /// The pictures, let go with the pane.
    pub(super) fn pictures(&mut self) -> impl Iterator<Item = Arc<RenderImage>> + '_ {
        self.thumbs.drain().map(|(_, d)| d.image)
    }
}

/// The headings of a document, in its order: each one's level, words and
/// place. A table of contents' own lines are none of them.
pub(super) fn headings(doc: &wordcraft_doc::Document) -> Vec<(usize, String, Pos)> {
    let mut out = Vec::new();
    for path in doc.para_paths(StoryRef::Body) {
        let Some(p) = doc.para(StoryRef::Body, &path) else { continue };
        let how = doc.styles.resolve_para(&p.props);
        let Some(level) = how.outline_level else { continue };
        let title = p.plain_text().split_whitespace().collect::<Vec<_>>().join(" ");
        if !title.is_empty() && !how.style.starts_with("TOC") {
            out.push((level as usize, title, Pos { story: StoryRef::Body, path, off: 0 }));
        }
    }
    out
}

impl Paneled for WordPane {
    fn panel(&mut self) -> &mut Panel {
        &mut self.side.panel
    }

    fn panel_room(&self) -> f32 {
        self.sheet.0
    }

    /// The caret to the heading, and the heading near the view's top.
    fn panel_head(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pos) = self.side.heads.get(ix).cloned() else { return };
        window.focus(&self.focus, cx);
        let spot = self.side.spots.get(ix).copied().flatten();
        self.go_to(spot, |this, cx| this.run("caret.set", json!({"pos": pos}), cx), cx);
    }

    fn panel_page(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.turn_to(page, cx);
    }

    fn panel_turned(&mut self, cx: &mut Context<Self>) {
        self.keep_side(cx);
    }
}

impl WordPane {
    pub(crate) fn side_out(&self) -> bool {
        self.side.panel.is_out()
    }

    /// The panel out or away: as the document's headings where it has some,
    /// else as its pages.
    pub(crate) fn toggle_side(&mut self, cx: &mut Context<Self>) {
        let panel = &mut self.side.panel;
        let to = if panel.is_out() { Beside::None } else if panel.has_heads() { Beside::Contents } else { Beside::Pages };
        panel.turn(to);
        self.keep_side(cx);
        cx.notify();
    }

    /// What scrolls beside the pages, for the window's router.
    pub(crate) fn side_scroller(&self) -> Option<ScrollHandle> {
        self.side.panel.scroller()
    }

    fn keep_side(&self, cx: &mut Context<Self>) {
        if self.mtime.is_some() {
            places::kept().put_beside(&self.path, self.side.panel.what());
            cx.background_executor().spawn(async { places::write() }).detach();
        }
    }

    /// The caret to a page's first line, and its top to the view's.
    pub(super) fn turn_to(&mut self, page: usize, cx: &mut Context<Self>) {
        let page = page.min(self.session.layout().pages.len().saturating_sub(1));
        self.go_to(Some((page, 0.)), |this, cx| this.run("edit.goto", json!({"page": page + 1}), cx), cx);
    }

    /// The caret moved by `run`, and the pages brought to a place: gliding
    /// there where it is near, at once where it is far.
    pub(super) fn go_to(&mut self, spot: Option<(usize, f32)>, run: impl FnOnce(&mut Self, &mut Context<Self>) -> bool, cx: &mut Context<Self>) {
        let was = self.scroll.offset();
        run(self, cx);
        let Some((page, down)) = spot else { return };
        let layout = self.session.layout();
        let scale = self.scale(&layout);
        let Some(top) = scale.tops(&layout.pages).get(page).copied() else { return };
        let view = f32::from(self.scroll.bounds().size.height);
        let above = if down > 0. { 28. } else { GAP.min(PAD) };
        let to = -(top + down * scale.of(&layout.pages[page]) - above).clamp(0., f32::from(self.scroll.max_offset().y).max(0.));
        // The caret's own move brought it into view at once.
        self.scroll.set_offset(point(was.x, was.y));
        let from = f32::from(was.y);
        if (to - from).abs() > view * 1.5 {
            self.scroll.set_offset(point(was.x, px(to)));
        } else if (to - from).abs() > 0.5 {
            self.side.glide = Some((from, to, Instant::now(), from));
        }
        cx.notify();
    }

    /// The pages a frame further on their way. A wheel over them ends it.
    pub(super) fn glide_on(&mut self, window: &mut Window) {
        let Some((from, to, at, last)) = self.side.glide else { return };
        let off = self.scroll.offset();
        if (f32::from(off.y) - last).abs() > 1. {
            self.side.glide = None;
            return;
        }
        let (t, moving) = crate::widgets::run(at, GLIDE);
        let y = from + (to - from) * t;
        self.scroll.set_offset(point(off.x, px(y)));
        self.side.glide = moving.then_some((from, to, at, y));
        if moving {
            window.request_animation_frame();
        }
    }

    /// Before the pages are laid out: how far out the panel is, and the
    /// headings asked for where the document has changed.
    pub(super) fn sync_side(&mut self, cx: &mut Context<Self>) {
        self.side.panel.step(self.sheet.0);
        let rev = self.session.rev();
        if self.side.changed.0 != rev {
            self.side.changed = (rev, Instant::now());
        }
        if self.side.of == Some(rev) || self.side.reading {
            return;
        }
        self.side.reading = true;
        let read = |doc: wordcraft_doc::Document| async move { std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| headings(&doc))).unwrap_or_default() };
        // The first, in the document's first frame where they are read in
        // that time: a switch that came a moment later moved the pages.
        let first = self.side.of.is_none().then(|| cx.background_executor().spawn(read(self.session.doc.clone())));
        let rest = match first.map(|task| cx.foreground_executor().block_with_timeout(crate::pane::HEADS_WAIT, task)) {
            Some(Ok(heads)) => return self.take_headings(rev, heads),
            Some(Err(rest)) => Some(rest),
            None => None,
        };
        cx.spawn(async move |this, cx| {
            let (rev, heads) = match rest {
                Some(rest) => (rev, rest.await),
                None => {
                    cx.background_executor().timer(RESTS).await;
                    let Ok((rev, doc)) = this.update(cx, |this, _| (this.session.rev(), this.session.doc.clone())) else { return };
                    (rev, cx.background_executor().spawn(read(doc)).await)
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.take_headings(rev, heads);
                cx.notify();
            });
        })
        .detach();
    }

    fn take_headings(&mut self, rev: u64, heads: Vec<(usize, String, Pos)>) {
        let side = &mut self.side;
        (side.reading, side.of, side.laid) = (false, Some(rev), Default::default());
        let now = heads_by_level(heads.iter().map(|(level, title, _)| (*level, title.clone())));
        side.heads = heads.into_iter().map(|h| h.2).collect();
        side.panel.take_heads(now, None);
    }

    /// The heading the view is under: the last one that has come past the
    /// first third of it, else the first on the page.
    fn head_here(&mut self, layout: &Arc<DocLayout>, scale: &Scale) -> Option<usize> {
        if self.side.laid.as_ptr() != Arc::as_ptr(layout) {
            self.side.spots = self.side.heads.iter().map(|pos| layout.caret_on(pos, 0).map(|c| (c.page, c.top))).collect();
            self.side.laid = Arc::downgrade(layout);
        }
        let tops = scale.tops(&layout.pages);
        let line = -f32::from(self.scroll.offset().y) + f32::from(self.scroll.bounds().size.height) * 0.3;
        self.side.spots.iter().rposition(|s| s.is_some_and(|(page, y)| tops.get(page).is_some_and(|top| top + y * scale.of(&layout.pages[page]) <= line)))
    }

    /// The small pages in view, one at a time drawn off the main thread, the
    /// page's large picture in its place until it is.
    fn draw_thumbs(&mut self, layout: &Arc<DocLayout>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let sizes: Vec<(f32, f32)> = layout.pages.iter().map(|p| (p.w, p.h)).collect();
        let tops = self.side.panel.tops(sizes.iter().copied());
        let seen = self.side.panel.seen(&tops, self.side.panel.tall(self.sheet.1));
        let rev = self.session.rev();
        let scale = window.scale_factor();
        let wide = |this: &Self, page: usize| (this.side.panel.thumb(sizes[page]).0 * scale).round().max(1.) as u32;
        let rests = self.side.changed.1.elapsed();
        let due = |this: &Self, page: usize| this.side.thumbs.get(&page).is_none_or(|t| t.rev != rev || t.px_w.abs_diff(wide(this, page)) > 1);
        let next = seen.clone().find(|page| due(self, *page));
        if let Some(page) = next.filter(|_| !self.side.drawing && !self.side.panel.pulling()) {
            self.side.drawing = true;
            // One there already waits for the typing to rest.
            let wait = if self.side.thumbs.contains_key(&page) { RESTS.saturating_sub(rests) } else { Duration::ZERO };
            let (doc, layout, px_w) = (self.session.doc.clone(), layout.clone(), wide(self, page));
            cx.spawn(async move |this, cx| {
                if wait > Duration::ZERO {
                    // The document may be another by then: looked at anew.
                    cx.background_executor().timer(wait).await;
                    let _ = this.update(cx, |this, cx| {
                        this.side.drawing = false;
                        cx.notify();
                    });
                    return;
                }
                let made = cx.background_executor().spawn(async move { Some(super::patch::whole(&doc, layout.pages.get(page)?, px_w, SMALL, rev)?.image) }).await;
                let _ = this.update(cx, |this, cx| {
                    this.side.drawing = false;
                    // One that would not be drawn is not asked for again
                    // until the document is another.
                    let image = made.unwrap_or_else(|| Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4])))])));
                    if let Some(old) = this.side.thumbs.insert(page, Small { rev, px_w, image }) {
                        cx.drop_image(old.image, None);
                    }
                    let here = this.page_here.get();
                    while this.side.thumbs.len() > THUMBS {
                        let Some(far) = this.side.thumbs.keys().copied().filter(|p| *p != page).max_by_key(|p| p.abs_diff(page).min(p.abs_diff(here))) else { break };
                        if let Some(old) = this.side.thumbs.remove(&far) {
                            cx.drop_image(old.image, None);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        let pages = seen
            .map(|page| {
                let image = self.side.thumbs.get(&page).map(|d| &d.image).or_else(|| self.drawn.get(&page).map(|d| &d.image)).cloned();
                Thumb { page, size: self.side.panel.thumb(sizes[page]), image }
            })
            .collect();
        let now = self.page_here.get().saturating_sub(1);
        self.side.panel.draw_pages(&tops, pages, now, gpui::white(), cx)
    }

    pub(super) fn draw_side(&mut self, layout: &Arc<DocLayout>, scale: &Scale, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.side.panel.takes() <= 0. {
            return None;
        }
        self.draw_lists(layout, scale, window, cx)
    }

    /// The same in a place of the product's own (`Viewer::navigation`).
    pub(crate) fn navigation(&mut self, room: Option<(f32, f32)>, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.side.panel.stand(room);
        room?;
        let layout = self.session.layout();
        let scale = self.scale(&layout);
        self.draw_lists(&layout, &scale, window, cx)
    }

    fn draw_lists(&mut self, layout: &Arc<DocLayout>, scale: &Scale, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Until the headings are read the panel kept on them stays on them.
        let has = self.side.panel.has_heads() || self.side.of.is_none() && self.side.panel.what() == Beside::Contents;
        let what = self.side.panel.shows(has, !self.as_sheet());
        let mut list = |this: &mut Self, what| {
            if what == Beside::Contents {
                let here = this.head_here(layout, scale);
                let tall = this.side.panel.tall(this.sheet.1);
                this.side.panel.draw_heads(here, tall, cx)
            } else {
                this.draw_thumbs(layout, window, cx)
            }
        };
        let gone = self.side.panel.going(what).map(|gone| {
            self.side.panel.hold(true);
            let gone = list(self, gone);
            self.side.panel.hold(false);
            gone
        });
        let list = list(self, what);
        self.side.panel.filter.as_ref()?;
        Some(self.side.panel.draw(has, what, list, gone, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::headings;
    use wordcraft_engine::Session;

    /// A Word document's own headings are its outline, in its order.
    #[test]
    fn a_documents_headings_are_read() {
        let mut session = Session::new(wordcraft_doc::Document::new());
        for (style, words) in [("Heading1", "One"), ("Normal", "Words"), ("Heading2", "Under  it")] {
            session.run("text.insert", &serde_json::json!({ "text": words })).unwrap();
            session.run("para.style", &serde_json::json!({ "style": style })).unwrap();
            session.run("text.newParagraph", &serde_json::json!({})).unwrap();
        }
        let found = headings(&session.doc);
        assert_eq!(found.iter().map(|h| (h.0, h.1.as_str())).collect::<Vec<_>>(), [(0, "One"), (1, "Under it")]);
    }
}
