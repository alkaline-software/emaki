//! The show: the slides on a screen of their own, with their builds and
//! their transitions, and beside it, where there is a second screen or it
//! is asked for, what the speaker sees: the slide, the one after, the
//! notes and the time.
//!
//! Where the show is, what a press does and how far a build has come are
//! DeckCraft's (`deckcraft_anim`), and so is each picture. One `Show` is
//! behind both windows, so they cannot differ. Its pictures are drawn off
//! the main thread, the newest asked for alone, and the slide after the
//! one showing is drawn before it is asked for.
//!
//! The keys are PowerPoint's. That a screen is covered on a Mac by the
//! window's simple full screen, and which of two screens the audience
//! gets, are as ElyShow has them (Ely Office, MIT, `docs/attribution.md`).

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use deckcraft_anim::{morph_frame, transition_layers, LinkJump, ShowAction, ShowState, Source, Timeline};
use deckcraft_engine::geom::{Point as At2, Vec2};
use deckcraft_render::{ParaState, PlacedLink, RenderOpts, ShapeState};

use super::*;
use crate::widgets::{choice_pill, swallow_click, Press};

/// The key context of a show's windows.
const SHOW_CONTEXT: &str = "DeckShow";
/// How long the pointer rests before it goes.
const REST: Duration = Duration::from_millis(2500);
/// As many digits as a slide's number has.
const DIGITS: usize = 5;
const KEPT: usize = 8;

actions!(deck_show, [EndShow]);

/// Escape is bound here since the window's own binding of it is for the
/// window's view alone.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", EndShow, Some(SHOW_CONTEXT))]);
}

/// The window a show is in now, for a script's picture of it.
static WINDOW: std::sync::Mutex<Option<AnyWindowHandle>> = std::sync::Mutex::new(None);

pub fn window() -> Option<AnyWindowHandle> {
    *WINDOW.lock().unwrap_or_else(|p| p.into_inner())
}

/// What a key does in a show.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Next,
    Back,
    First,
    Last,
    Digit(char),
    /// To the slide of a number, counted from one.
    To(usize),
    Black,
    White,
    End,
}

fn step(key: &Keystroke, typed: &str) -> Option<Step> {
    let m = &key.modifiers;
    if m.platform || m.control || m.alt || m.function {
        return None;
    }
    Some(match key.key.as_str() {
        "right" | "down" | "space" | "pagedown" | "n" => Step::Next,
        "enter" if typed.is_empty() => Step::Next,
        "enter" => Step::To(typed.parse().ok()?),
        "left" | "up" | "pageup" | "backspace" | "p" => Step::Back,
        "home" => Step::First,
        "end" => Step::Last,
        "b" | "." => Step::Black,
        "w" | "," => Step::White,
        "escape" | "-" => Step::End,
        d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => Step::Digit(d.chars().next()?),
        _ => return None,
    })
}

/// `m:ss`, and with the hours past the first.
fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h == 0 { format!("{m}:{s:02}") } else { format!("{h}:{m:02}:{s:02}") }
}

/// A picture of the show: a slide at a step, and how far into it.
#[derive(Clone, Debug, PartialEq)]
enum Frame {
    /// `None`: the step has not begun, or everything before it is done.
    Slide { slide: usize, step: usize, t: Option<f64> },
    /// Between two slides whose shapes become one another.
    Morph { from: usize, to: usize, p: f64 },
}

struct Turn {
    old: Option<Arc<RenderImage>>,
    from: Option<usize>,
    kind: String,
    option: String,
    long: f64,
    /// When it began, which is once the new slide is drawn.
    at: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq)]
enum Blank {
    Black,
    White,
}

pub struct Show {
    deck: Arc<Presentation>,
    state: ShowState,
    timeline: (usize, Rc<Timeline>),
    began: Instant,
    slide_at: Instant,
    step_at: Instant,
    step_end: Instant,
    turn: Option<Turn>,
    /// Pictures drawn, the last used at the end; and the one on the screen.
    kept: Vec<(Frame, u32, Arc<RenderImage>)>,
    on: Option<Arc<RenderImage>>,
    busy: bool,
    running: bool,
    /// How wide the slide is drawn, in pixels.
    wide: u32,
    blank: Option<Blank>,
    typed: String,
    links: (usize, Rc<Vec<PlacedLink>>),
    last_seen: Option<usize>,
    moved: Instant,
    windows: Vec<AnyWindowHandle>,
    owner: WeakEntity<DeckPane>,
    notes_scroll: ScrollHandle,
}

impl Show {
    fn new(deck: Arc<Presentation>, at: Option<usize>, owner: WeakEntity<DeckPane>, cx: &mut Context<Self>) -> Self {
        let now = Instant::now();
        let state = at.map_or_else(|| ShowState::new(&deck), |n| ShowState::start_at(&deck, n));
        // The time goes on, and a slide with a time of its own is turned.
        cx.spawn(async move |this, cx| {
            let mut drawn = (0, false);
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let gone = this.update(cx, |this: &mut Show, cx| {
                    this.tick(cx);
                    // What it does draws itself; past that only the clock's second and a pointer come to rest are news.
                    let now = (this.began.elapsed().as_secs(), this.moved.elapsed() > REST);
                    if std::mem::replace(&mut drawn, now) != now {
                        cx.notify();
                    }
                });
                if gone.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.on_release(|this, cx| {
            for (_, _, image) in this.kept.drain(..) {
                cx.drop_image(image, None);
            }
        })
        .detach();
        let mut me = Show {
            timeline: (state.slide, Rc::new(ShowState::timeline(&deck, state.slide))),
            deck,
            state,
            began: now,
            slide_at: now,
            step_at: now,
            step_end: now,
            turn: None,
            kept: Vec::new(),
            on: None,
            busy: false,
            running: false,
            wide: 0,
            blank: None,
            typed: String::new(),
            links: (usize::MAX, Rc::new(Vec::new())),
            last_seen: None,
            moved: now,
            windows: Vec::new(),
            owner,
            notes_scroll: ScrollHandle::new(),
        };
        me.run(cx);
        me
    }

    fn timeline(&mut self) -> Rc<Timeline> {
        if self.timeline.0 != self.state.slide {
            self.timeline = (self.state.slide, Rc::new(ShowState::timeline(&self.deck, self.state.slide)));
        }
        self.timeline.1.clone()
    }

    // -- what is done ---------------------------------------------------------------

    fn act(&mut self, action: ShowAction, cx: &mut Context<Self>) {
        let now = Instant::now();
        match action {
            ShowAction::PlayStep(_) => self.step_at = now,
            ShowAction::FinishStep(_) | ShowAction::StepBack(_) => self.step_end = now,
            ShowAction::Slide(n) => {
                let from = self.timeline.0;
                if from != n {
                    self.last_seen = Some(from);
                }
                let turn = self.deck.slides.get(n).and_then(|s| s.transition.as_ref()).filter(|t| t.kind != "none" && t.duration_ms > 0 && from != n && !self.deck.show.without_animation);
                self.turn = turn.map(|t| Turn { old: self.on.clone(), from: Some(from), kind: t.kind.clone(), option: t.option.clone(), long: t.duration_ms as f64 / 1000., at: None });
                (self.slide_at, self.step_at, self.step_end) = (now, now, now);
                self.notes_scroll.set_offset(Point::default());
                self.timeline();
            }
            ShowAction::Exit => return self.end(cx),
            ShowAction::End | ShowAction::None => {}
        }
        self.run(cx);
        cx.notify();
    }

    fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(step) = step(&e.keystroke, &self.typed) else { return };
        cx.stop_propagation();
        self.take(step, cx);
    }

    fn take(&mut self, step: Step, cx: &mut Context<Self>) {
        let deck = self.deck.clone();
        let typed = std::mem::take(&mut self.typed);
        // Anything that turns a slide shows it.
        if matches!(step, Step::Next | Step::Back | Step::First | Step::Last | Step::To(_)) {
            self.blank = None;
        }
        let action = match step {
            Step::Next => self.state.next(&deck),
            Step::Back => self.state.prev(&deck),
            Step::First => self.state.goto(&deck, deckcraft_anim::show_order(&deck).first().copied().unwrap_or(0)),
            Step::Last => self.state.goto(&deck, deckcraft_anim::show_order(&deck).last().copied().unwrap_or(0)),
            Step::To(n) => self.state.goto(&deck, n.clamp(1, deck.slides.len().max(1)) - 1),
            Step::Digit(d) => {
                self.typed = typed;
                if self.typed.len() < DIGITS {
                    self.typed.push(d);
                }
                ShowAction::None
            }
            Step::Black => {
                self.blank = (self.blank != Some(Blank::Black)).then_some(Blank::Black);
                ShowAction::None
            }
            Step::White => {
                self.blank = (self.blank != Some(Blank::White)).then_some(Blank::White);
                ShowAction::None
            }
            Step::End => return self.end(cx),
        };
        self.act(action, cx);
    }

    /// A press on the slide: a link followed, or the next step.
    fn press(&mut self, at: Option<At2>, cx: &mut Context<Self>) {
        if self.blank.take().is_some() {
            return cx.notify();
        }
        let link = at.and_then(|p| self.link_at(p)).map(|l| l.action.clone());
        if let Some(action) = link {
            let (deck, last) = (self.deck.clone(), self.last_seen);
            match self.state.follow(&deck, &action, last) {
                LinkJump::Show(a) => self.act(a, cx),
                LinkJump::Open(url) => cx.open_url(&url),
                LinkJump::Exit => self.end(cx),
                LinkJump::None => {}
            }
            return;
        }
        self.take(Step::Next, cx);
    }

    fn link_at(&mut self, p: At2) -> Option<deckcraft_model::text::Hyperlink> {
        if self.state.ended {
            return None;
        }
        if self.links.0 != self.state.slide {
            self.links = (self.state.slide, Rc::new(deckcraft_render::place_slide(&self.deck, self.state.slide).links));
        }
        self.links.1.iter().rev().find(|l| l.rect.contains(p)).map(|l| l.link.clone())
    }

    fn end(&mut self, cx: &mut Context<Self>) {
        let windows = std::mem::take(&mut self.windows);
        *WINDOW.lock().unwrap_or_else(|p| p.into_inner()) = None;
        let (owner, at) = (self.owner.clone(), self.state.slide);
        cx.defer(move |cx| {
            for w in windows {
                let _ = w.update(cx, |_, window, _| window.remove_window());
            }
            // Back to the slide the show was left at.
            let _ = owner.update(cx, |pane, cx| {
                pane.show = None;
                pane.go(at, cx);
            });
        });
    }

    // -- the clock --------------------------------------------------------------------

    fn turning(&self) -> bool {
        self.turn.is_some()
    }

    fn moves(&self) -> bool {
        self.state.playing || self.turning()
    }

    /// A step that is over, a turn that is over, a slide whose time is up.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.turn.as_ref().is_some_and(|t| t.at.is_some_and(|at| at.elapsed().as_secs_f64() >= t.long)) {
            self.turn = None;
            self.slide_at = Instant::now();
            self.step_at = self.slide_at;
            cx.notify();
        }
        if self.turning() || self.state.ended {
            return;
        }
        let (deck, line) = (self.deck.clone(), self.timeline());
        if self.state.playing {
            if self.step_at.elapsed().as_secs_f64() >= line.step_duration(self.state.step) {
                let done = self.state.step_done(&deck);
                self.act(done, cx);
            }
            return;
        }
        let idle = self.step_end.max(self.slide_at).elapsed().as_secs_f64();
        let due = self.state.step < line.steps() && line.step_is_auto(self.state.step) && self.state.step > 0;
        if due || (self.blank.is_none() && self.state.auto_advance_due(&deck, idle)) {
            let next = self.state.next(&deck);
            self.act(next, cx);
        }
    }

    /// The picture for this moment asked for, and while something moves,
    /// the next after it, a screen's frame at a time.
    fn run(&mut self, cx: &mut Context<Self>) {
        self.draw(cx);
        if self.running || !self.moves() {
            return;
        }
        self.running = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(8)).await;
            let on = this.update(cx, |this, cx| {
                this.tick(cx);
                this.draw(cx);
                cx.notify();
                this.running = this.moves();
                this.running
            });
            if !on.unwrap_or(false) {
                break;
            }
        })
        .detach();
    }

    /// What is to be on the screen now.
    fn frame(&self) -> Frame {
        if let Some(Turn { kind, from: Some(from), at: Some(at), long, .. }) = &self.turn {
            if kind == "morph" {
                return Frame::Morph { from: *from, to: self.state.slide, p: (at.elapsed().as_secs_f64() / long).clamp(0., 1.) };
            }
        }
        let t = (self.state.playing && !self.turning()).then(|| self.step_at.elapsed().as_secs_f64());
        Frame::Slide { slide: self.state.slide, step: self.state.step, t }
    }

    fn kept(&self, frame: &Frame) -> Option<Arc<RenderImage>> {
        self.kept.iter().find(|(f, wide, _)| f == frame && *wide == self.wide).map(|(.., i)| i.clone())
    }

    fn draw(&mut self, cx: &mut Context<Self>) {
        if self.wide == 0 || self.state.ended {
            return;
        }
        let now = self.frame();
        let moving = matches!(now, Frame::Morph { .. } | Frame::Slide { t: Some(_), .. });
        if let Some(image) = self.kept(&now).filter(|_| !moving) {
            self.put(image);
            // Nothing is waited for: what comes after is drawn.
            let (slide, step) = (self.state.slide, self.state.step);
            let order = deckcraft_anim::show_order(&self.deck);
            let after = order.iter().position(|n| *n == slide).and_then(|k| order.get(k + 1)).copied();
            let ahead = [(step < self.timeline.1.steps()).then_some((slide, step + 1)), after.map(|n| (n, 0))];
            let next = ahead.into_iter().flatten().map(|(slide, step)| Frame::Slide { slide, step, t: None }).find(|f| self.kept(f).is_none());
            if let Some(next) = next {
                self.ask(next, cx);
            }
            return;
        }
        self.ask(now, cx);
    }

    fn put(&mut self, image: Arc<RenderImage>) {
        self.on = Some(image);
        if let Some(t) = self.turn.as_mut().filter(|t| t.at.is_none()) {
            t.at = Some(Instant::now());
        }
    }

    fn ask(&mut self, frame: Frame, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let (deck, wide, what) = (self.deck.clone(), self.wide, frame.clone());
        let task = cx.background_executor().spawn(async move { std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| picture(&deck, &what, wide))).unwrap_or(None) });
        cx.spawn(async move |this, cx| {
            let image = task.await;
            let _ = this.update(cx, |this: &mut Show, cx| {
                this.busy = false;
                let Some(image) = image else { return };
                // A frame of something that is over is not shown.
                let still = match (&frame, this.frame()) {
                    (Frame::Slide { slide, step, t: Some(_) }, Frame::Slide { slide: s, step: n, t: Some(_) }) => *slide == s && *step == n,
                    (Frame::Morph { to, .. }, Frame::Morph { to: n, .. }) => *to == n,
                    (a, b) => *a == b,
                };
                this.kept.push((frame, wide, image.clone()));
                while this.kept.len() > KEPT {
                    // What is on the screen, or going from it, stays.
                    let old = this.turn.as_ref().and_then(|t| t.old.clone());
                    let on = this.on.clone();
                    let held = |i: &Arc<RenderImage>| [&old, &on].into_iter().flatten().any(|x| Arc::ptr_eq(x, i));
                    let Some(at) = this.kept.iter().position(|(.., i)| !held(i)) else { break };
                    let (.., gone) = this.kept.remove(at);
                    cx.drop_image(gone, None);
                }
                if still {
                    this.put(image);
                    this.run(cx);
                }
                this.draw(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

/// Where a build has brought a shape, as the renderer takes it.
fn shape_state(line: &Timeline, id: ShapeId, step: usize, t: f64) -> ShapeState {
    let a = line.state(id, None, step, t);
    ShapeState {
        visible: a.visible,
        opacity: a.opacity,
        offset: Vec2::new(a.offset_x, a.offset_y),
        scale: (a.scale_x, a.scale_y),
        rotate: a.rotate,
        clip: a.clip,
        tint: a.tint,
        paras: line
            .paragraph_targets(id)
            .into_iter()
            .map(|p| {
                let a = line.state(id, Some(p), step, t);
                (p, ParaState { visible: a.visible, opacity: a.opacity, offset: Vec2::new(a.offset_x, a.offset_y) })
            })
            .collect(),
    }
}

fn picture(deck: &Presentation, frame: &Frame, wide: u32) -> Option<Arc<RenderImage>> {
    let scale = wide as f64 / deck.slide_size.width.max(1.);
    let size = Some((wide, (deck.slide_size.height * scale).round().max(1.) as u32));
    let threads = draw::threads();
    let shot = match frame {
        Frame::Slide { slide, step, t } => {
            let line = if deck.show.without_animation { Timeline::default() } else { ShowState::timeline(deck, *slide) };
            let (step, t) = (*step, t.unwrap_or(0.));
            let state = move |id: ShapeId| shape_state(&line, id, step, t);
            deckcraft_render::render_slide(deck, *slide, &RenderOpts { scale, size, threads, state: Some(&state), ..Default::default() })
        }
        Frame::Morph { from, to, p } => {
            let line = ShowState::timeline(deck, *to);
            let hidden = |id: ShapeId| {
                let s = shape_state(&line, id, 0, 0.);
                !s.visible || s.opacity <= 0.
            };
            let m = morph_frame(deck, deck.slides.get(*from)?, deck.slides.get(*to)?, *p, &hidden);
            let state = |id: ShapeId| ShapeState { opacity: m.opacity_of(id), ..Default::default() };
            let text: Vec<_> = m.text.iter().map(|x| deckcraft_render::TextMorph { old: x.old, new: x.new, from: x.from, to: x.to, chars: x.chars, t: m.mix }).collect();
            let paths: Vec<_> = m.paths.iter().map(|x| deckcraft_render::PathMorph { id: x.id, from: x.from.clone(), from_box: x.from_box, to_box: x.to_box, t: m.mix }).collect();
            deckcraft_render::render_blend(deck, *from, *to, m.mix, &m.shapes, &text, &paths, &RenderOpts { scale, size, threads, state: Some(&state), ..Default::default() })
        }
    };
    draw::image(shot)
}

/// The slide as it is on the screen now, in a box it fills: one picture,
/// or the two a turn is between, cut and moved as it has them. A turn in
/// perspective is drawn flat, each of its faces by the box around it.
fn slide(show: &Show, w: f32, h: f32) -> Div {
    let whole = |i: &Arc<RenderImage>| img(ImageSource::Render(i.clone())).absolute().inset_0().size_full();
    let body = div().relative().w(px(w)).h(px(h)).overflow_hidden().bg(black());
    let turn = show.turn.as_ref().filter(|t| t.kind != "morph");
    let Some(turn) = turn else { return body.children(show.on.as_ref().map(whole)) };
    let Some(at) = turn.at else { return body.children(turn.old.as_ref().map(whole)) };
    let p = (at.elapsed().as_secs_f64() / turn.long.max(0.01)).clamp(0., 1.);
    body.children(transition_layers(&turn.kind, &turn.option, p).into_iter().filter_map(|l| {
        let span = |list: &[[f64; 2]; 4], axis: usize| (list.iter().map(|q| q[axis]).fold(f64::MAX, f64::min) as f32, list.iter().map(|q| q[axis]).fold(f64::MIN, f64::max) as f32);
        let ((x0, x1), (y0, y1)) = (span(&l.quad, 0), span(&l.quad, 1));
        let ((u0, u1), (v0, v1)) = (span(&l.uv, 0), span(&l.uv, 1));
        let (bw, bh) = ((x1 - x0) * w, (y1 - y0) * h);
        if !(bw > 0. && bh > 0.) {
            return None;
        }
        let at = div().absolute().left(px(x0 * w)).top(px(y0 * h)).w(px(bw)).h(px(bh)).overflow_hidden().opacity(l.alpha.clamp(0., 1.) as f32);
        let image = match l.source {
            Source::Old => turn.old.clone(),
            Source::New => show.on.clone(),
            Source::Black => return Some(at.bg(black())),
            Source::White => return Some(at.bg(white())),
        };
        let Some(image) = image else { return Some(at.bg(black())) };
        let (iw, ih) = (bw / (u1 - u0).max(0.0001), bh / (v1 - v0).max(0.0001));
        Some(at.child(img(ImageSource::Render(image)).absolute().left(px(-u0 * iw)).top(px(-v0 * ih)).w(px(iw)).h(px(ih))))
    }))
}

/// What the audience sees, or the speaker.
struct Screen {
    show: Entity<Show>,
    speaker: bool,
    focus: FocusHandle,
    _sub: Subscription,
}

impl Screen {
    fn new(show: Entity<Show>, speaker: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let _sub = cx.observe(&show, |_, _, cx| cx.notify());
        Screen { show, speaker, focus, _sub }
    }

    fn size(&self, (w, h): (f32, f32), cx: &App) -> (f32, f32) {
        let s = self.show.read(cx).deck.slide_size;
        let by = (w / s.width.max(1.) as f32).min(h / s.height.max(1.) as f32).max(0.01);
        (s.width as f32 * by, s.height as f32 * by)
    }

    fn audience(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let room = window.viewport_size();
        let (w, h) = self.size((f32::from(room.width), f32::from(room.height)), cx);
        let wide = (w * window.scale_factor()).round() as u32;
        self.show.update(cx, |s, cx| {
            if s.wide != wide {
                s.wide = wide;
                s.run(cx);
            }
        });
        let show = self.show.read(cx);
        let (left, top) = ((f32::from(room.width) - w) / 2., (f32::from(room.height) - h) / 2.);
        let per = show.deck.slide_size.width / w.max(1.) as f64;
        let on = move |p: Point<Pixels>| At2::new((f32::from(p.x) - left) as f64 * per, (f32::from(p.y) - top) as f64 * per);
        if show.moved.elapsed() > REST && window.is_window_active() {
            crate::sys::rest_pointer();
        }
        let body = if show.state.ended {
            div().size_full().flex().justify_center().pt(px(42.)).text_size(px(15.)).text_color(white().opacity(0.6)).child(t("End of the show"))
        } else {
            div().size_full().flex().items_center().justify_center().child(slide(show, w, h))
        };
        let cover = show.blank.map(|b| div().absolute().inset_0().bg(if b == Blank::Black { black() } else { white() }));
        let typed = (!show.typed.is_empty()).then(|| div().absolute().right(px(28.)).bottom(px(24.)).px(px(14.)).py(px(7.)).rounded(px(10.)).bg(black().opacity(0.6)).text_color(white()).text_size(px(20.)).child(show.typed.clone()));
        div()
            .size_full()
            .bg(black())
            .relative()
            .on_mouse_move(cx.listener(|this, _, _, cx| this.show.update(cx, |s, _| s.moved = Instant::now())))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                let at = on(e.position);
                this.show.update(cx, |s, cx| s.press(Some(at), cx))
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| this.show.update(cx, |s, cx| s.take(Step::Back, cx))))
            .child(body)
            .children(cover)
            .children(typed)
    }

    fn speaker(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let room = window.viewport_size();
        let (rw, rh) = (f32::from(room.width), f32::from(room.height));
        const PAD: f32 = 20.;
        const BAR: f32 = 52.;
        let side = ((rw - PAD * 3.) * 0.34).max(180.);
        let (w, h) = self.size((rw - PAD * 3. - side, rh - BAR * 2. - PAD), cx);
        let (nw, nh) = self.size((side, rh * 0.36), cx);
        // With no audience's window the slide is drawn for this one.
        let wide = (w * window.scale_factor()).round() as u32;
        self.show.update(cx, |s, cx| {
            if s.windows.len() < 2 && s.wide != wide {
                s.wide = wide;
                s.run(cx);
            }
        });
        let show = self.show.read(cx);
        let deck = &show.deck;
        let order = deckcraft_anim::show_order(deck);
        let place = order.iter().position(|n| *n == show.state.slide);
        let after = place.and_then(|k| order.get(k + 1)).copied();
        let next = after.and_then(|n| show.kept(&Frame::Slide { slide: n, step: 0, t: None }));
        let notes = deck.slides.get(show.state.slide).map(|s| s.notes.text().replace('\u{b}', "\n")).unwrap_or_default();
        let where_ = tf("Slide {n} of {total}", &[("n", &(show.state.slide + 1)), ("total", &deck.slides.len())]);
        let typed = if show.typed.is_empty() { where_ } else { format!("{where_} → {}", show.typed) };
        let time = chrono::Local::now().format("%H:%M").to_string();
        let press = |step: Step| {
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                swallow_click(window, cx);
                let step = step.clone();
                this.show.update(cx, |s, cx| s.take(step, cx));
            })
        };
        let blank = show.blank;
        let bar = h_flex()
            .h(px(BAR))
            .px(px(PAD))
            .gap(px(8.))
            .child(choice_pill("show-back", "icons/arrow-left.svg", t("Previous"), Press::Quiet, false, &theme).on_click(press(Step::Back)))
            .child(choice_pill("show-next", "icons/arrow-right.svg", t("Next"), Press::Primary, false, &theme).on_click(press(Step::Next)))
            .child(choice_pill("show-black", "icons/moon.svg", t("Black Screen"), Press::Quiet, false, &theme).on_click(press(Step::Black)))
            .child(div().flex_1())
            .child(choice_pill("show-end", "icons/close.svg", t("End Show"), Press::Quiet, false, &theme).on_click(press(Step::End)));
        let head = h_flex()
            .h(px(BAR))
            .px(px(PAD))
            .gap(px(18.))
            .when(cfg!(target_os = "macos"), |d| d.pl(px(84.)))
            .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(clock(show.began.elapsed().as_secs())))
            .child(div().text_size(px(13.)).text_color(theme.muted_foreground).child(typed))
            .child(div().flex_1())
            .child(div().text_size(px(13.)).text_color(theme.muted_foreground).child(time));
        let edge = |d: Div| d.border_1().border_color(theme.border);
        let now = edge(div()).child(if show.state.ended {
            div().w(px(w)).h(px(h)).bg(black()).flex().items_center().justify_center().text_color(white().opacity(0.6)).text_size(px(14.)).child(t("End of the show"))
        } else {
            slide(show, w, h).when_some(blank, |d, b| d.child(div().absolute().inset_0().bg(if b == Blank::Black { black() } else { white() })))
        });
        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(head)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .px(px(PAD))
                    .gap(px(PAD))
                    .child(now)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .gap(px(14.))
                            .child(edge(div()).flex_shrink_0().w(px(nw)).h(px(nh)).bg(theme.muted).children(next.map(|i| img(ImageSource::Render(i)).size_full())))
                            .child(div().id("show-notes").flex_1().min_h_0().overflow_y_scroll().track_scroll(&show.notes_scroll).text_size(px(17.)).line_height(px(26.)).child(notes)),
                    ),
            )
            .child(bar)
    }
}

impl Render for Screen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::drawing(window, cx);
        let body = if self.speaker { self.speaker(window, cx) } else { self.audience(window, cx) };
        div()
            .id("deck-show")
            .key_context(SHOW_CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .on_action(cx.listener(|this, _: &EndShow, _, cx| {
                // A number half typed is let go first.
                this.show.update(cx, |s, cx| if s.typed.is_empty() { s.take(Step::End, cx) } else { s.typed.clear(); cx.notify() })
            }))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| this.show.update(cx, |s, cx| s.key(e, cx))))
            .child(body)
    }
}

impl DeckPane {
    /// The show begun: from the first slide or the one showing, with the
    /// speaker's window when there is a second screen for the audience, or
    /// alone on this one when it is asked for (`speaker`).
    pub(super) fn present(&mut self, here: bool, speaker: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.show.is_some() {
            return;
        }
        let Some(deck) = self.deck().cloned().filter(|d| !d.slides.is_empty()) else { return };
        self.close_picker(window, cx);
        self.settle_composing();
        let at = here.then_some(self.slide());
        let owner = cx.entity().downgrade();
        let show = cx.new(|cx| Show::new(deck, at, owner, cx));
        self.show = Some(show.clone());

        // For a script, a window like any other, so no screen is covered.
        let small = crate::env("SHOW_WINDOW").is_some();
        let own = window.display(cx);
        let other = cx.displays().into_iter().find(|d| own.as_ref().is_some_and(|o| o.id() != d.id())).filter(|_| !small);
        let mut plan = Vec::new();
        match &other {
            Some(other) => plan.extend([(true, own.clone()), (false, Some(other.clone()))]),
            None => plan.push((speaker, own.clone())),
        }
        for (speaker, display) in plan {
            let cover = !speaker && !small;
            let area = display.as_ref().map(|d| d.bounds()).unwrap_or_default();
            let bounds = if cover { area } else { Bounds::centered(display.as_ref().map(|d| d.id()), size(px(1120.), px(700.)), cx) };
            let mac = cfg!(target_os = "macos");
            let options = WindowOptions {
                window_bounds: Some(if cover && !mac { WindowBounds::Fullscreen(bounds) } else { WindowBounds::Windowed(bounds) }),
                display_id: display.as_ref().map(|d| d.id()),
                titlebar: (!cover).then(|| TitlebarOptions { title: Some(t("Slide Show").into()), appears_transparent: mac, traffic_light_position: None }),
                app_id: Some(crate::app().into()),
                ..Default::default()
            };
            let its = show.clone();
            let opened = cx.open_window_sync(options, move |window, cx| {
                if small {
                    // Over the main window, which a script keeps over all
                    // others: a window that is covered is not drawn.
                    crate::sys::keep_on_top(window);
                }
                let ending = its.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    let _ = ending.update(cx, |s, cx| s.end(cx));
                    true
                });
                cx.new(|cx| Screen::new(its, speaker, window, cx))
            });
            match opened {
                Ok(handle) => {
                    if cover && mac {
                        let _ = handle.update(cx, |_, window, _| window.toggle_simple_fullscreen());
                    }
                    *WINDOW.lock().unwrap_or_else(|p| p.into_inner()) = Some(handle.into());
                    show.update(cx, |s, _| s.windows.push(handle.into()));
                }
                Err(e) => cx.emit(DeckEvent::Said(tf("The show could not begin: {e}", &[("e", &e)]))),
            }
        }
        if show.read(cx).windows.is_empty() {
            self.show = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{clock, picture, step, Frame, Step};
    use deckcraft_anim::ShowState;
    use deckcraft_engine::Session;
    use gpui::Keystroke;
    use serde_json::json;

    #[test]
    fn the_keys_of_a_show() {
        let key = |k: &str| Keystroke::parse_with_os(k, crate::shortcuts::OS).unwrap();
        for (k, typed, want) in [
            ("right", "", Some(Step::Next)),
            ("down", "", Some(Step::Next)),
            ("space", "", Some(Step::Next)),
            ("pagedown", "", Some(Step::Next)),
            ("n", "", Some(Step::Next)),
            ("enter", "", Some(Step::Next)),
            ("enter", "12", Some(Step::To(12))),
            ("left", "", Some(Step::Back)),
            ("backspace", "", Some(Step::Back)),
            ("p", "", Some(Step::Back)),
            ("home", "", Some(Step::First)),
            ("end", "", Some(Step::Last)),
            ("7", "", Some(Step::Digit('7'))),
            ("b", "", Some(Step::Black)),
            (".", "", Some(Step::Black)),
            ("w", "", Some(Step::White)),
            ("escape", "", Some(Step::End)),
            ("cmd-right", "", None),
            ("x", "", None),
        ] {
            assert_eq!(step(&key(k), typed), want, "{k} after {typed:?}");
        }
    }

    #[test]
    fn the_time_is_said_with_hours_past_the_first() {
        assert_eq!(clock(65), "1:05");
        assert_eq!(clock(3661), "1:01:01");
    }

    #[test]
    fn a_build_is_drawn_step_by_step() {
        let mut s = Session::with_new();
        let id = s.execute("shape.insert", &json!({"preset": "rect", "rect": [0, 0, 960, 540]})).unwrap()["id"].as_u64().unwrap();
        s.execute("shape.fill", &json!({"color": "#FF0000"})).unwrap();
        s.execute("animation.add", &json!({"ids": [id], "effect": "appear", "class": "entrance"})).unwrap();
        let deck = s.doc().unwrap().doc.clone();
        assert_eq!(ShowState::steps(&deck, 0), 1);
        let middle = |step: usize| {
            let image = picture(&deck, &Frame::Slide { slide: 0, step, t: None }, 96).unwrap();
            let b = image.as_bytes(0).unwrap();
            let at = (27 * 96 + 48) * 4;
            [b[at], b[at + 1], b[at + 2]]
        };
        assert_eq!(middle(1), [0, 0, 255], "red, its blue first");
        assert_ne!(middle(0), middle(1));
    }
}
