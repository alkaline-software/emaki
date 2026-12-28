//! A lane: a row of cards of one width that goes sideways, three of them
//! in sight and the start of a fourth, its two ends fading into the page
//! while there is more that way. The agents page has two
//! (`docs/agents.md`, The page).

use file_view::widgets::{Lights as _};
use crate::look::{light, toward};
use std::cell::Cell;
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, ActiveTheme as _, Icon};

use crate::i18n::t;
use crate::workbench::{swallow_click, tip, Workbench};

/// Between two cards.
pub(crate) const GAP: f32 = 16.;
/// How much of the next card is in sight.
const PEEK: f32 = 64.;
/// The cards in sight at most, and the least one of several is wide.
const MOST: usize = 3;
const CARD_MIN: f32 = 236.;
/// How wide the fade at an end is: with cards past both ends, what is in
/// sight of one and the gap after it, so the whole ones stand clear.
const FADE_W: f32 = (PEEK - GAP) / 2. + GAP;
/// How fast a lane goes where a button sent it: the share of the way left
/// gone in this many seconds.
const EASE: f32 = 0.09;

/// How many cards a lane `w` wide has in sight, and how wide each is. The
/// same for every lane of a page, so their cards stand in columns.
pub(crate) fn measure(w: f32) -> (usize, f32) {
    let wide = |n: usize| (w - PEEK - GAP * n as f32) / n as f32;
    let n = (1..=MOST).rev().find(|n| wide(*n) >= CARD_MIN).unwrap_or(1);
    (n, wide(n).max(0.).floor())
}

/// Whether `count` cards are more than a lane `w` wide shows.
pub(crate) fn runs_past(w: f32, count: usize) -> bool {
    let card = measure(w).1;
    card * count as f32 + GAP * count.saturating_sub(1) as f32 > w
}

/// How far along a lane `w` wide a button sends it from `at`: to whole
/// cards, with as much of one past the left as of one past the right.
fn landing(w: f32, most: f32, at: f32, right: bool) -> f32 {
    let (n, card) = measure(w);
    let first = ((at + FADE_W) / (card + GAP)).round();
    let to = if right { first + n as f32 } else { first - n as f32 };
    (to * (card + GAP) - FADE_W).clamp(0., most.max(0.))
}

#[derive(Default)]
pub(crate) struct Lane {
    scroll: ScrollHandle,
    /// Where a button sent it, and when it last moved.
    to: Cell<Option<(f32, Instant)>>,
    /// A card to bring in sight.
    shown: Cell<Option<usize>>,
}

impl Lane {
    /// What is to be done to a lane `w` wide before it is drawn: a card
    /// brought in sight, or one frame of the way a button sent it.
    pub fn step(&self, w: f32, window: &mut Window) {
        if let Some(ix) = self.shown.take() {
            self.to.set(None);
            let end = (ix + 1) as f32 * (measure(w).1 + GAP) - GAP + FADE_W;
            // The row holds it to what it has as it is laid out.
            self.scroll.set_offset(point(px(-(end - w).max(0.)), px(0.)));
        }
        let Some((to, last)) = self.to.take() else { return };
        let to = to.clamp(-f32::from(self.scroll.max_offset().x), 0.);
        let at = self.scroll.offset();
        let left = to - f32::from(at.x);
        if left.abs() < 0.5 {
            self.scroll.set_offset(point(px(to), at.y));
            return;
        }
        let now = Instant::now();
        let step = left * (1. - (-(now - last).as_secs_f32().min(0.05) / EASE).exp());
        // No slower than a point a frame, or the end is a crawl.
        let step = if step.abs() < 1. { left.abs().min(1.) * left.signum() } else { step };
        self.scroll.set_offset(point(at.x + px(step), at.y));
        self.to.set(Some((to, now)));
        window.request_animation_frame();
    }

    /// Off by as many cards as are in sight, from where it is going when
    /// it is on its way: a second press goes a second step.
    pub fn go(&self, right: bool) {
        let from = self.to.get().map(|(to, _)| to).unwrap_or(f32::from(self.scroll.offset().x));
        let to = -landing(f32::from(self.scroll.bounds().size.width), f32::from(self.scroll.max_offset().x), -from, right);
        self.to.set(Some((to, Instant::now())));
    }

    /// Brings a card in sight, clear of the fade, at the next draw.
    pub fn show(&self, ix: usize) {
        self.shown.set(Some(ix));
    }

    /// Whether there is more at that side of it.
    fn more(&self, right: bool) -> bool {
        let (at, most) = (self.scroll.offset().x, self.scroll.max_offset().x);
        if right { at > px(1.) - most } else { at < px(-1.) }
    }

    /// The cards in their row. `which` finds the lane again in the window.
    pub fn row(&self, id: &'static str, which: fn(&Workbench) -> &Lane, cards: Vec<AnyElement>, cx: &mut Context<Workbench>) -> Div {
        let ground = cx.theme().background;
        div()
            .relative()
            .w_full()
            .child(
                h_flex()
                    .id(id)
                    .w_full()
                    .gap(px(GAP))
                    .items_stretch()
                    .overflow_x_scroll()
                    .scrolls_bare()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.scroll)
                    // The fingers have it from a button's way.
                    .on_scroll(cx.listener(move |this, ev: &ScrollEvent, window, _| {
                        let by = ev.delta.pixel_delta(window.line_height());
                        if by.x.abs() > by.y.abs() {
                            which(this).to.set(None);
                        }
                    }))
                    .children(cards),
            )
            .child(self.fade(ground, false))
            .child(self.fade(ground, true))
    }

    /// An end's fade, as strong as there is more past it. It reads the
    /// handle as it is placed, after the row is laid out.
    fn fade(&self, ground: Hsla, right: bool) -> Div {
        let handle = self.scroll.clone();
        let paint = canvas(
            move |_, _, _| {
                let at = -handle.offset().x;
                crate::look::fade_strength(f32::from(if right { handle.max_offset().x - at } else { at }))
            },
            move |bounds, strength, window, _| {
                if strength <= 0. {
                    return;
                }
                let (on, off) = (ground.opacity(strength), ground.opacity(0.));
                let (from, to) = if right { (off, on) } else { (on, off) };
                window.paint_quad(fill(bounds, linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.))));
            },
        )
        .size_full();
        div().absolute().top_0().bottom_0().w(px(FADE_W)).map(|d| if right { d.right_0() } else { d.left_0() }).child(paint)
    }

    /// The two buttons that send it along, at its title's right, for a
    /// mouse, which has no sideways stroke. The one with no more its way
    /// is dim and keeps its place.
    pub fn arrows(&self, id: &'static str, which: fn(&Workbench) -> &Lane, view: &Workbench, cx: &mut Context<Workbench>) -> Vec<AnyElement> {
        [false, true]
            .into_iter()
            .map(|right| {
                let key = format!("{id}-{}", if right { "right" } else { "left" });
                let more = self.more(right);
                let lit = view.amount(&key, more, cx).unwrap_or(if more { 1. } else { 0. });
                let moving = lit > 0. && lit < 1.;
                round(key, if right { "icons/chevron-right.svg" } else { "icons/chevron-left.svg" }, more, cx)
                    .opacity(0.3 + 0.7 * lit)
                    .when(moving, |d| d.child(crate::workbench::next_frame()))
                    .when(more, |d| {
                        d.on_click(cx.listener(move |this, _, window, cx| {
                            swallow_click(window, cx);
                            which(this).go(right);
                            cx.notify();
                        }))
                    })
                    .into_any_element()
            })
            .collect()
    }
}

/// A round button of an icon alone at a lane's title.
fn round(id: String, icon: &'static str, live: bool, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let (hover, ink) = (theme.muted, theme.foreground);
    div()
        .id(SharedString::from(id.clone()))
        .size(px(28.))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(theme.muted_foreground)
        .when(live, |d| d.cursor_pointer().text_color(toward(theme.muted_foreground, ink, SharedString::from(id.clone()))).lights(light(SharedString::from(id.clone())), hover))
        .child(Icon::default().path(icon).size(px(16.)))
}

/// The button that adds one, beside the arrows of a lane whose own card
/// for it may be out of sight.
pub(crate) fn add_button(id: &'static str, name: &'static str, cx: &App) -> Stateful<Div> {
    round(id.into(), "icons/plus.svg", true, cx).managed_tooltip(move |window, cx| tip(t(name), window, cx))
}

#[cfg(test)]
mod tests {
    // By name: `gpui::*` has a `test` of its own.
    use super::{landing, measure, runs_past, CARD_MIN, FADE_W, GAP, PEEK};

    #[test]
    fn a_lane_shows_three_cards_and_the_start_of_a_fourth() {
        for w in [868., 1040.] {
            let (n, card) = measure(w);
            assert_eq!(n, 3);
            let seen = w - 3. * (card + GAP);
            assert!((PEEK..PEEK + 3.).contains(&seen), "{seen} of the fourth at {w}");
        }
        assert!(runs_past(868., 4) && !runs_past(868., 3));
    }

    #[test]
    fn a_lane_sent_along_lands_on_whole_cards() {
        let (w, count) = (868., 9.);
        let step = measure(w).1 + GAP;
        let most = count * step - GAP - w;
        let once = landing(w, most, 0., true);
        assert_eq!(once, 3. * step - FADE_W);
        assert_eq!(landing(w, most, once, true), most);
        // Back from the end, the three before those in sight there.
        assert_eq!(landing(w, most, most, false), once);
        assert_eq!(landing(w, most, once, false), 0.);
    }

    #[test]
    fn a_narrow_lane_has_fewer_and_never_thinner_cards() {
        for w in (320..1100).map(|w| w as f32) {
            let (n, card) = measure(w);
            assert!(n == 1 || card >= CARD_MIN - 1., "{n} cards of {card} at {w}");
        }
        assert_eq!(measure(640.).0, 2);
        assert_eq!(measure(400.).0, 1);
    }
}
