//! The card of signatures under its tool: those the person keeps, a press on one puts it on the page, and a sheet to make another on, drawn with the pointer or with a finger on the trackpad, or lifted from a picture of one on paper. Where they are kept is `file_core::signatures`.

use file_core::pdf_marks::{closed_curves, Kind, Mark, Spot};
use file_core::signatures::{self as kept, Dot, Signature};
use gpui_component::{h_flex, v_flex, Sizable as _, Theme};

use super::drops::Out;
use super::hand::Kit;
use super::*;
use crate::i18n::phrase;
use crate::sys::Fingers;
use crate::widgets::{card_button, choice_pill, small_pill, swallow_click, Lights as _, Press, MENU_OUT};

/// How wide the card is with the list, and how tall one of its rows.
const LIST: f32 = 268.;
const ROW: f32 = 68.;
/// The sheet one is drawn on.
const SHEET: (f32, f32) = (428., 196.);
/// How far down it the line stands that a name is written on.
const LINE: f32 = 0.74;

/// The one chosen, to be put on the page.
pub(super) struct Signed(pub(super) Signature);

/// How one is made.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Pointer,
    Trackpad,
    Picture,
}

const WAYS: [(Way, &str, &str, &str); 3] = [(Way::Pointer, "pointer", "icons/pointer.svg", phrase("Pointer")), (Way::Trackpad, "trackpad", "icons/trackpad.svg", phrase("Trackpad")), (Way::Picture, "picture", "icons/photo.svg", phrase("Picture"))];

struct Making {
    way: Way,
    /// The ink there is, a line round each stroke of it, and the stroke under way.
    ink: Vec<Vec<Spot>>,
    now: Vec<Dot>,
    began: Instant,
    /// The trackpad, while it is drawn on, and what ends that where the window is left.
    pad: Option<(crate::sys::Trackpad, Subscription)>,
    /// A picture is being read, or had none in it.
    busy: bool,
    why: Option<String>,
}

pub(super) struct Signer {
    out: Option<Out>,
    all: Vec<Signature>,
    /// Taken out since the card came, each still in its place to be put back.
    gone: HashSet<String>,
    making: Option<Making>,
    sheet: Rc<Cell<Bounds<Pixels>>>,
    motion: Motion,
    focus: FocusHandle,
    back: Option<FocusHandle>,
    rows: ScrollHandle,
}

impl EventEmitter<Signed> for Signer {}

/// Ink from the corner of its box, as large as `scale`: what is inside any of its lines.
fn paint_ink(ink: &[Vec<Spot>], corner: Point<Pixels>, scale: f64, color: Hsla, window: &mut Window) {
    let at = |p: Spot| corner + point(px((p[0] * scale) as f32), px((p[1] * scale) as f32));
    if let Some(path) = ink_path(ink, at) {
        window.paint_path(path, color);
    }
}

/// The path of ink, each point of it put where `at` says.
pub(super) fn ink_path(ink: &[Vec<Spot>], at: impl Fn(Spot) -> Point<Pixels>) -> Option<gpui::Path> {
    let mut path = PathBuilder::fill();
    path.style = PathStyle::Fill(FillOptions { fill_rule: FillRule::NonZero });
    for line in ink.iter().filter(|l| l.len() > 2) {
        path.move_to(at(line[0]));
        for [a, b, c] in closed_curves(line) {
            path.cubic_bezier_to(at(c), at(a), at(b));
        }
        path.close();
    }
    path.build().ok()
}

impl Signer {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        Signer { out: None, all: Vec::new(), gone: HashSet::new(), making: None, sheet: Default::default(), motion: Motion::default(), focus: cx.focus_handle(), back: None, rows: ScrollHandle::new() }
    }

    pub(super) fn is_out(&self) -> bool {
        self.out.as_ref().is_some_and(|o| !o.going)
    }

    pub(super) fn name(&self, scrollers: &crate::scroll::Scrollers) {
        if self.is_out() {
            if self.making.is_none() { scrollers.name_over(&self.rows) } else { scrollers.over() }
        }
    }

    /// Dropped from under its tool, or put away where it is out.
    pub(super) fn turn(&mut self, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_out() {
            return self.close(window, cx);
        }
        self.back = window.focused(cx);
        cx.spawn_in(window, async move |this, cx| {
            let all = cx.background_executor().spawn(async { kept::all() }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                (this.all, this.gone) = (all, HashSet::new());
                this.rows.set_offset(Point::default());
                this.making = None;
                this.out = Some(Out::new(under));
                window.focus(&this.focus, cx);
                // With none kept the sheet is what is wanted.
                if this.all.is_empty() {
                    this.make(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(out) = self.out.as_mut().filter(|o| !o.going) else { return };
        out.go();
        if let Some(making) = &mut self.making {
            making.pad = None;
        }
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MENU_OUT).await;
            let _ = this.update(cx, |this, cx| {
                if this.out.as_ref().is_some_and(Out::gone) {
                    (this.out, this.making) = (None, None);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // -- those kept ------------------------------------------------------------------

    fn choose(&mut self, one: Signature, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        cx.emit(Signed(one));
    }

    /// One taken out, or put back where it was: it stands in its place until the card goes.
    fn turn_out(&mut self, one: Signature, cx: &mut Context<Self>) {
        let back = self.gone.contains(&one.id);
        let done = if back { kept::keep(&one).map(drop) } else { kept::remove(&one.id) };
        if done.is_ok() {
            if back { self.gone.remove(&one.id) } else { self.gone.insert(one.id.clone()) };
        }
        cx.notify();
    }

    // -- making one ------------------------------------------------------------------

    fn make(&mut self, cx: &mut Context<Self>) {
        self.making = Some(Making { way: Way::Pointer, ink: Vec::new(), now: Vec::new(), began: Instant::now(), pad: None, busy: false, why: None });
        cx.notify();
    }

    /// Another way to make it, begun at once. What was drawn stays between the two that draw.
    fn take_way(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = &mut self.making else { return };
        if m.way != way && [m.way, way].contains(&Way::Picture) {
            m.ink.clear();
        }
        (m.way, m.pad, m.why) = (way, None, None);
        m.now.clear();
        match way {
            Way::Pointer => {}
            Way::Trackpad => self.take_pad(window, cx),
            Way::Picture => self.ask_picture(window, cx),
        }
        cx.notify();
    }

    fn take_pad(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<(Fingers, Instant)>();
        let pad = crate::sys::trackpad(window, move |f| drop(tx.unbounded_send((f, Instant::now()))));
        // The pointer is given back as the window is left.
        let left = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.pad_over(cx);
            }
        });
        let Some(m) = &mut self.making else { return };
        m.pad = pad.map(|p| (p, left));
        cx.spawn(async move |this, cx| {
            while let Some((said, when)) = rx.next().await {
                if this.update(cx, |this, cx| this.fingers(said, when, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn pad_over(&mut self, cx: &mut Context<Self>) {
        self.lift();
        if let Some(m) = &mut self.making {
            m.pad = None;
        }
        cx.notify();
    }

    /// What the trackpad says: all of it is the whole sheet's height, in the sheet's middle.
    fn fingers(&mut self, said: Fingers, when: Instant, cx: &mut Context<Self>) {
        match said {
            Fingers::Key => self.pad_over(cx),
            Fingers::Finger(f) => {
                let (w, h) = SHEET;
                let at = [((w - 1.6 * h) / 2. + f.at.0 * h).clamp(0., w) as f64, (f.at.1 * h).clamp(0., h) as f64];
                self.dot(at, when);
                if !f.down {
                    self.lift();
                }
                cx.notify();
            }
        }
    }

    /// The pen at a place of the sheet.
    fn dot(&mut self, at: Spot, when: Instant) {
        if let Some(m) = &mut self.making {
            m.now.push(Dot { at, when: when.saturating_duration_since(m.began).as_secs_f64() });
        }
    }

    /// The pen off the sheet: the stroke is ink.
    fn lift(&mut self) {
        if let Some(m) = &mut self.making {
            let line = kept::stroke(&std::mem::take(&mut m.now), true);
            if line.len() > 2 {
                m.ink.push(line);
            }
        }
    }

    /// Where the pointer is on the sheet.
    fn on_sheet(&self, at: Point<Pixels>) -> Spot {
        let to = at - self.sheet.get().origin;
        [f32::from(to.x).clamp(0., SHEET.0) as f64, f32::from(to.y).clamp(0., SHEET.1) as f64]
    }

    fn ask_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = crate::ask::one("signature", crate::pictures::is_picture, cx);
        cx.spawn_in(window, async move |this, cx| {
            let path = asked.await;
            let _ = this.update_in(cx, |this, window, cx| {
                window.focus(&this.focus, cx);
                if let Some(path) = path {
                    this.read_picture(path, cx);
                }
            });
        })
        .detach();
    }

    /// The ink of a picture, off the main thread.
    fn read_picture(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(m) = &mut self.making else { return };
        (m.way, m.busy, m.why) = (Way::Picture, true, None);
        m.ink.clear();
        let svg = cx.svg_renderer();
        cx.spawn(async move |this, cx| {
            let read = move || {
                let bytes = crate::bring::ready(std::fs::read(&path).ok()?, Some(&path), &svg)?;
                Some(kept::lifted(&image::load_from_memory(&bytes).ok()?))
            };
            let got = cx.background_executor().spawn(async move { std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok().flatten() }).await;
            let _ = this.update(cx, |this, cx| {
                let Some(m) = this.making.as_mut().filter(|m| m.way == Way::Picture) else { return };
                m.busy = false;
                match got {
                    Some(Some(ink)) => m.ink = ink,
                    Some(None) => m.why = Some(t("There is no signature to be seen in that picture.").into()),
                    None => m.why = Some(t("This picture could not be read.").into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        if let Some(m) = &mut self.making {
            m.ink.clear();
            m.now.clear();
            m.why = None;
        }
        cx.notify();
    }

    /// Back to those kept, or away where there are none.
    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.all.is_empty() {
            return self.close(window, cx);
        }
        self.making = None;
        cx.notify();
    }

    /// The one made is kept, and goes on the page as one chosen does.
    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pad_over(cx);
        let Some(one) = self.making.as_ref().and_then(|m| Signature::of(m.ink.clone())) else { return };
        match kept::keep(&one) {
            Ok(one) => self.choose(one, window, cx),
            Err(e) => {
                if let Some(m) = &mut self.making {
                    m.why = Some(e.to_string());
                }
                cx.notify();
            }
        }
    }

    /// Escape: out of the sheet, then away.
    fn put_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.making.is_some() { self.cancel(window, cx) } else { self.close(window, cx) }
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if e.keystroke.key == "enter" && self.making.is_some() {
            cx.stop_propagation();
            self.done(window, cx);
        }
    }

    // -- drawn -------------------------------------------------------------------------

    fn draw_list(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let wash = theme.foreground.opacity(0.06);
        let ink = theme.popover_foreground;
        let rows = self.all.iter().enumerate().map(|(n, one)| {
            let gone = self.gone.contains(&one.id);
            let (drawn, chosen, turned) = (one.clone(), one.clone(), one.clone());
            let ink = ink.opacity(crate::widgets::strength(&format!("sign-gone-{}", one.id), if gone { 0.22 } else { 0.92 }));
            div()
                .id(("sign-row", n))
                .relative()
                .h(px(ROW))
                .w_full()
                .flex_shrink_0()
                .rounded(px(7.))
                .when(!gone, |d| {
                    d.cursor_pointer().lights(format!("sign-row-{}", one.id), wash).on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.choose(chosen.clone(), window, cx);
                    }))
                })
                .child(
                    canvas(|_, _, _| (), move |b, _, window, _| {
                        let (w, h) = (f32::from(b.size.width) as f64, f32::from(b.size.height) as f64);
                        let k = (w / drawn.wide).min(h / drawn.tall).min(1.2);
                        let corner = b.origin + point(px(((w - drawn.wide * k) / 2.) as f32), px(((h - drawn.tall * k) / 2.) as f32));
                        paint_ink(&drawn.ink, corner, k, ink, window);
                    })
                    .absolute()
                    .top(px(10.))
                    .bottom(px(10.))
                    .left(px(40.))
                    .right(px(40.)),
                )
                .child(div().absolute().top_0().bottom_0().right(px(8.)).flex().items_center().child({
                    let (icon, words) = if gone { ("icons/arrow-back-up.svg", t("Put Back")) } else { ("icons/trash.svg", t("Delete")) };
                    card_button("sign-out", icon, words, false, true, theme).id(("sign-out", n)).on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        cx.stop_propagation();
                        this.turn_out(turned.clone(), cx);
                    }))
                }))
        });
        let list = div().id("sign-rows").w_full().max_h(px(ROW * 4.5)).overflow_y_scroll().track_scroll(&self.rows).child(v_flex().w_full().children(rows));
        let new = h_flex()
            .id("sign-new")
            .h(px(30.))
            .w_full()
            .px(px(10.))
            .gap(px(8.))
            .rounded(px(7.))
            .cursor_pointer()
            .lights("sign-new", wash)
            .child(gpui_component::Icon::default().path("icons/plus.svg").with_size(px(14.)).text_color(theme.muted_foreground))
            .child(t("New Signature"))
            .on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.make(cx);
            }));
        v_flex().w(px(LIST)).p(px(5.)).gap(px(5.)).child(list).child(div().h(px(1.)).mx(px(5.)).bg(theme.border)).child(new)
    }

    fn draw_sheet(&self, m: &Making, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let empty = m.ink.is_empty() && m.now.is_empty();
        let (ink, line) = (theme.popover_foreground.opacity(0.92), theme.foreground.opacity(0.16));
        let mut all = m.ink.clone();
        all.extend((!m.now.is_empty()).then(|| kept::stroke(&m.now, false)));
        // One off a picture has no place of its own on the sheet: it is as large as fits.
        let picture = m.way == Way::Picture;
        let (sheet, drawing, drawn) = (self.sheet.clone(), !m.now.is_empty() && m.pad.is_none(), cx.entity().downgrade());
        let canvas = canvas(
            move |b, _, _| sheet.set(b),
            move |b, _, window, _| {
                let y = b.top() + px((SHEET.1 * LINE).round());
                if !picture {
                    window.paint_quad(fill(Bounds::new(point(b.left() + px(24.), y), size(b.size.width - px(48.), px(1.))), line));
                }
                match Signature::of(all.clone()).filter(|_| picture) {
                    Some(one) => {
                        let k = ((SHEET.0 - 64.) as f64 / one.wide).min((SHEET.1 - 40.) as f64 / one.tall);
                        let corner = b.origin + point(px((SHEET.0 - (one.wide * k) as f32) / 2.), px((SHEET.1 - (one.tall * k) as f32) / 2.));
                        paint_ink(&one.ink, corner, k, ink, window);
                    }
                    None => paint_ink(&all, b.origin, 1., ink, window),
                }
                if drawing {
                    // Heard wherever the pointer goes with its button down.
                    let on = drawn.clone();
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            let _ = on.update(cx, |this, cx| {
                                let at = this.on_sheet(e.position);
                                if e.pressed_button == Some(MouseButton::Left) { this.dot(at, Instant::now()) } else { this.lift() }
                                cx.notify();
                            });
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            let _ = drawn.update(cx, |this, cx| {
                                this.lift();
                                cx.notify();
                            });
                        }
                    });
                }
            },
        )
        .absolute()
        .inset_0();
        let held = m.pad.is_some();
        // What is to be done where nothing is drawn yet: a press, or a word where the pointer cannot make one.
        let ask = match m.way {
            Way::Trackpad if held => Some(div().absolute().bottom(px(12.)).left_0().right_0().text_center().text_size(px(12.)).text_color(theme.muted_foreground).child(t("Press any key when you are done.")).into_any_element()),
            Way::Trackpad if empty => Some(choice_pill("sign-pad", "icons/trackpad.svg", t("Begin"), Press::Quiet, false, theme).on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.take_way(Way::Trackpad, window, cx);
            })).into_any_element()),
            Way::Picture if empty && !m.busy => Some(choice_pill("sign-picture", "icons/photo.svg", t("Choose Picture…"), Press::Quiet, false, theme).on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.take_way(Way::Picture, window, cx);
            })).into_any_element()),
            _ => None,
        };
        let pointer = m.way == Way::Pointer;
        let sheet = div()
            .id("sign-sheet")
            .relative()
            .w(px(SHEET.0))
            .h(px(SHEET.1))
            .rounded(px(8.))
            .bg(gpui_component::input::ground(theme))
            .border_1()
            .border_color(theme.primary.opacity(crate::widgets::chosen("sign-held", held)))
            .child(canvas)
            .when(pointer, |d| d.pointer(Cursor::Draw))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if this.making.as_ref().is_some_and(|m| m.way == Way::Pointer) {
                    this.dot(this.on_sheet(e.position), Instant::now());
                    cx.notify();
                }
            }))
            // Let go before a frame was drawn between: nothing follows the pointer yet.
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.lift();
                cx.notify();
            }))
            .children(m.why.clone().map(|why| div().absolute().top(px(18.)).left(px(24.)).right(px(24.)).text_center().text_size(px(12.)).text_color(theme.danger).child(why)))
            .children(ask.map(|ask| if held { ask } else { div().absolute().inset_0().flex().items_center().justify_center().child(ask).into_any_element() }));
        let ways = WAYS.iter().filter(|w| w.0 != Way::Trackpad || cfg!(target_os = "macos")).map(|w| (w.1, w.2, SharedString::from(t(w.3)))).collect();
        let now = WAYS.iter().find(|w| w.0 == m.way).map_or("pointer", |w| w.1);
        let ways = self.motion.segmented("sign-way", ways, now, true, Rc::new(|this: &mut Self, key, window, cx| {
            swallow_click(window, cx);
            if let Some(way) = WAYS.iter().find(|w| w.1 == key) {
                this.take_way(way.0, window, cx);
            }
        }), cx);
        v_flex()
            .p(px(12.))
            .gap(px(10.))
            .child(ways)
            .child(sheet)
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(small_pill("sign-clear", "icons/eraser.svg", t("Clear"), Press::Quiet, empty, theme).when(!empty, |d| d.on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.clear(cx);
                    }))))
                    .child(div().flex_1())
                    .child(small_pill("sign-cancel", "icons/close.svg", t("Cancel"), Press::Quiet, false, theme).on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.cancel(window, cx);
                    })))
                    .child(small_pill("sign-done", "icons/check.svg", t("Done"), Press::Primary, empty, theme).when(!empty, |d| d.on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.done(window, cx);
                    })))),
            )
    }
}

impl Render for Signer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let Some(out) = &self.out else { return div().into_any_element() };
        let body = match &self.making {
            Some(m) => self.draw_sheet(m, &theme, cx),
            None => self.draw_list(&theme, cx),
        };
        let card = body.id("sign-card").track_focus(&self.focus).on_action(cx.listener(|this, _: &crate::office_ui::PutAway, window, cx| this.put_away(window, cx))).on_key_down(cx.listener(Self::key));
        out.draw(card, &theme, cx.listener(|this, _, window, cx| this.close(window, cx)))
    }
}

impl Reader {
    /// The signatures' card under its tool, out or away.
    pub(crate) fn sign_card(&mut self, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.put_down(window, cx);
        if self.refuse(cx) {
            return;
        }
        self.marking.hand = None;
        self.signer.update(cx, |s, cx| s.turn(under, window, cx));
        cx.notify();
    }

    /// A signature put on the page in the middle of what is looked at, upright as it is read, and chosen.
    pub(super) fn sign(&mut self, one: &Signature, cx: &mut Context<Self>) {
        let view = self.roll.0.view.get();
        let Some((page, leaf, middle)) = self.spot(view.center()) else { return };
        let paper = self.paper(page);
        let turn = self.upright(page);
        let (right, down) = super::hand::ways(turn);
        let (w, h) = if turn % 2 == 1 { (paper[3] - paper[1], paper[2] - paper[0]) } else { (paper[2] - paper[0], paper[3] - paper[1]) };
        // About as large as one is written on a page of this size.
        let k = (w * 0.27 / one.wide).min(h * 0.12 / one.tall);
        let to = |p: &Spot| {
            let (x, y) = ((p[0] - one.wide / 2.) * k, (p[1] - one.tall / 2.) * k);
            [middle[0] + right[0] * x + down[0] * y, middle[1] + right[1] * x + down[1] * y]
        };
        let mut mark = Mark { strokes: Arc::new(one.ink.iter().map(|l| l.iter().map(to).collect()).collect()), ink: Some(Kit::now().sign), wide: 0., turn, ..Mark::new(self.marking.name(), Kind::Sign) };
        mark.bound();
        self.beside_others(leaf, &mut mark);
        super::hand::onto_paper(&mut mark, paper);
        self.sel = None;
        self.put_mark(leaf, mark, true, None, cx);
        cx.notify();
    }
}
