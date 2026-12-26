//! The gallery a diagram is chosen from, by Office's groups, and the one
//! its colors and its style are, each drawn small as the diagram itself.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};

use super::{color_said, style_said, Diagram, Group, Layout, COLORS, LAYOUTS, STYLES};
use crate::i18n::{phrase, t, tf};
use crate::parts::card::{self, Drops, Shell};
use crate::parts::{draw, Theme};
use crate::scroll::Scrollers;
use crate::widgets::{chosen, mix, swallow_click, tip, Lights as _};

#[derive(Clone, Copy)]
pub enum DiagramPicked {
    Layout(&'static Layout),
    /// By its id, `accent1_2`.
    Colors(&'static str),
    Style(&'static str),
}

/// What the card shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Of {
    Layouts,
    Colors,
    Styles,
}

/// One drawn small: which layout, in which colors and style, on a theme.
type Key = (&'static str, String, String, String);

pub struct DiagramCard {
    shell: Shell,
    focus: FocusHandle,
    of: Of,
    /// The group showing, and none for all of them.
    group: Option<Group>,
    theme: Theme,
    /// The one the card is for: what is ticked, and what the colors are shown on.
    now: Option<Diagram>,
    small: RefCell<HashMap<Key, Option<Arc<RenderImage>>>>,
    asked: RefCell<HashSet<Key>>,
    scroll: ScrollHandle,
    /// Where each choice stands as last drawn, by its column and the line of the list it is in, and what it is.
    spots: RefCell<Vec<((i32, i32, SharedString), DiagramPicked)>>,
    line: std::cell::Cell<i32>,
    /// The one the arrows are on.
    lit: Option<SharedString>,
}

impl EventEmitter<DiagramPicked> for DiagramCard {}

impl Drops for DiagramCard {
    fn shell(&mut self) -> &mut Shell {
        &mut self.shell
    }

    fn struck(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.key(e, window, cx);
    }
}

const GROUPS: [(Group, &str); 8] = [
    (Group::List, "icons/list-details.svg"),
    (Group::Process, "icons/arrow-right.svg"),
    (Group::Cycle, "icons/refresh.svg"),
    (Group::Hierarchy, "icons/sitemap.svg"),
    (Group::Relationship, "icons/blend-mode.svg"),
    (Group::Matrix, "icons/layout-grid.svg"),
    (Group::Pyramid, "icons/pyramid.svg"),
    (Group::Picture, "icons/photo.svg"),
];

/// One drawn small, in points, and its cell.
const DRAWN: (f32, f32) = (96., 64.);
/// Its name has two lines: German and French ones are long.
const CELL: (f32, f32) = (112., 110.);
const GAP: f32 = 4.;

impl DiagramCard {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        DiagramCard { shell: Shell::default(), focus: cx.focus_handle(), of: Of::Layouts, group: None, theme: Theme::default(), now: None, small: Default::default(), asked: Default::default(), scroll: ScrollHandle::new(), spots: Default::default(), line: Default::default(), lit: None }
    }

    pub fn is_out(&self) -> bool {
        self.shell.is_out()
    }

    /// Drops the gallery from under a tool, or puts it away: `now` is the
    /// diagram chosen, and none for a new one. `theme` is the document's.
    pub fn open(&mut self, of: Of, now: Option<Diagram>, theme: Theme, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let other = self.is_out() && self.of != of;
        if other {
            card::put_away(self, window, cx);
        }
        if !card::drop_card(self, under, window, cx) {
            return;
        }
        (self.of, self.now, self.theme, self.lit) = (of, now, theme, None);
        self.scroll.set_offset(Point::default());
        window.focus(&self.focus, cx);
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        card::put_away(self, window, cx);
    }

    /// Said to the window's router as it is drawn.
    pub fn name(&self, scrollers: &Scrollers) {
        if self.is_out() {
            scrollers.name_over(&self.scroll);
        }
    }

    /// For a script: `group=3`, `pick=process1`, `pick=colorful1`.
    pub fn step(&mut self, what: &str, with: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match what {
            "group" => self.group = with.parse::<usize>().ok().and_then(|n| GROUPS.get(n)).map(|g| g.0),
            "pick" => {
                let picked = Layout::of(with).map(DiagramPicked::Layout).or_else(|| COLORS.iter().find(|c| c.0 == with).map(|c| DiagramPicked::Colors(c.0))).or_else(|| STYLES.iter().find(|s| s.0 == with).map(|s| DiagramPicked::Style(s.0)));
                let Some(picked) = picked else { return false };
                self.pick(picked, window, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn pick(&mut self, picked: DiagramPicked, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        cx.emit(picked);
    }

    /// The arrows go from one to the next, and Return takes the one they are on.
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &e.keystroke.modifiers;
        if m.platform || m.control || m.alt || m.function {
            return;
        }
        let spots = self.spots.borrow().clone();
        let at = self.lit.as_ref().and_then(|lit| spots.iter().position(|s| s.0.2 == *lit));
        match e.keystroke.key.as_str() {
            "enter" | "space" => {
                if let Some(at) = at {
                    self.pick(spots[at].1, window, cx);
                }
            }
            arrow @ ("up" | "down" | "left" | "right") => {
                let places: Vec<_> = spots.iter().map(|s| s.0.clone()).collect();
                if let Some(to) = crate::office_ui::beside(&places, at, arrow) {
                    self.lit = Some(places[to].2.clone());
                    self.scroll.scroll_to_item(places[to].1 as usize);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// One drawn small, asked for as it is first seen and drawn off the main thread.
    fn drawn(&self, layout: &'static Layout, colors: &str, style: &str, window: &Window, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let key: Key = (layout.id, colors.into(), style.into(), format!("{:X?}", self.theme.colors));
        if let Some(had) = self.small.borrow().get(&key) {
            return had.clone();
        }
        if !self.asked.borrow_mut().insert(key.clone()) {
            return None;
        }
        let mut one = Diagram::new(layout);
        one.set_colors(colors);
        one.set_style(style);
        let (theme, scale) = (self.theme.clone(), window.scale_factor());
        // Drawn on a larger sheet, so an edge is a hairline as on a slide.
        const BY: f32 = 3.;
        let work = cx.background_executor().spawn(async move { one.shot((DRAWN.0 * BY, DRAWN.1 * BY), &theme, scale / BY, false).and_then(draw::shown) });
        cx.spawn(async move |this, cx| {
            let made = work.await;
            let _ = this.update(cx, |this, cx| {
                this.small.borrow_mut().insert(key, made);
                cx.notify();
            });
        })
        .detach();
        None
    }

    fn cell(&self, id: String, words: SharedString, picture: Option<Arc<RenderImage>>, here: bool, named: bool, picked: impl Fn() -> DiagramPicked + 'static, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        {
            let (mut spots, line) = (self.spots.borrow_mut(), self.line.get());
            let across = spots.iter().filter(|s| s.0.1 == line).count() as i32;
            spots.push(((across, line, SharedString::from(id.clone())), picked()));
        }
        let here = self.lit.as_ref().map_or(here, |lit| *lit == id);
        let on = theme.primary.opacity(if theme.mode.is_dark() { 0.24 } else { 0.14 });
        let tall = if named { CELL.1 } else { DRAWN.1 + 16. };
        v_flex()
            .id(SharedString::from(id.clone()))
            .w(px(CELL.0))
            .h(px(tall))
            .p(px(4.))
            .gap(px(3.))
            .items_center()
            .rounded(px(8.))
            .cursor_pointer()
            .lights_or(id, here, theme.foreground.opacity(0.07), on)
            // A diagram is drawn for paper: its white lines are lost on a dark card.
            .child(div().w(px(DRAWN.0 + 8.)).h(px(DRAWN.1 + 8.)).p(px(4.)).rounded(px(6.)).bg(gpui::white()).border_1().border_color(theme.border).children(picture.map(|p| img(ImageSource::Render(p)).w(px(DRAWN.0 - 2.)).h(px(DRAWN.1 - 2.)))))
            .map(|d| if named { d.child(div().w_full().h(px(27.)).line_height(px(13.5)).line_clamp(2).text_ellipsis().text_center().text_size(px(11.)).child(words.clone())) } else { d })
            .managed_tooltip(move |window, cx| tip(words.clone(), window, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                this.pick(picked(), window, cx);
            }))
            .into_any_element()
    }

    fn layouts(&self, across: usize, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let now = self.now.as_ref().filter(|d| d.known()).map(|d| d.layout().id);
        let mut out = Vec::new();
        for (group, _) in GROUPS.iter().filter(|g| self.group.is_none_or(|of| of == g.0)) {
            // Among all, each stands once, in its own group.
            let of: Vec<&'static Layout> = LAYOUTS.iter().filter(|l| if self.group.is_some() { l.groups.contains(group) } else { l.groups[0] == *group }).collect();
            if self.group.is_none() {
                out.push(div().pt(px(6.)).pb(px(2.)).pl(px(6.)).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(t(group.words())).into_any_element());
            }
            for row in of.chunks(across) {
                self.line.set(out.len() as i32);
                let cells: Vec<AnyElement> = row
                    .iter()
                    .map(|l| {
                        let l: &'static Layout = l;
                        self.cell(format!("part-diagram-{}-{}", group.words(), l.id), t(l.name).into(), self.drawn(l, "accent1_2", "simple1", window, cx), now == Some(l.id), true, move || DiagramPicked::Layout(l), cx)
                    })
                    .collect();
                out.push(side_by_side(cells, across).into_any_element());
            }
        }
        out
    }

    fn colors(&self, across: usize, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let layout = self.now.as_ref().map_or(&LAYOUTS[0], |d| d.layout());
        let now = self.now.as_ref().map(|d| d.colors().to_string());
        let mut out = Vec::new();
        for (from, to, words) in [(0, 3, t("Primary Theme Colors").to_string()), (3, 8, t("Colorful").to_string())].into_iter().chain((0..6).map(|n| (8 + n * 5, 13 + n * 5, tf("Accent {n}", &[("n", &(n + 1))])))) {
            out.push(div().pt(px(6.)).pb(px(2.)).pl(px(6.)).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(words).into_any_element());
            for row in COLORS[from..to].chunks(across) {
                self.line.set(out.len() as i32);
                let cells: Vec<AnyElement> = row.iter().map(|(id, _)| self.cell(format!("part-diagram-ink-{id}"), color_said(id).into(), self.drawn(layout, id, "simple1", window, cx), now.as_deref() == Some(*id), false, move || DiagramPicked::Colors(id), cx)).collect();
                out.push(side_by_side(cells, across).into_any_element());
            }
        }
        out
    }

    fn styles(&self, across: usize, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (layout, colors) = self.now.as_ref().map_or((&LAYOUTS[0], "accent1_2"), |d| (d.layout(), d.colors()));
        let now = self.now.as_ref().map(|d| d.style());
        STYLES
            .chunks(across)
            .enumerate()
            .map(|(line, row)| {
                self.line.set(line as i32);
                let cells: Vec<AnyElement> = row.iter().map(|(id, _)| self.cell(format!("part-diagram-style-{id}"), style_said(id).to_string().into(), self.drawn(layout, colors, id, window, cx), now == Some(*id), true, move || DiagramPicked::Style(id), cx)).collect();
                side_by_side(cells, across).into_any_element()
            })
            .collect()
    }
}

/// A row over the whole width; those of a short one stand under those over them.
fn side_by_side(cells: Vec<AnyElement>, across: usize) -> Div {
    let missing = across.saturating_sub(cells.len());
    h_flex().w_full().justify_between().pb(px(GAP)).children(cells).children((0..missing).map(|_| div().w(px(CELL.0))))
}

impl Render for DiagramCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if card::away(self) {
            return div().into_any_element();
        }
        let theme = cx.theme().clone();
        let galleries = self.of == Of::Layouts;
        let wide = card::width(if galleries { 660. } else { 5. * (CELL.0 + GAP) + 18. }, window);
        let narrow = wide < 560.;
        let side = if !galleries { 0. } else if narrow { 40. } else { 156. };
        let across = (((wide - side - 16. + GAP) / (CELL.0 + GAP)).floor().max(1.) as usize).min(if galleries { usize::MAX } else { 5 });
        let tall = card::height(self, if galleries { 494. } else { 430. }, 240., window);
        // The layouts end at a whole row, under the name of the first group.
        const ENDS: f32 = 8. + 24. + 6.;
        let tall = if galleries { ENDS + ((tall - ENDS) / (CELL.1 + GAP)).floor().max(1.) * (CELL.1 + GAP) } else { tall };
        self.spots.borrow_mut().clear();
        let rows = match self.of {
            Of::Layouts => self.layouts(across, window, cx),
            Of::Colors => self.colors(across, window, cx),
            Of::Styles => self.styles(across, window, cx),
        };
        let groups = galleries.then(|| {
            let all = std::iter::once((None, "icons/shapes.svg", phrase("All"))).chain(GROUPS.iter().map(|(g, icon)| (Some(*g), *icon, g.words())));
            v_flex().id("part-diagram-groups").w(px(side)).h_full().flex_shrink_0().p(px(6.)).border_r_1().border_color(theme.border).children(all.map(|(group, icon, words)| {
                let id = format!("part-diagram-group-{words}");
                let here = group == self.group;
                let on = chosen(&id, here);
                h_flex()
                    .id(SharedString::from(id.clone()))
                    .h(px(28.))
                    .px(px(if narrow { 6. } else { 8. }))
                    .gap(px(7.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .lights_or(id, here, theme.foreground.opacity(0.07), theme.primary.opacity(if theme.mode.is_dark() { 0.24 } else { 0.14 }))
                    .child(Icon::default().path(icon).with_size(px(15.)).text_color(mix(theme.muted_foreground, theme.link, on)))
                    .when(!narrow, |d| d.child(div().flex_1().min_w_0().truncate().child(t(words))))
                    .when(narrow, |d| d.managed_tooltip(move |window, cx| tip(t(words), window, cx)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        (this.group, this.lit) = (group, None);
                        this.scroll.set_offset(Point::default());
                        cx.notify();
                    }))
            }))
        });
        let list = div().relative().flex_1().min_w_0().when(galleries, |d| d.h_full()).child(div().id("part-diagram-list").w_full().max_h(px(tall)).when(galleries, |d| d.h_full()).overflow_y_scroll().track_scroll(&self.scroll).p(px(8.)).flex().flex_col().children(rows.into_iter().map(|row| div().flex_shrink_0().child(row)))).vertical_scrollbar(&self.scroll);
        let body = div().w(px(wide)).when(galleries, |d| d.h(px(tall))).flex().children(groups).child(list);
        let focus = self.focus.clone();
        card::render(self, &focus, body, window, cx)
    }
}
