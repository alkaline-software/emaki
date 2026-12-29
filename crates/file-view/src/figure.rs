//! What stands on a line of its own in a text written in as it reads: a
//! picture, a file in a frame, a link as a card (`docs/editor.md`, Pictures,
//! frames and cards). One view a line, drawn over the line's room by the
//! rendered editor (`live::Piece`, `Stop::Whole`), and kept by the file's pane
//! (`pane/things.rs`), which hears what is done to it (`FigureEvent`) and
//! writes the line.
//!
//! A bar comes over its top while the pointer is on it and goes with the
//! pointer: its name, where it stands across the page, its width against its
//! own, and a menu. A picture's and a page's edge takes a drag, as a window's
//! does; the line is written once, as it is let go.
//!
//! Under a finger (`touch.rs`) nothing comes with a pointer: the bar is there
//! while the line is the one selected, a tap opens a picture and follows a card,
//! and what is in a frame scrolls only while it is selected, so a pull over one
//! as wide as the page goes on with the page. In a window as narrow as a phone's
//! one is as wide as the words, whatever its line asks.
//!
//! Its height goes by its line, its file's own measure and the room, never by
//! what has come in of it, so nothing moves as it is read.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{Enter, Escape, Input, InputEvent, InputState};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, ActiveTheme as _, Icon, Sizable as _};

use cursors::{Cursor, Pointer as _};
use file_core::notes::{Across, CardSize, Lone, Width};

use crate::i18n::t;
use crate::naming::CARET;
use crate::pane::framed::{Framed, Frames};
use crate::pane::Pane;
use crate::scroll::{Inner, Scrollers};
use crate::touch;
use crate::widgets::{chosen, mix, swallow_click, tip, Glide, Lights as _};

mod card;
mod clip;

/// The room over one and under it, so none needs an empty line round it to
/// stand apart from the words.
pub(crate) const PAD: f32 = 10.;
/// Its corners.
pub(crate) const ROUND: f32 = 10.;
/// How far in and out of its edge a press takes the edge, and how far along it
/// from a corner takes the corner.
const EDGE: f32 = 6.;
const CORNER: f32 = 16.;
/// How long the pointer is on an edge before the edge says so: one that only
/// passes over it, on its way in or out, lights nothing.
const RESTS: Duration = Duration::from_millis(110);
/// The narrowest a drag leaves a picture, and a frame.
const LEAST: (f32, f32) = (48., 160.);
/// The ring round one that is selected: how far out, and how wide.
const RING: (f32, f32) = (3., 2.);
/// The tallest a picture stands with no width asked, by the words' width.
const TALLEST: f32 = 0.9;
/// The shortest and the tallest a frame of words is, and the room round them.
const WORDS: (f32, f32) = (56., 560.);
const WORDS_PAD: (f32, f32) = (18., 12.);
/// A frame while it is not known how tall it is.
const UNREAD: f32 = 120.;
const BAR: f32 = touch::by(36., 44.);
/// The line of a table's name, which stands for good.
const HEAD: f32 = touch::by(32., 44.);
/// A button of the bar, its icon, and the size of the bar's words.
const BUTTON: f32 = touch::by(24., 34.);
const ICON: f32 = touch::by(14., 17.);
const NAME: f32 = touch::by(12.5, 14.);
const NUMBER: f32 = touch::by(12., 14.);
const BAR_IN: Duration = Duration::from_millis(180);

/// What one is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum What {
    Picture,
    Frame(Frames),
    /// A film or a sound.
    Clip { film: bool },
    /// A link to a page of the web, or to a file.
    Card(CardSize),
}

/// What is done to one.
pub(crate) enum FigureEvent {
    /// Its line is to be selected; the keyboard stays in it.
    Pick { keep: bool },
    /// Its line is to be written so.
    Write(Lone),
    Menu(Point<Pixels>),
    /// A picture is to be looked at over the window, from where it stands.
    View(Bounds<Pixels>),
    /// What it leads to is to be opened.
    Open,
    /// A link in a frame was followed, from the file it is in.
    Link(String, PathBuf),
    /// Its file is to have this name.
    Rename(String),
    Bad(String),
    /// How tall it is may be another.
    Measured,
    /// A pinch over it, which makes the whole text larger: it takes the pointer from
    /// what is under it.
    Pinch(PinchEvent),
    /// A menu of what is in its frame.
    Inside(Point<Pixels>, Vec<(&'static str, crate::menu::MenuDo)>, Entity<Pane>),
}

/// What its place is worked out from, shared with the piece that asks how tall
/// it is.
pub(crate) struct Facts {
    pub what: What,
    pub lone: Lone,
    /// Its own size in points: a picture's pixels, a page's.
    pub own: (f32, f32),
    /// How tall its words are, once they were laid out.
    words: Cell<f32>,
    /// Its width as a drag has it, of its own points.
    hold: Cell<Option<f32>>,
    /// How large the text it stands in is made (`Pane::larger`): it is made so
    /// with the words, and what is said of its width stays what is written.
    by: Rc<Cell<f32>>,
}

/// Where one stands in the room its line has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub x: f32,
    pub w: f32,
    pub h: f32,
}

impl Facts {
    /// Whether it has a width to be given.
    pub(crate) fn sized(&self) -> bool {
        !touch::full_width() && matches!(self.what, What::Picture | What::Frame(Frames::Pages) | What::Clip { film: true })
    }

    /// Whether it has a side to stand at.
    pub(crate) fn placed(&self) -> bool {
        self.sized() || !touch::full_width() && self.what == What::Card(CardSize::Large)
    }

    fn least(&self) -> f32 {
        if self.what == What::Picture { LEAST.0 } else { LEAST.1 }
    }

    /// Its width where nothing asks another: its own, no wider than the room
    /// and no taller than most of it.
    fn natural(&self, room: f32) -> f32 {
        let (w, h) = (self.own.0.max(1.), self.own.1.max(1.));
        match self.what {
            What::Picture => w * (room / w).min(room * TALLEST / h).min(1.),
            _ => w.min(room),
        }
    }

    pub fn place(&self, room: f32) -> Place {
        let by = self.by.get();
        // A card's words are as large as the window's, and a sound's player.
        if by == 1. || matches!(self.what, What::Card(_) | What::Clip { film: false }) {
            return self.at_one(room);
        }
        let Place { x, w, h } = self.at_one(room / by);
        Place { x: (x * by).round(), w: (w * by).round().min(room), h: (h * by).round() }
    }

    /// Where it stands with nothing made larger.
    fn at_one(&self, room: f32) -> Place {
        let across = self.lone.across.unwrap_or_default();
        let (w, h) = match self.what {
            What::Picture | What::Frame(Frames::Pages) | What::Clip { film: true } => {
                let (own, tall) = (self.own.0.max(1.), self.own.1.max(1.));
                // The whole width, and a picture never past its own.
                let full = touch::full_width().then(|| if self.what == What::Picture { own.min(room) } else { room });
                let asked = full.or(self.lone.width.map(|w| w.in_room(room)));
                let w = self.hold.get().or(asked).unwrap_or_else(|| self.natural(room)).min(room).max(self.least().min(room)).round();
                let h = match self.what {
                    // One page whole, with the room the reader keeps round it.
                    What::Frame(_) => crate::size::wide(w) / own * tall + 2. * crate::reader::ROUND_PAGE,
                    _ => w / own * tall,
                };
                (w, h.round().max(1.))
            }
            What::Frame(frames) => {
                let head = if frames == Frames::Table { HEAD } else { 2. * WORDS_PAD.1 };
                let words = self.words.get() / self.by.get();
                (room, if words > 0. { (words + head).clamp(WORDS.0, WORDS.1).round() } else { UNREAD })
            }
            What::Clip { film: false } => (room.min(460.), clip::SOUND_H),
            What::Card(size) => card::size_of(size, room),
        };
        let x = match across {
            Across::Start => 0.,
            Across::Center => ((room - w) / 2.).max(0.),
            Across::End => (room - w).max(0.),
        };
        Place { x: x.round(), w, h }
    }

    pub fn tall(&self, room: f32) -> f32 {
        self.place(room).h + 2. * PAD
    }

    /// Its width against its own, in whole percent.
    fn share(&self, room: f32) -> u32 {
        (self.at_one(room / self.by.get()).w / self.own.0.max(1.) * 100.).round() as u32
    }

    /// The width that shows it at its own size: none asked where that is what
    /// none gives.
    pub(crate) fn hundred(&self, room: f32) -> Option<Width> {
        let room = room / self.by.get();
        (self.natural(room) < self.own.0 - 0.5 && self.own.0 <= room).then(|| Width::Px(self.own.0.round() as u32))
    }
}

/// A part of its edge: which way each of its sides moves it out, -1, 0 or 1
/// across and down. A corner moves both.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Edge {
    x: i8,
    y: i8,
}

impl Edge {
    fn cursor(self) -> Cursor {
        match (self.x, self.y) {
            (0, _) => Cursor::Height,
            (_, 0) => Cursor::Width,
            (x, y) if x == y => Cursor::CornerDown,
            _ => Cursor::CornerUp,
        }
    }

    /// The part a point is on, from the corner of a box this large.
    fn at(x: f32, y: f32, w: f32, h: f32) -> Option<Edge> {
        if x < -EDGE || y < -EDGE || x > w + EDGE || y > h + EDGE {
            return None;
        }
        let side = |at: f32, to: f32, near: f32| if at <= near { -1 } else if at >= to - near { 1 } else { 0 };
        let reach = CORNER.min(w / 3.).min(h / 3.);
        match (side(x, w, EDGE), side(y, h, EDGE)) {
            (0, 0) => None,
            (0, y) => Some(Edge { x: side(x, w, reach), y }),
            (x, 0) => Some(Edge { x, y: side(y, h, reach) }),
            (x, y) => Some(Edge { x, y }),
        }
    }
}

struct Drag {
    edge: Edge,
    from: Point<Pixels>,
    was: Place,
}

/// What it shows in its box.
enum Body {
    Picture(ImageSource),
    /// A file's pane, once it is read.
    File(Option<Entity<Pane>>),
    Clip(clip::Player),
    Card(card::Facts),
    /// Why it shows nothing.
    Not(String),
}

pub(crate) struct Figure {
    pub facts: Rc<Facts>,
    /// The same, for the piece it is drawn by, which asks with no app at hand.
    held: Rc<RefCell<Rc<Facts>>>,
    /// The file, or none for a page of the web.
    pub file: Option<PathBuf>,
    /// Its line can be written anew, and its file's name.
    pub changes: bool,
    pub renames: bool,
    pub picked: Rc<Cell<bool>>,
    /// The room its line has, said as the line is laid out.
    room: Rc<Cell<f32>>,
    body: Body,
    scrollers: Rc<Scrollers>,
    /// The pointer is over it or its bar, and how far the bar is in.
    over: bool,
    bar: Glide,
    edge: Option<Edge>,
    /// The edge the pointer came onto just now, and the wait before it is lit.
    edge_due: Option<(Edge, Task<()>)>,
    drag: Option<Drag>,
    /// Where its box was last painted.
    at: Rc<Cell<Bounds<Pixels>>>,
    /// What of the window the page it stands in shows.
    view: Rc<Cell<Bounds<Pixels>>>,
    renaming: Option<(Entity<InputState>, Subscription)>,
    page_field: Option<(Entity<InputState>, Subscription)>,
    /// When its file was written, as it was read.
    mtime: Option<std::time::SystemTime>,
    /// How many pixels its picture was last asked for (`pictures::through`).
    most: u32,
    kept: Entity<crate::pictures::Kept>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<FigureEvent> for Figure {}

/// What is known of one before it is drawn, read off the window's thread.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Known {
    pub what: What,
    pub own: (f32, f32),
    /// What a picture is drawn from: itself, or a PNG made of it.
    pub drawn: Option<PathBuf>,
    /// How tall a frame's words may come out, till they are laid out.
    pub words: f32,
}

/// What the file of a line is there, if it can stand on it at all: read from
/// the head of a picture, and of any other file by its name.
pub(crate) fn known(lone: &Lone, file: Option<&Path>) -> Option<Known> {
    if let Some(size) = lone.card {
        return (file.is_some() || file_core::link_card::is_web(&lone.src)).then_some(Known { what: What::Card(size), own: (0., 0.), drawn: None, words: 0. });
    }
    let file = file?;
    let name = file.file_name()?.to_string_lossy().to_string();
    if crate::pictures::can_draw(&name) {
        let drawn = crate::pictures::drawable(file)?;
        let (w, h) = crate::pictures::dims(&drawn).or_else(|| crate::pictures::svg_dims(&drawn))?;
        return Some(Known { what: What::Picture, own: (w as f32, h as f32), drawn: Some(drawn), words: 0. });
    }
    if crate::media::is_video(&name) || crate::media::is_sound(&name) {
        // With no player of the system's here a clip is a card, which opens it.
        let Some(probe) = crate::media::probe(file) else {
            return cfg!(not(target_os = "macos")).then_some(Known { what: What::Card(CardSize::Small), own: (0., 0.), drawn: None, words: 0. });
        };
        let size = if probe.video { (probe.size.0 as f32, probe.size.1 as f32) } else { (0., 0.) };
        return Some(Known { what: What::Clip { film: probe.video }, own: size, drawn: None, words: 0. });
    }
    let frames = crate::pane::framed::frames(file)?;
    // Read here already, so the line has its height from the first: what is read
    // is kept, and read again in no time as the frame is made.
    let read = crate::pane::framed::read(file, lone.part_shown().as_deref());
    let (own, words) = read.map_or(((612., 792.), 40.), |r| (r.first.unwrap_or((612., 792.)), r.guess()));
    Some(Known { what: What::Frame(frames), own, drawn: None, words })
}

impl Figure {
    pub(crate) fn new(lone: Lone, file: Option<PathBuf>, known: Known, scrollers: Rc<Scrollers>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let body = match (&known.what, &known.drawn) {
            (What::Picture, Some(drawn)) => Body::Picture(ImageSource::Resource(Resource::Path(drawn.clone().into()))),
            (What::Clip { film }, _) => file.as_deref().and_then(|f| clip::Player::open(f, *film)).map_or_else(|| Body::Not(t("This could not be played.").into()), Body::Clip),
            (What::Card(_), _) => Body::Card(Default::default()),
            _ => Body::File(None),
        };
        // What is known is of the link, and two of one link may be cards of two sizes.
        let what = lone.card.map_or(known.what, What::Card);
        let facts = Rc::new(Facts { what, lone, own: known.own, words: Cell::new(known.words), hold: Default::default(), by: Rc::new(Cell::new(1.)) });
        let mut me = Figure {
            held: Rc::new(RefCell::new(facts.clone())),
            facts,
            file,
            changes: true,
            renames: false,
            picked: Default::default(),
            room: Rc::new(Cell::new(600.)),
            body,
            scrollers,
            over: false,
            bar: Glide::rest(0., BAR_IN).soft(),
            edge: None,
            edge_due: None,
            drag: None,
            at: Default::default(),
            view: Default::default(),
            renaming: None,
            page_field: None,
            mtime: None,
            most: 0,
            kept: crate::pictures::Kept::new(cx),
            _subs: Vec::new(),
        };
        me.read(window, cx);
        me
    }

    /// Its file read off the window's thread: a frame's words or pages, a
    /// card's facts.
    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mtime = self.file.as_deref().and_then(written_at);
        match self.facts.what {
            What::Frame(_) => {
                let (Some(file), part) = (self.file.clone(), self.facts.lone.part_shown()) else { return };
                let reading = cx.background_executor().spawn({
                    let file = file.clone();
                    async move { crate::pane::framed::read(&file, part.as_deref()) }
                });
                cx.spawn_in(window, async move |this, cx| {
                    let read = reading.await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        match read {
                            Ok(read) => {
                                if let Some(own) = read.first {
                                    let f = this.facts.clone();
                                    this.set_facts(Facts { what: f.what, lone: f.lone.clone(), own, words: f.words.clone(), hold: Default::default(), by: f.by.clone() });
                                }
                                if let Body::File(Some(pane)) = &this.body {
                                    pane.update(cx, |p, cx| p.frame_again(read, cx));
                                } else {
                                    let scrollers = this.scrollers.clone();
                                    // A link followed in the frame goes where
                                    // the note's own go, from the file it is in.
                                    let (me, from) = (cx.entity().downgrade(), file.clone());
                                    let follows = Rc::new(move |url: &str, cx: &mut App| {
                                        let (me, from, url) = (me.clone(), from.clone(), url.to_string());
                                        cx.defer(move |cx| drop(me.update(cx, |_, cx| cx.emit(FigureEvent::Link(url, from)))));
                                    });
                                    let by = this.facts.by.get();
                                    let pane = cx.new(|cx| {
                                        let mut pane = Pane::framed(&file, read, follows, scrollers, window, cx);
                                        pane.words_to(by, None, cx);
                                        pane
                                    });
                                    this._subs = vec![cx.observe(&pane, |_, _, cx| cx.notify()), cx.subscribe(&pane, Self::heard)];
                                    this.body = Body::File(Some(pane));
                                }
                            }
                            Err(why) => this.body = Body::Not(why),
                        }
                        cx.emit(FigureEvent::Measured);
                        cx.notify();
                    });
                })
                .detach();
            }
            What::Card(_) => self.read_card(cx),
            _ => {}
        }
    }

    /// The note it stands in goes to another window (`Pane::move_to`).
    pub(crate) fn move_to(&mut self, scrollers: Rc<Scrollers>, window: &mut Window, cx: &mut Context<Self>) {
        if let Body::File(Some(pane)) = &self.body {
            pane.update(cx, |p, cx| p.move_to(scrollers.clone(), window, cx));
        }
        self.scrollers = scrollers;
    }

    /// Its file looked at: read again where it was written since.
    pub(crate) fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file.is_some() && self.file.as_deref().and_then(written_at) != self.mtime && !matches!(self.body, Body::Picture(_)) {
            self.read(window, cx);
        }
    }

    /// The text it stands in is made so much larger, and what is in it with it.
    pub(crate) fn set_larger(&mut self, by: f32, cx: &mut Context<Self>) {
        if self.facts.by.replace(by) != by {
            cx.notify();
        }
        if let Body::File(Some(pane)) = &self.body {
            if pane.read(cx).larger() != by {
                pane.update(cx, |p, cx| p.words_to(by, None, cx));
            }
        }
    }

    fn set_facts(&mut self, facts: Facts) {
        self.facts = Rc::new(facts);
        *self.held.borrow_mut() = self.facts.clone();
    }

    /// How tall its line is in a room, for the piece it is drawn by.
    pub(crate) fn tall(&self) -> Rc<dyn Fn(f32) -> f32> {
        let (held, room) = (self.held.clone(), self.room.clone());
        Rc::new(move |w| {
            room.set(w);
            held.borrow().tall(w)
        })
    }

    /// Its line as it is written now, with the same file on it.
    pub(crate) fn set_lone(&mut self, lone: Lone, cx: &mut Context<Self>) {
        if self.facts.lone != lone {
            let f = &self.facts;
            let what = lone.card.map_or(f.what, What::Card);
            let facts = Facts { what, lone, own: f.own, words: f.words.clone(), hold: Default::default(), by: f.by.clone() };
            self.set_facts(facts);
            cx.notify();
        }
    }

    /// What its file's pane asks: a link followed goes to the note's.
    fn heard(&mut self, pane: Entity<Pane>, ev: &crate::pane::PaneEvent, cx: &mut Context<Self>) {
        use crate::pane::PaneEvent;
        match ev {
            PaneEvent::Bad(words) => cx.emit(FigureEvent::Bad(words.clone())),
            PaneEvent::Menu(at, items) => cx.emit(FigureEvent::Inside(*at, items.clone(), pane)),
            _ => {}
        }
    }

    /// The pane of the file in its frame.
    pub(crate) fn pane(&self) -> Option<&Entity<Pane>> {
        if let Body::File(pane) = &self.body { pane.as_ref() } else { None }
    }


    pub(crate) fn stands(&self) -> Bounds<Pixels> {
        self.at.get()
    }

    /// What it is called: its file's name, or the site of a page.
    pub(crate) fn name(&self) -> String {
        match &self.file {
            Some(f) => f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            None => file_core::link_card::host(&self.facts.lone.src),
        }
    }

    // -- the hand ---------------------------------------------------------------

    fn write(&self, change: impl FnOnce(&mut Lone), cx: &mut Context<Self>) {
        let mut lone = self.facts.lone.clone();
        change(&mut lone);
        if lone != self.facts.lone {
            cx.emit(FigureEvent::Write(lone));
        }
    }

    pub(crate) fn put(&mut self, across: Across, cx: &mut Context<Self>) {
        self.write(|l| l.across = Some(across).filter(|a| *a != Across::Start), cx);
    }

    /// Back to its own size, or as wide as the words.
    pub(crate) fn set_width(&mut self, full: bool, cx: &mut Context<Self>) {
        let width = if full { Some(Width::Share(100)) } else { self.facts.hundred(self.room.get()) };
        self.write(|l| l.width = width, cx);
    }

    fn pressed(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.prevent_default();
        let b = self.at.get();
        let (x, y) = (f32::from(ev.position.x - b.left()), f32::from(ev.position.y - b.top()));
        let edge = Edge::at(x, y, f32::from(b.size.width), f32::from(b.size.height)).filter(|_| self.changes && self.facts.sized() && !touch::ON);
        if let Some(edge) = edge {
            if ev.click_count >= 2 {
                self.set_width(false, cx);
            } else {
                self.drag = Some(Drag { edge, from: ev.position, was: self.facts.place(self.room.get()) });
                cx.emit(FigureEvent::Pick { keep: false });
                cx.notify();
            }
            return;
        }
        let views = self.facts.what == What::Picture;
        let opens = matches!(self.facts.what, What::Card(_));
        if ev.click_count >= 2 || !self.changes || touch::ON && (views || opens) {
            if views {
                cx.emit(FigureEvent::View(b));
            } else if opens {
                cx.emit(FigureEvent::Open);
            }
            return;
        }
        cx.emit(FigureEvent::Pick { keep: false });
    }

    /// The drag carried on, from a listener of the whole window.
    fn dragged(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(d) = &self.drag else { return };
        // One in the middle grows on both its sides, so each goes as far as the
        // pointer; the top and the foot grow it by its shape, and a corner goes
        // by whichever of its two was carried further.
        let k = if self.facts.lone.across == Some(Across::Center) { 2. } else { 1. };
        let across = f32::from(d.edge.x) * f32::from(at.x - d.from.x) * k;
        let down = f32::from(d.edge.y) * f32::from(at.y - d.from.y) * d.was.w / d.was.h.max(1.);
        let by = match (d.edge.x, d.edge.y) {
            (0, _) => down,
            (_, 0) => across,
            _ if across.abs() >= down.abs() => across,
            _ => down,
        };
        let w = (d.was.w + by).clamp(self.facts.least().min(d.was.w), self.room.get()).round();
        let w = w / self.facts.by.get();
        if self.facts.hold.get() != Some(w) {
            self.facts.hold.set(Some(w));
            cx.emit(FigureEvent::Measured);
            cx.notify();
        }
    }

    fn dropped(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.drag.take() else { return };
        if let Some(w) = self.facts.hold.take().filter(|w| (w * self.facts.by.get() - d.was.w).abs() >= 1.) {
            let width = if w * self.facts.by.get() >= self.room.get() - 0.5 { Width::Share(100) } else { Width::Px(w.round() as u32) };
            self.write(|l| l.width = Some(width), cx);
        }
        cx.emit(FigureEvent::Measured);
        cx.notify();
    }

    fn pointed(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let b = self.at.get();
        let edge = Edge::at(f32::from(at.x - b.left()), f32::from(at.y - b.top()), f32::from(b.size.width), f32::from(b.size.height)).filter(|_| self.changes && self.facts.sized() && self.over);
        if self.drag.is_some() {
            return;
        }
        match edge {
            None => {
                self.edge_due = None;
                if self.edge.take().is_some() {
                    cx.notify();
                }
            }
            // From one part of the edge along to the next, there is no wait.
            Some(edge) if self.edge.is_some() => {
                if self.edge != Some(edge) {
                    self.edge = Some(edge);
                    cx.notify();
                }
            }
            Some(edge) => match &mut self.edge_due {
                Some((due, _)) => *due = edge,
                None => {
                    let wait = cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(RESTS).await;
                        let _ = this.update(cx, |this, cx| {
                            this.edge = this.edge_due.take().map(|(edge, _)| edge);
                            cx.notify();
                        });
                    });
                    self.edge_due = Some((edge, wait));
                }
            },
        }
    }

    // -- its name ---------------------------------------------------------------

    fn begin_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((name, end)) = self.file.as_deref().map(named) else { return };
        let stem = name.len() - end.len();
        let field = cx.new(|cx| InputState::new(window, cx));
        field.update(cx, |s, cx| {
            s.set_value(name, window, cx);
            s.focus(window, cx);
            s.set_selected_range(0..stem, cx);
            // One longer than its room still shows from its first letter.
            s.set_scroll_offset(Point::default(), cx);
        });
        let sub = cx.subscribe_in(&field, window, |this, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } => {
                this.end_rename(true, cx);
                cx.emit(FigureEvent::Pick { keep: false });
            }
            InputEvent::Blur => this.end_rename(true, cx),
            // What it stands in is as wide as the name.
            _ => cx.notify(),
        });
        self.renaming = Some((field, sub));
        cx.notify();
    }

    fn end_rename(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some((field, _)) = self.renaming.take() else { return };
        let typed = field.read(cx).value().to_string();
        if let Some(name) = self.file.as_deref().filter(|_| keep).and_then(|f| another(f, &typed)) {
            cx.emit(FigureEvent::Rename(name));
        }
        cx.notify();
    }

    // -- the bar ----------------------------------------------------------------

    fn button(&self, id: &'static str, icon: &'static str, words: &'static str, on: bool, live: bool, does: impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme().clone();
        // Two of them light apart, each by a key of its own.
        let key = format!("figure-{}-{id}", cx.entity_id());
        let wash = if live { theme.foreground.opacity(0.07) } else { transparent_black() };
        div()
            .id(id)
            .relative()
            .flex_shrink_0()
            .size(px(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .children(touch::light(6.))
            .text_color(mix(theme.muted_foreground, theme.link, chosen(&key, on)))
            .lights_or(key.clone(), on, wash, theme.primary.opacity(0.14))
            .when(!live, |d| d.opacity(0.4))
            .cursor_pointer()
            .child(Icon::default().path(icon).with_size(px(ICON)))
            .managed_tooltip(move |window, cx| tip(words, window, cx))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(move |this, ev, window, cx| {
                swallow_click(window, cx);
                if live {
                    does(this, ev, window, cx);
                }
            }))
    }

    /// The page the reader is on, in a field that goes to another, and how many
    /// there are.
    fn draw_pages(&mut self, reader: &Entity<crate::reader::Reader>, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (page, all) = {
            let r = reader.read(cx);
            (r.page_now() + 1, r.doc()?.len())
        };
        if self.page_field.is_none() {
            let field = cx.new(|cx| InputState::new(window, cx));
            let to = reader.downgrade();
            let sub = cx.subscribe_in(&field, window, move |this, field, ev: &InputEvent, _, cx| match ev {
                InputEvent::PressEnter { .. } => {
                    if let Ok(n) = field.read(cx).value().trim().parse::<i64>() {
                        let _ = to.update(cx, |r, cx| r.go_page(n - 1, true, cx));
                    }
                    cx.emit(FigureEvent::Pick { keep: false });
                    this.bar.head(1.);
                }
                InputEvent::Blur => cx.notify(),
                _ => {}
            });
            self.page_field = Some((field, sub));
        }
        let (field, _) = self.page_field.as_ref()?;
        let said = page.to_string();
        if !field.read(cx).focus_handle(cx).is_focused(window) && field.read(cx).value() != said {
            field.update(cx, |s, cx| s.set_value(said, window, cx));
        }
        let theme = cx.theme().clone();
        // As wide as the number after it, as the foot's is.
        let digits = crate::ribbon::measure(&"0".repeat(all.to_string().len()), NUMBER, FontWeight::NORMAL, cx);
        Some(
            h_flex()
                .flex_shrink_0()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_action(|_: &Enter, _, _| {})
                .on_action(cx.listener(|_, _: &Escape, _, cx| cx.emit(FigureEvent::Pick { keep: false })))
                .child(div().w(px(digits + 10.)).h(px(touch::by(22., 30.))).px(px(5. - CARET)).flex().items_center().rounded(px(5.)).bg(theme.muted).text_size(px(NUMBER)).cursor_text().child(Input::new(field).in_place().text_center()))
                .child(div().pl(px(5.)).pr(px(2.)).whitespace_nowrap().text_size(px(NUMBER)).text_color(theme.muted_foreground).child(format!("/ {all}")))
                .into_any_element(),
        )
    }

    /// Its name, or the field it is given another in.
    fn draw_name(&self, room: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        if let Some((field, _)) = &self.renaming {
            let typed = field.read(cx).value().to_string();
            // The box the name has at rest, its letters where they were, and as
            // wide as what is typed.
            return h_flex()
                .flex_1()
                .min_w_0()
                .child(
                    h_flex()
                        .min_w_0()
                        .px(px(4.))
                        .mx(px(-4.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .bg(theme.foreground.opacity(0.07))
                        .text_size(px(NAME))
                        .text_color(theme.muted_foreground)
                        .cursor_text()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_action(|_: &Enter, _, _| {})
                        .on_action(cx.listener(|this, _: &Escape, _, cx| {
                            this.end_rename(false, cx);
                            cx.emit(FigureEvent::Pick { keep: false });
                        }))
                        .child(
                            div()
                                .relative()
                                .min_w_0()
                                .child(div().invisible().whitespace_nowrap().overflow_hidden().child(if typed.is_empty() { " ".into() } else { typed }))
                                .child(div().absolute().top_0().left_0().right(px(-CARET)).child(Input::new(field).in_place())),
                        ),
                )
                .into_any_element();
        }
        if room < 40. {
            return div().flex_1().into_any_element();
        }
        let key = format!("figure-{}-name", cx.entity_id());
        let renames = self.renames && self.changes;
        h_flex()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .id("name")
                    .relative()
                    .min_w_0()
                    .px(px(4.))
                    .mx(px(-4.))
                    .py(px(touch::by(2., 10.)))
                    .rounded(px(5.))
                    .children(renames.then(|| touch::light(5.)).flatten())
                    .when(renames, |d| {
                        d.lights(key, theme.foreground.opacity(0.07)).pointer(Cursor::Text).managed_tooltip(|window, cx| tip(t("Rename"), window, cx)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(cx.listener(|this, _, window, cx| {
                            swallow_click(window, cx);
                            this.begin_rename(window, cx);
                        }))
                    })
                    .child(div().truncate().text_size(px(NAME)).text_color(theme.muted_foreground).child(self.name())),
            )
            .into_any_element()
    }

    /// How much of its top is over the page's, no more than `most`: as the last
    /// frame had it, for the bar that stays in sight.
    fn hidden(&self, most: f32) -> f32 {
        let (at, view) = (self.at.get(), self.view.get());
        if view.size.height <= px(0.) { 0. } else { (f32::from(view.top() - at.top()) + crate::look::FADE_H).clamp(0., most.max(0.)) }
    }

    /// The bar over it, as wide as it is, with what it has the room for: the
    /// menu first, then a file's pages, View, its size, its place, the button
    /// of what stands beside its pages, its icon and its name.
    fn draw_bar(&mut self, wide: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let step = BUTTON + 2.;
        let mut left = wide - 20. - step;
        let mut has = |need: f32| {
            let fits = left >= need;
            left -= if fits { need } else { 0. };
            fits
        };
        let reader = self.pane().and_then(|p| p.read(cx).reader.clone()).filter(|r| r.read(cx).is_open());
        let pages = reader.is_some() && has(touch::by(88., 100.));
        // A finger's View of a file is the system's, over the whole window.
        let system = touch::ON && matches!(self.facts.what, What::Frame(_));
        let views = (self.facts.what == What::Picture || system) && has(step);
        let sized = self.changes && self.facts.sized() && has(touch::by(50., 58.));
        let placed = self.changes && self.facts.placed() && has(3. * step + 9.);
        let side = reader.is_some() && has(step + 4.);
        let iconed = has(22.);
        let rule = || div().w(px(1.)).h(px(14.)).mx(px(4.)).flex_shrink_0().bg(theme.border);
        let mut right = h_flex().gap(px(2.)).flex_shrink_0();
        if let Some(reader) = reader.as_ref().filter(|_| pages) {
            right = right.children(self.draw_pages(reader, window, cx)).when(placed || sized, |d| d.child(rule()));
        }
        if placed {
            let (across, full) = (self.facts.lone.across.unwrap_or_default(), self.facts.sized() && self.facts.place(self.room.get()).w >= self.room.get() - 0.5);
            let one = |me: &Self, id, icon, words, to: Across, cx: &mut Context<Self>| me.button(id, icon, words, !full && across == to, !full, move |this, _, _, cx| this.put(to, cx), cx);
            right = right
                .child(one(self, "left", "icons/align-left.svg", t("Align Left"), Across::Start, cx))
                .child(one(self, "center", "icons/align-center.svg", t("Align Center"), Across::Center, cx))
                .child(one(self, "right", "icons/align-right.svg", t("Align Right"), Across::End, cx))
                .child(rule());
        }
        if sized {
            let share = self.facts.share(self.room.get());
            let key = format!("figure-{}-share", cx.entity_id());
            right = right.child(
                div()
                    .id("share")
                    .relative()
                    .h(px(BUTTON))
                    .min_w(px(44.))
                    .px(px(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .children(touch::light(6.))
                    .lights(key, theme.foreground.opacity(0.07))
                    .text_size(px(NUMBER))
                    .text_color(if share == 100 { theme.link } else { theme.muted_foreground })
                    .child(format!("{share}%"))
                    .managed_tooltip(|window, cx| tip(t("Original Size"), window, cx))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.set_width(false, cx);
                    })),
            );
        }
        if views {
            right = right.child(self.button("view", "icons/maximize.svg", t("View"), false, true, move |this, _, _, cx| match this.file.as_deref().filter(|_| system) {
                Some(file) => crate::host().into_iter().for_each(|h| h.open_elsewhere(file)),
                None => cx.emit(FigureEvent::View(this.at.get())),
            }, cx));
        }
        right = right.child(self.button("more", "icons/ellipsis.svg", t("More"), false, true, |_, ev, _, cx| cx.emit(FigureEvent::Menu(ev.position() + point(px(-8.), px(touch::by(14., 20.))))), cx));
        let side = reader.filter(|_| side).map(|reader| self.button("side", "icons/panel-left.svg", t("Navigation"), false, true, move |_, _, _, cx| reader.update(cx, |r, cx| r.toggle_side(cx)), cx).ml(px(-4.)));
        let icon = iconed.then(|| match &self.file {
            Some(_) => icons::icon(icons::files::path(&self.name(), theme.mode.is_dark()), px(ICON)).into_any_element(),
            None => Icon::default().path("icons/globe.svg").with_size(px(ICON)).text_color(theme.muted_foreground).into_any_element(),
        });
        h_flex().w_full().px(px(10.)).gap(px(8.)).items_center().children(side).children(icon.map(|i| div().flex_shrink_0().child(i))).child(self.draw_name(left, cx)).child(right)
    }

    // -- its box ----------------------------------------------------------------

    fn draw_body(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let table = self.facts.what == What::Frame(Frames::Table);
        match &mut self.body {
            Body::Picture(source) => {
                // Decoded no larger than it is drawn: a photo's every pixel is
                // forty megabytes.
                let need = place.w.max(place.h) * window.scale_factor();
                let most = if self.facts.own.0.max(self.facts.own.1) <= need * 1.25 { 0 } else { ((need / 512.).ceil() * 512.) as u32 };
                let most = if self.drag.is_some() { self.most } else { most };
                self.most = most;
                // Half under the line round it: as large as that and as round, its own edge
                // showed past the line at each corner, an arc in the picture's color.
                div().absolute().inset(px(0.5)).child(img(crate::pictures::through(&self.kept, source.clone(), most)).size_full().rounded(px(ROUND - 0.5)).object_fit(ObjectFit::Fill)).into_any_element()
            }
            Body::Clip(player) => player.draw(place, window, cx),
            Body::Card(_) => self.draw_card(place, cx),
            Body::Not(why) => div().size_full().p(px(14.)).flex().items_center().justify_center().text_size(px(12.5)).text_color(theme.muted_foreground).child(div().max_w_full().truncate().child(why.clone())).into_any_element(),
            Body::File(None) => div().into_any_element(),
            Body::File(Some(pane)) => {
                let (w, h) = (place.w, place.h);
                let room = if table { (w, h - HEAD) } else { (w - 2., h - 2.) };
                let framed = pane.update(cx, |p, cx| p.frame_sync(room, window, cx));
                let scrollers = self.scrollers.clone();
                // As wide as the page, one that took every pull over it held the
                // page: a finger's goes on with the page till the frame is taken.
                let scrolls = !touch::ON || self.picked.get();
                match framed {
                    Some(Framed::Pages(reader)) => {
                        let (to, asks) = (reader.downgrade(), reader.downgrade());
                        let name = canvas(
                            |_, _, _| (),
                            move |b, _, window, cx| {
                                let seen = b.intersect(&window.content_mask().bounds);
                                let left = asks.upgrade().map(|r| {
                                    let r = r.read(cx);
                                    (r.left_to_go(point(px(0.), px(1.))), r.left_to_go(point(px(0.), px(-1.))), r.left_to_go(point(px(1.), px(0.))), r.left_to_go(point(px(-1.), px(0.))))
                                });
                                if !scrolls {
                                    return;
                                }
                                scrollers.name_inner(Inner {
                                    seen,
                                    wheel: Rc::new(move |e, _, cx| {
                                        let _ = to.update(cx, |r, cx| r.wheel(e, cx));
                                    }),
                                    left: Rc::new(move |by, _| left.is_some_and(|(up, down, back, on)| if by.x.abs() > by.y.abs() { if by.x > px(0.) { back } else { on } } else if by.y > px(0.) { up } else { down })),
                                    zooms: true,
                                });
                            },
                        );
                        div().relative().size_full().child(reader).child(name.absolute().inset_0()).into_any_element()
                    }
                    Some(Framed::Words(editor, scroll)) => {
                        let (facts, asks) = (self.facts.clone(), editor.downgrade());
                        let me = cx.entity().downgrade();
                        let moved = scroll.clone();
                        let name = canvas(
                            |_, _, _| (),
                            move |b, _, window, cx| {
                                if scrolls {
                                    scrollers.name_inner(Inner::of(&moved, b.intersect(&window.content_mask().bounds)));
                                }
                                // How tall its words came out, for the next
                                // layout of the line it stands on.
                                let tall = asks.upgrade().map_or(0., |e| e.read(cx).tall());
                                if (facts.words.get() - tall).abs() > 0.5 {
                                    facts.words.set(tall);
                                    let me = me.clone();
                                    window.on_next_frame(move |_, cx| {
                                        let _ = me.update(cx, |_, cx| {
                                            cx.emit(FigureEvent::Measured);
                                            cx.notify();
                                        });
                                    });
                                }
                            },
                        );
                        let pad = if table { (0., 0.) } else { WORDS_PAD };
                        div()
                            .relative()
                            .size_full()
                            .child(div().id("words").size_full().overflow_y_scroll().track_scroll(&scroll).child(div().w_full().px(px(pad.0)).py(px(pad.1)).child(editor)))
                            .child(name.absolute().inset_0())
                            .child(crate::look::edge_fade(&scroll, theme.background, true))
                            .child(crate::look::edge_fade(&scroll, theme.background, false))
                            .child(div().absolute().inset_0().vertical_scrollbar(&scroll))
                            .into_any_element()
                    }
                    None => div().into_any_element(),
                }
            }
        }
    }
}

/// A file's name, and the end of it that says its kind, with the dot.
fn named(file: &Path) -> (String, String) {
    let of = |s: Option<&std::ffi::OsStr>| s.map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let end = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (of(file.file_name()), end)
}

/// The other name a file is given by what was typed: it stays of its kind,
/// whatever became of the end of its name, and nothing typed is no name.
fn another(file: &Path, typed: &str) -> Option<String> {
    let (name, end) = named(file);
    let typed = typed.trim();
    let cut = typed.len().saturating_sub(end.len());
    let stem = if typed.get(cut..).is_some_and(|e| e.eq_ignore_ascii_case(&end)) { &typed[..cut] } else { typed };
    let to = format!("{}{end}", stem.trim_end());
    (!stem.trim().is_empty() && to != name).then_some(to)
}

fn written_at(file: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(file).ok()?.modified().ok()
}

impl Render for Figure {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let table = self.facts.what == What::Frame(Frames::Table);
        let picture = self.facts.what == What::Picture;
        let (at, view) = (self.at.clone(), self.view.clone());
        let place = self.facts.place(self.room.get());
        let shows = (if touch::ON { self.picked.get() } else { self.over }) || self.renaming.is_some() || self.page_field.as_ref().is_some_and(|(f, _)| f.read(cx).focus_handle(cx).is_focused(window)) || self.drag.is_some();
        self.bar.head(if shows && !matches!(self.facts.what, What::Card(CardSize::Small | CardSize::Medium)) { 1. } else { 0. });
        let bar = self.bar.now();
        let moves = !self.bar.done();
        let ground = theme.background;
        let sheet = crate::page().ground.unwrap_or_else(|| crate::look::sheet_ground(&theme));
        let body = self.draw_body(place, window, cx);
        let head = (table || bar > 0.).then(|| self.draw_bar(place.w, window, cx));
        let edged = !picture && !table;
        // A drag goes on wherever the pointer is, and is over as the button is
        // let go, in the frame it was pressed in too: heard only from the next
        // one, a quick press on an edge left the picture in the hand.
        let dragging = self.drag.is_some();
        let hears = {
            let me = cx.entity().downgrade();
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let to = me.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture && to.upgrade().is_some_and(|f| f.read(cx).drag.is_some()) {
                            let _ = to.update(cx, |this, cx| this.dragged(ev.position, cx));
                            cx.stop_propagation();
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            let _ = me.update(cx, |this, cx| this.dropped(cx));
                        }
                    });
                },
            )
        };
        let cursor = match (&self.drag, self.edge) {
            (Some(d), _) => d.edge.cursor(),
            (_, Some(edge)) => edge.cursor(),
            _ => Cursor::Arrow,
        };
        let ring = if self.picked.get() { Some(theme.primary) } else { (self.edge.is_some() || dragging).then(|| theme.primary.opacity(0.55)) };
        let round = px(ROUND);
        let boxed = div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .rounded(round)
            .when(!table, |d| d.bg(ground))
            .when(edged, |d| d.border_1().border_color(theme.border))
            .when(table, |d| d.pt(px(HEAD)))
            // A press in a frame is its words' and keeps the keyboard there; its
            // line is selected all the same.
            .when(matches!(self.facts.what, What::Frame(_)), |d| {
                d.capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                    if !this.picked.get() {
                        cx.emit(FigureEvent::Pick { keep: true });
                    }
                }))
            })
            .child(body)
            // Where a box clips to a square, what lies past its round corners
            // is covered in the ground it stands on.
            .when(edged, |d| d.child(crate::widgets::round_corners(sheet, ROUND - 1.)));
        let edge_line = picture.then(|| div().absolute().inset_0().rounded(round).border_1().border_color(theme.border));
        let bar_el = head.map(|head| {
            let plate = head
                .h(px(if table { HEAD } else { BAR }))
                .when(!table, |d| d.rounded_t(px(if edged { ROUND - 1. } else { ROUND }))
                    // A page's words going by under it would be read with its own.
                    .bg(if edged { theme.background } else { theme.background.opacity(0.94) }).border_b_1().border_color(theme.border).opacity(bar))
                .when(table, |d| d.px(px(2.)));
            let inset = if edged { 1. } else { 0. };
            // Taller than the page shows, a frame's bar stays in sight while the
            // frame is taken.
            let down = if touch::ON && !table { self.hidden(place.h - BAR) } else { 0. };
            div().absolute().top(px(inset + down)).left(px(inset)).right(px(inset)).child(plate)
        });
        div()
            .w_full()
            .h(px(place.h + 2. * PAD))
            .relative()
            .child(
                canvas(
                    move |b, window, _| {
                        at.set(Bounds::new(b.origin + point(px(place.x), px(PAD)), size(px(place.w), px(place.h))));
                        view.set(window.content_mask().bounds);
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .id("figure")
                    .absolute()
                    .left(px(place.x - EDGE))
                    .top(px(PAD - EDGE))
                    .w(px(place.w + 2. * EDGE))
                    .h(px(place.h + 2. * EDGE))
                    .occlude()
                    .pointer(cursor)
                    .on_hover(cx.listener(|this, on: &bool, _, cx| {
                        this.over = *on;
                        if !*on && this.drag.is_none() {
                            this.edge = None;
                            this.edge_due = None;
                        }
                        cx.notify();
                    }))
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| this.pointed(ev.position, cx)))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
                    // A PDF's own pages are made larger in their frame.
                    .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| {
                        if this.pane().is_none_or(|p| p.read(cx).reader.is_none()) {
                            cx.emit(FigureEvent::Pinch(e.clone()));
                        }
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(|_, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        cx.emit(FigureEvent::Pick { keep: false });
                        cx.emit(FigureEvent::Menu(ev.position));
                    }))
                    .child(
                        div()
                            .absolute()
                            .left(px(EDGE))
                            .top(px(EDGE))
                            .w(px(place.w))
                            .h(px(place.h))
                            .child(boxed)
                            .children(edge_line)
                            .children(bar_el)
                            .children(ring.map(|ink| {
                                let out = RING.0;
                                div().absolute().top(px(-out)).left(px(-out)).right(px(-out)).bottom(px(-out)).rounded(px(ROUND + out)).border_2().border_color(ink)
                            })),
                    )
                    .child(hears.absolute().size_0()),
            )
            .when(moves, |d| d.child(crate::widgets::next_frame()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn facts(what: What, own: (f32, f32), line: &str) -> Facts {
        Facts { what, lone: file_core::notes::lone(line, true).unwrap(), own, words: Cell::new(0.), hold: Default::default(), by: Rc::new(Cell::new(1.)) }
    }

    #[test]
    fn a_picture_is_its_own_size_and_never_past_the_words() {
        let at = |own, line: &str| facts(What::Picture, own, line).place(600.);
        assert_eq!(at((200., 100.), "![a](a.png)"), Place { x: 0., w: 200., h: 100. });
        assert_eq!(at((1200., 600.), "![a](a.png)"), Place { x: 0., w: 600., h: 300. });
        // One that is tall is no taller than most of the words' width.
        assert_eq!(at((1000., 2000.), "![a](a.png)").h, 540.);
        assert_eq!(at((200., 100.), "![a|400](a.png)").w, 400.);
        assert_eq!(at((200., 100.), "<p align=\"center\"><img src=\"a.png\" width=\"50%\"></p>"), Place { x: 150., w: 300., h: 150. });
        let f = facts(What::Picture, (200., 100.), "![a|400](a.png)");
        assert_eq!((f.share(600.), f.hundred(600.)), (200, None));
        // A tall one shown short of its size asks for it by its width.
        assert_eq!(facts(What::Picture, (500., 1000.), "![a](a.png)").hundred(600.), Some(Width::Px(500)));
    }

    #[test]
    fn what_stands_in_a_text_made_larger_is_made_so_with_it() {
        let f = facts(What::Picture, (200., 100.), "![a](a.png)");
        f.by.set(2.);
        assert_eq!(f.place(600.), Place { x: 0., w: 400., h: 200. });
        // What is said of its width stays, and it is never wider than the words.
        assert_eq!((f.share(600.), f.hundred(600.)), (100, None));
        assert_eq!(f.place(300.).w, 300.);
        let card = facts(What::Card(CardSize::Medium), (1., 1.), "![a](a.png)");
        let own = card.place(600.);
        card.by.set(2.);
        assert_eq!(card.place(600.), own);
    }

    #[test]
    fn a_frame_is_as_tall_as_its_words_up_to_a_height() {
        let f = facts(What::Frame(Frames::Words), (0., 0.), "![[a]]");
        assert_eq!(f.place(600.), Place { x: 0., w: 600., h: UNREAD });
        for (words, h) in [(10., WORDS.0), (200., 224.), (9000., WORDS.1)] {
            f.words.set(words);
            assert_eq!(f.place(600.).h, h);
        }
    }

    #[test]
    fn a_file_given_another_name_stays_of_its_kind() {
        let to = |typed: &str| another(Path::new("/a/pier.png"), typed);
        assert_eq!(to("quay.png").as_deref(), Some("quay.png"));
        assert_eq!(to(" quay ").as_deref(), Some("quay.png"));
        assert_eq!(to("第一张.PNG").as_deref(), Some("第一张.png"));
        assert_eq!(to("v1.2").as_deref(), Some("v1.2.png"));
        assert_eq!((to("pier.png"), to("pier"), to(".png"), to("  ")), (None, None, None, None));
        assert_eq!(another(Path::new("/a/Makefile"), "Other").as_deref(), Some("Other"));
    }

    #[test]
    fn an_edge_is_taken_where_the_pointer_is() {
        let at = |x, y| Edge::at(x, y, 200., 100.);
        assert_eq!(at(100., 50.), None);
        assert_eq!(at(-4., 50.), Some(Edge { x: -1, y: 0 }));
        assert_eq!(at(203., 98.), Some(Edge { x: 1, y: 1 }));
        assert_eq!(at(10., 2.), Some(Edge { x: -1, y: -1 }));
        assert_eq!(at(100., 103.), Some(Edge { x: 0, y: 1 }));
        assert_eq!(at(-9., 50.), None);
    }
}
