//! The cards beside a list of faces, each from a row of the one before it: the
//! machine's collections, the families in one, and a family's faces, the plain
//! one over the others. The pointer opens them as it rests on a row, and the
//! keys with → and ←.

use super::*;

/// How wide a card is, by what is in it.
const COLLECTIONS: f32 = 180.;
const FAMILIES: f32 = 290.;
const WEIGHTS: f32 = 220.;
/// How far the choices of a part stand in from its name.
pub(super) const IN: f32 = 12.;
/// A row over a list, with the line between.
const OVER: f32 = ROW + 11.;
/// The card's own padding and edge.
const EDGE: f32 = 6.;

pub(super) struct Beside {
    /// The row it is of, and its place in the card before.
    of: SharedString,
    at: usize,
    /// What stands over its rows: the family, as itself.
    head: Option<Row>,
    rows: Rc<Vec<Row>>,
    since: Instant,
    /// The row the arrows are on, what stands over them counted.
    lit: Option<usize>,
    pub(super) list: UniformListScrollHandle,
}

impl Beside {
    fn over(&self) -> usize {
        self.head.is_some() as usize
    }

    fn row(&self, at: usize) -> Option<&Row> {
        match &self.head {
            Some(head) if at == 0 => Some(head),
            _ => self.rows.get(at - self.over()),
        }
    }

    fn wide(&self) -> f32 {
        match &self.head {
            Some(_) => WEIGHTS,
            None if self.of.as_ref() == SETS => COLLECTIONS,
            None => FAMILIES,
        }
    }

    /// Where its row's list is in the window, how far it is scrolled, and whether it has a bar beside it.
    fn seen(list: &UniformListScrollHandle) -> (Bounds<Pixels>, Pixels, bool) {
        let state = list.0.borrow();
        let handle = &state.base_handle;
        (handle.bounds(), handle.offset().y, handle.max_offset().y > px(0.5))
    }
}

/// Where a card so wide stands beside another: on the side the one before went to while there is room, on the other where there is none, and at the window's end where neither has it.
fn stands(from: (f32, f32), wide: f32, view: f32, left: bool) -> (f32, bool) {
    let (at_left, at_right) = (from.0 - wide + 2., from.1 - 2.);
    let (goes_left, goes_right) = (at_left >= 8., at_right + wide + 8. <= view);
    match (left, goes_left, goes_right) {
        (true, true, _) | (false, true, false) => (at_left, true),
        (_, _, true) => (at_right, false),
        _ => ((view - wide - 8.).max(8.), left),
    }
}

impl Picker {
    /// The collections, as rows of their card.
    fn collections(&self) -> Row {
        let rows = self.sets.sets.iter().enumerate().map(|(ix, (name, families))| Row { more: Some(families.clone()), ..Row::new(format!("{SET}{ix}"), name.clone()) }).collect();
        Row { more: Some(Rc::new(rows)), ..Row::new(SETS, t("Font Collections")) }
    }

    /// The card the arrows are in.
    pub(super) fn deep(&self) -> Option<usize> {
        self.beside.iter().rposition(|b| b.lit.is_some())
    }

    /// The row the arrows are on in a card beside the list.
    pub(super) fn deep_row(&self) -> Option<Row> {
        let b = &self.beside[self.deep()?];
        b.row(b.lit?).cloned()
    }

    /// Whether a row's card is out, as the `depth`th.
    pub(super) fn shows(&self, depth: usize, of: &SharedString, at: usize) -> bool {
        self.beside.get(depth).is_some_and(|b| b.of == *of && b.at == at)
    }

    /// The card of a row, as the `depth`th from the list, with none beyond it; or none, where the row has none.
    pub(super) fn show_beside(&mut self, depth: usize, of: Option<(Row, usize)>, cx: &mut Context<Self>) {
        let keep = of.as_ref().is_some_and(|(row, at)| self.shows(depth, &row.key, *at));
        let was = self.beside.len();
        self.beside.truncate(depth + keep as usize);
        if let Some((row, at)) = of.filter(|_| !keep && depth <= self.beside.len()) {
            if let Some(rows) = row.more.clone() {
                let head = (!row.key.starts_with(SETS)).then(|| Row { more: None, aside: None, stand: Stand::Choice, ..row.clone() });
                self.beside.push(Beside { of: row.key, at, head, rows, since: Instant::now(), lit: None, list: UniformListScrollHandle::new() });
            }
        } else if self.beside.len() == was {
            return;
        }
        cx.notify();
    }

    /// The pointer is on a row: its card comes, and another's goes, once it has stayed a moment. On its way into a card it crosses the rows between.
    pub(super) fn over(&mut self, depth: usize, of: Option<(Row, usize)>, cx: &mut Context<Self>) {
        let wait = if self.beside.len() > depth { 180 } else { 90 };
        let due = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(wait)).await;
            let _ = this.update(cx, |this, cx| this.show_beside(depth, of, cx));
        });
        self.due = Some((depth, due));
    }

    /// → on a row with a card beside it: into that card.
    pub(super) fn go_beside(&mut self, cx: &mut Context<Self>) -> bool {
        let (depth, row, at) = if let Some(depth) = self.deep() {
            let b = &self.beside[depth];
            let Some((row, at)) = b.lit.and_then(|at| Some((b.row(at)?.clone(), at))) else { return false };
            (depth + 1, row, at)
        } else if self.top {
            (0, self.collections(), usize::MAX)
        } else {
            let Some(Card::List(list)) = self.open.as_ref().map(|o| &o.card) else { return false };
            let Some(row) = self.left(list, cx).get(self.lit).map(|i| list.rows[*i].clone()) else { return false };
            (0, row, self.lit)
        };
        if row.more.is_none() {
            return false;
        }
        self.due = None;
        self.show_beside(depth, Some((row, at)), cx);
        if let Some(b) = self.beside.get_mut(depth) {
            b.lit = Some(0);
        }
        true
    }

    /// ← in a card: back to the row it is of.
    pub(super) fn go_back(&mut self) -> bool {
        let Some(depth) = self.deep() else { return false };
        (self.due, self.keyed) = (None, true);
        self.beside.truncate(depth);
        true
    }

    /// ↑ and ↓ in the card the arrows are in, where they are in one.
    pub(super) fn go_within(&mut self, by: isize) -> bool {
        let Some(depth) = self.deep() else { return false };
        self.beside.truncate(depth + 1);
        let b = &mut self.beside[depth];
        let last = (b.rows.len() + b.over()).saturating_sub(1);
        let to = (b.lit.unwrap_or(0) as isize + by).clamp(0, last as isize) as usize;
        b.lit = Some(to);
        if to >= b.over() {
            b.list.scroll_to_item(to - b.over(), ScrollStrategy::Nearest);
        }
        true
    }

    /// A press on a collection, or on the row over them all: its card, or none where it is out.
    pub(super) fn press_set(&mut self, key: &str, cx: &mut Context<Self>) {
        self.due = None;
        let all = self.collections();
        let (depth, row, at) = match key.strip_prefix(SET).and_then(|ix| ix.parse::<usize>().ok()) {
            Some(ix) => match all.more.as_ref().and_then(|rows| rows.get(ix)) {
                Some(row) => (1, row.clone(), ix),
                None => return,
            },
            None => (0, all, usize::MAX),
        };
        let out = self.shows(depth, &row.key, at);
        self.show_beside(depth, (!out).then_some((row, at)), cx);
    }

    /// Whether the collections stand over the list: nothing is looked for.
    pub(super) fn has_sets(&self, cx: &App) -> bool {
        let typed = self.entry.read(cx).value().trim().to_string();
        !self.sets.sets.is_empty() && (typed.is_empty() || self.untouched(&typed))
    }

    /// The sign at the end of a row, whose place every row of the card keeps, so their words end at one line.
    pub(super) fn sign(more: bool, theme: &Theme) -> Div {
        div().w(px(12.)).flex_shrink_0().when(more, |d| d.child(Icon::default().path("icons/chevron-right.svg").with_size(px(12.)).text_color(theme.muted_foreground)))
    }

    /// Over a list of faces: the machine's collections.
    pub(super) fn sets_row(&self, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let row = self.collections();
        let lit = self.shows(0, &row.key, usize::MAX) || (self.top && self.deep().is_none());
        self.choice("pick-sets", &row, false, lit, theme, cx).child(Self::sign(true, theme)).on_hover(cx.listener(move |this, on: &bool, _, cx| if *on { this.over(0, Some((row.clone(), usize::MAX)), cx) }))
    }

    /// A row of the `depth`th card.
    fn row_beside(&self, depth: usize, at: usize, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let b = self.beside.get(depth)?;
        let of = b.row(at)?;
        let mut drawn = of.clone();
        drawn.face = drawn.face.filter(|f| !crate::font_list::of_drawings(f)).and_then(|f| crate::office_faces::family(&f, window));
        // Among a family's faces it is the one face; among families, the one it is of.
        let here = if b.head.is_some() { at > 0 && self.sets.face.as_ref() == Some(&of.key) } else { !of.key.starts_with(SETS) && self.in_use().is_some_and(|now| holds(of, Some(&now))) };
        let lit = b.lit == Some(at) || self.shows(depth + 1, &of.key, at);
        let next = of.more.is_some().then(|| (of.clone(), at));
        Some(
            self.choice(SharedString::from(format!("pick-beside-{depth}-{at}")), &drawn, here, lit, theme, cx)
                .when(b.head.is_some() && at > 0, |d| d.pl(px(8. + IN)))
                .when(b.head.is_none(), |d| d.child(Self::sign(of.more.is_some(), theme)))
                .on_hover(cx.listener(move |this, on: &bool, _, cx| if *on { this.over(depth + 1, next.clone(), cx) })),
        )
    }

    fn in_use(&self) -> Option<SharedString> {
        match self.open.as_ref().map(|o| &o.card) {
            Some(Card::List(list)) => list.chosen.clone(),
            _ => None,
        }
    }

    /// The cards beside the list, each level with the row it is of.
    pub(super) fn cards_beside(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use gpui_component::scroll::ScrollableElement as _;
        let view = window.viewport_size();
        let (mut from, mut over, mut goes_left) = (&self.list, self.has_sets(cx) as usize, false);
        let mut cards = Vec::new();
        for (depth, b) in self.beside.iter().enumerate() {
            let (seen, scrolled, barred) = Beside::seen(from);
            // The card before it was not drawn yet: this one comes with the next frame.
            if seen.size.width <= px(0.) {
                cards.push(crate::widgets::next_frame().into_any_element());
                break;
            }
            let stood_over = b.at == usize::MAX || (depth > 0 && over > 0 && b.at == 0);
            let row = if stood_over { seen.top() - px(OVER) } else { seen.top() + scrolled + px((b.at - if depth > 0 { over } else { 0 }) as f32 * ROW) };
            // Rolled out of the list, the row takes its cards with it.
            if !stood_over && (row + px(ROW / 2.) < seen.top() || row + px(ROW / 2.) > seen.bottom()) {
                break;
            }
            let (wide, head) = (b.wide(), b.head.is_some());
            let most = if head { ROWS } else { FACES };
            let room = f32::from(view.height) - 16. - 2. * EDGE - if head { OVER } else { 0. };
            let shows = b.rows.len().min(most).min((room / ROW).max(1.) as usize);
            let tall = shows as f32 * ROW + 2. * EDGE + if head { OVER } else { 0. };
            let edges = (f32::from(seen.left()) - EDGE, f32::from(seen.right()) + EDGE + if barred { BAR } else { 0. });
            let (left, went) = stands(edges, wide, view.width.into(), goes_left);
            goes_left = went;
            let top = (row - px(EDGE)).min(view.height - px(tall + 8.)).max(px(8.));
            let bar = b.rows.len() > shows;
            let list = uniform_list(
                ("pick-beside", depth),
                b.rows.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, window: &mut Window, cx| {
                    let theme = cx.theme().clone();
                    range.filter_map(|at| this.row_beside(depth, at + head as usize, &theme, window, cx)).collect()
                }),
            )
            .track_scroll(&b.list)
            .h(px(shows as f32 * ROW));
            let (t, moving) = run(b.since, MENU_IN);
            let card = v_flex()
                .id(("pick-beside-card", depth))
                .occlude()
                .w(px(wide))
                .p(px(5.))
                .gap(px(5.))
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .text_size(px(12.5))
                .text_color(theme.popover_foreground)
                .shadow(float_shadow(theme))
                .opacity(t)
                // Come to, it stays: the rows crossed on the way are not meant.
                .on_hover(cx.listener(move |this, on: &bool, _, _| if *on && this.due.as_ref().is_some_and(|(of, _)| *of <= depth) { this.due = None }))
                .children(if head { self.row_beside(depth, 0, theme, window, cx) } else { None })
                .when(head, |d| d.child(div().h(px(1.)).mx(px(8.)).bg(theme.border)))
                .child(div().relative().child(div().when(bar, |d| d.pr(px(BAR))).child(list)).when(bar, |d| d.flashing_scrollbar(&b.list.0.borrow().base_handle)))
                .when(moving, |d| d.child(next_frame()));
            let hung = self.open.as_ref().map(|o| (o.hung.clone(), o.under));
            cards.push(anchored().position(point(px(left), top)).map(|d| match &hung { Some((hung, under)) => d.hangs_on(hung, *under), None => d }).child(card).into_any_element());
            (from, over) = (&b.list, b.over());
        }
        cards
    }
}

#[cfg(test)]
mod tests {
    use super::stands;

    #[test]
    fn a_card_keeps_to_the_side_the_one_before_went_to() {
        // Room at the right.
        assert_eq!(stands((300., 600.), 200., 1000., false), (598., false));
        // None there: over to the left, and the next one goes on that way.
        assert_eq!(stands((300., 900.), 200., 1000., false), (102., true));
        assert_eq!(stands((400., 700.), 200., 1000., true), (202., true));
        // The left is full: back to the right.
        assert_eq!(stands((100., 400.), 200., 1000., true), (398., false));
        // A window with room on neither side has it at its end.
        assert_eq!(stands((100., 400.), 200., 500., false), (292., false));
    }
}
