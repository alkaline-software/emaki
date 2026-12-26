//! The tools of Word, Excel and PowerPoint: the pages of tools by their
//! names, under them a row of what the page showing is reached for most,
//! and, unfolded from that row's right end, the rows of its other tools.
//! What the tools are is each view's own (`Ribbon::sets`), said once and
//! drawn as a button or as a row of a menu.
//!
//! The tools are dealt out in their order into as few rows as hold them,
//! each about as long as the others, and the rows of a page begin and end
//! under one another. A window too narrow for a page's rows has more of them,
//! as far as `ROWS`; past that the names beside the icons go, one at a time
//! from the right (`named_of`), and with every icon alone and still no room
//! the last tools are in the menu of a button at the last row's end
//! (`shown_of`), each with its name (`deal`).
//!
//! A tool stands as its icon, its name in its tooltip, where Office has it
//! so: the words' looks, how they lie, a table's lines (`set`). One of a page
//! of a few, each a thing of its own to do, has its name beside it (`named`).
//! The groups are told apart by a hairline and by their icons' ink, which is
//! by what they are for (`Hue`) and the same in the three.
//!
//! The names are a level over the tools and read as one: words with no
//! ground of their own, the one showing in the full ink over a line that
//! slides between them. A thing with tools of its own, a table, a picture,
//! brings a name after the last, in room that is always kept for it.
//!
//! A text, code, a table that is a text and a PDF have one page and no
//! names (`bar`): their tools are the same tools in the same inks, in a row
//! between what stands at its two ends, with the same button to the rest.

use std::cell::{Cell, RefCell};

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _, Theme};
use serde_json::Value;

use crate::i18n::t;
use crate::menu::Entry;
use crate::office_ui::{button, by_rows, drop_button, fold_button, hairline, hairline_w, icon_w, kinds_button, kinds_w, said_w, step, strip_tool, turn_button, words_size, Lit, Name};
use crate::widgets::{anchor, chosen, hover_layer, lit, mix, next_frame, swallow_click, tip, turned, Anchors, Glide, Lights as _, FOLD_ANIM, HOVER};

/// How tall the row of names is, its line in it; the tools' is as every
/// file's. Slim, each is a pane's head with the line under it.
pub fn names_h() -> f32 {
    by_rows(38., 31.)
}

/// The first row of tools, and each row under it.
pub fn first_h() -> f32 {
    by_rows(40., 30.)
}

fn next_h() -> f32 {
    by_rows(34., 27.)
}

/// The line under the name showing.
const LINE_H: f32 = 2.5;
/// Between what stands at a row's end and the names.
const APART: f32 = 14.;
/// Between a page's icon and its name, which are as large as this.
fn page_words() -> f32 {
    by_rows(13., 12.)
}

const NAME_GAP: f32 = 6.;
/// How long a page's rows are dealt out to be, and how long where that
/// would make more than two of them, as Office has.
pub const ROW: f32 = 800.;
pub const LONG: f32 = 980.;
/// The same of a file with one page, whose row has its two ends as well.
pub const BAR: f32 = 780.;
const ROWS: usize = 3;
/// How many there are at most in a window too narrow for those.
const MOST: usize = 4;
/// What a row's own menu is called, a row each.
const REST: [&str; 8] = ["tools-rest-1", "tools-rest-2", "tools-rest-3", "tools-rest-4", "tools-rest-5", "tools-rest-6", "tools-rest-7", "tools-rest-8"];
/// The pages as a menu, in a window too narrow for more than one, and those
/// alone that have no room beside the others.
const PAGES_MENU: &str = "tools-pages";
const PAGES_REST: &str = "tools-pages-rest";

/// How much more room than it takes a name needs to come back: at the edge
/// of its going, a window drawn a point to and fro would turn it on and off.
const BACK: f32 = 12.;

thread_local! {
    /// Whether every row of tools shows, in every file.
    static ALL: Cell<Option<bool>> = const { Cell::new(None) };
    /// How wide each name has been measured to stand.
    static WIDE: RefCell<std::collections::HashMap<(SharedString, String), f32>> = RefCell::default();
}

/// Whether the rows under the first are out.
pub fn all_out() -> bool {
    ALL.with(|all| {
        let out = all.get().unwrap_or_else(|| crate::kept().all_tools.unwrap_or(false));
        all.set(Some(out));
        out
    })
}

pub type Act<V> = fn(&mut V, &mut Window, &mut Context<V>);

pub enum Do<V: 'static> {
    /// One of the engine's commands.
    Run(&'static str, Value),
    /// A menu under the tool.
    Menu(Vec<Entry>),
    Call(Act<V>),
}

pub enum Face {
    Icon,
    /// Words in a control that drops a list, and how wide it stands.
    Words(String, f32),
    /// The icon over a bar of the color it gives.
    Color(Option<Hsla>),
}

pub struct Tool<V: 'static> {
    pub id: &'static str,
    pub icon: &'static str,
    pub words: &'static str,
    pub lit: Lit,
    pub live: bool,
    pub what: Do<V>,
    pub face: Face,
    /// Its name beside the icon, for one that has it there: `words`, or
    /// what is shorter.
    pub short: Option<&'static str>,
    /// The kinds there are of what it does, dropped from a narrow part of
    /// its own after it.
    pub kinds: Option<(&'static str, &'static str, Do<V>)>,
    /// It changes nothing in the file, so a file that is only read has it.
    pub reads: bool,
    /// The keys that do the same, where `words` does not end in them: those
    /// a person may have changed.
    pub keys: String,
}

/// What a group of tools is for, told by its icons' ink: the words, how
/// they and the page lie, how a thing looks, what is put in, and what is
/// counted. The rest is in the row's own ink.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hue {
    Text,
    Lay,
    Look,
    Put,
    Data,
    Plain,
}

impl Hue {
    /// The ink, a quiet one: most of the way from the row's own.
    fn ink(self, theme: &Theme) -> Hsla {
        let inks = if theme.mode.is_dark() { &crate::look::INKS_DARK } else { &crate::look::INKS_LIGHT };
        let ink = match self {
            Hue::Text => inks.blue,
            Hue::Lay => inks.teal,
            Hue::Look => inks.violet,
            Hue::Put => inks.gold,
            Hue::Data => inks.green,
            Hue::Plain => return theme.muted_foreground,
        };
        mix(theme.muted_foreground, rgb(ink).into(), 0.75)
    }
}

/// A group of tools.
pub struct Set<V: 'static> {
    pub hue: Hue,
    pub tools: Vec<Tool<V>>,
}

/// A tool that runs a command of the engine's.
pub fn does<V>(id: &'static str, icon: &'static str, words: &'static str, cmd: &'static str, with: Value) -> Tool<V> {
    Tool { id, icon, words, lit: Lit::Off, live: true, what: Do::Run(cmd, with), face: Face::Icon, short: None, kinds: None, reads: false, keys: String::new() }
}

/// One that drops a menu.
pub fn menu<V>(id: &'static str, icon: &'static str, words: &'static str, rows: Vec<Entry>) -> Tool<V> {
    Tool { id, icon, words, lit: Lit::Off, live: true, what: Do::Menu(rows), face: Face::Icon, short: None, kinds: None, reads: false, keys: String::new() }
}

/// One the view answers itself.
pub fn call<V>(id: &'static str, icon: &'static str, words: &'static str, act: Act<V>) -> Tool<V> {
    Tool { id, icon, words, lit: Lit::Off, live: true, what: Do::Call(act), face: Face::Icon, short: None, kinds: None, reads: false, keys: String::new() }
}

impl<V> Tool<V> {
    pub fn lit(mut self, on: bool) -> Self {
        self.lit = if on { Lit::On } else { Lit::Off };
        self
    }
    pub fn part(mut self, lit: Lit) -> Self {
        self.lit = lit;
        self
    }
    pub fn live(mut self, live: bool) -> Self {
        self.live = live;
        self
    }
    pub fn face(mut self, face: Face) -> Self {
        self.face = face;
        self
    }
    /// What it is called beside its icon.
    pub fn short(mut self, words: &'static str) -> Self {
        self.short = Some(words);
        self
    }
    /// A part after it that drops the kinds of what it does: its id, its
    /// tooltip, and what a press on it does.
    pub fn kinds(mut self, id: &'static str, words: &'static str, what: Do<V>) -> Self {
        self.kinds = Some((id, words, what));
        self
    }
    pub fn reads(mut self) -> Self {
        self.reads = true;
        self
    }
    pub fn keys(mut self, keys: impl Into<String>) -> Self {
        self.keys = keys.into();
        self
    }

    /// Its name beside its icon, for one that has it there.
    fn said(&self) -> Option<SharedString> {
        let said = self.short.filter(|_| !matches!(self.face, Face::Words(..)))?;
        Some(if said == self.words { plain(said) } else { t(said).to_string() }.trim_end_matches('…').to_string().into())
    }

    /// How much of a row it takes, with the gap after it, and how much of
    /// that is its name.
    fn wide(&self, cx: &App) -> (f32, f32) {
        let (own, name) = match self.face {
            Face::Words(_, wide) => (wide + 6., 0.),
            _ => match self.said() {
                Some(said) => {
                    let own = measure(&said, words_size(), FontWeight::NORMAL, cx) + said_w() + GAP;
                    (own, own - step())
                }
                None => (step(), 0.),
            },
        };
        (own + if self.kinds.is_some() { kinds_w() } else { 0. }, name)
    }
}

/// Tools that each stand as an icon.
pub fn set<V>(hue: Hue, tools: Vec<Tool<V>>) -> Set<V> {
    Set { hue, tools }
}

/// Tools that each have their name beside them.
pub fn named<V>(hue: Hue, mut tools: Vec<Tool<V>>) -> Set<V> {
    for tool in &mut tools {
        tool.short.get_or_insert(tool.words);
    }
    set(hue, tools)
}

/// A row of a menu that runs a command of the engine's: its id is the
/// command and what it is given (`command`).
pub fn row(cmd: &str, with: Value, icon: &'static str, words: impl Into<SharedString>) -> Entry {
    Entry::choice(format!("{cmd} {with}"), icon, words)
}

pub fn row_on(cmd: &str, with: Value, icon: &'static str, words: impl Into<SharedString>, chosen: bool) -> Entry {
    Entry::Choice { id: format!("{cmd} {with}").into(), icon, label: words.into(), picture: false, chosen }
}

/// The command a menu's row runs, where it is one that does.
pub fn command(id: &str) -> Option<(&str, Value)> {
    let (cmd, with) = id.split_once(' ')?;
    Some((cmd, serde_json::from_str(with).ok()?))
}

/// What a view keeps of its pages.
pub struct Kept<P> {
    /// The page showing, and the one before a thing's own was turned to.
    pub on: P,
    back: P,
    /// How far each page's tools have come in, those on their way out too.
    come: RefCell<Vec<(P, Glide)>>,
    /// Where the line under the name showing is among them.
    at: Cell<Glide>,
    /// The thing's name last drawn, for its going.
    named: Cell<(&'static str, &'static str)>,
    /// How tall the rows under the first stand, on their way out and away,
    /// and from one page's to another's; whether they were out when last
    /// drawn, and whether it was here that they were turned.
    tall: Cell<Glide>,
    was_out: Cell<Option<bool>>,
    turned: Cell<bool>,
    /// How many tools of each row have their names beside their icons, as
    /// last drawn.
    beside: RefCell<Vec<((P, usize), usize)>>,
    /// The same as last drawn, for what stands under them.
    stood: Cell<f32>,
}

impl<P: Copy + PartialEq> Kept<P> {
    pub fn new(on: P) -> Self {
        Kept { on, back: on, come: Default::default(), at: Cell::new(Glide::rest(0., HOVER)), named: Cell::new(("icons/shapes.svg", "")), tall: Cell::new(Glide::rest(0., FOLD_ANIM)), was_out: Cell::new(None), turned: Cell::new(false), beside: Default::default(), stood: Cell::new(0.) }
    }

    /// The rows under the first put out or away, in every file: this one's
    /// glide, and another's are as they should be when it shows.
    fn turn_all(&self) {
        let out = !all_out();
        ALL.with(|all| all.set(Some(out)));
        crate::on(|ui| ui.all_tools = Some(out));
        self.turned.set(true);
    }

    /// How many tools of a row have their names, `of` so much room: those
    /// that have it, and one that had gone only with `BACK` to spare.
    fn named(&self, row: (P, usize), room: f32, of: impl Fn(f32) -> usize) -> usize {
        let mut all = self.beside.borrow_mut();
        let now = of(room);
        match all.iter_mut().find(|(r, _)| *r == row) {
            Some((_, was)) => {
                *was = if now > *was { of(room - BACK).max(*was) } else { now };
                *was
            }
            None => {
                all.push((row, now));
                now
            }
        }
    }

    /// How tall the rows under the first stand now, with `rows` of them.
    fn tall(&self, rows: usize) -> Glide {
        let out = all_out();
        let to = if out { rows as f32 * next_h() } else { 0. };
        let mut glide = self.tall.get();
        if self.was_out.replace(Some(out)) == Some(out) || self.turned.take() {
            glide.head(to);
        } else {
            glide = Glide::rest(to, FOLD_ANIM);
        }
        self.tall.set(glide);
        glide
    }

    /// How tall the tools stand over the sheet, as last drawn.
    pub fn stood(&self) -> f32 {
        first_h() + self.stood.get()
    }

    pub fn turn(&mut self, to: P) {
        if self.on != to {
            // One not drawn since the last turn is where it was headed.
            let come = self.come.get_mut();
            if !come.iter().any(|(page, _)| *page == self.on) {
                come.push((self.on, Glide::rest(1., HOVER).soft()));
            }
            self.on = to;
        }
    }

    /// How far a page's tools have come, and whether they are on their way.
    fn come(&self, page: P) -> (f32, bool) {
        let mut come = self.come.borrow_mut();
        let to = if page == self.on { 1. } else { 0. };
        let at = match come.iter().position(|(p, _)| *p == page) {
            Some(at) => at,
            // The first page a view shows is there; one turned to comes.
            None => {
                let from = if come.is_empty() { to } else { 0. };
                come.push((page, Glide::rest(from, HOVER).soft()));
                come.len() - 1
            }
        };
        let glide = &mut come[at].1;
        glide.head(to);
        (glide.now(), !glide.done())
    }

    /// The caret, or what is chosen, went to another thing or from one.
    /// `turns` is whether its page is turned to as it is gone into, none
    /// where there is no thing.
    pub fn follow(&mut self, own: P, turns: Option<bool>) {
        if turns == Some(true) {
            if self.on != own {
                self.back = self.on;
            }
            self.turn(own);
        } else if self.on == own {
            self.turn(self.back);
        }
    }
}

/// How the pages are dressed, by the room there is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dress {
    Roomy,
    Tight,
    /// Each its icon, and its name as far as there is room (`pages_named`);
    /// with no room for every icon, the last in a menu after them
    /// (`pages_shown`).
    Icons,
    /// The one showing alone, over a menu of them all.
    One,
    /// Its icon alone, over that menu.
    Mark,
}

impl Dress {
    /// Whether one stands for them all.
    fn alone(self) -> bool {
        matches!(self, Dress::One | Dress::Mark)
    }
}

impl Dress {
    fn pad(self) -> f32 {
        match self {
            Dress::Roomy => 15.,
            Dress::Tight | Dress::Icons => 8.,
            Dress::One | Dress::Mark => 9.,
        }
    }
}

pub trait Ribbon: Sized + 'static {
    type Page: Copy + PartialEq + 'static;
    /// The pages that are always there: each with its icon and its name. The
    /// icon is one that is filled in and moves (`icons::moving::turns`).
    const PAGES: &'static [(Self::Page, &'static str, &'static str)];
    /// The page of the thing the caret is in, or that is chosen.
    const OWN: Self::Page;
    /// The names that page can have, for the room kept for it.
    const THINGS: &'static [&'static str];
    /// The id of the button that puts the rows under the first out and away.
    const MORE: &'static str;

    fn kept(&self) -> &Kept<Self::Page>;
    fn kept_mut(&mut self) -> &mut Kept<Self::Page>;
    /// The thing's icon and name, while there is one.
    fn thing(&self) -> Option<(&'static str, &'static str)>;
    fn sets(&self, page: Self::Page) -> Vec<Set<Self>>;
    fn history(&self) -> Set<Self>;
    /// Tools that stand by themselves (`lone`), for a press to find.
    fn lone_tools(&self) -> Vec<Tool<Self>> {
        Vec::new()
    }
    /// How long the rows of tools are dealt out to be, and how long at most.
    fn long_rows(&self) -> (f32, f32) {
        (ROW, LONG)
    }
    fn anchors(&self) -> &Anchors;
    fn writes(&self) -> bool;
    /// The keyboard goes to the file as a tool is pressed.
    fn ready(&mut self, window: &mut Window, cx: &mut Context<Self>);
    fn command(&mut self, cmd: &str, with: Value, cx: &mut Context<Self>);
    fn drop_menu(&mut self, id: &'static str, under: Bounds<Pixels>, rows: Vec<Entry>, cx: &mut Context<Self>);

    /// Every page and the tools in it, by id and name, for a script.
    fn there_are(&self) -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
        let own = self.thing().map(|(icon, words)| (Self::OWN, icon, words));
        let pages = Self::PAGES.iter().copied().chain(own);
        pages.map(|(page, _, words)| (words, self.shown_sets(page).into_iter().flat_map(|s| s.tools).map(|tool| (tool.id, tool.words)).collect())).collect()
    }

    /// A page's tools, without those that stand somewhere else in the
    /// product's window (`host::stands`).
    fn shown_sets(&self, page: Self::Page) -> Vec<Set<Self>> {
        let mut sets = self.sets(page);
        for set in &mut sets {
            set.tools.retain(|tool| crate::host::stands(tool.id));
        }
        sets.retain(|s| !s.tools.is_empty());
        sets
    }

    /// What a tool does, found again as it is pressed: what it was drawn
    /// from may have changed since.
    fn press_tool(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let sets = std::iter::once(self.history()).chain(std::iter::once(set(Hue::Plain, self.lone_tools()))).chain(self.shown_sets(self.kept().on));
        let known = |tool: &Tool<Self>| tool.live && (tool.id == id || tool.kinds.as_ref().is_some_and(|k| k.0 == id));
        let Some(tool) = sets.flat_map(|s| s.tools).find(known) else { return };
        self.ready(window, cx);
        let (at, what) = match tool.kinds {
            Some((kinds, _, what)) if kinds == id => (kinds, what),
            _ => (tool.id, tool.what),
        };
        match what {
            Do::Run(cmd, with) => self.command(cmd, with, cx),
            Do::Call(act) => act(self, window, cx),
            Do::Menu(list) => {
                let under = self.anchors().borrow().get(at).copied();
                if let Some(under) = under {
                    self.drop_menu(at, under, list, cx);
                }
            }
        }
    }

    /// A row chosen in the menu at a row's end: the tool it is, its card
    /// dropped from `what`, the button the menu came from. Or a page, from
    /// the menu of them.
    fn press_folded(&mut self, what: &'static str, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = id.strip_prefix("page:").and_then(|ix| ix.parse::<usize>().ok()) {
            let to = Self::PAGES.get(ix).map_or(Self::OWN, |(page, ..)| *page);
            self.kept_mut().turn(to);
            cx.notify();
            return;
        }
        let known = self.shown_sets(self.kept().on).into_iter().chain(std::iter::once(self.history())).flat_map(|s| s.tools).flat_map(|tool| std::iter::once(tool.id).chain(tool.kinds.map(|k| k.0))).find(|tool| *tool == id);
        let Some(tool) = known else { return };
        if self.anchors().borrow().contains_key(what) {
            crate::office_ui::under_more(self.anchors(), tool, what);
        }
        self.press_tool(tool, window, cx);
    }
}

/// A tool's name with no keys after it, for a menu's row.
fn plain(words: &'static str) -> String {
    let words = t(words);
    match words.rfind(['(', '（']) {
        Some(at) if words.ends_with([')', '）']) => words[..at].trim_end().to_string(),
        _ => words.to_string(),
    }
}

/// Tools as rows of a menu, those that can be done now, with the kinds of
/// what one does after it.
fn entries<'a, V: 'static>(tools: impl Iterator<Item = &'a Tool<V>>, writes: bool) -> Vec<Entry> {
    let mut out = Vec::new();
    for tool in tools.filter(|tool| tool.live && (tool.reads || writes)) {
        out.push(Entry::Choice { id: format!("tool:{}", tool.id).into(), icon: tool.icon, label: plain(tool.words).into(), picture: false, chosen: tool.lit == Lit::On });
        out.extend(tool.kinds.as_ref().map(|(id, words, _)| Entry::choice(format!("tool:{id}"), tool.icon, plain(words))));
    }
    out
}

/// One tool, as its face has it, with so much of its name.
fn face<V: Ribbon>(v: &V, tool: &Tool<V>, hue: Hue, share: f32, theme: &Theme, cx: &mut Context<V>) -> AnyElement {
    let (id, live, words) = (tool.id, tool.live && (tool.reads || v.writes()), t(tool.words));
    let a = v.anchors();
    let (said, ink) = (tool.said().filter(|_| share > 0.), hue.ink(theme));
    // With its name there, the tooltip has what the name leaves out: the
    // keys, or the rest of the words.
    let whole = || if tool.keys.is_empty() { words.to_string() } else { format!("{words} ({})", tool.keys) };
    let hint: Option<SharedString> = match &said {
        None => Some(whole().into()),
        Some(said) if !tool.keys.is_empty() && words == said.as_ref() => Some(tool.keys.clone().into()),
        Some(said) if plain(tool.words).trim_end_matches('…') == said.as_ref() => words.rfind(['(', '（']).filter(|_| words.ends_with([')', '）'])).map(|at| words[at..].trim_matches(['(', ')', '（', '）']).to_string().into()),
        Some(_) => Some(whole().into()),
    };
    let said = said.map(|words| Name { wide: measure(&words, words_size(), FontWeight::NORMAL, cx), words, share });
    let button = match &tool.face {
        Face::Icon => strip_tool(id, tool.icon, said, hint, None, ink, tool.lit, live, theme).child(anchor(a, id)),
        Face::Color(color) => strip_tool(id, tool.icon, said, hint, Some(*color), ink, tool.lit, live, theme).child(anchor(a, id)),
        // A face that is not here says what stands in for it.
        Face::Words(said, wide) => {
            let shown = id.ends_with("-font").then(|| crate::office_faces::set_in(said)).flatten();
            drop_button(id, said.clone(), shown.map_or_else(|| SharedString::from(words), SharedString::from), *wide, live, a, theme)
        }
    };
    let press = |id: &'static str, d: Stateful<Div>, cx: &mut Context<V>| {
        d.when(live, |d| {
            d.on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                this.press_tool(id, window, cx);
            }))
        })
    };
    let button = press(id, button, cx);
    match &tool.kinds {
        Some((id, words, _)) => h_flex().flex_shrink_0().child(button).child(press(id, kinds_button(id, t(words), live, a, theme), cx)).into_any_element(),
        None => button.into_any_element(),
    }
}

/// A tool in the order of its page: its group, its place in it, and how
/// wide it is with the gap after it, its name's part of that apart too.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Unit {
    set: usize,
    at: usize,
    wide: f32,
    name: f32,
}

/// Tools with their icons alone.
fn bare(units: &[Unit]) -> Vec<Unit> {
    units.iter().map(|u| Unit { wide: u.wide - u.name, name: 0., ..*u }).collect()
}

/// How many of a row's tools, from its first, have room for their names with
/// every tool in the row. The names go one at a time from the right, where
/// the tools used least are: a whole group's at once left its icons far
/// apart in the room the names had.
fn named_of(units: &[Unit], room: f32) -> usize {
    let mut wide = long(units);
    for at in (0..units.len()).rev() {
        if wide <= room {
            return at + 1;
        }
        wide -= units[at].name;
    }
    0
}

/// How long tools stand side by side, a hairline between two groups.
fn long(units: &[Unit]) -> f32 {
    units.iter().map(|u| u.wide).sum::<f32>() + units.windows(2).filter(|w| w[0].set != w[1].set).count() as f32 * hairline_w() - if units.is_empty() { 0. } else { GAP }
}

/// The gap after a tool, which `Unit::wide` has in it.
const GAP: f32 = 2.;

/// A page's tools dealt out into rows, by their own widths and nothing of
/// the window's: as few as hold them at `row`, or at `most` where that
/// spares a row past the second, each as near as can be to as long as the
/// others, and broken between groups where that costs little.
fn rows_of(units: &[Unit], (row, most_long): (f32, f32)) -> Vec<std::ops::Range<usize>> {
    let n = units.len();
    if n == 0 {
        return Vec::new();
    }
    let needed = |most: f32| {
        let (mut rows, mut from) = (1, 0);
        for to in 1..n {
            if long(&units[from..=to]) > most {
                (rows, from) = (rows + 1, to);
            }
        }
        rows
    };
    let (mut most, mut rows) = (row, needed(row));
    if rows > 2 && needed(most_long) < rows {
        (most, rows) = (most_long, needed(most_long));
    }
    let even = long(units) / rows as f32;
    let cost = |from: usize, to: usize| {
        let w = long(&units[from..to]);
        // A group is parted only where the rows would be far from even
        // without it, and one tool alone from its group sooner not at all.
        let split = to < n && units[to - 1].set == units[to].set;
        let lone = split && (to - 1 == 0 || units[to.max(2) - 2].set != units[to].set || units.get(to + 1).is_none_or(|u| u.set != units[to].set));
        let over = if w > most && to - from > 1 { 1e9 } else { 0. };
        // Nor does one stand in a row by itself where another can go with it.
        let single = to - from == 1;
        (even - w).powi(2) + if lone { 260f32.powi(2) } else if split { 150f32.powi(2) } else { 0. } + if single { 600f32.powi(2) } else { 0. } + over
    };
    // The best way to end a row at each tool, a row more at a time.
    let mut best: Vec<f32> = (0..=n).map(|to| if to == 0 { f32::INFINITY } else { cost(0, to) }).collect();
    let mut from: Vec<Vec<usize>> = Vec::new();
    for _ in 1..rows {
        let mut next = vec![f32::INFINITY; n + 1];
        let mut back = vec![0; n + 1];
        for to in 1..=n {
            for mid in 1..to {
                let c = best[mid] + cost(mid, to);
                if c < next[to] {
                    (next[to], back[to]) = (c, mid);
                }
            }
        }
        from.push(back);
        best = next;
    }
    let mut out = Vec::new();
    let mut to = n;
    for back in from.iter().rev() {
        out.push(back[to]..to);
        to = back[to];
    }
    out.push(0..to);
    out.reverse();
    out
}

/// Tools in rows of at most `room`, the first as full as it can be, since it
/// is all there is while the rest is folded, and the others alike.
fn filled(units: &[Unit], room: f32) -> Vec<std::ops::Range<usize>> {
    let Some(first) = (1..=units.len()).rev().find(|n| *n == 1 || long(&units[..*n]) <= room) else { return Vec::new() };
    // A group is not parted where the ones before it fill most of the row and
    // one tool of it alone would stand on either side: two of it in the first
    // row are two more to reach while the rest is folded.
    let whole = (1..first).rev().find(|n| units[*n - 1].set != units[*n].set);
    let parted = first < units.len() && units[first - 1].set == units[first].set;
    let first = whole.filter(|n| {
        let group = units[*n..].iter().take_while(|u| u.set == units[*n].set).count();
        parted && long(&units[..*n]) >= room * 0.72 && (first - n < 2 || group - (first - n) < 2)
    }).unwrap_or(first);
    // The last tool alone in the row after it takes one more down with it.
    let first = if units.len() - first == 1 && first > 2 { first - 1 } else { first };
    // Little left for one more row is shared out with the first.
    if first < units.len() && long(&units[first..]) < long(&units[..first]) * 0.4 {
        return rows_of(units, (room, room));
    }
    std::iter::once(0..first).chain(rows_of(&units[first..], (room, room)).into_iter().map(|r| r.start + first..r.end + first)).collect()
}

/// A page's rows in so much `room`: dealt out as
/// they are at their best where they fit; in less room, more rows, up to
/// `ROWS`; then `ROWS` with the names giving way; then `MOST` of icons alone,
/// the last of them longer than the room, and what it has no room for in its
/// menu. A press moves nothing: the first row is the first tools of the page
/// whether the rest are out or not.
fn deal(units: &[Unit], (row, most): (f32, f32), room: f32) -> Vec<std::ops::Range<usize>> {
    let best = rows_of(units, (row, most));
    let holds = |rows: &[std::ops::Range<usize>], units: &[Unit]| rows.iter().all(|r| long(&units[r.clone()]) <= room);
    if holds(&best, units) {
        return best;
    }
    let named = filled(units, most.min(room));
    // Names so long that one tool stands in a row by itself give way too.
    let company = units.len() < 3 || named.iter().all(|r| r.len() > 1);
    if named.len() <= ROWS && holds(&named, units) && company {
        return named;
    }
    let icons = bare(units);
    // As long as the names had been, so the fewest go.
    if best.len() <= ROWS && holds(&best, &icons) {
        let more = rows_of(units, (long(units) / ROWS as f32 + 40., f32::MAX));
        return if more.len() > best.len() && more.len() <= ROWS && holds(&more, &icons) { more } else { best };
    }
    let mut rows = filled(&icons, room);
    if rows.len() > MOST {
        let from = rows[MOST - 1].start;
        rows.truncate(MOST - 1);
        rows.push(from..units.len());
    }
    rows
}

/// How many of a row's tools stand in so much room: all, or as many as
/// leave room for the button that has the rest.
fn shown_of(units: &[Unit], room: f32) -> usize {
    if long(units) <= room {
        return units.len();
    }
    (0..units.len()).rev().find(|n| long(&units[..*n]) + GAP + button() <= room).unwrap_or(0)
}

/// What is undone and done again, for the left end of the row of names.
pub fn history<V: Ribbon>(v: &V, cx: &mut Context<V>) -> AnyElement {
    let theme = cx.theme().clone();
    let tools = v.history().tools;
    h_flex().gap(px(2.)).children(tools.iter().map(|tool| face(v, tool, Hue::Plain, 1., &theme, cx)).collect::<Vec<_>>()).into_any_element()
}

/// One tool that stands by itself at an end of the row, with its name or without, and how wide it is.
pub fn lone<V: Ribbon>(v: &V, tool: &Tool<V>, hue: Hue, named: bool, cx: &mut Context<V>) -> (AnyElement, f32) {
    let theme = cx.theme().clone();
    let (wide, name) = tool.wide(cx);
    let share = chosen(&format!("{}:named", tool.id), named);
    (div().child(face(v, tool, hue, share, &theme, cx)).when(share > 0. && share < 1., |d| d.child(next_frame())).into_any_element(), wide - name * (1. - share))
}

pub fn history_w<V: Ribbon>(v: &V) -> f32 {
    v.history().tools.len() as f32 * step()
}

/// A page's rows: the first, and those under it.
struct Page {
    first: Div,
    under: Vec<Div>,
}

/// A page's rows in a window `whole` wide, and how much of the first is taken
/// at its two ends: the button at its right has its room at both, so the
/// tools are in the window's middle with it and without. Among pages it is
/// there on a page of one row too while the rows are out, and its room is kept
/// on every page and either way: a press of it moves no tool.
fn dealt<V: Ribbon>(v: &V, units: &[Unit], whole: f32, ends: Option<(f32, f32, f32)>) -> (Vec<std::ops::Range<usize>>, (f32, f32, f32)) {
    let rows = |ends: (f32, f32, f32)| deal(units, v.long_rows(), (whole - ends.0 - ends.1).max(0.));
    let Some((left, right, spare)) = ends else {
        let ends = (step() + APART, step() + APART, 0.);
        return (rows(ends), ends);
    };
    let with = |more: f32| (left + APART, right + more + APART, spare);
    let alone = with(0.);
    let one = rows(alone);
    if one.len() < 2 {
        return (one, alone);
    }
    let beside = with(step());
    (rows(beside), beside)
}

/// The rows of a page `whole` wide, the under ones only where they show.
/// Their middle is `aside` of the window's, as far as `ends` leave room for
/// it: how much of the first row is taken at its left and its right, and how
/// much of the room between no name comes back for (`bar`).
fn page_rows<V: Ribbon>(v: &V, page: V::Page, whole: f32, aside: f32, ends: Option<(f32, f32, f32)>, theme: &Theme, cx: &mut Context<V>) -> (Page, usize) {
    let sets = v.shown_sets(page);
    let units = units_of(&sets, cx);
    let shared = ends.is_some();
    let (mut rows, ends) = dealt(v, &units, whole, ends);
    let between = (whole - ends.0 - ends.1).max(0.);
    // A first row between two ends too close for it has what it has room for,
    // and the rows under it, which have none beside them, the whole window.
    let parted = shared && rows.len() > 1 && rows_of(&units, v.long_rows()).iter().any(|r| long(&units[r.clone()]) > between);
    let edge = button() - icon_w();
    if parted {
        // With no room for one tool there is the button to the rows alone.
        let icons = bare(&units);
        let first = Some(filled(&icons, between)[0].end).filter(|n| long(&icons[..*n]) <= between).unwrap_or(0);
        let under = deal(&units[first..], v.long_rows(), whole - 2. * edge);
        rows = std::iter::once(0..first).chain(under.into_iter().map(|r| r.start + first..r.end + first)).collect();
    }
    // Every row is as long as the longest, or as the room.
    let place = |rows: &[std::ops::Range<usize>], ends: (f32, f32, f32)| {
        let longest = rows.iter().map(|r| long(&units[r.clone()])).fold(0., f32::max);
        let wide = longest.min(whole - ends.0 - ends.1).max(0.);
        // All the room there is and not the row's own length, which a name gone
    // would never have `BACK` to spare in: it stayed away in the widest window.
    let names = whole - ends.0 - ends.1 - ends.2;
        (((whole - wide) / 2. + aside).min(whole - ends.1 - wide).max(ends.0).round(), wide, names)
    };
    let (first, under) = if parted { (place(&rows[..1], ends), place(&rows[1..], (edge, edge, 0.))) } else { (place(&rows, ends), place(&rows, ends)) };
    let shown = all_out() || v.kept().tall.get().now() > 0.;
    let mut drawn = rows.iter().enumerate().take(if shown { rows.len() } else { 1 }).map(|(ix, r)| line(v, &sets, &units[r.clone()], (page, ix), if ix == 0 { first } else { under }, theme, cx)).collect::<Vec<_>>().into_iter();
    (Page { first: drawn.next().unwrap_or_else(div), under: drawn.collect() }, rows.len().saturating_sub(1))
}

/// One row, `wide` from its first tool's edge to its last one's and `from`
/// the window's: what room is over goes between the tools, most of it between the groups.
fn line<V: Ribbon>(v: &V, sets: &[Set<V>], units: &[Unit], (page, ix): (V::Page, usize), (from, wide, names): (f32, f32, f32), theme: &Theme, cx: &mut Context<V>) -> Div {
    if units.is_empty() {
        return div();
    }
    let icons = bare(units);
    let n = shown_of(&icons, wide);
    let tool = |u: &Unit| &sets[u.set].tools[u.at];
    let named = v.kept().named((page, ix), names, |room| named_of(units, room));
    // How much of each name is there. One goes and comes over a moment, and
    // never past the room there is: a window drawn in fast takes them faster.
    let shares: Vec<f32> = units.iter().enumerate().map(|(at, u)| if u.name > 0. { chosen(&format!("{}:named", tool(u).id), at < named) } else { 0. }).collect();
    let taken = |on: bool| (0..n).filter(|at| (*at < named) == on).map(|at| units[at].name * shares[at]).sum::<f32>();
    let left = (wide - long(&icons[..n]) - if n < units.len() { GAP + button() } else { 0. }).max(0.);
    let (stay, go) = (taken(true), taken(false));
    let fit = |all: f32, room: f32| if all > room { (room / all).max(0.) } else { 1. };
    let (stays, goes) = (fit(stay, left), fit(go, (left - stay).max(0.)));
    let share = |at: usize| {
        let s = shares[at] * if at < named { stays } else { goes };
        if s < 0.02 { 0. } else { s }
    };
    let moving = shares.iter().any(|s| *s > 0. && *s < 1.);
    let space = |least: f32, grows: f32| {
        let mut d = div().flex_shrink_0().w(px(least)).h(px(1.));
        d.style().flex_grow = Some(grows);
        d
    };
    // A button's icon stands in from its edge, and a control with a border
    // does not: the rows are flush by what is seen.
    let edge = (button() - icon_w()) / 2.;
    let inset = |u: Option<&Unit>, end: f32| u.map_or(end, |u| if matches!(tool(u).face, Face::Words(..)) { 0. } else { end });
    let (before, after) = (inset(units.first(), edge), if n < units.len() { edge } else { inset(units.last(), edge + 2. * share(n - 1)) });
    let mut row = h_flex().flex_shrink_0().items_center().w(px(wide + before + after)).ml(px(from - before)).when(moving, |d| d.child(next_frame()));
    for (at, u) in units[..n].iter().enumerate() {
        if at > 0 {
            row = if units[at - 1].set == u.set { row.child(space(GAP, 1.)) } else { row.child(space(hairline_w() / 2., 2.)).child(hairline(theme)).child(space(hairline_w() / 2., 2.)) };
        }
        row = row.child(face(v, tool(u), sets[u.set].hue, share(at), theme, cx));
    }
    if n < units.len() {
        let rest = &units[n..];
        let mut list: Vec<Entry> = Vec::new();
        for part in rest.chunk_by(|a, b| a.set == b.set) {
            let part = entries(part.iter().map(tool), v.writes());
            if !list.is_empty() && !part.is_empty() {
                list.push(Entry::Rule);
            }
            list.extend(part);
        }
        let id = REST[ix.min(REST.len() - 1)];
        let on = if rest.iter().any(|u| tool(u).lit == Lit::On) { Lit::On } else { Lit::Off };
        let live = !list.is_empty();
        row = row.child(space(GAP, 1.)).child(fold_button(id, "icons/ellipsis.svg", t("More"), on, live, v.anchors(), theme).when(live, |d| {
            d.on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                let under = this.anchors().borrow().get(id).copied();
                if let Some(under) = under {
                    this.drop_menu(id, under, list.clone(), cx);
                }
            }))
        }));
    }
    row
}

impl Page {
    fn draw(self) -> Div {
        v_flex()
            .size_full()
            .child(h_flex().w_full().h(px(first_h())).flex_shrink_0().child(self.first))
            .children(self.under.into_iter().map(|row| h_flex().w_full().h(px(next_h())).flex_shrink_0().items_start().child(row)))
    }
}

/// The tools of the page showing, `whole` wide. A page turned to comes in
/// over the last one, which goes at the same time: the rows are never bare
/// between the two. The rows under the first come out from beneath it, and
/// what stands under them follows (`Kept::stood`). Their middle is `aside`
/// of the row's, as far as there is room.
pub fn tools<V: Ribbon>(v: &V, whole: f32, aside: f32, cx: &mut Context<V>) -> AnyElement {
    rows(v, whole, aside, None, cx).into_any_element()
}

/// A page's tools in their order, each with how wide it is.
fn units_of<V>(sets: &[Set<V>], cx: &App) -> Vec<Unit> {
    sets.iter().enumerate().flat_map(|(set, s)| s.tools.iter().enumerate().map(move |(at, tool)| (set, at, tool))).map(|(set, at, tool)| {
        let (wide, name) = tool.wide(cx);
        Unit { set, at, wide, name }
    }).collect()
}

/// Whether every tool of the first row has room between two ends, its icon
/// alone.
pub fn icons_fit<V: Ribbon>(v: &V, whole: f32, ends: (f32, f32), cx: &App) -> bool {
    let units = units_of(&v.shown_sets(v.kept().on), cx);
    let rows = rows_of(&units, v.long_rows());
    let more = if rows.len() > 1 { step() } else { 0. };
    rows.first().is_none_or(|r| long(&bare(&units[r.clone()])) <= whole - ends.0 - ends.1 - more - 2. * APART)
}

/// The tools of a file with one page, and what stands at the first row's two
/// ends, each with how wide it is. `spare` is what an end has given up for
/// the tools to stay, which no name comes back for.
pub fn bar<V: Ribbon>(v: &V, whole: f32, aside: f32, left: (AnyElement, f32), right: (AnyElement, f32), spare: f32, cx: &mut Context<V>) -> AnyElement {
    let end = || h_flex().absolute().top_0().h(px(first_h()));
    rows(v, whole, aside, Some((left.1, right.1, spare)), cx).child(end().left_0().child(left.0)).child(end().right_0().child(right.0)).into_any_element()
}

fn rows<V: Ribbon>(v: &V, whole: f32, aside: f32, ends: Option<(f32, f32, f32)>, cx: &mut Context<V>) -> Div {
    let theme = cx.theme().clone();
    let kept = v.kept();
    let (page, under) = page_rows(v, kept.on, whole, aside, ends, &theme, cx);
    // Out, a page of one row keeps the second one's room, so turning to it, or
    // choosing a thing with a page of its own, does not move the file.
    let under = if all_out() && ends.is_none() { under.max(1) } else { under };
    let glide = kept.tall(under);
    kept.stood.set(glide.now());
    let (come, coming) = kept.come(kept.on);
    let leaving = leaving_pages(v);
    // A thing that is gone took its tools with it, and there is nothing to
    // come in over.
    let come = if leaving.is_empty() { 1. } else { come };
    let leaving: Vec<_> = leaving.into_iter().enumerate().map(|(ix, (page, come))| div().id(("page-tools-leaving", ix)).absolute().inset_0().opacity(come).child(page_rows(v, page, whole, aside, ends, &theme, cx).0.draw())).collect();
    let going = !leaving.is_empty();
    let more = (under > 0).then(|| {
        let out = all_out();
        turn_button(V::MORE, out, if out { t("Fewer Tools") } else { t("All Tools") }, &theme)
            .absolute()
            .top(px((first_h() - button()) / 2.))
            .right(px(ends.map_or(0., |e| e.1)))
            .on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.kept().turn_all();
                cx.notify();
                // Every window has them out, or none.
                cx.refresh_windows();
            }))
    });
    div()
        .relative()
        .w_full()
        .h(px(first_h() + glide.now()))
        .flex_shrink_0()
        .overflow_hidden()
        .children(leaving)
        // What is going is out of the pointer's reach.
        .when(going, |d| d.child(div().absolute().inset_0().occlude()))
        .child(div().absolute().inset_0().opacity(come).child(page.draw()))
        .children(more)
        .when(coming || going || !glide.done(), |d| d.child(next_frame()))
}

/// The pages on their way out that still have tools to draw.
fn leaving_pages<V: Ribbon>(v: &V) -> Vec<(V::Page, f32)> {
    let kept = v.kept();
    let pages = V::PAGES.iter().map(|(page, ..)| *page).chain(std::iter::once(V::OWN));
    pages.filter(|page| *page != kept.on && kept.come.borrow().iter().any(|(p, _)| p == page)).map(|page| (page, kept.come(page).0)).filter(|(page, come)| *come > 0. && (*page != V::OWN || v.thing().is_some())).collect()
}

/// How wide words stand, in points: measured once.
pub fn measure(words: &str, size: f32, weight: FontWeight, cx: &App) -> f32 {
    measure_in(cx.theme().font_family.clone(), words, size, weight, cx)
}

/// The same in a face of its own.
pub fn measure_in(family: SharedString, words: &str, size: f32, weight: FontWeight, cx: &App) -> f32 {
    let key = (family.clone(), format!("{size}{}{words}", weight.0));
    if let Some(wide) = WIDE.with(|w| w.borrow().get(&key).copied()) {
        return wide;
    }
    // Laid out as it will be: letters added up one by one came out short of a
    // long word, whose last one was cut.
    let run = TextRun { len: words.len(), font: Font { weight, ..font(family) }, color: Hsla::default(), background_color: None, underline: None, strikethrough: None };
    let wide = f32::from(WindowTextSystem::new(cx.text_system().clone()).layout_line(words, px(size), &[run], None).width).ceil();
    WIDE.with(|w| w.borrow_mut().insert(key, wide));
    wide
}

/// How wide a page's name is beside its icon, with the gap between them.
fn said(words: &str, cx: &App) -> f32 {
    NAME_GAP + measure(t(words), page_words(), FontWeight::SEMIBOLD, cx)
}

/// The same of the longest name the thing's page can have, which its room is
/// kept for.
fn said_own<V: Ribbon>(cx: &App) -> f32 {
    V::THINGS.iter().map(|words| said(words, cx)).fold(0., f32::max)
}

/// How many pages, from the first, have room for their names beside their
/// icons, `names` being how wide each is and the thing's the last. They go one
/// at a time from the right, as the tools' do, and every icon stays.
fn pages_named(names: &[f32], whole: f32, ends: (f32, f32)) -> usize {
    let icon = icon_w() + 2. * Dress::Tight.pad();
    let mut left = whole - ends.0 - ends.1 - 2. * APART - names.len() as f32 * icon;
    names.iter().take_while(|name| {
        left -= **name;
        left >= 0.
    }).count()
}

/// Which of `count` pages stand in so much `room`, an `icon` each and the
/// button to the others as wide: all, or the first ones, the one showing
/// (`on`) in the last one's place where it is none of them. The ones before it
/// stand where they did, whichever is turned to.
fn pages_shown(count: usize, on: usize, room: f32, icon: f32) -> Vec<bool> {
    let fit = (room / icon).max(0.) as usize;
    if fit >= count {
        return vec![true; count];
    }
    let n = fit.saturating_sub(1).max(1);
    (0..count).map(|ix| if on < n { ix < n } else { ix < n - 1 || ix == on }).collect()
}

/// How few of the pages stand beside the button to the others: with less room
/// one stands for them all (`Dress::One`).
const LEAST_PAGES: f32 = 2.;

/// Whether the pages have room between the two ends, dressed so, and with
/// `middle` in the middle of the row as well.
pub fn fits<V: Ribbon>(whole: f32, ends: (f32, f32), dress: Dress, middle: bool, cx: &App) -> bool {
    if dress.alone() {
        return ends.0 + one_wide::<V>(if dress == Dress::One { 1. } else { 0. }, cx) + APART + ends.1 <= whole;
    }
    if dress == Dress::Icons {
        return ends.0 + (LEAST_PAGES + 1.) * (icon_w() + 2. * dress.pad()) + 2. * APART + ends.1 <= whole;
    }
    let pages = V::PAGES;
    let w = |words: f32| icon_w() + 2. * dress.pad() + words;
    let fixed = pages.iter().map(|(.., words)| w(said(words, cx))).sum::<f32>();
    let own = w(said_own::<V>(cx));
    if middle {
        let x = (whole - fixed) / 2.;
        x >= ends.0 + APART && x + fixed + own + APART + ends.1 <= whole
    } else {
        ends.0 + fixed + own + 2. * APART + ends.1 <= whole
    }
}

/// The pages, in a row `whole` wide with `ends` of it taken at its left
/// and its right: each its icon and, while there is room, its name. Those that
/// are always there stand in the row's middle, the thing's after them, moved
/// off the middle only where an end is in the way. The middle is the page's,
/// `aside` of the row's. `least` is how much the ends take with what gives way
/// in them gone, which is what the names' room is counted by: what an end gives
/// up brings none of them back.
pub fn names<V: Ribbon>(v: &V, whole: f32, aside: f32, ends: (f32, f32), least: f32, dress: Dress, cx: &mut Context<V>) -> AnyElement {
    // The one over its menu and the row of them all come in for each other,
    // the one nearly gone as the other comes: the same name stands in both, a
    // little apart, and was seen twice.
    let one = chosen(&format!("{}-pages:one", V::MORE), dress.alone());
    let row = (one < 1.).then(|| each_name(v, whole, aside, ends, least, dress, cx));
    let alone = (one > 0.).then(|| one_name(v, whole, aside, ends, dress, cx));
    if one <= 0. || one >= 1. {
        return row.or(alone).unwrap();
    }
    let part = |share: f32, d: Option<AnyElement>| div().absolute().inset_0().opacity(share).children(d);
    let there = |share: f32| (1.6 * share - 0.6).max(0.);
    let (row, alone) = (part(there(1. - one), row), part(there(one), alone));
    // What is going is under what comes.
    let both = if dress.alone() { [row, alone] } else { [alone, row] };
    div().relative().w(px(whole)).h_full().children(both).child(next_frame()).into_any_element()
}

fn each_name<V: Ribbon>(v: &V, whole: f32, aside: f32, ends: (f32, f32), least: f32, dress: Dress, cx: &mut Context<V>) -> AnyElement {
    let theme = cx.theme().clone();
    let all = V::PAGES;
    let kept = v.kept();
    let thing = v.thing();
    if let Some(named) = thing {
        kept.named.set(named);
    }
    let to = all.iter().position(|(page, ..)| *page == kept.on).unwrap_or(all.len());
    let mut glide = kept.at.get();
    glide.head(to as f32);
    kept.at.set(glide);
    let at = glide.now();
    let from = ends.0 + APART;
    let room = whole - from - APART - ends.1;
    let id = |ix: usize| SharedString::from(format!("{}-page-{ix}", V::MORE));
    // How much of each name is there, and of the room round them all. They go
    // and come over a moment, and never past the room there is.
    let own = kept.named.get();
    let mut says: Vec<f32> = all.iter().map(|(.., words)| said(words, cx)).collect();
    says.push(said_own::<V>(cx));
    let named = kept.named((V::OWN, usize::MAX), whole, |whole| pages_named(&says, whole, (ends.0, least)));
    let roomy = chosen(&format!("{}-pages:roomy", V::MORE), dress == Dress::Roomy);
    let shares: Vec<f32> = (0..says.len()).map(|ix| chosen(&format!("{}:named", id(ix)), ix < named)).collect();
    let tight = icon_w() + 2. * Dress::Tight.pad();
    let more = 2. * (Dress::Roomy.pad() - Dress::Tight.pad());
    // Those with no room are in a menu after the rest, counted by the room
    // there is with what gives way at the ends gone.
    let there = all.len() + usize::from(thing.is_some());
    let shown = pages_shown(there, to.min(there - 1), whole - from - APART - least, tight);
    let rest = shown.contains(&false);
    let mut stands: Vec<f32> = (0..says.len()).map(|ix| chosen(&format!("{}:there", id(ix)), shown.get(ix).copied().unwrap_or(!rest))).collect();
    let menu = chosen(&format!("{}-pages:rest", V::MORE), rest) * tight;
    let on_its_way = stands.iter().any(|s| *s > 0. && *s < 1.) || (menu > 0. && menu < tight);
    // One on its way out has what room the others leave.
    let going = |stands: &[f32], out: bool| stands.iter().enumerate().filter(|(ix, _)| shown.get(*ix).copied().unwrap_or(!rest) != out).map(|(_, s)| s * tight).sum::<f32>();
    let (stay, leave) = (going(&stands, false) + menu, going(&stands, true));
    if rest && leave > 0. {
        let fit = ((room - stay) / leave).clamp(0., 1.);
        stands.iter_mut().enumerate().filter(|(ix, _)| !shown.get(*ix).copied().unwrap_or(false)).for_each(|(_, s)| *s *= fit);
    }
    let count = says.len() as f32;
    // A name on its way out has what room those that stay leave it, and so
    // has the wider pad: a name that stays is never cut for one that goes.
    let pads = count * more * roomy;
    let taken = |on: bool| says.iter().zip(&shares).enumerate().filter(|(ix, _)| (*ix < named) == on).map(|(_, (w, s))| w * s).sum::<f32>() + if (dress == Dress::Roomy) == on { pads } else { 0. };
    let (left, keep, gone) = ((room - count * tight).max(0.), taken(true), taken(false));
    let fit = |all: f32, room: f32| if all > room { (room / all).max(0.) } else { 1. };
    let (keeps, goes) = (fit(keep, left), fit(gone, (left - keep).max(0.)));
    let moving = on_its_way || (roomy > 0. && roomy < 1.) || shares.iter().any(|s| *s > 0. && *s < 1.);
    let pad = Dress::Tight.pad() + more / 2. * roomy * if dress == Dress::Roomy { keeps } else { goes };
    let share = |ix: usize| {
        let s = shares[ix] * if ix < named { keeps } else { goes };
        if s < 0.02 { 0. } else { s }
    };
    let mut each = Vec::with_capacity(says.len());
    let mut long = 0.;
    for (ix, says) in says.iter().enumerate() {
        let wide = (icon_w() + 2. * pad + says * share(ix)) * stands[ix];
        each.push((long, wide));
        long += wide;
    }
    // The thing's name is as wide as it is, not as the widest there is.
    let own_says = said(own.1, cx);
    each[all.len()].1 = (icon_w() + 2. * pad + own_says * share(all.len())) * stands[all.len()];
    // The button to the others comes after the last there is.
    let menu_at = each[all.len()].0 + if thing.is_some() { each[all.len()].1 } else { 0. };
    long = long.max(menu_at + menu);
    let fixed = each[all.len()].0 + (menu_at + menu - each[all.len()].0) * (menu / tight);
    let x = ((whole - fixed) / 2. + aside).min(from + room - long).max(from).round();
    let span = |ix: usize| (each[ix].0 + pad, (each[ix].1 - 2. * pad).max(0.));
    let (a, b) = (span(at.floor() as usize), span((at.ceil() as usize).min(all.len())));
    let way = at.fract();
    let (line_x, line_w) = (a.0 + (b.0 - a.0) * way, a.1 + (b.1 - a.1) * way);
    let pages = all.iter().copied().chain(std::iter::once((V::OWN, own.0, own.1)));
    let words: Vec<_> = pages
        .enumerate()
        .map(|(ix, (page, icon, words))| {
            let id = id(ix);
            let live = (page != V::OWN || thing.is_some()) && (!rest || shown.get(ix).copied().unwrap_or(false));
            let alive = chosen(&format!("{id}:live"), live);
            let near = (1. - (at - ix as f32).abs()).clamp(0., 1.);
            let ink = mix(theme.muted_foreground, theme.foreground, lit(&id).max(near));
            let (x, w) = each[ix];
            let share = share(ix);
            let wide = if ix == all.len() { own_says } else { says[ix] };
            // Filled in and moving as it is turned to, as one of a few is.
            let icon = turned(&id, icon, ix == to);
            div()
                .id(id.clone())
                .absolute()
                .top_0()
                .left(px(x))
                .w(px(w))
                .h_full()
                .flex()
                .items_center()
                .pl(px(pad))
                .whitespace_nowrap()
                .text_size(px(page_words()))
                .font_weight(FontWeight::SEMIBOLD)
                // Gone before its icon is cut by the room it still has.
                .text_color(ink.opacity(alive * (2. * stands[ix] - 1.).max(0.)))
                .when(stands[ix] < 1., |d| d.overflow_hidden())
                .when(alive > 0. && alive < 1., |d| d.child(next_frame()))
                .child(hover_layer(id))
                .when(live, |d| {
                    d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.kept_mut().turn(page);
                        cx.notify();
                    }))
                })
                .when(live && ix >= named, |d| d.managed_tooltip(move |window, cx| tip(t(words), window, cx)))
                .child(Icon::default().path(icon).with_size(px(icon_w())).flex_shrink_0())
                .when(share > 0. && !words.is_empty(), |d| {
                    let name = div().flex_shrink_0().pl(px(NAME_GAP * share)).child(t(words));
                    d.child(if share < 1. { name.w(px(wide * share)).overflow_hidden().opacity(share) } else { name })
                })
        })
        .collect();
    let button = (menu > 0.).then(|| {
        let list: Vec<Entry> = all.iter().copied().chain(thing.map(|(icon, words)| (V::OWN, icon, words))).enumerate().filter(|(ix, _)| !shown[*ix]).map(|(ix, (_, icon, words))| Entry::choice(format!("tool:page:{ix}"), icon, t(words))).collect();
        fold_button(PAGES_REST, "icons/ellipsis.svg", t("More"), Lit::Off, rest, v.anchors(), &theme).when(rest, |d| {
            d.on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                let under = this.anchors().borrow().get(PAGES_REST).copied();
                if let Some(under) = under {
                    this.drop_menu(PAGES_REST, under, list.clone(), cx);
                }
            }))
        })
    });
    div()
        .absolute()
        .top_0()
        .left(px(x))
        .w(px(long))
        .h_full()
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation()
        })
        .children(words)
        .children(button.map(|b| div().absolute().top_0().left(px(menu_at)).w(px(menu)).h_full().flex().items_center().justify_center().overflow_hidden().opacity(menu / tight).child(b)))
        .child(div().absolute().bottom_0().left(px(line_x)).w(px(line_w)).h(px(LINE_H)).rounded(px(LINE_H / 2.)).bg(theme.primary))
        .when(moving || !glide.done(), |d| d.child(next_frame()))
        .into_any_element()
}

/// How wide the one that stands for them all is, `share` of its name there:
/// room for the longest, so another page's name moves nothing.
fn one_wide<V: Ribbon>(share: f32, cx: &App) -> f32 {
    let name = V::PAGES.iter().map(|(.., words)| said(words, cx)).fold(said_own::<V>(cx), f32::max);
    name * share + icon_w() + 2. * Dress::One.pad() + icon_w()
}

/// The name of the page showing, over a menu of them all.
fn one_name<V: Ribbon>(v: &V, whole: f32, aside: f32, ends: (f32, f32), dress: Dress, cx: &mut Context<V>) -> AnyElement {
    let theme = cx.theme().clone();
    let share = 1. - chosen(&format!("{}-pages:mark", V::MORE), dress == Dress::Mark);
    let wide = one_wide::<V>(share, cx);
    let least = ends.0 + APART;
    let x = ((whole - wide) / 2. + aside).min(whole - ends.1 - APART - wide).max(least).round();
    let (on, thing) = (v.kept().on, v.thing());
    let pages: Vec<_> = V::PAGES.iter().copied().chain(thing.map(|(icon, words)| (V::OWN, icon, words))).collect();
    let (icon, words) = pages.iter().find(|(page, ..)| *page == on).map_or(("icons/pencil.svg", ""), |(_, icon, words)| (*icon, t(words)));
    let list: Vec<Entry> = pages.iter().enumerate().map(|(ix, (page, icon, words))| Entry::Choice { id: format!("tool:page:{ix}").into(), icon, label: t(words).into(), picture: false, chosen: *page == on }).collect();
    h_flex()
        .id(PAGES_MENU)
        .absolute()
        .left(px(x))
        .w(px(wide))
        .h_full()
        .justify_center()
        .items_center()
        .gap(px(NAME_GAP))
        .whitespace_nowrap()
        .text_size(px(page_words()))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.foreground)
        .cursor_pointer()
        .lights(PAGES_MENU, theme.foreground.opacity(0.07))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation()
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            swallow_click(window, cx);
            let under = this.anchors().borrow().get(PAGES_MENU).copied();
            if let Some(under) = under {
                this.drop_menu(PAGES_MENU, under, list.clone(), cx);
            }
        }))
        .child(anchor(v.anchors(), PAGES_MENU))
        .child(Icon::default().path(icons::moving::worn(icon, true)).with_size(px(icon_w())).flex_shrink_0())
        .when(share > 0., |d| d.child(div().min_w_0().overflow_hidden().opacity(share).child(words)))
        .when(share > 0. && share < 1., |d| d.child(next_frame()))
        .when(share <= 0., |d| d.managed_tooltip(move |window, cx| tip(words, window, cx)))
        .child(Icon::default().path("icons/chevron-down.svg").with_size(px(11.)).text_color(theme.muted_foreground))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{bare, long, named_of, pages_named, pages_shown, deal, rows_of, shown_of, Kept, Unit, button, BACK, GAP, LONG, MOST, ROW};

    fn page(sets: &[&[f32]]) -> Vec<Unit> {
        sets.iter().enumerate().flat_map(|(set, each)| each.iter().enumerate().map(move |(at, wide)| Unit { set, at, wide: *wide, name: 0. })).collect()
    }

    /// The rows hold every tool once and in order, none longer than a row
    /// is, and are near to one length; a page of a few tools is one row.
    #[test]
    fn a_pages_tools_are_dealt_out_evenly() {
        let few = page(&[&[100., 100.], &[60.; 4]]);
        assert_eq!(rows_of(&few, (ROW, LONG)), [0..6]);
        let many = page(&[&[104., 110., 62.], &[30.; 8], &[90., 110.], &[30.; 5], &[45., 45., 30., 30., 30.], &[70.; 5], &[70.; 4], &[60.; 7], &[100., 90.], &[90., 70., 70.]]);
        let rows = rows_of(&many, (ROW, LONG));
        assert_eq!((rows[0].start, rows.last().unwrap().end), (0, many.len()));
        assert!(rows.windows(2).all(|w| w[0].end == w[1].start), "{rows:?}");
        let longs: Vec<f32> = rows.iter().map(|r| long(&many[r.clone()])).collect();
        let (least, most) = (longs.iter().copied().fold(f32::MAX, f32::min), longs.iter().copied().fold(0., f32::max));
        assert_eq!(rows.len(), 3, "{longs:?}");
        assert!(most <= LONG && least > most * 0.7, "{longs:?}");
        // A tool wider than a row has one of its own.
        assert_eq!(rows_of(&page(&[&[ROW + 200.], &[50.]]), (ROW, LONG)).len(), 2);
        assert!(rows_of(&[], (ROW, LONG)).is_empty());
    }

    /// The names go one at a time from the right, then the tools; and
    /// all the way in no step leaves the row longer than its room.
    #[test]
    fn the_names_go_before_the_tools_do() {
        let named = |set: usize, at: usize| Unit { set, at, wide: 90., name: 60. };
        let icon = |set: usize, at: usize| Unit { set, at, wide: 30., name: 0. };
        let row = [named(0, 0), named(0, 1), icon(1, 0), named(2, 0), named(2, 1), named(3, 0)];
        let whole = long(&row);
        assert_eq!((named_of(&row, whole), named_of(&row, whole - 1.), named_of(&row, whole - 61.), named_of(&row, whole - 181.), named_of(&row, whole - 301.)), (6, 5, 4, 1, 0));
        let icons = bare(&row);
        assert_eq!(long(&icons), whole - 5. * 60.);
        for room in 0..=whole as usize {
            let room = room as f32;
            let (n, k) = (shown_of(&icons, room), named_of(&row, room));
            assert!(n == row.len() || k == 0, "a name is there and a tool is not, in {room}");
            let with: f32 = row[..k].iter().map(|u| u.name).sum();
            assert!(n < row.len() || long(&icons) + with <= room, "{room}");
        }
        // Gone, a name wants a little more to come back.
        let kept = Kept::new(());
        let of = |room: f32| kept.named(((), 0), room, |r| named_of(&row, r));
        assert_eq!((of(whole), of(whole - 1.), of(whole), of(whole + BACK)), (6, 5, 5, 6));
    }

    /// The pages' names go one at a time from the right, the thing's first,
    /// and none comes back while the row is drawn in.
    #[test]
    fn a_pages_name_goes_before_its_icon() {
        let names = [40., 50., 60., 70.];
        let of = |whole: usize| pages_named(&names, whole as f32, (100., 160.));
        assert_eq!((of(1200), of(0)), (4, 0));
        let each: Vec<usize> = (0..1200).map(of).collect();
        assert!(each.windows(2).all(|w| w[1] == w[0] || w[1] == w[0] + 1), "{each:?}");
    }

    /// In any room the rows hold every tool in order, all but the last of the
    /// most there are fit, and the first has what there is room for.
    #[test]
    fn a_narrow_window_has_more_rows() {
        let named = |n: usize, wide: f32| -> Vec<Unit> { (0..n).map(|ix| Unit { set: ix / 5, at: ix % 5, wide, name: wide - 30. }).collect() };
        for units in [page(&[&[104., 110., 62.], &[30., 30., 44., 30., 30.], &[30.; 5], &[44., 44., 30., 30., 30.], &[30.; 24]]), named(16, 110.)] {
            for room in (120..1400).step_by(7) {
                let room = room as f32;
                let rows = deal(&units, (ROW, LONG), room);
                assert!(rows.len() <= MOST && rows[0].start == 0 && rows[rows.len() - 1].end == units.len() && rows.windows(2).all(|w| w[0].end == w[1].start), "{room}: {rows:?}");
                let icons = bare(&units);
                assert!(rows[..rows.len() - 1].iter().all(|r| r.len() == 1 || long(&icons[r.clone()]) <= room), "{room}: {rows:?}");
                assert!(room < 330. || rows.iter().all(|r| r.len() > 1), "one alone in {room}: {rows:?}");
            }
        }
        // Bold is in the first row while there is room for it.
        let home = page(&[&[104., 110., 62.], &[30., 30., 44., 30., 30.], &[30.; 30]]);
        assert!(deal(&home, (ROW, LONG), 400.)[0].end > 5);
        assert_eq!(deal(&home, (ROW, LONG), long(&home[..5]))[0].end, 5);
    }

    /// The pages go into the menu one at a time from the right, never the one
    /// showing, and none before it moves for being turned to.
    #[test]
    fn the_pages_go_one_at_a_time() {
        let of = |room: f32, on: usize| pages_shown(7, on, room, 33.);
        assert!(of(7. * 33., 0).iter().all(|s| *s));
        for on in 0..7 {
            let counts: Vec<usize> = (66..240).map(|room| of(room as f32, on)).map(|s| { assert!(s[on]); s.iter().filter(|s| **s).count() }).collect();
            assert!(counts.windows(2).all(|w| w[1] == w[0] || w[1] == w[0] + 1 || (w[0], w[1]) == (5, 7)), "{counts:?}");
        }
        let (a, b) = (of(140., 0), of(140., 5));
        assert_eq!((a, b), (vec![true, true, true, false, false, false, false], vec![true, true, false, false, false, true, false]));
    }

    /// Short of room a row keeps its first tools, with the button's room.
    #[test]
    fn what_has_no_room_is_in_the_rows_menu() {
        let row = page(&[&[50.; 4], &[80.; 2]]);
        assert_eq!(shown_of(&row, long(&row)), 6);
        let n = shown_of(&row, long(&row) - 1.);
        assert_eq!(n, 5);
        assert!(long(&row[..n]) + GAP + button() < long(&row));
        assert_eq!(shown_of(&row, 10.), 0);
    }
}
