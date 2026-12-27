//! The contact sheet: every page small, side by side, in the pages' place. Pages are chosen on it, one, several or a dragged box of them, carried to another place, and opened by a second press. The size of the pictures is what the zoom turns while it shows.

use gpui_component::scroll::ScrollableElement as _;
use gpui_component::v_flex;

use super::*;
use crate::panel::Lasso;
use crate::widgets::Lights as _;

/// The room round the sheet and between two pages, and what a page has under it for its number.
const ROUND: f32 = 20.;
const BETWEEN: f32 = 14.;
const NUMBER: f32 = 22.;
/// The room a page has inside its lit ground.
const INSIDE: f32 = 8.;
const SMALL: f32 = 72.;
const LARGE: f32 = 640.;
/// How near the edge a drag takes the sheet along, and how fast.
const NEAR: f32 = 30.;
const PULL: f32 = 14.;

/// Pages carried on it.
#[derive(Clone, Copy)]
struct Carried {
    leaf: u32,
    from: Point<Pixels>,
    at: Point<Pixels>,
    to: usize,
    moved: bool,
    /// It was chosen among others: let go where it was, it is chosen alone.
    alone: bool,
}

pub(super) struct Contact {
    pub(super) on: bool,
    /// How wide a page's picture is.
    size: f32,
    pub(super) scroll: ScrollHandle,
    carried: Option<Carried>,
    lasso: Option<Lasso<u32>>,
    /// Where the pointer was last carried to.
    last: Option<Point<Pixels>>,
    /// The page to be in sight at the next draw.
    show: Option<usize>,
    /// The same of one on its way into the file, by its leaf.
    pub(super) due: Option<u32>,
}

impl Default for Contact {
    fn default() -> Self {
        Contact { on: false, size: 150., scroll: ScrollHandle::new(), carried: None, lasso: None, last: None, show: None, due: None }
    }
}

/// Where the pages stand on it: so many in a row, all of them in cells of one size.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Grid {
    across: usize,
    cell: (f32, f32),
    left: f32,
    all: usize,
}

impl Grid {
    /// `tall` is how tall the tallest page is for its width.
    fn new(all: usize, size: f32, tall: f32, room: f32) -> Self {
        let size = size.min(room - 2. * ROUND - 2. * INSIDE).max(40.);
        let cell = (size + 2. * INSIDE, size * tall + INSIDE + NUMBER);
        let across = (((room - 2. * ROUND + BETWEEN) / (cell.0 + BETWEEN)) as usize).max(1);
        let wide = across as f32 * (cell.0 + BETWEEN) - BETWEEN;
        // In the middle, and one row stands where a whole one would.
        Grid { across, cell, left: ((room - wide) / 2.).max(0.).round(), all }
    }

    fn at(&self, page: usize) -> [f32; 4] {
        let (row, col) = (page / self.across, page % self.across);
        [self.left + col as f32 * (self.cell.0 + BETWEEN), ROUND + row as f32 * (self.cell.1 + BETWEEN), self.cell.0, self.cell.1]
    }

    fn tall(&self) -> f32 {
        2. * ROUND + self.all.div_ceil(self.across) as f32 * (self.cell.1 + BETWEEN) - BETWEEN
    }

    fn rows(&self, from: f32, to: f32) -> Range<usize> {
        let row = |y: f32| ((y - ROUND) / (self.cell.1 + BETWEEN)).floor().max(0.) as usize * self.across;
        row(from).min(self.all)..(row(to) + self.across).min(self.all)
    }

    /// Before which page one let go at a point would stand.
    fn before(&self, x: f32, y: f32) -> usize {
        let row = ((y - ROUND + BETWEEN / 2.) / (self.cell.1 + BETWEEN)).floor().max(0.) as usize;
        let col = ((x - self.left + BETWEEN / 2.) / (self.cell.0 + BETWEEN) + 0.5).floor().clamp(0., self.across as f32) as usize;
        (row * self.across + col).min(self.all)
    }

    /// The pages a box touches.
    fn boxed(&self, [x0, y0, x1, y1]: [f32; 4]) -> Vec<usize> {
        (0..self.all).filter(|p| { let [x, y, w, h] = self.at(*p); x < x1 && x + w > x0 && y < y1 && y + h > y0 }).collect()
    }
}

impl Reader {
    fn grid(&self) -> Grid {
        let sizes = self.doc().map(|d| d.sizes.clone()).unwrap_or_default();
        let tall = sizes.iter().map(|s| layout::turned(*s, self.turn)).map(|(w, h)| h / w).fold(0.2, f32::max).min(1.42);
        Grid::new(sizes.len(), self.contact.size, tall, self.view_room().0)
    }

    /// How large a page is drawn on it: whole in its cell.
    fn contact_size(&self, grid: &Grid, (w, h): (f32, f32)) -> (f32, f32) {
        let k = ((grid.cell.0 - 2. * INSIDE) / w).min((grid.cell.1 - INSIDE - NUMBER) / h);
        (w * k, h * k)
    }

    /// Out in the pages' place, or away again: to the page chosen on it, where there is one.
    pub(crate) fn contact_turn(&mut self, cx: &mut Context<Self>) {
        if !self.is_open() {
            return;
        }
        if self.contact.on {
            let page = self.picked_places().first().copied().filter(|p| *p != self.page_now());
            return self.contact_away(page, cx);
        }
        (self.marking.hand, self.marking.area, self.marking.card, self.marking.chosen) = (None, None, None, None);
        self.contact.on = true;
        self.contact.show = Some(self.page_now());
        cx.notify();
    }

    /// Away, and the page gone to.
    pub(super) fn contact_away(&mut self, page: Option<usize>, cx: &mut Context<Self>) {
        self.contact.on = false;
        (self.contact.carried, self.contact.lasso) = (None, None);
        if let Some(page) = page {
            self.due = Some((page, -0.01));
        }
        cx.notify();
    }

    /// A page asked for by its number while it shows: chosen on it.
    pub(super) fn contact_go(&mut self, page: usize, cx: &mut Context<Self>) {
        self.pick(page, Default::default(), cx);
        self.contact.show = Some(page);
    }

    /// A page brought into sight on it.
    pub(super) fn contact_show(&mut self, page: usize) {
        self.contact.show = Some(page);
    }

    /// How large the pages are on it, for the percent at the foot.
    pub(super) fn contact_percent(&self) -> f32 {
        let grid = self.grid();
        let usual = self.doc().and_then(|d| d.sizes.get(self.page_now()).copied()).unwrap_or((612., 792.));
        let usual = layout::turned(usual, self.turn);
        self.contact_size(&grid, usual).0 / usual.0
    }

    /// Its pictures as large as a percent of the page, or by a step or a pinch, what is in the view's middle staying there.
    pub(super) fn contact_sized(&mut self, to: f32, cx: &mut Context<Self>) {
        let to = to.clamp(SMALL, LARGE.min(self.view_room().0 - 2. * (ROUND + INSIDE)).max(SMALL));
        if (to - self.contact.size).abs() < 0.5 {
            return;
        }
        let half = self.view_room().1 / 2.;
        let down = -f32::from(self.contact.scroll.offset().y) + half;
        let was = self.grid();
        let page = was.before(was.left, down).min(was.all.saturating_sub(1));
        let part = (down - was.at(page)[1]) / was.cell.1;
        self.contact.size = to;
        let now = self.grid();
        let y = (now.at(page)[1] + part * now.cell.1 - half).clamp(0., (now.tall() - half * 2.).max(0.));
        self.contact.scroll.set_offset(point(px(0.), px(-y)));
        self.on_its_way(cx);
        cx.notify();
    }

    pub(super) fn contact_step(&mut self, closer: Option<bool>, cx: &mut Context<Self>) {
        let to = match closer {
            Some(true) => self.contact.size * 1.25,
            Some(false) => self.contact.size / 1.25,
            None => 150.,
        };
        self.contact_sized(to, cx);
    }

    pub(super) fn contact_percent_to(&mut self, percent: f32, cx: &mut Context<Self>) {
        let now = self.contact_percent();
        self.contact_sized(self.contact.size * percent / now.max(0.01), cx);
    }

    pub(super) fn contact_pinch(&mut self, by: f32, cx: &mut Context<Self>) {
        self.contact_sized(self.contact.size * by.exp(), cx);
    }

    /// A key while it shows. Whether it was one of its own.
    pub(super) fn contact_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = &e.keystroke.modifiers;
        let cmd = m.secondary(cx) && !m.alt;
        let grid = self.grid();
        let row = grid.across as isize;
        let screen = (((self.view_room().1 / (grid.cell.1 + BETWEEN)) as isize).max(1)) * row;
        let last = grid.all as isize;
        let by = match e.keystroke.key.as_str() {
            "a" if cmd && !m.shift => {
                self.pick_all(cx);
                return true;
            }
            "enter" if !m.modified() => {
                let page = self.picked_places().first().copied();
                self.contact_away(page, cx);
                return true;
            }
            _ if cmd || m.alt || m.control => return false,
            "left" => -1,
            "right" => 1,
            "up" => -row,
            "down" => row,
            "pageup" => -screen,
            "pagedown" | "space" => screen,
            "home" => -last,
            "end" => last,
            _ => return false,
        };
        // As far as there is a page that way.
        let at = self.picked_at();
        let to = match (by, at) {
            (by, Some(at)) if by.abs() == last => if by < 0 { -(at as isize) } else { last - 1 - at as isize },
            (by, Some(at)) if by.abs() > 1 => {
                let to = at as isize + by;
                if (0..last).contains(&to) { by } else if by > 0 && at / grid.across < (grid.all - 1) / grid.across { last - 1 - at as isize } else { 0 }
            }
            (by, _) => by,
        };
        if to != 0 || at.is_none() {
            if let Some(page) = self.pick_step(to, m.shift, cx) {
                self.contact.show = Some(page);
            }
        }
        true
    }

    /// The pictures of it that are to be drawn: those in view, then a screen on.
    fn contact_tasks(&mut self, doc: &Arc<Doc>, grid: &Grid, seen: &Range<usize>, still: bool) -> Vec<Task> {
        let ahead = seen.end..(seen.end + seen.len()).min(grid.all);
        let mut tasks = Vec::new();
        for page in seen.clone().chain(ahead) {
            let exact = self.contact_look(doc, grid, page);
            let small = Look { scale: tiles::whole_scale(doc.sizes[page]), ..exact };
            // Small ones first in a size on its way, which their one picture serves.
            if !still && !self.shelf.has(&(small, Part::Whole)) && !self.shelf.has(&(exact, Part::Whole)) {
                tasks.push(Task::Whole(small));
            }
            if still && !self.shelf.has(&(exact, Part::Whole)) {
                tasks.push(Task::Whole(exact));
            }
        }
        tasks
    }

    fn contact_look(&self, doc: &Doc, grid: &Grid, page: usize) -> Look {
        let size = layout::turned(doc.sizes[page], self.turn);
        Look { doc: doc.leaves[page].1, page: doc.leaves[page].0, turn: self.turn, night: self.night, scale: tiles::steps(self.contact_size(grid, size).0 * self.scale / size.0) }
    }

    pub(super) fn draw_contact(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(doc) = self.doc().cloned() else { return div().into_any_element() };
        let grid = self.grid();
        let room = self.view_room();
        let most = (grid.tall() - room.1).max(0.);
        if let Some(page) = self.contact.due.and_then(|leaf| doc.place_of(leaf)) {
            (self.contact.due, self.contact.show) = (None, Some(page));
        }
        let mut top = (-f32::from(self.contact.scroll.offset().y)).clamp(0., most);
        if let Some(page) = self.contact.show.take().filter(|p| *p < grid.all) {
            let [_, y, _, h] = grid.at(page);
            top = if y - ROUND < top { y - ROUND } else if y + h + ROUND > top + room.1 { y + h + ROUND - room.1 } else { top }.clamp(0., most);
        }
        self.contact.scroll.set_offset(point(px(0.), px(-top)));
        self.shelf.begin();
        let still = self.moving.is_none_or(|at| at.elapsed() >= STILL);
        if still {
            self.moving = None;
        }
        let seen = grid.rows(top, top + room.1);
        let mut tasks = self.contact_tasks(&doc, &grid, &seen, still);
        self.side_tasks(&doc, &mut tasks);
        if tasks != self.asked {
            work::want(self.id, &doc, tasks.clone(), &self.tell);
            self.asked = tasks;
        }
        let ground: Hsla = if self.night { view::color(hayro::NIGHT_PAPER) } else { view::color([255; 4]) }.into();
        let owner = cx.entity_id();
        let carried = self.contact.carried.filter(|c| c.moved);
        let pages: Vec<AnyElement> = seen
            .map(|page| {
                let look = self.contact_look(&doc, &grid, page);
                let leaf = doc.leaves[page].0;
                let size_of = doc.sizes[page];
                let made = self.shelf.get(&(look, Part::Whole)).or_else(|| self.shelf.get(&(Look { scale: tiles::whole_scale(size_of), ..look }, Part::Whole))).or_else(|| self.shelf.others(&look).into_iter().rfind(|((_, part), _)| *part == Part::Whole).map(|o| o.1)).or_else(|| {
                    let was = Look { doc: *self.before.get(&leaf)?, ..look };
                    self.shelf.get(&(was, Part::Whole)).or_else(|| self.shelf.get(&(Look { scale: tiles::whole_scale(size_of), ..was }, Part::Whole)))
                });
                let image = match made {
                    Some(Made::Image(image, _)) => Some(image),
                    _ => None,
                };
                let (w, h) = self.contact_size(&grid, layout::turned(size_of, self.turn));
                let [x, y, cw, ch] = grid.at(page);
                let on = self.picked.has(leaf);
                let key = format!("contact-{owner}-{leaf}");
                let goes = carried.is_some_and(|c| c.leaf == leaf || self.picked.has(c.leaf) && on);
                v_flex()
                    .id(("contact-page", leaf as usize))
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(cw))
                    .h(px(ch))
                    .pt(px(INSIDE))
                    .items_center()
                    .justify_end()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .lights_or(key.clone(), on, theme.foreground.opacity(0.06), theme.primary.opacity(0.16))
                    .when(goes, |d| d.opacity(0.45))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.pages_pressed(window, cx);
                            this.contact.carried = (!this.framed && !this.unmarked).then_some(Carried { leaf, from: e.position, at: e.position, to: page, moved: false, alone: this.picked.has(leaf) && !e.modifiers.modified() });
                            // One chosen among others stays until the press is let go, or they could not be carried.
                            if e.click_count >= 2 {
                                this.contact.carried = None;
                                this.contact_away(Some(page), cx);
                                this.picked.clear();
                            } else if !this.picked.has(leaf) || e.modifiers.modified() {
                                this.pick(page, e.modifiers, cx);
                            }
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.pages_pressed(window, cx);
                            if !this.picked.has(leaf) {
                                this.pick(page, Default::default(), cx);
                            }
                            this.leaf_menu(page, e.position, cx);
                        }),
                    )
                    .child(div().w(px(w)).h(px(h)).flex_shrink_0().border_1().border_color(theme.border).bg(ground).children(image.map(|i| img(ImageSource::Render(i)).size_full())))
                    .child(div().h(px(NUMBER)).flex_shrink_0().flex().items_center().text_size(px(11.)).text_color(crate::widgets::mix(theme.muted_foreground, theme.foreground, crate::widgets::chosen(&key, on))).child((page + 1).to_string()))
                    .into_any_element()
            })
            .collect();
        drop_images(self.shelf.off_the_card(), cx);
        // Where they would be let go: a line before the page there, at its row's end after the last.
        let line = carried.map(|c| {
            let after = c.to > 0 && (c.to == grid.all || c.to % grid.across == 0 && f32::from(c.at.x - self.contact.scroll.bounds().left()) > room.0 / 2.);
            let [x, y, w, h] = grid.at(if after { c.to - 1 } else { c.to });
            let x = if after { x + w + BETWEEN / 2. } else { x - BETWEEN / 2. };
            div().absolute().left(px((x - 1.).max(0.))).top(px(y)).w(px(2.)).h(px(h)).rounded(px(1.)).bg(theme.primary)
        });
        let boxed = self.contact.lasso.as_ref().filter(|l| l.moved).map(|l| l.draw(&theme));
        let hears = (self.contact.carried.is_some() || self.contact.lasso.is_some()).then(|| self.contact_hears(grid, cx));
        let list = div().relative().w_full().h(px(grid.tall())).children(pages).children(line).children(boxed).children(hears);
        div()
            .id("pdf-contact")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| {
                cx.stop_propagation();
                this.contact_pinch(crate::magnet::by_pinch(e.delta), cx);
            }))
            .child(
                div()
                    .id("pdf-contact-list")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.contact.scroll)
                    // Beside every page a drag draws a box, and a press lets go.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &MouseDownEvent, window, cx| {
                            this.pages_pressed(window, cx);
                            let adds = e.modifiers.shift || e.modifiers.secondary(cx);
                            let had = if adds { this.picked_leaves() } else { Vec::new() };
                            if !adds {
                                this.picked.clear();
                            }
                            this.contact.lasso = Some(Lasso::new(this.contact_spot(e.position), had));
                            cx.notify();
                        }),
                    )
                    // A press let go before a frame was drawn between: nothing follows the pointer yet.
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        if this.contact.carried.is_some() || this.contact.lasso.is_some() {
                            this.contact_let_go(cx);
                        }
                    }))
                    .child(list),
            )
            .vertical_scrollbar(&self.contact.scroll)
            .into_any_element()
    }

    /// A point of the window on the sheet, from its corner.
    fn contact_spot(&self, at: Point<Pixels>) -> (f32, f32) {
        let (view, off) = (self.contact.scroll.bounds(), self.contact.scroll.offset());
        (f32::from(at.x - view.left()), f32::from(at.y - view.top() - off.y))
    }

    /// While a page or a box is held the pointer is followed wherever it goes, and near an edge the sheet comes along.
    fn contact_hears(&self, grid: Grid, cx: &mut Context<Self>) -> AnyElement {
        let (this, up) = (cx.entity().downgrade(), cx.entity().downgrade());
        let carries = self.contact.carried.is_some_and(|c| c.moved);
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        // Let go before anything heard it: a press and no more.
                        let held = e.pressed_button == Some(MouseButton::Left);
                        let _ = this.update(cx, |this, cx| if held { this.contact_dragged(e.position, grid, cx) } else { this.contact_let_go(cx) });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = up.update(cx, |this, cx| this.contact_let_go(cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .when(carries, |d| d.cursor(Cursor::Grabbing.style()))
        .into_any_element()
    }

    fn contact_dragged(&mut self, at: Point<Pixels>, grid: Grid, cx: &mut Context<Self>) {
        self.contact.last = Some(at);
        let spot = self.contact_spot(at);
        let may = self.layout.len() > 1;
        if let Some(c) = &mut self.contact.carried {
            c.moved |= may && (at - c.from).magnitude() >= 4.;
            if c.moved {
                (c.at, c.to) = (at, grid.before(spot.0, spot.1));
            }
        }
        let boxed = self.contact.lasso.as_mut().and_then(|l| l.to(spot).then(|| (l.bounds(), l.had.clone())));
        if let Some((b, had)) = boxed {
            self.pick_boxed(&grid.boxed(b), &had, cx);
        }
        if self.contact.carried.is_some_and(|c| c.moved) || self.contact.lasso.is_some() {
            let view = self.contact.scroll.bounds();
            let by = if at.y < view.top() + px(NEAR) { PULL } else if at.y > view.bottom() - px(NEAR) { -PULL } else { 0. };
            if by != 0. {
                let y = (self.contact.scroll.offset().y + px(by)).clamp(px(-(grid.tall() - self.view_room().1).max(0.)), px(0.));
                if y != self.contact.scroll.offset().y {
                    self.contact.scroll.set_offset(point(px(0.), y));
                    // It goes on while the pointer rests there.
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(Duration::from_millis(16)).await;
                        let _ = this.update(cx, |this, cx| {
                            if this.contact.last == Some(at) {
                                this.contact_dragged(at, grid, cx);
                            }
                        });
                    })
                    .detach();
                }
            }
            cx.notify();
        }
    }

    fn contact_let_go(&mut self, cx: &mut Context<Self>) {
        (self.contact.lasso, self.contact.last) = (None, None);
        if let Some(c) = self.contact.carried.take() {
            let from = self.doc().and_then(|d| d.place_of(c.leaf));
            match from {
                Some(from) if c.moved => self.leaf_carried(&crate::panel::Carry::over(from, c.to), cx),
                Some(from) if c.alone && self.picked.len() > 1 => drop(self.pick(from, Default::default(), cx)),
                _ => {}
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Grid, BETWEEN, ROUND};

    #[test]
    fn pages_stand_in_rows_and_are_found_again() {
        let g = Grid::new(7, 100., 1.4, 500.);
        // 116 each and 14 between: three in 460.
        assert_eq!((g.across, g.cell), (3, (116., 170.)));
        let [x, y, w, h] = g.at(4);
        assert_eq!(g.boxed([x + 5., y + 5., x + 6., y + 6.]), [4]);
        assert_eq!(g.boxed([0., 0., 500., y + 1.]), [0, 1, 2, 3, 4, 5]);
        assert_eq!((g.before(x + 5., y + 5.), g.before(x + w - 5., y + 5.)), (4, 5));
        assert_eq!(g.before(499., 5000.), 7);
        assert_eq!(g.before(499., ROUND + 5.), 3);
        assert_eq!(g.rows(0., 100.), 0..3);
        assert_eq!(g.rows(y + h + BETWEEN + 1., 5000.), 6..7);
        // In a room narrower than one page it is as wide as there is.
        assert_eq!(Grid::new(2, 300., 1., 200.).across, 1);
    }
}
