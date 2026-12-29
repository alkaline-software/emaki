//! The order a folder's things stand in: by the head of the list pressed, or by
//! the button beside the views, which says it in all three of them.

use super::*;

/// The list of orders, under its button.
const ORDERS_W: f32 = 190.;
/// The arrow of the order in use.
const ARROW: f32 = 11.;

impl By {
    pub(super) const ALL: [By; 3] = [By::Name, By::Size, By::Date];

    pub(super) fn word(self) -> &'static str {
        match self {
            By::Name => t("Name"),
            By::Size => t("Size"),
            By::Date => t("Date Modified"),
        }
    }
}

/// The sign of an order: up where it climbs, as the Finder's heads have it.
fn arrow(order: Order) -> &'static str {
    if order.climbs() { "icons/chevron-up.svg" } else { "icons/chevron-down.svg" }
}

impl Browser {
    pub(super) fn how(&self) -> How {
        How { order: self.order, folders: self.ask.folder() }
    }

    /// Everything read put in another order: what it is now by goes to its first
    /// rows, or to what is chosen. It is kept.
    pub(super) fn picker_put_in(&mut self, order: Order, cx: &mut Context<Self>) {
        if self.order == order {
            return;
        }
        // Where a name being written is would be another place.
        self.rename_keep(cx);
        let before = self.picker_rows(cx);
        self.order = order;
        self.orders += 1;
        let how = self.how();
        let again = |read: &mut Read| {
            if let Read::Ready(l) = read {
                let mut to = Listing::clone(l);
                how.set(&mut to);
                *l = Rc::new(to);
            }
        };
        again(&mut self.read);
        self.kids.values_mut().for_each(again);
        self.scroll.set_offset(Point::default());
        self.col_scrolls.values().for_each(|s| s.set_offset(Point::default()));
        self.reveal_after = self.chosen.last().cloned();
        // The icons slide to where they stand now, as at every other change.
        let after = self.picker_rows(cx);
        if self.view == View::Icons && after.len() <= MOVES_MOST {
            let stood: HashMap<&str, usize> = before.iter().enumerate().map(|(ix, r)| (r.path.as_str(), ix)).collect();
            let now = Instant::now();
            self.rows_moved = after.iter().enumerate().filter_map(|(to, r)| stood.get(r.path.as_str()).filter(|from| **from != to).map(|from| (r.path.clone(), (*from, now)))).collect();
        }
        self.keep(cx);
        cx.notify();
    }

    /// A press on a head: the list by it, turned round where it is by it
    /// already. Two at once put the column's width back and leave the order as it
    /// was.
    fn picker_head(&mut self, ix: usize, presses: usize, cx: &mut Context<Self>) {
        if presses == 1 {
            self.order_was = Some(self.order);
            return self.picker_put_in(self.order.asked(By::ALL[ix]), cx);
        }
        if let Some(was) = self.order_was.take() {
            self.picker_put_in(was, cx);
        }
        self.picker_col_reset(ix, cx);
    }

    /// The name of a column: all of its room takes the press. The arrow stands
    /// beside it in room that is there for it always.
    pub(super) fn picker_head_cell(&self, ix: usize, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let by = By::ALL[ix];
        let light = format!("browser-head-{ix}");
        let there = chosen(&light, self.order.by == by);
        let ink = mix(theme.muted_foreground, theme.foreground, there.max(lit(&light)));
        let sign = div().w(px(ARROW)).flex_shrink_0().opacity(there).child(Icon::default().path(arrow(self.order)).with_size(px(ARROW)));
        let word = div().min_w_0().truncate().child(by.word());
        // To the middle of the gaps at its sides, where the next one's begins:
        // the room the edges between them do not take.
        let ground = div().absolute().top(px(3.)).bottom(px(3.)).left(px(if ix == 0 { 0. } else { -6. })).right(px(-6.)).rounded(px(5.)).bg(theme.foreground.opacity(0.06 * lit(&light)));
        h_flex()
            .id(("browser-col", ix))
            .relative()
            .h_full()
            .w(px(self.picker_col_w(ix)))
            .flex_shrink_0()
            .min_w_0()
            .gap(px(4.))
            .items_center()
            .cursor_pointer()
            .text_color(ink)
            .child(ground)
            .child(hover_layer(light))
            .map(|d| match by {
                // Its numbers end where it does.
                By::Size => d.justify_end().child(sign).child(word),
                By::Name => d.pl(px(TWIST_W)).child(word).child(sign),
                By::Date => d.child(word).child(sign),
            })
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| this.picker_head(ix, ev.click_count(), cx)))
            .into_any_element()
    }

    /// The button of the order, at the top beside the views.
    pub(super) fn picker_order(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let wash = theme.foreground.opacity(if theme.mode.is_dark() { 0.12 } else { 0.1 });
        let at = self.order_at.clone();
        let icon = if self.order.climbs() { "icons/sort-ascending.svg" } else { "icons/sort-descending.svg" };
        div()
            .id("browser-order")
            .relative()
            .size(px(28.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .cursor_pointer()
            .lights_or("browser-order", self.ordering, gpui_component::input::ground(&theme), wash)
            .managed_tooltip(|window, cx| tip(t("Sort By"), window, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                this.ordering = !this.ordering;
                this.order_hung = Hung::default();
                this.order_scroll.set_offset(Point::default());
                (this.crumbs, this.computers) = (false, false);
                cx.notify();
            }))
            .child(Icon::default().path(icon).with_size(px(15.)))
            .child(canvas(move |bounds, _, _| at.set(Some(bounds)), |_, _, _, _| {}).absolute().inset_0())
            .into_any_element()
    }

    /// The orders under it, the one in use with its arrow: pressed again it
    /// turns round.
    pub(super) fn picker_orders(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let (there, moving) = self.motion.stands("orders", self.ordering);
        if !self.ordering && !moving {
            return None;
        }
        let rows = By::ALL.into_iter().enumerate().map(|(ix, by)| {
            let on = self.order.by == by;
            let row = menu_row(format!("browser-order-{ix}").into(), theme.foreground, (theme.primary, theme.primary_foreground))
                .h(px(26.))
                .gap(px(7.))
                .child(div().flex_1().min_w_0().truncate().child(by.word()))
                .child(div().w(px(12.)).flex().flex_shrink_0().justify_center().when(on, |d| d.child(Icon::default().path(arrow(self.order)).with_size(px(12.)))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ordering = false;
                    this.picker_put_in(this.order.asked(by), cx);
                    cx.notify();
                }));
            (26., row.into_any_element())
        });
        let at = self.order_at.get();
        let (x, y) = at.map_or((14., BAR_H - 8.), |b| (f32::from(b.left()) - f32::from(SIDE_W), f32::from(b.bottom()) + 4.));
        let x = x.min(self.pane_w - ORDERS_W - 8.).max(8.);
        let menu = drop_card(ORDERS_W, rows.collect(), self.pane_h - y, &self.order_scroll, &theme);
        let menu = div().absolute().left(px(x)).top(px(y)).child(menu).opacity(there).when(moving, |d| d.child(next_frame()));
        let away = |this: &mut Self, cx: &mut Context<Self>| {
            this.ordering = false;
            cx.notify();
        };
        let menu = match at.filter(|_| self.ordering) {
            Some(at) => {
                let this = cx.weak_entity();
                hanging(&self.order_hung, at, move |_, cx| _ = this.update(cx, away), menu).into_any_element()
            }
            None => menu.into_any_element(),
        };
        let shut = move |this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| away(this, cx);
        Some(
            div()
                .id("browser-orders-over")
                .absolute()
                .inset_0()
                // As over the folders' list: a press off it shuts it, and does
                // nothing more.
                .when(self.ordering, |d| d.occlude().on_mouse_down(MouseButton::Left, cx.listener(shut)).on_mouse_down(MouseButton::Right, cx.listener(shut)))
                .child(menu)
                .into_any_element(),
        )
    }
}
