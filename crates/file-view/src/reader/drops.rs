//! What two of a PDF's tools drop that is no list: how a line is drawn, its width, its way and its ends in one card, which stays while they are tried; and what the file says of itself. And the ground every card of this reader's own stands on.

use file_core::pdf_marks::Dash;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, v_flex, Theme};

use super::hand::{heads_of, DASHES};
use super::*;
use crate::i18n::phrase;
use crate::widgets::{float_shadow, run, swallow_click, tip, Lights as _, MENU_IN, MENU_OUT};

/// The key context of a card that is out: the window has Escape for itself, and a key that is bound reaches no listener.
pub(crate) const CONTEXT: &str = "PdfCard";

/// A card under the tool that dropped it, and since when.
pub(crate) struct Out {
    under: Bounds<Pixels>,
    hung: Hung,
    at: Instant,
    pub(crate) going: bool,
}

impl Out {
    pub(crate) fn new(under: Bounds<Pixels>) -> Self {
        Out { under, hung: Hung::default(), at: Instant::now(), going: false }
    }

    /// On its way out, which is over after `MENU_OUT`.
    pub(crate) fn go(&mut self) {
        (self.going, self.at) = (true, Instant::now());
    }

    pub(crate) fn gone(&self) -> bool {
        self.going && self.at.elapsed() >= MENU_OUT
    }

    /// It with what is in it, and the ground round it, where a press puts it away.
    pub(crate) fn draw(&self, body: Stateful<Div>, theme: &Theme, off: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> AnyElement {
        let (t, moving) = run(self.at, if self.going { MENU_OUT } else { MENU_IN });
        let t = if self.going { 1. - t } else { t };
        let under = self.hung.bounds(self.under);
        let at = point(under.left(), under.bottom() + px(4.));
        let off = std::rc::Rc::new(off);
        let loose = off.clone();
        let card = body
            .occlude()
            .key_context(CONTEXT)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .text_size(px(12.5))
            .text_color(theme.popover_foreground)
            .shadow(float_shadow(theme))
            .opacity(t)
            .when(moving, |d| d.child(crate::widgets::next_frame()));
        let ground = div().absolute().inset_0();
        div()
            .absolute()
            .inset_0()
            .child(if self.going { ground.into_any_element() } else { crate::widgets::press_off(ground.id("pdf-drop-off"), move |e, window, cx| off(e, window, cx)).into_any_element() })
            .child(anchored().position(at).hangs(&self.hung, self.under, move |window, cx| loose(&MouseDownEvent::default(), window, cx)).snap_to_window_with_margin(px(8.)).child(card))
            .into_any_element()
    }
}

/// How the line chosen, or the next one, is drawn: its width, its way and its ends as the kit has them, and whether it has ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lined {
    pub(super) wide: f32,
    pub(super) dash: u8,
    pub(super) heads: Option<u8>,
}

pub(super) enum Dropped {
    Line(Lined),
    /// Names and what they are.
    About(Vec<(SharedString, SharedString)>),
}

/// Something of a line chosen.
pub(super) enum Ruled {
    Wide(f32),
    Dash(u8),
    Heads(u8),
}

pub(super) struct Drops {
    out: Option<(Out, Dropped)>,
    focus: FocusHandle,
    back: Option<FocusHandle>,
}

impl EventEmitter<Ruled> for Drops {}

const WIDTHS: [f32; 7] = [0.5, 1., 1.5, 2., 3., 5., 8.];
/// How wide the card of lines is inside, and how tall a cell of it.
const LINES: f32 = 308.;
const CELL: f32 = 30.;

impl Drops {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        Drops { out: None, focus: cx.focus_handle(), back: None }
    }

    pub(super) fn is_out(&self) -> bool {
        self.out.as_ref().is_some_and(|o| !o.0.going)
    }

    /// Whether what the file says of itself is out.
    pub(super) fn about(&self) -> bool {
        self.is_out() && matches!(self.out, Some((_, Dropped::About(_))))
    }

    /// Dropped from under its tool, or put away where it is out.
    pub(super) fn turn(&mut self, what: Dropped, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_out() {
            return self.close(window, cx);
        }
        self.back = window.focused(cx);
        window.focus(&self.focus, cx);
        self.out = Some((Out::new(under), what));
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((out, _)) = self.out.as_mut().filter(|o| !o.0.going) else { return };
        out.go();
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MENU_OUT).await;
            let _ = this.update(cx, |this, cx| {
                this.out.take_if(|o| o.0.gone());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn rule(&mut self, what: Ruled, cx: &mut Context<Self>) {
        if let Some((_, Dropped::Line(now))) = &mut self.out {
            match what {
                Ruled::Wide(w) => now.wide = w,
                Ruled::Dash(d) => now.dash = d,
                Ruled::Heads(h) => now.heads = Some(h),
            }
        }
        cx.emit(what);
        cx.notify();
    }

    fn draw_lines(&self, now: Lined, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let row = |of: &'static str, all: Vec<(SharedString, Lined, bool, fn(usize) -> Ruled)>, live: bool| {
            let count = all.len() as f32;
            h_flex().w(px(LINES)).gap(px(2.)).when(!live, |d| d.opacity(0.35)).children(all.into_iter().enumerate().map(|(n, (words, line, here, does))| {
                let key = format!("line-{of}-{n}");
                let ink = if here { theme.link } else { theme.popover_foreground.opacity(0.75) };
                div()
                    .id(SharedString::from(key.clone()))
                    .w(px((LINES - 2. * (count - 1.)) / count))
                    .h(px(CELL))
                    .rounded(px(6.))
                    .lights_or(key, here, if live { theme.foreground.opacity(0.07) } else { transparent_black() }, theme.primary.opacity(if theme.mode.is_dark() { 0.24 } else { 0.14 }))
                    .child(canvas(|_, _, _| (), move |b, _, window, _| draw_line(b, line, ink, window)).size_full())
                    .managed_tooltip(move |window, cx| tip(words.clone(), window, cx))
                    .when(live, |d| {
                        d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                            swallow_click(window, cx);
                            this.rule(does(n), cx);
                        }))
                    })
            }))
        };
        let plain = Lined { wide: 1.75, dash: 0, heads: None };
        let points = |v: f32| SharedString::from(format!("{} pt", if v.fract() == 0. { format!("{v:.0}") } else { format!("{v:.1}") }));
        let widths = WIDTHS.iter().map(|w| (points(*w), Lined { wide: *w, ..plain }, *w == now.wide, (|n| Ruled::Wide(WIDTHS[n])) as fn(usize) -> Ruled)).collect();
        const WAYS: [&str; 3] = [phrase("Solid"), phrase("Dashed"), phrase("Dotted")];
        let ways = WAYS.iter().enumerate().map(|(n, w)| (t(w).into(), Lined { dash: n as u8, ..plain }, n as u8 == now.dash, (|n| Ruled::Dash(n as u8)) as fn(usize) -> Ruled)).collect();
        const ENDS: [&str; 4] = [phrase("No Arrows"), phrase("Arrow at the End"), phrase("Arrow at the Start"), phrase("Arrows at Both Ends")];
        let ends = ENDS.iter().enumerate().map(|(n, w)| (t(w).into(), Lined { heads: Some(n as u8), ..plain }, now.heads == Some(n as u8), (|n| Ruled::Heads(n as u8)) as fn(usize) -> Ruled)).collect();
        let rule = || div().h(px(1.)).bg(theme.border);
        v_flex().p(px(6.)).gap(px(6.)).child(row("wide", widths, true)).child(rule()).child(row("way", ways, true)).child(rule()).child(row("end", ends, now.heads.is_some()))
    }

    fn draw_about(&self, rows: &[(SharedString, SharedString)], theme: &Theme) -> Div {
        v_flex().w(px(320.)).p(px(14.)).gap(px(7.)).children(rows.iter().map(|(name, what)| {
            h_flex()
                .items_start()
                .gap(px(12.))
                .child(div().w(px(92.)).flex_shrink_0().text_right().text_color(theme.muted_foreground).child(name.clone()))
                .child(div().flex_1().min_w_0().line_clamp(3).text_ellipsis().child(what.clone()))
        }))
    }
}

/// A line as it will be drawn, across the middle of its cell.
fn draw_line(b: Bounds<Pixels>, line: Lined, ink: Hsla, window: &mut Window) {
    let dash = DASHES[(line.dash as usize).min(2)];
    let (first, last) = heads_of(line.heads.unwrap_or(0));
    let y = b.center().y;
    let side = px(if line.heads.is_some() { 14. } else { 10. }).min(b.size.width / 4.);
    let (from, to) = (b.left() + side, b.right() - side);
    let mut path = PathBuilder::stroke(px(line.wide));
    path.style = PathStyle::Stroke(StrokeOptions { line_width: line.wide, line_cap: if dash == Dash::Dashed { LineCap::Butt } else { LineCap::Round }, ..Default::default() });
    if let Some([on, off]) = dash.steps(line.wide as f64) {
        path = path.dash_array(&[px(on as f32), px(off as f32 * if dash == Dash::Dotted { 1.4 } else { 1. })]);
    }
    let head = px(8.);
    path.move_to(point(from + if first { head * 0.7 } else { px(0.) }, y));
    path.line_to(point(to - if last { head * 0.7 } else { px(0.) }, y));
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
    for (at, way) in [(from, 1.), (to, -1.)].into_iter().zip([first, last]).filter(|(_, on)| *on).map(|(end, _)| end) {
        let mut path = PathBuilder::fill();
        path.add_polygon(&[point(at, y), point(at + head * way, y - px(3.6)), point(at + head * way, y + px(3.6))], true);
        if let Ok(path) = path.build() {
            window.paint_path(path, ink);
        }
    }
}

impl Render for Drops {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let Some((out, what)) = &self.out else { return div().into_any_element() };
        let body = match what {
            Dropped::Line(now) => self.draw_lines(*now, &theme, cx),
            Dropped::About(rows) => self.draw_about(rows, &theme),
        };
        let body = body.id("pdf-drop").track_focus(&self.focus).on_action(cx.listener(|this, _: &crate::office_ui::PutAway, window, cx| this.close(window, cx)));
        out.draw(body, &theme, cx.listener(|this, _, window, cx| this.close(window, cx)))
    }
}
