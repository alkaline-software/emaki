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

use std::collections::HashSet;

use deckcraft_anim::{morph_frame, transition_layers, LinkJump, Sequence, ShowAction, ShowState, Source, Timeline, TriggerPlay};
use deckcraft_engine::geom::{Point as At2, Vec2};
use deckcraft_render::{ParaState, PlacedLink, RenderOpts, ShapeState};

use deckcraft_model::anim::AnimClass;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{Icon, Sizable as _};

use super::clips::{self, Played};
use super::*;
use crate::ink::{Drawing, Ink, Sheet};
use crate::media;
use crate::widgets::{choice_pill, swallow_click, Lights as _, Press};

mod captions;
mod hand;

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
    Captions,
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
        "j" => Step::Captions,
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
    Slide { slide: usize, step: usize, t: Option<f64>, pressed: Vec<(ShapeId, usize, f64)> },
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

/// What a show is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum For {
    #[default]
    Seeing,
    /// Each slide's time is taken, for a show that goes by itself.
    Timing,
    /// The same, and what is said over each slide.
    Recording,
}

/// What a show left: each slide by its place, how long it was up, and what was said over it.
pub struct Taken {
    pub slide: usize,
    pub ms: u32,
    pub voice: Option<std::path::PathBuf>,
}

/// A press on a shape that began something: which of its steps, and since when it goes.
struct Pressed {
    on: ShapeId,
    step: usize,
    since: Option<Instant>,
}

pub struct Show {
    what: For,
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
    /// The clips begun on this slide, or on one before and going on.
    clips: Vec<Played>,
    /// The animations of this slide that a clip has been told by.
    fired: HashSet<usize>,
    pressed: Vec<Pressed>,
    /// The sound a slide came with, and whether it goes on and on.
    sound: Option<(media::Clip, bool)>,
    /// The clip under the pointer.
    over: Option<ShapeId>,
    /// The thing under it that goes somewhere by that.
    hot: Option<ShapeId>,
    taken: Vec<Taken>,
    /// How long this slide was up before it was paused, and since when it is up again.
    up: (Duration, Option<Instant>),
    voice: Option<(media::Recorder, std::path::PathBuf)>,
    /// What is drawn over the slides (`show/hand.rs`).
    marks: hand::Marks,
    /// What is said, on the screen as it is said (`show/captions.rs`).
    captions: Option<captions::Captions>,
}

/// The link under a point, the topmost. A clip that says a press plays it is no link: the slide's own timing has what that press does.
fn under(links: &[deckcraft_render::PlacedLink], p: At2) -> Option<deckcraft_model::text::Hyperlink> {
    links.iter().rev().filter(|l| l.link.action != deckcraft_model::text::Action::PlayMedia).find(|l| l.rect.contains(p)).map(|l| l.link.clone())
}

impl Show {
    pub(super) fn new(deck: Arc<Presentation>, at: Option<usize>, what: For, owner: WeakEntity<DeckPane>, cx: &mut Context<Self>) -> Self {
        let now = Instant::now();
        let state = at.map_or_else(|| ShowState::new(&deck), |n| ShowState::start_at(&deck, n));
        // The time goes on, and a slide with a time of its own is turned.
        cx.spawn(async move |this, cx| {
            let mut drawn = (0, false);
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let gone = this.update(cx, |this: &mut Show, cx| {
                    this.tick(cx);
                    this.captions_rest(cx);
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
            what,
            timeline: (state.slide, Rc::new(timeline(&deck, state.slide))),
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
            clips: Vec::new(),
            fired: HashSet::new(),
            pressed: Vec::new(),
            sound: None,
            over: None,
            hot: None,
            taken: Vec::new(),
            up: (Duration::ZERO, Some(now)),
            voice: None,
            marks: Default::default(),
            captions: None,
        };
        // The person said once that they come with every show, and gave the microphone then.
        if what == For::Seeing && crate::hear::ready() && crate::kept().subtitles.is_some_and(|s| s.always) {
            me.captions_on(cx);
        }
        me.sounds();
        me.listen();
        me.run(cx);
        me
    }

    /// Drawn as wide as this, in pixels.
    pub(super) fn widen(&mut self, wide: u32, cx: &mut Context<Self>) {
        if self.wide != wide {
            self.wide = wide;
            self.run(cx);
        }
    }

    pub(super) fn is_drawn(&self) -> bool {
        self.on.is_some()
    }

    /// Nothing moves and nothing is about to.
    pub(super) fn at_rest(&self) -> bool {
        !self.moves()
    }

    pub(super) fn turn_to(&mut self, n: usize, cx: &mut Context<Self>) {
        let deck = self.deck.clone();
        let action = self.state.goto(&deck, n);
        self.act(action, cx);
    }

    fn timeline(&mut self) -> Rc<Timeline> {
        if self.timeline.0 != self.state.slide {
            self.timeline = (self.state.slide, Rc::new(timeline(&self.deck, self.state.slide)));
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
                if from != n {
                    self.leave(from);
                }
                self.timeline();
                self.clips.retain(|c| from != n && c.on && c.of.play_across_slides);
                self.fired.clear();
                self.pressed.clear();
                self.over = None;
                self.sounds();
                self.listen();
            }
            ShowAction::Exit => return self.end(cx),
            ShowAction::End => {
                self.leave(self.state.slide);
                self.clips.clear();
                self.sound = None;
                // Nothing is said over the end: what was taken is given.
                if self.what != For::Seeing {
                    return self.end(cx);
                }
            }
            ShowAction::None => {}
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
        // At a stand nobody turns the slides but its links and their own times.
        if deck.show.show_type == "kiosk" && !matches!(step, Step::End) {
            return;
        }
        if step == Step::Next && self.state.playing && self.clips_alone() {
            // A clip that plays is not waited for: the press is for what comes after it.
            let over = self.state.step_done(&deck);
            self.act(over, cx);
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
            Step::Captions => {
                self.captions_turn(cx);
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
            return self.follow(&action, cx);
        }
        if let Some(id) = at.and_then(|p| self.trigger_at(p)) {
            return self.pressed_on(id, cx);
        }
        self.take(Step::Next, cx);
    }

    /// Where a link, a press or the pointer over a thing goes.
    fn follow(&mut self, action: &deckcraft_model::text::Action, cx: &mut Context<Self>) {
        {
            if let deckcraft_model::text::Action::CustomShow { name } = action {
                Arc::make_mut(&mut self.deck).show.custom_show = Some(name.clone());
                let deck = self.deck.clone();
                let first = deckcraft_anim::show_order(&deck).first().copied().unwrap_or(0);
                let go = self.state.goto(&deck, first);
                return self.act(go, cx);
            }
            let (deck, last) = (self.deck.clone(), self.last_seen);
            match self.state.follow(&deck, action, last) {
                LinkJump::Show(a) => self.act(a, cx),
                LinkJump::Open(url) => crate::sys::go(&url, cx),
                LinkJump::Exit => self.end(cx),
                LinkJump::None => {}
            }
        }
    }

    // -- clips, and what a press on a shape begins --------------------------------

    /// The shape under a point that a press begins something by, the topmost.
    fn trigger_at(&mut self, p: At2) -> Option<ShapeId> {
        let line = self.timeline();
        let all = line.trigger_shapes();
        let slide = self.deck.slides.get(self.state.slide)?;
        slide.shapes.iter().rev().filter(|s| all.contains(&s.id)).find(|s| shape_box(&self.deck, self.state.slide, s.id).is_some_and(|x| within(&x, p))).map(|s| s.id)
    }

    fn pressed_on(&mut self, id: ShapeId, cx: &mut Context<Self>) {
        let line = self.timeline();
        let steps = line.trigger_steps(id);
        let at = self.pressed.iter().position(|p| p.on == id).unwrap_or_else(|| {
            self.pressed.push(Pressed { on: id, step: 0, since: None });
            self.pressed.len() - 1
        });
        let now = &mut self.pressed[at];
        // Pressed again as it goes it is at its end, and past the last it begins anew.
        if now.since.take().is_some() {
            now.step += 1;
        }
        if now.step >= steps {
            now.step = 0;
        }
        now.since = Some(Instant::now());
        let step = now.step;
        for e in line.effects().into_iter().filter(|e| e.sequence == Sequence::Trigger(id) && e.step == step && e.class == AnimClass::Media) {
            self.tell(e.anim);
        }
        self.run(cx);
        cx.notify();
    }

    /// Whether all that still goes of the step playing is clips.
    fn clips_alone(&mut self) -> bool {
        let (line, step, t) = (self.timeline(), self.state.step, self.step_at.elapsed().as_secs_f64());
        let mut some = false;
        let all = line.effects().into_iter().filter(|e| e.sequence == Sequence::Main && e.step == step && e.start + e.span > t).all(|e| {
            some = true;
            e.class == AnimClass::Media
        });
        all && some
    }

    /// A clip does what one of the slide's animations says.
    fn tell(&mut self, anim: usize) {
        let deck = self.deck.clone();
        let Some((a, slide)) = deck.slides.get(self.state.slide).and_then(|s| Some((s.animations.get(anim)?, s))) else { return };
        let Some(ShapeKind::Media(m)) = slide.shape(a.shape).map(|s| &s.kind) else { return };
        if m.narration && deck.show.without_narration {
            return;
        }
        let at = self.clips.iter().position(|c| c.shape == a.shape).or_else(|| {
            self.clips.push(Played::open(&deck, a.shape, m)?);
            Some(self.clips.len() - 1)
        });
        let Some(clip) = at.map(|at| &mut self.clips[at]) else { return };
        match a.effect.as_str() {
            "play" => clip.again(),
            "stop" => {
                clip.pause();
                clip.seek(0.);
                clip.on = false;
            }
            _ => clip.toggle(),
        }
    }

    /// The clips whose time in the step has come.
    fn fire(&mut self) {
        if !self.state.playing || self.turning() {
            return;
        }
        let (step, t) = (self.state.step, self.step_at.elapsed().as_secs_f64());
        let due: Vec<usize> = self.timeline().effects().into_iter().filter(|e| e.sequence == Sequence::Main && e.step == step && e.class == AnimClass::Media && e.start <= t && !self.fired.contains(&e.anim)).map(|e| e.anim).collect();
        for anim in due {
            self.fired.insert(anim);
            self.tell(anim);
        }
    }

    /// The sound this slide comes with, or its word to be still.
    fn sounds(&mut self) {
        let deck = self.deck.clone();
        let Some(t) = deck.slides.get(self.state.slide).and_then(|s| s.transition.as_ref()) else { return };
        if t.sound_stop {
            self.sound = None;
        }
        let Some(item) = t.sound.and_then(|id| deck.media(id)).filter(|m| !m.data.is_empty()) else { return };
        self.sound = media::lend(&item.data, &item.name).and_then(|file| media::Clip::open(&file.path.clone(), false, Some(file))).map(|clip| {
            clip.play();
            (clip, t.sound_loop)
        });
    }

    // -- a slide's own time, and what is said over it -------------------------------

    fn up_for(&self) -> Duration {
        self.up.0 + self.up.1.map_or(Duration::ZERO, |at| at.elapsed())
    }

    fn paused(&self) -> bool {
        self.up.1.is_none()
    }

    fn pause(&mut self, cx: &mut Context<Self>) {
        self.up = match self.up {
            (was, Some(at)) => (was + at.elapsed(), None),
            (was, None) => (was, Some(Instant::now())),
        };
        if let Some((voice, _)) = &self.voice {
            voice.pause(self.up.1.is_none());
        }
        cx.notify();
    }

    /// This slide begun over: what was taken of it goes.
    fn over_again(&mut self, cx: &mut Context<Self>) {
        if let Some((voice, file)) = self.voice.take() {
            voice.end();
            let _ = std::fs::remove_file(file);
        }
        self.up = (Duration::ZERO, Some(Instant::now()));
        self.listen();
        let (deck, at) = (self.deck.clone(), self.state.slide);
        self.state.goto(&deck, at);
        self.fired.clear();
        self.clips.clear();
        (self.slide_at, self.step_at, self.step_end) = (Instant::now(), Instant::now(), Instant::now());
        self.run(cx);
        cx.notify();
    }

    /// The microphone listened to for the slide that is up.
    fn listen(&mut self) {
        if self.what != For::Recording || self.state.ended {
            return;
        }
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file = std::env::temp_dir().join(format!("{}-voice-{}-{n}.m4a", crate::app().to_lowercase(), std::process::id()));
        self.voice = media::Recorder::begin(&file).map(|r| (r, file));
    }

    /// A slide is gone from: how long it was up is written down.
    fn leave(&mut self, slide: usize) {
        if self.what == For::Seeing || self.up_for() < Duration::from_millis(50) {
            return;
        }
        let ms = self.up_for().as_millis() as u32;
        let voice = self.voice.take().map(|(r, file)| {
            r.end();
            file
        });
        // Come to a second time, it is as it was the last time.
        if let Some(at) = self.taken.iter().position(|t| t.slide == slide) {
            if let Some(old) = self.taken.remove(at).voice {
                let _ = std::fs::remove_file(old);
            }
        }
        self.taken.push(Taken { slide, ms, voice });
        self.up = (Duration::ZERO, Some(Instant::now()));
    }

    fn link_at(&mut self, p: At2) -> Option<deckcraft_model::text::Hyperlink> {
        if self.state.ended {
            return None;
        }
        if self.links.0 != self.state.slide {
            self.links = (self.state.slide, Rc::new(deckcraft_render::place_slide(&self.deck, self.state.slide).links));
        }
        under(&self.links.1, p)
    }

    fn end(&mut self, cx: &mut Context<Self>) {
        if !self.marks.drawn.is_empty() {
            // What was drawn is kept or let go by the person's word, and the show waits for it.
            self.marks.asked = true;
            return cx.notify();
        }
        let windows = std::mem::take(&mut self.windows);
        *WINDOW.lock().unwrap_or_else(|p| p.into_inner()) = None;
        if !self.state.ended {
            self.leave(self.state.slide);
        }
        self.clips.clear();
        self.sound = None;
        let (owner, at, taken, what) = (self.owner.clone(), self.state.slide, std::mem::take(&mut self.taken), self.what);
        cx.defer(move |cx| {
            for w in windows {
                let _ = w.update(cx, |_, window, _| window.remove_window());
            }
            // Back to the slide the show was left at.
            let _ = owner.update(cx, |pane, cx| {
                pane.show = None;
                pane.go(at, cx);
                pane.shown(what, taken, cx);
            });
        });
    }

    /// The clip under the pointer has its controls out.
    fn point_at(&mut self, p: At2, cx: &mut Context<Self>) {
        let deck = self.deck.clone();
        let n = self.state.slide;
        // What the pointer comes over may go somewhere by that alone, once each time it comes.
        let hot = deck.slides.get(n).filter(|_| !self.state.ended && self.turn.is_none()).and_then(|s| s.shapes.iter().rev().find(|x| x.hover.is_some() && shape_box(&deck, n, x.id).is_some_and(|b| within(&b, p)))).map(|x| x.id);
        if std::mem::replace(&mut self.hot, hot) != hot {
            if let Some(l) = hot.and_then(|id| deck.slides[n].shape(id)?.hover.clone()) {
                return self.follow(&l.action, cx);
            }
        }
        let over = deck.slides.get(n).filter(|_| deck.show.show_media_controls && !self.state.ended && self.turn.is_none()).and_then(|s| {
            s.shapes.iter().rev().filter(|x| matches!(x.kind, ShapeKind::Media(_)) && !unseen(&deck, n, x.id)).find(|x| shape_box(&deck, n, x.id).is_some_and(|mut b| {
                // The controls hang a little under a sound's sign.
                b.h += 44.;
                within(&b, p)
            })).map(|x| x.id)
        });
        if std::mem::replace(&mut self.over, over) != over {
            cx.notify();
        }
    }

    fn clip_press(&mut self, id: ShapeId, what: clips::Press, cx: &mut Context<Self>) {
        let deck = self.deck.clone();
        if !self.clips.iter().any(|c| c.shape == id) {
            let Some(ShapeKind::Media(m)) = deck.slides.get(self.state.slide).and_then(|s| s.shape(id)).map(|s| &s.kind) else { return };
            self.clips.extend(Played::open(&deck, id, m));
        }
        let Some(c) = self.clips.iter_mut().find(|c| c.shape == id) else { return };
        match what {
            clips::Press::Turn => c.toggle(),
            clips::Press::To(share) => c.seek(share),
            clips::Press::Hush => c.hushed = !c.hushed,
        }
        c.tick(true);
        self.run(cx);
        cx.notify();
    }

    // -- the clock --------------------------------------------------------------------

    fn turning(&self) -> bool {
        self.turn.is_some()
    }

    fn moves(&self) -> bool {
        self.state.playing || self.turning() || self.pressed.iter().any(|p| p.since.is_some()) || self.clips.iter().any(|c| c.playing())
    }

    /// A step that is over, a turn that is over, a slide whose time is up.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.turn.as_ref().is_some_and(|t| t.at.is_some_and(|at| at.elapsed().as_secs_f64() >= t.long)) {
            self.turn = None;
            self.slide_at = Instant::now();
            self.step_at = self.slide_at;
            cx.notify();
        }
        for c in &mut self.clips {
            c.tick(true);
        }
        if let Some((sound, true)) = self.sound.as_ref().filter(|(s, _)| s.long().is_some_and(|l| s.at() + 20 >= l)) {
            sound.seek(0);
            sound.play();
        }
        if self.turning() || self.state.ended {
            return;
        }
        self.fire();
        let (deck, line) = (self.deck.clone(), self.timeline());
        for p in self.pressed.iter_mut() {
            if p.since.is_some_and(|at| at.elapsed().as_secs_f64() >= line.trigger_step_duration(p.on, p.step)) {
                (p.step, p.since) = (p.step + 1, None);
            }
        }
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
        let pressed = self.pressed.iter().map(|p| (p.on, p.step, p.since.map_or(0., |at| at.elapsed().as_secs_f64().max(0.001)))).collect();
        Frame::Slide { slide: self.state.slide, step: self.state.step, t, pressed }
    }

    fn kept(&self, frame: &Frame) -> Option<Arc<RenderImage>> {
        self.kept.iter().find(|(f, wide, _)| f == frame && *wide == self.wide).map(|(.., i)| i.clone())
    }

    fn draw(&mut self, cx: &mut Context<Self>) {
        if self.wide == 0 || self.state.ended {
            return;
        }
        let now = self.frame();
        let moving = match &now {
            Frame::Slide { t: None, pressed, .. } => pressed.iter().any(|p| p.2 > 0.),
            _ => true,
        };
        if let Some(image) = self.kept(&now).filter(|_| !moving) {
            self.put(image);
            // Nothing is waited for: what comes after is drawn.
            let (slide, step) = (self.state.slide, self.state.step);
            let order = deckcraft_anim::show_order(&self.deck);
            let after = order.iter().position(|n| *n == slide).and_then(|k| order.get(k + 1)).copied();
            let ahead = [(step < self.timeline.1.steps()).then_some((slide, step + 1)), after.map(|n| (n, 0))];
            let next = ahead.into_iter().flatten().map(|(slide, step)| Frame::Slide { slide, step, t: None, pressed: Vec::new() }).find(|f| self.kept(f).is_none());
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
                    (Frame::Slide { slide, step, t: Some(_), .. }, Frame::Slide { slide: s, step: n, t: Some(_), .. }) => *slide == s && *step == n,
                    (Frame::Slide { slide, step, pressed, .. }, Frame::Slide { slide: s, step: n, .. }) if pressed.iter().any(|p| p.2 > 0.) => *slide == s && *step == n,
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

/// A slide's animations in time, each from the box its shape has, its layout's too.
fn timeline(deck: &Presentation, n: usize) -> Timeline {
    let Some(slide) = deck.slides.get(n) else { return Timeline::default() };
    let scheme = deck.master_for(slide).map(|(m, _)| m.scheme());
    Timeline::with(slide, deck.slide_size.width, deck.slide_size.height, scheme.as_ref(), &|id| shape_box(deck, n, id))
}

/// Where a shape of a slide stands.
fn shape_box(deck: &Presentation, n: usize, id: ShapeId) -> Option<deckcraft_engine::geom::Xfrm> {
    let slide = deck.slides.get(n)?;
    let ctx = deckcraft_model::resolve::Ctx::for_slide(deck, slide)?;
    Some(deckcraft_model::resolve::xfrm(&ctx, slide.shape(id)?))
}

fn within(x: &deckcraft_engine::geom::Xfrm, p: At2) -> bool {
    let q = x.affine().inverse() * p;
    q.x >= 0. && q.y >= 0. && q.x <= x.w && q.y <= x.h
}

/// Whether a clip is not seen where it stands: one hidden while it is still, or a narration nobody is to hear.
fn unseen(deck: &Presentation, slide: usize, id: ShapeId) -> bool {
    matches!(deck.slides.get(slide).and_then(|s| s.shape(id)).map(|s| &s.kind), Some(ShapeKind::Media(m)) if m.hide_while_not_playing || (m.narration && deck.show.without_narration))
}

/// Where a build has brought a shape, as the renderer takes it.
fn shape_state(line: &Timeline, id: ShapeId, step: usize, t: f64, pressed: &[TriggerPlay]) -> ShapeState {
    let a = line.state_with(id, None, step, t, pressed);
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
                let a = line.state_with(id, Some(p), step, t, pressed);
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
        Frame::Slide { slide, step, t, pressed } => {
            let line = if deck.show.without_animation { Timeline::default() } else { timeline(deck, *slide) };
            let (slide, step, t) = (*slide, *step, t.unwrap_or(0.));
            let pressed: Vec<TriggerPlay> = pressed.iter().map(|(trigger, step, t)| TriggerPlay { trigger: *trigger, step: *step, t: *t }).collect();
            let state = move |id: ShapeId| {
                let s = shape_state(&line, id, step, t, &pressed);
                ShapeState { visible: s.visible && !unseen(deck, slide, id), ..s }
            };
            deckcraft_render::render_slide(deck, slide, &RenderOpts { scale, size, threads, state: Some(&state), ..Default::default() })
        }
        Frame::Morph { from, to, p } => {
            let line = timeline(deck, *to);
            let hidden = |id: ShapeId| {
                let s = shape_state(&line, id, 0, 0., &[]);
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
pub(super) fn slide(show: &Show, w: f32, h: f32) -> Div {
    let whole = |i: &Arc<RenderImage>| img(ImageSource::Render(i.clone())).absolute().inset_0().size_full();
    let body = div().relative().w(px(w)).h(px(h)).overflow_hidden().bg(black());
    let turn = show.turn.as_ref().filter(|t| t.kind != "morph");
    let Some(turn) = turn else { return body.children(show.on.as_ref().map(whole)).children(clips_over(show, w, h)) };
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
            Source::Old if leans(&l.quad) => return turn.old.clone().map(|i| slanted(i, &l, (w, h))),
            Source::New if leans(&l.quad) => return show.on.clone().map(|i| slanted(i, &l, (w, h))),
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

/// Whether a face has two edges upright, or two level, and the others not: one that turns away.
fn leans(q: &[[f64; 2]; 4]) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < 0.0005;
    let (upright, level) = (near(q[0][0], q[3][0]) && near(q[1][0], q[2][0]), near(q[0][1], q[1][1]) && near(q[3][1], q[2][1]));
    upright != level
}

/// A face that turns away from who looks: its picture in strips, each as tall as that much of it is seen, and nearer ones wider on the picture's far side. The renderer draws boxes alone, and enough of them make the edge.
fn slanted(image: Arc<RenderImage>, l: &deckcraft_anim::Layer, (w, h): (f32, f32)) -> Div {
    /// How wide a strip is, in points.
    const STRIP: f32 = 3.;
    let near = |a: f64, b: f64| (a - b).abs() < 0.0005;
    let upright = near(l.quad[0][0], l.quad[3][0]);
    let at = |n: usize, axis: usize| l.quad[n][axis] as f32 * if axis == 0 { w } else { h };
    // Along the face, from its first edge to its second; and at each of them, from where to where across.
    let (along, across) = if upright { (0, 1) } else { (1, 0) };
    let ends: [[usize; 2]; 2] = if upright { [[0, 3], [1, 2]] } else { [[0, 1], [3, 2]] };
    let (from, to) = (at(ends[0][0], along), at(ends[1][0], along));
    let edge = ends.map(|[a, b]| (at(a, across), at(b, across)));
    let uv = l.uv.map(|p| p.map(|v| v as f32));
    let (u0, u1) = (uv[ends[0][0]][along], uv[ends[1][0]][along]);
    let (v0, v1) = (uv[ends[0][0]][across], uv[ends[0][1]][across]);
    let sheet = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let one = window.scale_factor();
            let whole = |v: f32| (v * one).round() / one;
            let n = ((to - from).abs() / STRIP).ceil().clamp(1., 1200.) as usize;
            // What is seen as twice as tall is half as far.
            let (a, b) = ((edge[0].1 - edge[0].0).abs().max(0.01), (edge[1].1 - edge[1].0).abs().max(0.01));
            let on = |s: f32| (u0 * a * (1. - s) + u1 * b * s) / (a * (1. - s) + b * s);
            for k in 0..n {
                let (s, e) = (k as f32 / n as f32, (k + 1) as f32 / n as f32);
                let (x0, x1) = (whole(from + (to - from) * s), whole(from + (to - from) * e));
                let (x0, x1) = (x0.min(x1), x0.max(x1));
                if x1 <= x0 {
                    continue;
                }
                let m = (s + e) / 2.;
                let (y0, y1) = (edge[0].0 + (edge[1].0 - edge[0].0) * m, edge[0].1 + (edge[1].1 - edge[0].1) * m);
                let (p, q) = (on(s).min(on(e)), on(s).max(on(e)));
                // The whole picture, so large and so placed that this much of it is in the strip.
                let (long, tall) = ((x1 - x0) / (q - p).max(0.00001), (y1 - y0) / (v1 - v0).max(0.00001));
                let (x, y) = (x0 - p * long, y0 - v0 * tall);
                let turned = |a: f32, b: f32| if upright { (px(a), px(b)) } else { (px(b), px(a)) };
                let ((sx, sy), (sw, sh)) = (turned(x0, y0), turned(x1 - x0, y1 - y0));
                let ((ix, iy), (iw, ih)) = (turned(x, y), turned(long, tall));
                let strip = Bounds::new(bounds.origin + point(sx, sy), size(sw, sh));
                let all = Bounds::new(bounds.origin + point(ix, iy), size(iw, ih));
                let _ = window.paint_image(strip, all, Corners::default(), image.clone(), 0, false);
            }
        },
    );
    div().absolute().inset_0().opacity(l.alpha.clamp(0., 1.) as f32).child(sheet.absolute().inset_0().size_full())
}

/// The videos that play, each where it stands on the slide, or over all of it.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables, unused_mut))]
fn clips_over(show: &Show, w: f32, h: f32) -> Vec<AnyElement> {
    let mut out: Vec<AnyElement> = Vec::new();
    #[cfg(target_os = "macos")]
    if show.turn.is_none() {
        let line = &show.timeline.1;
        let by = w / show.deck.slide_size.width.max(1.) as f32;
        for c in show.clips.iter().filter(|c| c.on) {
            let (Some(SurfaceSource::Surface(frame)), Some(x)) = (c.frame(), shape_box(&show.deck, show.state.slide, c.shape)) else { continue };
            if c.of.full_screen {
                out.push(div().absolute().inset_0().bg(black()).child(surface(frame).size_full().object_fit(ObjectFit::Contain)).into_any_element());
                continue;
            }
            let t = if show.state.playing { show.step_at.elapsed().as_secs_f64() } else { 0. };
            let a = line.state(c.shape, None, show.state.step, t);
            if !a.visible {
                continue;
            }
            let at = |v: f64| px(v as f32 * by);
            let (sw, sh) = (x.w * a.scale_x, x.h * a.scale_y);
            out.push(div().absolute().left(at(x.x + a.offset_x + (x.w - sw) / 2.)).top(at(x.y + a.offset_y + (x.h - sh) / 2.)).w(at(sw)).h(at(sh)).child(surface(frame).size_full().object_fit(ObjectFit::Fill)).into_any_element());
        }
    }
    let _ = h;
    out
}

/// What the audience sees, or the speaker.
struct Screen {
    show: Entity<Show>,
    speaker: bool,
    focus: FocusHandle,
    /// The hand, where the slide it draws on is, and what the show has been drawn on so far.
    ink: Ink,
    sheet: Cell<Option<Sheet>>,
    drawn: Vec<Drawing>,
    /// The pointer is on the hand's own tools.
    on_bar: Rc<Cell<bool>>,
    _sub: Subscription,
}

impl Screen {
    fn new(show: Entity<Show>, speaker: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let _sub = cx.observe(&show, |_, _, cx| cx.notify());
        Screen { show, speaker, focus, ink: Default::default(), sheet: Cell::new(None), drawn: Vec::new(), on_bar: Default::default(), _sub }
    }

    fn size(&self, (w, h): (f32, f32), cx: &App) -> (f32, f32) {
        let s = self.show.read(cx).deck.slide_size;
        let by = (w / s.width.max(1.) as f32).min(h / s.height.max(1.) as f32).max(0.01);
        (s.width as f32 * by, s.height as f32 * by)
    }

    fn audience(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let room = window.viewport_size();
        let all = (f32::from(room.width), f32::from(room.height));
        // Subtitles beside the slide have their room before it.
        let (head, foot) = self.show.read(cx).captions_room(all.1);
        let (w, h) = self.size((all.0, all.1 - head - foot), cx);
        let wide = (w * window.scale_factor()).round() as u32;
        self.show.update(cx, |s, cx| {
            if s.wide != wide {
                s.wide = wide;
                s.run(cx);
            }
        });
        let (left, top) = ((all.0 - w) / 2., head + (all.1 - head - foot - h) / 2.);
        let over = self.over_slide(point(px(left), px(top)), (w, h), window, cx);
        // Over the subtitles where those are at the foot, words there or not, so it stands still.
        let foot = self.show.read(cx).captions_foot(all.1);
        let hand = self.hand_bar(cx).map(|b| div().absolute().left(px(18.)).bottom(px(18. + foot)).child(b));
        let card = self.keep_card(cx);
        let clip = self.clip_bar((left, top), w / self.show.read(cx).deck.slide_size.width.max(1.) as f32, cx);
        let bar = self.taking_bar(cx);
        let show = self.show.read(cx);
        let per = show.deck.slide_size.width / w.max(1.) as f64;
        let on = move |p: Point<Pixels>| At2::new((f32::from(p.x) - left) as f64 * per, (f32::from(p.y) - top) as f64 * per);
        if show.marks.lit || (show.moved.elapsed() > REST && window.is_window_active() && self.ink.tool().is_none()) {
            crate::sys::rest_pointer();
        }
        let body = if show.state.ended {
            div().size_full().flex().justify_center().pt(px(42.)).text_size(px(15.)).text_color(white().opacity(0.6)).child(t("End of the show"))
        } else {
            div().absolute().left(px(left)).top(px(top)).child(slide(show, w, h))
        };
        let words = show.captions_box(all);
        let cover = show.blank.map(|b| div().absolute().inset_0().bg(if b == Blank::Black { black() } else { white() }));
        let typed = (!show.typed.is_empty()).then(|| div().absolute().right(px(28.)).bottom(px(24.)).px(px(14.)).py(px(7.)).rounded(px(10.)).bg(black().opacity(0.6)).text_color(white()).text_size(px(20.)).child(show.typed.clone()));
        div()
            .size_full()
            .bg(black())
            .relative()
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                let p = on(e.position);
                this.show.update(cx, |s, cx| {
                    let rested = s.moved.elapsed() > REST;
                    s.moved = Instant::now();
                    if s.marks.lit {
                        s.marks.light = Some(p);
                        return cx.notify();
                    }
                    if rested {
                        cx.notify();
                    }
                    s.point_at(p, cx);
                })
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                let at = on(e.position);
                this.show.update(cx, |s, cx| s.press(Some(at), cx))
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| this.show.update(cx, |s, cx| s.take(Step::Back, cx))))
            .child(body)
            .children(over)
            .children(clip)
            .children(cover)
            .children(words)
            .children(typed)
            .children(hand)
            .children(bar)
            .children(card)
    }

    /// What a clip under the pointer is played by, at its foot.
    fn clip_bar(&self, (left, top): (f32, f32), by: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let show = self.show.read(cx);
        let id = show.over?;
        let m = match &show.deck.slides.get(show.state.slide)?.shape(id)?.kind {
            ShapeKind::Media(m) => m,
            _ => return None,
        };
        let x = shape_box(&show.deck, show.state.slide, id)?;
        let c = show.clips.iter().find(|c| c.shape == id);
        let (at, long) = c.map_or((0, clips::played_ms(m) as u64), |c| c.place());
        let said = (c.is_some_and(|c| c.playing()), at, long, m.mute || c.is_some_and(|c| c.hushed));
        let wide = (x.w as f32 * by).clamp(220., 520.);
        let video = m.video;
        let theme = cx.theme().clone();
        let bar = clips::controls(id, said, wide, &theme, Rc::new(move |this: &mut Self, what, _: &mut Window, cx: &mut Context<Self>| this.show.update(cx, |s, cx| s.clip_press(id, what, cx))), cx);
        let mid = left + (x.x + x.w / 2.) as f32 * by;
        Some(div().absolute().left(px((mid - wide / 2.).max(8.))).top(px(top + (x.y + x.h) as f32 * by - if video { 40. } else { 0. })).child(bar).into_any_element())
    }

    /// What a show that is timed or recorded is done by: on, held, over again, the times, and whether it is heard.
    fn taking_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let show = self.show.read(cx);
        if show.what == For::Seeing {
            return None;
        }
        let theme = cx.theme().clone();
        let (paused, up, records, held) = (show.paused(), show.up_for(), show.what == For::Recording, show.voice.is_some());
        let all: u64 = show.taken.iter().filter(|t| t.slide != show.state.slide).map(|t| t.ms as u64).sum::<u64>() + up.as_millis() as u64;
        let level = show.voice.as_ref().filter(|_| !paused).map(|(v, _)| v.level());
        let press = |id: &'static str, icon: &'static str, words: &'static str, act: fn(&mut Show, &mut Context<Show>), cx: &mut Context<Self>| {
            let words = t(words);
            div()
                .id(id)
                .size(px(28.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .lights(id, theme.foreground.opacity(0.08))
                .child(Icon::default().path(icon).with_size(px(16.)).text_color(theme.foreground))
                .managed_tooltip(move |window, cx| crate::widgets::tip(words, window, cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    this.show.update(cx, act)
                }))
        };
        let next = press("taking-next", "icons/arrow-right.svg", phrase("Next"), |s, cx| s.take(Step::Next, cx), cx);
        let hold = press("taking-hold", if paused { "icons/play.svg" } else { "icons/pause.svg" }, if paused { phrase("Resume") } else { phrase("Pause") }, Show::pause, cx);
        let again = press("taking-again", "icons/arrow-back-up.svg", phrase("Repeat"), Show::over_again, cx);
        let end = press("taking-end", "icons/close.svg", phrase("End Show"), Show::end, cx);
        let words = |s: String, on: bool| div().text_size(px(13.)).text_color(if on { theme.foreground } else { theme.muted_foreground }).whitespace_nowrap().child(s);
        // The microphone as it hears: a line that is longer the louder it is.
        let voice = records.then(|| {
            h_flex()
                .gap(px(6.))
                .items_center()
                .child(Icon::default().path(if level.is_some() || (paused && held) { "icons/microphone.svg" } else { "icons/volume-x.svg" }).with_size(px(15.)).text_color(if level.is_some() { theme.danger } else { theme.muted_foreground }))
                .child(div().w(px(46.)).h(px(4.)).rounded(px(2.)).bg(theme.foreground.opacity(0.12)).child(div().h_full().rounded(px(2.)).bg(theme.danger).w(relative(level.unwrap_or(0.)))))
        });
        Some(
            h_flex()
                .id("taking")
                .absolute()
                .left(px(18.))
                .top(px(if cfg!(target_os = "macos") { 34. } else { 18. }))
                .h(px(40.))
                .px(px(8.))
                .gap(px(6.))
                .items_center()
                .rounded(px(11.))
                .bg(theme.popover)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation()
                })
                .children([next, hold, again])
                .child(words(media::said(up.as_millis() as u64, false), true))
                .child(words(media::said(all, false), false))
                .children(voice)
                .child(end)
                .into_any_element(),
        )
    }

    fn speaker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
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
        // Under the head, which is as tall as the foot, and within the edge round it.
        let over = self.over_slide(point(px(PAD + 1.), px(BAR + 1.)), (w, h), window, cx);
        let hand = self.hand_bar(cx);
        let card = self.keep_card(cx);
        let show = self.show.read(cx);
        let deck = &show.deck;
        let order = deckcraft_anim::show_order(deck);
        let place = order.iter().position(|n| *n == show.state.slide);
        let after = place.and_then(|k| order.get(k + 1)).copied();
        let next = after.and_then(|n| show.kept(&Frame::Slide { slide: n, step: 0, t: None, pressed: Vec::new() }));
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
            .children(hand)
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
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .child(div().id("show-notes").size_full().overflow_y_scroll().track_scroll(&show.notes_scroll).text_size(px(17.)).line_height(px(26.)).child(notes))
                                    .child(crate::widgets::bar_beside(&show.notes_scroll, PAD)),
                            ),
                    ),
            )
            .child(bar)
            .relative()
            .children(over)
            .children(card)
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
                if this.show.read(cx).marks.asked {
                    // The question is answered by its buttons: Escape is back in the show.
                    return this.show.update(cx, |s, cx| {
                        s.marks.asked = false;
                        cx.notify()
                    });
                }
                if this.let_go(cx) {
                    return;
                }
                // A number half typed is let go first.
                this.show.update(cx, |s, cx| if s.typed.is_empty() { s.take(Step::End, cx) } else { s.typed.clear(); cx.notify() })
            }))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if this.show.read(cx).marks.asked {
                    return;
                }
                if let Some(what) = hand::taken(&e.keystroke, cx) {
                    cx.stop_propagation();
                    return this.take_up(what, window, cx);
                }
                this.show.update(cx, |s, cx| s.key(e, cx))
            }))
            .child(body)
    }
}

impl DeckPane {
    /// The show begun: from the first slide or the one showing, with the
    /// speaker's window when there is a second screen for the audience, or
    /// alone on this one when it is asked for (`speaker`).
    pub(super) fn present(&mut self, here: bool, speaker: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.present_as(here, speaker, false, For::Seeing, None, window, cx)
    }

    /// The same in a window (`within`), for another purpose, or of one of the deck's own shows alone.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn present_as(&mut self, here: bool, speaker: bool, within: bool, what: For, of: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if self.show.is_some() {
            return;
        }
        if self.mastering() {
            self.master_close(cx);
        }
        let Some(mut deck) = self.deck().cloned().filter(|d| !d.slides.is_empty()) else { return };
        if of.is_some() || what != For::Seeing {
            let own = &mut Arc::make_mut(&mut deck).show;
            if let Some(name) = of {
                own.custom_show = Some(name.to_string());
            }
            if what != For::Seeing {
                // Its times are being taken, so none turns a slide.
                (own.use_timings, own.loop_until_esc) = (false, false);
                own.show_type = "speaker".into();
                own.without_narration = true;
            }
        }
        let within = within || deck.show.show_type == "browsed";
        self.played = None;
        self.close_picker(window, cx);
        self.settle_composing();
        let at = here.then_some(self.slide());
        let owner = cx.entity().downgrade();
        let deck = self.drawn(deck);
        let show = cx.new(|cx| Show::new(deck, at, what, owner, cx));
        self.show = Some(show.clone());

        // For a script, a window like any other, so no screen is covered.
        let small = crate::env("SHOW_WINDOW").is_some() || within;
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
                if small && !within {
                    // Over the main window, which a script keeps over all
                    // others: a window that is covered is not drawn.
                    crate::sys::keep_on_top(window);
                }
                let ending = its.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    // One that asks what to keep stays until it is told.
                    ending.update(cx, |s, cx| {
                            s.end(cx);
                            !s.marks.asked
                        })
                        .unwrap_or(true)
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
    fn a_press_on_a_clip_is_the_clips() {
        use deckcraft_model::text::{Action, Hyperlink};
        let mut s = Session::with_new();
        s.execute("shape.insert", &json!({"preset": "rect", "rect": [100, 100, 200, 100]})).unwrap();
        let found = |s: &mut Session, action: Action| {
            s.edit(|d, sel| {
                let id = sel.shapes[0];
                std::sync::Arc::make_mut(&mut d.slides[0]).shape_mut(id).unwrap().click = Some(Hyperlink { action, tooltip: String::new(), highlight_click: false });
                Ok(())
            })
            .unwrap();
            let links = deckcraft_render::place_slide(&s.doc().unwrap().doc, 0).links;
            assert_eq!(links.len(), 1);
            super::under(&links, deckcraft_engine::geom::Point::new(150., 150.)).is_some()
        };
        assert!(found(&mut s, Action::NextSlide));
        assert!(!found(&mut s, Action::PlayMedia));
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
            let image = picture(&deck, &Frame::Slide { slide: 0, step, t: None, pressed: Vec::new() }, 96).unwrap();
            let b = image.as_bytes(0).unwrap();
            let at = (27 * 96 + 48) * 4;
            [b[at], b[at + 1], b[at + 2]]
        };
        assert_eq!(middle(1), [0, 0, 255], "red, its blue first");
        assert_ne!(middle(0), middle(1));
    }
}
