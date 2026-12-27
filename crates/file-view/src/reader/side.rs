//! What the panel beside a PDF's pages has in it (`panel.rs`): the pages
//! small, drawn by the same workers the pages are, and the file's own table
//! of contents.

use super::*;

use crate::panel::{Carry, Head, Panel, Paneled, Thumb};

impl Paneled for Reader {
    fn panel(&mut self) -> &mut Panel {
        &mut self.side
    }

    fn panel_room(&self) -> f32 {
        self.room.0
    }

    fn panel_head(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(to) = self.doc().and_then(|d| d.headings_now().get(ix)?.to) {
            self.contact_away(None, cx);
            self.go(to, true, cx);
            self.went = Some((ix, self.heading_for()));
        }
    }

    fn panel_page(&mut self, page: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.go((page, None), true, cx);
    }

    fn panel_picks(&self) -> bool {
        !self.framed && !self.unmarked
    }

    fn panel_press(&mut self, page: usize, held: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        if !self.panel_picks() {
            return self.panel_page(page, window, cx);
        }
        self.pages_pressed(window, cx);
        self.sel = None;
        if self.pick(page, held, cx) && !self.contact.on {
            return self.panel_page(page, window, cx);
        }
        self.contact_show(page);
    }

    fn panel_boxed(&mut self, pages: &[usize], had: &[usize], cx: &mut Context<Self>) {
        let had: Vec<u32> = self.doc().map(|d| had.iter().filter_map(|p| d.leaves.get(*p)).map(|l| l.0).collect()).unwrap_or_default();
        self.pick_boxed(pages, &had, cx);
    }

    fn panel_page_menu(&mut self, page: usize, at: Point<Pixels>, _: &mut Window, cx: &mut Context<Self>) {
        self.leaf_menu(page, at, cx);
    }

    fn panel_carries(&self) -> bool {
        self.marking.may().pages && self.layout.len() > 1
    }

    fn panel_carried(&mut self, carry: &Carry, _: &mut Window, cx: &mut Context<Self>) {
        self.leaf_carried(carry, cx);
    }
}

impl Reader {
    /// The file's headings taken in, folded as the file says.
    pub(super) fn side_read(&mut self, doc: &Doc) {
        let heads = doc.headings_now();
        if self.side_of != Some((doc.id, heads.len())) {
            self.side_of = Some((doc.id, heads.len()));
            let folded = heads.iter().enumerate().filter(|(_, h)| h.folded).map(|(ix, _)| ix).collect();
            self.side.take_heads(heads.iter().map(|h| Head { title: h.title.clone(), depth: h.depth, kids: h.kids, goes: h.to.is_some() }).collect(), Some(folded));
        }
    }

    /// Whether the panel beside the pages is out.
    pub(crate) fn side_out(&self) -> bool {
        self.side.is_out()
    }

    /// The panel out or away. It comes out as the file's own headings where
    /// it has some, else as its pages.
    pub(crate) fn toggle_side(&mut self, cx: &mut Context<Self>) {
        let to = if self.side.is_out() { Beside::None } else if self.side.has_heads() { Beside::Contents } else { Beside::Pages };
        self.side.turn(to);
        cx.notify();
    }

    fn thumb_look(&self, doc: &Doc, page: usize) -> Look {
        let size = layout::turned(doc.sizes[page], self.turn);
        Look { doc: doc.leaves[page].1, page: doc.leaves[page].0, turn: self.turn, night: self.night, scale: tiles::steps(self.side.thumb(size).0 * self.scale / size.0) }
    }

    fn thumb_tops(&self, doc: &Doc) -> Vec<f32> {
        self.side.tops(doc.sizes.iter().map(|s| layout::turned(*s, self.turn)))
    }

    /// The small pages in view in the list that are still to be drawn.
    pub(super) fn side_tasks(&mut self, doc: &Arc<Doc>, tasks: &mut Vec<Task>) {
        if !self.side.is_out() || self.side.shows(self.side.has_heads(), true) != Beside::Pages || self.side.pulling() {
            return;
        }
        let tops = self.thumb_tops(doc);
        for page in self.side.seen(&tops, self.side.tall(self.room.1)) {
            let key = (self.thumb_look(doc, page), Part::Whole);
            if !self.shelf.has(&key) && !tasks.contains(&Task::Whole(key.0)) {
                tasks.push(Task::Whole(key.0));
            }
        }
    }

    fn draw_thumbs(&mut self, doc: &Arc<Doc>, cx: &mut Context<Self>) -> AnyElement {
        let now = self.page_now();
        let tops = self.thumb_tops(doc);
        self.side.picked = self.picked_places().into_iter().collect();
        let ground = if self.night { hayro::NIGHT_PAPER } else { [255; 4] };
        let ground = rgb(u32::from_be_bytes([0, ground[0], ground[1], ground[2]]));
        let pages = self
            .side
            .seen(&tops, self.side.tall(self.room.1))
            .map(|page| {
                let look = self.thumb_look(doc, page);
                let size_of = doc.sizes[page];
                // Its own, or the page's other small picture until that is in.
                let made = self.shelf.get(&(look, Part::Whole)).or_else(|| self.shelf.get(&(Look { scale: tiles::whole_scale(size_of), ..look }, Part::Whole)))
                    // As it was, while a change of it is drawn.
                    .or_else(|| self.shelf.get(&(Look { doc: *self.before.get(&look.page)?, ..look }, Part::Whole)));
                let image = match made {
                    Some(Made::Image(image, _)) => Some(image),
                    _ => None,
                };
                Thumb { page, size: self.side.thumb(layout::turned(size_of, self.turn)), image }
            })
            .collect();
        self.side.draw_pages(&tops, pages, now, ground.into(), cx)
    }

    fn draw_heads(&mut self, doc: &Arc<Doc>, cx: &mut Context<Self>) -> AnyElement {
        let heads = doc.headings_now();
        // The heading the page read now is under: the last one before its
        // foot.
        let now = self.page_now();
        let down = self.roll.at().1 + self.view_room().1 as f64 * 0.3 - self.layout.page(now)[1];
        let down = (down / self.layout.zoom(now) as f64) as f32;
        let past = |h: &file::Heading| h.to.is_some_and(|(page, at)| page < now || page == now && at.unwrap_or(0.) <= down.max(1.));
        self.went = self.went.filter(|(ix, at)| *ix < heads.len() && (self.heading_for() - at).abs() < 1.);
        let under = self.went.map(|(ix, _)| ix).or_else(|| heads.iter().rposition(past)).or_else(|| heads.iter().position(|h| h.to.is_some_and(|(p, _)| p == now)));
        {
            let tall = self.side.tall(self.room.1);
            self.side.draw_heads(under, tall, cx)
        }
    }

    /// The panel as wide as it stands now.
    pub(super) fn draw_side(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.side.takes() <= 0. {
            return None;
        }
        self.draw_lists(cx)
    }

    /// The same in a place of the product's own (`Viewer::navigation`).
    pub(crate) fn navigation(&mut self, room: Option<(f32, f32)>, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.side.is_out() != room.is_some() {
            // The small pages are drawn while they are listed.
            cx.notify();
        }
        self.side.stand(room);
        room.and_then(|_| self.draw_lists(cx))
    }

    fn draw_lists(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let doc = self.doc().cloned()?;
        // Until the headings are read the panel kept on them stays on them.
        let has = self.side.has_heads() || !self.side_known && self.side.what() == Beside::Contents;
        let marks = self.lists_marks(cx);
        self.side.marks = marks;
        let what = self.side.shows(has, true);
        let mut list = |this: &mut Self, what| match what {
            Beside::Contents => this.draw_heads(&doc, cx),
            Beside::Marks => this.draw_marks(cx),
            _ => this.draw_thumbs(&doc, cx),
        };
        let gone = self.side.going(what).map(|gone| {
            self.side.hold(true);
            let gone = list(self, gone);
            self.side.hold(false);
            gone
        });
        let list = list(self, what);
        self.side.filter.as_ref()?;
        Some(self.side.draw(has || marks, what, list, gone, cx))
    }
}
