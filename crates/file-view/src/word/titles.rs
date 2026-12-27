//! A chart's title written over where it is on the page. The page is drawn with what is typed in its place, by what draws it when it is only read, and the caret is painted among the letters it has there.

use wordcraft_doc::graphic::{Graphic, GraphicItem, GraphicKind};
use wordcraft_doc::{Document, InlineObject};
use wordcraft_geom::Rect;

use super::*;
use crate::naming::{Over, Shown, Written};

#[derive(Default)]
pub(super) struct Titles {
    /// The chart by its place in the words.
    pub(super) over: Option<Written<Pos>>,
    /// Pressed on in a chart that was chosen: let go where it was, it is the title's words that are meant.
    down: Option<(Pos, Point<Pixels>)>,
    /// The document as it is drawn, by the words it has and the revision it was made of, and what its pictures are known by.
    seen: Option<(String, u64, Rc<Document>, u64)>,
    /// Whether what is written is something else than the chart says.
    pub(super) new: bool,
}

/// Where a title is on its page: its line's upper left corner, how tall it and its letters are, and how far along each byte of it is.
struct Line {
    at: (f32, f32),
    tall: f32,
    size: f32,
    xs: Vec<(usize, f32)>,
}

impl Line {
    /// As `wordcraft-layout` sets it: in the middle of its room, in the document's own face.
    fn of(doc: &Document, g: &Graphic, rect: Rect) -> Option<Line> {
        // The title is the first of a chart's words.
        let GraphicItem::Text { rect: r, text, size, bold, font, .. } = g.items.iter().find(|i| matches!(i, GraphicItem::Text { .. }))? else { return None };
        let by = |now: f32, was: f32| if was > 0. { now / was } else { 1. };
        let (sx, sy) = (by(rect.w, g.w), by(rect.h, g.h));
        let size = size * (sx + sy) / 2.;
        let family = font.as_deref().filter(|f| !f.is_empty()).unwrap_or(&doc.settings.minor_font);
        let (mut xs, mut x) = (Vec::new(), 0.);
        for run in wordcraft_layout::display::caption_runs(family, *bold, text, size) {
            for g in &run.glyphs {
                xs.push((run.from + g.cluster, x));
                x += g.x_advance as f32 * run.k;
            }
        }
        xs.push((text.len(), x));
        Some(Line { at: (rect.x + r[0] * sx + (r[2] * sx - x) / 2., rect.y + r[1] * sy), tall: r[3] * sy, size, xs })
    }

    fn x(&self, byte: usize) -> f32 {
        self.xs.iter().rev().find(|(i, _)| *i <= byte).map_or(0., |(_, x)| *x)
    }

    fn long(&self) -> f32 {
        self.xs.last().map_or(0., |x| x.1)
    }
}

impl WordPane {
    /// The chart at a place, where its title can be changed: one another program made is a picture the file keeps as it is.
    fn chart_at<'a>(&self, doc: &'a Document, at: &Pos) -> Option<&'a Graphic> {
        match doc.para_at(at)?.object_at(at.off)? {
            InlineObject::Graphic { graphic, .. } if graphic.kind == GraphicKind::Chart && graphic.chart.is_some() => Some(graphic),
            _ => None,
        }
    }

    /// The title of the chart chosen, by a point of a page.
    fn title_at(&mut self, page: usize, x: f32, y: f32) -> Option<Pos> {
        let (at, _) = wordcraft_engine::cmd::objects::object_selection(&self.session)?;
        let layout = self.session.layout();
        let o = layout.object(&at, self.session.page_hint).filter(|o| o.page == page)?;
        let g = self.chart_at(&self.session.doc, &at)?;
        g.chart.as_ref()?.title.as_ref()?;
        let line = Line::of(&self.session.doc, g, o.rect)?;
        (x >= line.at.0 - 6. && x <= line.at.0 + line.long() + 6. && y >= line.at.1 - 2. && y <= line.at.1 + line.tall + 2.).then_some(at)
    }

    /// A press on a page, before it does anything. Whether it was a title's: two of them write in it, and one does where its chart was chosen already, once it is let go.
    pub(super) fn title_pressed(&mut self, page: usize, x: f32, y: f32, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.titles.down = None;
        let Some(at) = self.title_at(page, x, y).filter(|_| !e.modifiers.modified()) else { return false };
        if e.click_count == 2 {
            // The keyboard is the title's now, and not the page's.
            cx.stop_propagation();
            self.write_title(at, window, cx);
            return true;
        }
        self.titles.down = (e.click_count == 1).then_some((at, e.position));
        false
    }

    pub(super) fn title_let_go(&mut self, to: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((at, _)) = self.titles.down.take().filter(|(_, from)| crate::links::stayed(*from, to)) {
            self.write_title(at, window, cx);
        }
    }

    pub(super) fn title_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((at, _)) = wordcraft_engine::cmd::objects::object_selection(&self.session) {
            self.write_title(at, window, cx);
        }
    }

    /// Written over where it is, and made where there is none.
    fn write_title(&mut self, at: Pos, window: &mut Window, cx: &mut Context<Self>) {
        let Some(spec) = self.chart_at(&self.session.doc, &at).and_then(|g| g.chart.clone()) else { return };
        let words = spec.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| t("Chart Title").into());
        self.titles.over = Some(Written::line(at, &words, Self::title_done, window, cx));
        cx.notify();
    }

    fn title_done(&mut self, over: Over, window: &mut Window, cx: &mut Context<Self>) {
        if over != Over::Undone {
            self.keep_title(cx);
        }
        if self.titles.over.take().is_some() && over != Over::Left {
            window.focus(&self.focus, cx);
        }
        (self.titles.seen, self.titles.new) = (None, false);
        cx.notify();
    }

    fn title_was(&self, at: &Pos) -> String {
        self.chart_at(&self.session.doc, at).and_then(|g| g.chart.as_ref()?.title.clone()).unwrap_or_default()
    }

    /// What is written so far is the chart's, and goes on being written.
    pub(super) fn keep_title(&mut self, cx: &mut Context<Self>) {
        let Some((of, words)) = self.titles.over.as_ref().map(|w| (w.of.clone(), w.typed(cx).trim().to_string())) else { return };
        self.titles.new = false;
        let was = self.title_was(&of);
        if was == words {
            return;
        }
        // The command is for the one chosen, which a press elsewhere may have changed.
        let sel = self.session.sel.clone();
        let end = Pos { off: of.off + wordcraft_doc::para::OBJ.len_utf8(), ..of.clone() };
        self.session.sel = wordcraft_engine::Selection { anchor: of, focus: end };
        self.run("chart.title", json!({ "text": if words.is_empty() { Value::Null } else { json!(words) } }), cx);
        self.session.sel = sel;
    }

    fn title_shown(&self, cx: &App) -> Option<Shown> {
        // It is not cut where it is longer than its chart.
        self.titles.over.as_ref().map(|w| w.shown(f32::MAX, |_| 0., cx))
    }

    /// The document as it is drawn while a title of it is written, and what its pictures are known by.
    pub(super) fn titled(&mut self, cx: &App) -> Option<(Rc<Document>, u64)> {
        let shown = self.title_shown(cx)?;
        let (at, rev) = (self.titles.over.as_ref()?.of.clone(), self.session.rev());
        self.titles.new = self.titles.over.as_ref().is_some_and(|w| w.typed(cx).trim() != self.title_was(&at));
        if let Some((_, _, doc, of)) = self.titles.seen.as_ref().filter(|s| s.0 == shown.words && s.1 == rev) {
            return Some((doc.clone(), *of));
        }
        let mut doc = self.session.doc.clone();
        let theme = doc.settings.theme_colors.clone();
        if let Some(InlineObject::Graphic { w, h, graphic, .. }) = doc.para_mut(at.story, &at.path).ok()?.object_at_mut(at.off) {
            let mut spec = (**graphic.chart.as_ref()?).clone();
            spec.title = Some(shown.words.clone());
            *graphic = Arc::new(wordcraft_engine::cmd::chart::chart_graphic(spec, &theme, *w, *h));
        }
        static TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 62);
        let of = TURN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let doc = Rc::new(doc);
        self.titles.seen = Some((shown.words, rev, doc.clone(), of));
        Some((doc, of))
    }

    /// The title being written, on this page.
    fn title_line(&self, page: usize) -> Option<Line> {
        let (at, (_, _, doc, _)) = (&self.titles.over.as_ref()?.of, self.titles.seen.as_ref()?);
        let laid = self.laid.borrow().clone()?;
        let o = laid.object(at, self.session.page_hint).filter(|o| o.page == page)?;
        Line::of(doc, self.chart_at(doc, at)?, o.rect)
    }

    /// The caret among a title's letters, on a page whose corner is at `origin`.
    pub(super) fn paint_title(&self, page: usize, origin: Point<Pixels>, zoom: f32, window: &mut Window, cx: &mut App) {
        let Some(((line, w), shown)) = self.title_line(page).zip(self.titles.over.as_ref()).zip(self.title_shown(cx)) else { return };
        w.anew();
        w.put(shown.row(origin + point(px(line.at.0 * zoom), px(line.at.1 * zoom)), 0., line.tall * zoom, line.size * zoom, |i| line.x(i) * zoom));
        w.paint(black(), window, cx);
    }

    /// What takes the presses and the keys while a title is written, over its page.
    pub(super) fn render_title(&self, page: usize, zoom: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (line, w) = self.title_line(page).zip(self.titles.over.as_ref())?;
        let more = 40.;
        let area = Bounds::new(point(px((line.at.0 - more) * zoom), px((line.at.1 - 2.) * zoom)), size(px((line.long() + more * 2.) * zoom), px((line.tall + 4.) * zoom)));
        Some(w.layer(area, px(line.size * zoom), px(line.tall * zoom), Self::title_done, cx))
    }
}
