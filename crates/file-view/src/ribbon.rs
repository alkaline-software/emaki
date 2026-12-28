//! The tools of Word, Excel and PowerPoint: the pages of tools by their
//! names, under them a row of what the page showing is reached for most,
//! and, unfolded from that row's right end, the rows of its other tools.
//! What the tools are is each view's own (`Ribbon::sets`), said once and
//! drawn as a button or as a row of a menu.
//!
//! What is in a row is the page's (`Ribbon::breaks`), at every width, and the
//! rows of a page begin and end under one another. In less room the names
//! beside the icons go, one at a time from the right (`named_of`), and the
//! lists narrow to their icons (`signs_in`). Then the groups do, from the
//! right: each is one button that drops its tools (`grouped`), so everything
//! is a press away and where it was. Only with every group a button, and
//! still no room, are the last of them in the menu at the row's end
//! (`shown_of`).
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
use crate::office_ui::{button, by_rows, drop_box, fold_button, hairline, hairline_w, icon_w, kinds_button, kinds_w, said_w, step, strip_tool, turn_button, words_size, Lit, Name};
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
/// What a row's own menu is called, a row each.
const REST: [&str; 8] = ["tools-rest-1", "tools-rest-2", "tools-rest-3", "tools-rest-4", "tools-rest-5", "tools-rest-6", "tools-rest-7", "tools-rest-8"];
/// A group that is one button, by its place in the page.
const GROUPS: [&str; 24] = [
    "tools-group-1", "tools-group-2", "tools-group-3", "tools-group-4", "tools-group-5", "tools-group-6", "tools-group-7", "tools-group-8",
    "tools-group-9", "tools-group-10", "tools-group-11", "tools-group-12", "tools-group-13", "tools-group-14", "tools-group-15", "tools-group-16",
    "tools-group-17", "tools-group-18", "tools-group-19", "tools-group-20", "tools-group-21", "tools-group-22", "tools-group-23", "tools-group-24",
];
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
    static WIDE: RefCell<Wide> = RefCell::default();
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
    /// The ink, a quiet one: most of the way from the row's own. The words'
    /// is a blue of its own by day: the one words of code have is next to the
    /// lines' teal, and a page of the two read as one color.
    fn ink(self, theme: &Theme) -> Hsla {
        let inks = if theme.mode.is_dark() { &crate::look::INKS_DARK } else { &crate::look::INKS_LIGHT };
        let ink = match self {
            Hue::Text if theme.mode.is_dark() => inks.blue,
            Hue::Text => 0x2F62B5,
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

    /// How much of a row it takes with all it has, the gap after it too; how
    /// much of that is its name; and, for a list with words in it, how much
    /// they can give, and how much more they do as its icon stands for them.
    fn unit(&self, (set, at): (usize, usize), cx: &App) -> Unit {
        let more = if self.kinds.is_some() { kinds_w() } else { 0. };
        let unit = |wide: f32, name: f32, gives: f32, box_: f32| Unit { set, at, wide: wide + more, name, gives, words: box_ };
        match (&self.face, self.said()) {
            (Face::Words(_, wide), _) => {
                let least = box_least(*wide);
                unit(wide + BOX_GAP, 0., wide - least, least + BOX_GAP - step())
            }
            (_, Some(said)) => {
                let own = measure(&said, words_size(), FontWeight::NORMAL, cx) + said_w() + GAP;
                unit(own, own - step(), 0., 0.)
            }
            _ => unit(step(), 0., 0., 0.),
        }
    }
}

/// The gap after a list with words in it.
const BOX_GAP: f32 = 6.;

/// How narrow a list `wide` at its best still says something: a name that is
/// cut, a size that is whole.
fn box_least(wide: f32) -> f32 {
    if wide > 80. { (wide * 0.7).round() } else { wide - 8. }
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
    /// Each its name, and no icon: the tools under them have those.
    Roomy,
    Tight,
    /// The one showing its name, and the others theirs as far as there is
    /// room, their icons in place of them after that; with no room for every
    /// icon, the last in a menu after them (`pages_laid`). They begin at the
    /// row's left end.
    Icons,
    /// The one showing alone, over a menu of them all.
    One,
    /// Its icon alone, over that menu.
    Mark,
}

impl Dress {
    /// Whether one stands for them all.
    pub(crate) fn alone(self) -> bool {
        matches!(self, Dress::One | Dress::Mark)
    }
}

impl Dress {
    fn pad(self) -> f32 {
        match self {
            Dress::Roomy => 10.,
            Dress::Tight | Dress::Icons => 7.,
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
    /// Whether the pages stand by name over the tools, for a person to turn.
    const PAGED: bool = true;
    /// The id of the button that puts the rows under the first out and away.
    const MORE: &'static str;

    fn kept(&self) -> &Kept<Self::Page>;
    fn kept_mut(&mut self) -> &mut Kept<Self::Page>;
    /// The thing's icon and name, while there is one.
    fn thing(&self) -> Option<(&'static str, &'static str)>;
    fn sets(&self, page: Self::Page) -> Vec<Set<Self>>;
    /// The tools a page's rows under the first begin with. What is in a row is
    /// settled here, by the page: no width of the window and no language moves
    /// a tool to another row, or adds one.
    fn breaks(&self, page: Self::Page) -> &'static [&'static str];
    fn history(&self) -> Set<Self>;
    /// Tools that stand by themselves (`lone`), for a press to find.
    fn lone_tools(&self) -> Vec<Tool<Self>> {
        Vec::new()
    }
    fn anchors(&self) -> &Anchors;
    fn writes(&self) -> bool;
    /// The field in the place of a control's words, while they are written over there; with nothing in it where the card dropped from it has the field.
    fn written(&self, _id: &'static str, _cx: &mut Context<Self>) -> Option<AnyElement> {
        None
    }
    /// The keyboard goes to the file as a tool is pressed.
    fn ready(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// The same, for a tool that may find what is being written still open.
    fn ready_for(&mut self, _id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.ready(window, cx);
    }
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
        self.shown_rows(page).0
    }

    /// The same, and which of them each row begins with, counted from the
    /// page's first. Where a row's own first tool stands somewhere else the
    /// next one begins it.
    fn shown_rows(&self, page: Self::Page) -> (Vec<Set<Self>>, Vec<usize>) {
        let (mut sets, breaks) = (self.sets(page), self.breaks(page));
        let starts = starts(sets.iter().flat_map(|s| &s.tools).map(|tool| tool.id), breaks, crate::host::stands);
        for set in &mut sets {
            set.tools.retain(|tool| crate::host::stands(tool.id));
        }
        sets.retain(|s| !s.tools.is_empty());
        (sets, starts)
    }

    /// What a tool does, found again as it is pressed: what it was drawn
    /// from may have changed since.
    fn press_tool(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let sets = std::iter::once(self.history()).chain(std::iter::once(set(Hue::Plain, self.lone_tools()))).chain(self.shown_sets(self.kept().on));
        let known = |tool: &Tool<Self>| tool.live && (tool.id == id || tool.kinds.as_ref().is_some_and(|k| k.0 == id));
        let Some(tool) = sets.flat_map(|s| s.tools).find(known) else { return };
        self.ready_for(id, window, cx);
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

/// Where a page's rows begin, counted in the tools that stand in it.
fn starts(tools: impl Iterator<Item = &'static str>, breaks: &[&str], stands: impl Fn(&str) -> bool) -> Vec<usize> {
    let (mut out, mut count, mut due) = (Vec::new(), 0, true);
    for id in tools {
        due |= breaks.contains(&id);
        if stands(id) {
            if due {
                out.push(count);
            }
            (count, due) = (count + 1, false);
        }
    }
    out
}

/// A tool's name with no keys after it, for a menu's row.
pub(crate) fn plain(words: &'static str) -> String {
    let words = t(words);
    match words.rfind(['(', '（']) {
        Some(at) if words.ends_with([')', '）']) => words[..at].trim_end().to_string(),
        _ => words.to_string(),
    }
}

/// How wide words have been found to be, by their face, size and weight.
type Wide = std::collections::HashMap<(SharedString, u32, u32), std::collections::HashMap<String, f32>>;

/// The tools of a page known by their ids as rows of a menu, a line between
/// two groups: made as they are asked for, since a row that is narrow would
/// make several lists at every frame.
fn listed<V: Ribbon>(v: &V, page: V::Page, ids: &[&'static str]) -> Vec<Entry> {
    let mut list: Vec<Entry> = Vec::new();
    for set in v.shown_sets(page) {
        let part = entries(set.tools.iter().filter(|tool| ids.contains(&tool.id)), v.writes());
        if !list.is_empty() && !part.is_empty() {
            list.push(Entry::Rule);
        }
        list.extend(part);
    }
    list
}

/// Whether a menu of tools would have any.
fn any_live<V: Ribbon>(v: &V, tools: &[&Tool<V>]) -> bool {
    tools.iter().any(|tool| tool.live && (tool.reads || v.writes()))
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

/// One tool, as its face has it, with so much of its name. A list with words
/// in it is as wide as `stands` says, and has as much of them, its icon in
/// their place with none.
fn face<V: Ribbon>(v: &V, tool: &Tool<V>, hue: Hue, share: f32, stands: Option<(f32, f32)>, theme: &Theme, cx: &mut Context<V>) -> AnyElement {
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
            let shown = id.ends_with("-font").then(|| crate::office_faces::set_in_for(said, crate::office_faces::For::of(id))).flatten();
            let (wide, there) = stands.unwrap_or((*wide, 1.));
            drop_box(id, tool.icon, said.clone(), shown.map_or_else(|| SharedString::from(words), SharedString::from), (wide, there), live, v.written(id, cx), a, theme)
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

/// A tool in the order of its page: its group, its place in it, and how wide
/// it is with all it has and the gap after it. Of that `name` is its name's
/// part, `gives` what a list's words can do without, and `words` what is
/// saved past that by its icon in their place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Unit {
    set: usize,
    at: usize,
    wide: f32,
    name: f32,
    gives: f32,
    words: f32,
}

/// Tools with no more than they need to stand in a row: no names, the lists
/// narrow, the first `signs` of those with a long word in them icons alone.
fn lean(units: &[Unit], signs: usize) -> Vec<Unit> {
    let mut left = signs;
    units
        .iter()
        .map(|u| {
            let sign = left > 0 && long_words(u);
            left -= usize::from(sign);
            Unit { wide: u.wide - u.name - u.gives - if sign { u.words } else { 0. }, name: 0., gives: 0., ..*u }
        })
        .collect()
}

/// A list whose icon can stand for it: a style's or a face's name, never a
/// size, which is short and read.
fn long_words(u: &Unit) -> bool {
    u.words > 0. && u.wide > 80.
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

/// How many of a row's lists are icons, the first of them first: as few as
/// leave room for every tool of the row, and all of them before a tool is
/// folded away.
fn signs_in(units: &[Unit], room: f32) -> usize {
    let lists = units.iter().filter(|u| long_words(u)).count();
    (0..lists).find(|signs| long(&lean(units, *signs)) <= room).unwrap_or(lists)
}

/// A whole group in the place of its tools (`Unit::at`).
const GROUP: usize = usize::MAX;

/// How wide such a button is: an icon and an arrow.
pub(crate) fn group_w() -> f32 {
    button() + 10.
}

/// A row with as many of its groups as have to be one button each, from the
/// right, where the tools used least are; and whether any is. A group no wider
/// than the button stays as it is, and the last to fold keeps as many of its
/// tools before the button as there is room for, which then has the rest.
fn grouped(units: &[Unit], room: f32) -> (Vec<Unit>, bool) {
    let mut now = lean(units, usize::MAX);
    if long(&now) <= room {
        return (units.to_vec(), false);
    }
    let mut any = false;
    let groups: Vec<usize> = units.chunk_by(|a, b| a.set == b.set).map(|g| g[0].set).collect();
    for set in groups.into_iter().rev() {
        let tools: Vec<Unit> = now.iter().filter(|u| u.set == set).copied().collect();
        if tools.len() < 2 || tools.iter().map(|u| u.wide).sum::<f32>() <= group_w() + GAP {
            continue;
        }
        let at = now.iter().position(|u| u.set == set).unwrap_or(0);
        now.retain(|u| u.set != set);
        now.insert(at, Unit { set, at: GROUP, wide: group_w() + GAP, ..Default::default() });
        any = true;
        let mut over = room - long(&now);
        if over >= 0. {
            for (k, u) in tools.iter().enumerate().take(tools.len() - 2) {
                over -= u.wide;
                if over < 0. {
                    break;
                }
                now.insert(at + k, *u);
            }
            break;
        }
    }
    // The rest with all they have, for what they give is asked of them again.
    (now.into_iter().map(|u| units.iter().find(|w| (w.set, w.at) == (u.set, u.at)).copied().unwrap_or(u)).collect(), any)
}

/// The rows of `count` tools, by where each begins.
fn rows_of(starts: &[usize], count: usize) -> Vec<std::ops::Range<usize>> {
    starts.iter().zip(starts.iter().skip(1).chain(std::iter::once(&count))).map(|(from, to)| *from..*to).collect()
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
    h_flex().gap(px(2.)).children(tools.iter().map(|tool| face(v, tool, Hue::Plain, 1., None, &theme, cx)).collect::<Vec<_>>()).into_any_element()
}

/// One tool that stands by itself at an end of the row, with its name or without, and how wide it is.
pub fn lone<V: Ribbon>(v: &V, tool: &Tool<V>, hue: Hue, named: bool, cx: &mut Context<V>) -> (AnyElement, f32) {
    let theme = cx.theme().clone();
    let Unit { wide, name, .. } = tool.unit((0, 0), cx);
    let share = chosen(&format!("{}:named", tool.id), named);
    (div().child(face(v, tool, hue, share, None, &theme, cx)).when(share > 0. && share < 1., |d| d.child(next_frame())).into_any_element(), wide - name * (1. - share))
}

/// A page's rows: the first, and those under it.
struct Page {
    first: Div,
    under: Vec<Div>,
}

/// From a row's edge to its first button's icon, so that the icons of every
/// row begin on one line.
fn edge() -> f32 {
    (button() - icon_w()) / 2.
}

/// Where a page's rows stand in a window `whole` wide, the first and those
/// under it. `ends` is how much of the first is taken at its left and its
/// right, `turn` the room of the button to the rest. All are as long as the
/// `longest` of them with all it has, in the window's middle or `aside` of it,
/// so that they begin on one line and end on one; with less room they go to the
/// left end. Those under a first row that has things at its ends begin where it
/// does for as long as they have room so, and then go into the room under the
/// things at its left, a point for a point.
fn places(longest: f32, whole: f32, aside: f32, (left, right): (f32, f32), turn: f32) -> [Stands; 2] {
    let room = (whole - left - right - turn).max(0.);
    let wide = longest.min(room);
    let from = ((whole - wide) / 2. + aside).min(left + room - wide).max(left).round();
    let under = (whole - edge() - longest).min(from).max(edge());
    let under_room = (whole - edge() - under).max(0.);
    [Stands { from, wide, room }, Stands { from: under, wide: longest.min(under_room), room: under_room }]
}

/// The rows of a page `whole` wide, the under ones only where they show, and
/// how many those are. What is in each is the page's (`Ribbon::breaks`), and
/// each gives way by itself (`line`). `ends` is how much of the first row is
/// taken at its left and its right. The button to the rest stands after the
/// tools; among pages its room is kept on every one of them, so that turning
/// to a page moves nothing.
fn page_rows<V: Ribbon>(v: &V, page: V::Page, made: Option<Made<V>>, whole: f32, aside: f32, ends: Option<(f32, f32)>, theme: &Theme, cx: &mut Context<V>) -> (Page, usize) {
    let (sets, starts) = made.unwrap_or_else(|| v.shown_rows(page));
    let units = units_of(&sets, cx);
    let rows = rows_of(&starts, units.len());
    let (left, right) = ends.map_or((0., 0.), |(l, r)| (l + if l > 0. { APART } else { 0. }, r + if r > 0. { APART / 2. } else { 0. }));
    let left = left + if left > 0. { 0. } else { edge() };
    let turn = if ends.is_none() || rows.len() > 1 { step() + edge() } else { 0. };
    let longest = rows.iter().map(|r| long(&units[r.clone()])).fold(0., f32::max);
    let [first, under] = places(longest, whole, aside, (left, right.max(edge())), turn);
    let shown = all_out() || v.kept().tall.get().now() > 0.;
    let mut drawn = rows
        .iter()
        .enumerate()
        .take(if shown { rows.len() } else { 1 })
        .map(|(ix, r)| line(v, &sets, &units[r.clone()], (page, ix), if ix == 0 { first } else { under }, theme, cx))
        .collect::<Vec<_>>()
        .into_iter();
    (Page { first: drawn.next().unwrap_or_else(div), under: drawn.collect() }, rows.len().saturating_sub(1))
}

/// Where a row stands: from where, how wide, and how much room there is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stands {
    from: f32,
    wide: f32,
    room: f32,
}

/// How much of what a row has over goes between two tools of a group: up to
/// `FLUSH` to have it as long as the other row, and `NEAR` where that is not
/// enough and it is a row of its own length. Four times it goes between two
/// groups.
const FLUSH: f32 = 18.;
const NEAR: f32 = 6.;

/// Among how many shares what a row has over is divided: one to a gap in a
/// group, four to one between two.
fn joints(units: &[Unit]) -> f32 {
    units.windows(2).map(|w| if w[0].set == w[1].set { 1. } else { 4. }).sum()
}

/// How long a row is and where it begins, with `over` more room than its tools
/// want, `apart` of the way (0 to 1) from flush with the other row to as long
/// as it is by itself. By itself it stands in the middle of the room it had
/// where it has `all` its tools with all they have, and at its beginning where
/// it is giving way, so its first tool stays where it was.
fn by_itself(over: f32, joints: f32, apart: f32, all: bool, (wide, from): (f32, f32)) -> (f32, f32) {
    let less = (over - joints * NEAR).max(0.) * apart;
    (wide - less, if all { (from + less / 2.).round() } else { from })
}

/// One row, from its first tool's edge to its last one's. In less room than
/// it wants the names beside its icons go first, from the right; then its
/// lists narrow, and stand as icons one by one; then its groups are a button
/// each; and only then do the last of them go into a menu at its own end. What room is over goes between the tools,
/// most of it between the groups. A row much shorter than the other is not drawn
/// out to its length: six tools across a window of 1280 were six words with
/// holes between them (December 2026).
fn line<V: Ribbon>(v: &V, sets: &[Set<V>], units: &[Unit], (page, ix): (V::Page, usize), stands: Stands, theme: &Theme, cx: &mut Context<V>) -> Div {
    if units.is_empty() {
        return div();
    }
    let Stands { from, wide, room } = stands;
    let (all, whole_long) = (units, long(units));
    let (units, folds) = grouped(all, wide);
    let units = &units[..];
    // With a group folded the lists are icons and stay so, whatever room that left.
    let signs = if folds { units.len() } else { signs_in(units, wide) };
    let tool = |u: &Unit| &sets[u.set].tools[if u.at == GROUP { 0 } else { u.at }];
    // What its button has: those of it that do not stand in the row.
    let of = |set: usize| all.iter().filter(move |w| w.set == set && !units.iter().any(|u| (u.set, u.at) == (w.set, w.at)));
    // A list goes to its icon and comes back over a moment.
    let mut left = signs;
    let worded: Vec<f32> = units
        .iter()
        .map(|u| {
            if u.words <= 0. {
                return 1.;
            }
            let sign = left > 0 && long_words(u);
            left -= usize::from(sign);
            chosen(&format!("{}:worded", tool(u).id), !sign)
        })
        .collect();
    let mut icons = lean(units, signs);
    for (at, u) in icons.iter_mut().enumerate() {
        u.wide = units[at].wide - units[at].name - units[at].gives - units[at].words * (1. - worded[at]);
    }
    let n = shown_of(&lean(units, signs), wide);
    let mut left = (wide - long(&icons[..n]) - if n < units.len() { GAP + button() } else { 0. }).max(0.);
    let gives = |at: usize| units[at].gives * worded[at];
    let give = (0..n).map(gives).sum::<f32>();
    let grown = if give > 0. { (left / give).min(1.) } else { 0. };
    left -= give * grown;
    let mut whole = units.to_vec();
    lean(units, signs).iter().zip(&mut whole).filter(|(l, u)| u.words > 0. && l.wide < u.wide - u.gives).for_each(|(l, u)| u.wide = l.wide);
    let named = v.kept().named((page, ix), room, |room| if folds { 0 } else { named_of(&whole, room) });
    // How much of each name is there. One goes and comes over a moment, and
    // never past the room there is: a window drawn in fast takes them faster.
    let shares: Vec<f32> = units.iter().enumerate().map(|(at, u)| if u.name > 0. { chosen(&format!("{}:named", tool(u).id), at < named) } else { 0. }).collect();
    let taken = |on: bool| (0..n).filter(|at| (*at < named) == on).map(|at| units[at].name * shares[at]).sum::<f32>();
    let (stay, go) = (taken(true), taken(false));
    let fit = |all: f32, room: f32| if all > room { (room / all).max(0.) } else { 1. };
    let (stays, goes) = (fit(stay, left), fit(go, (left - stay).max(0.)));
    let share = |at: usize| {
        let s = shares[at] * if at < named { stays } else { goes };
        if s < 0.02 { 0. } else { s }
    };
    let moving = shares.iter().chain(&worded).any(|s| *s > 0. && *s < 1.);
    let rest = if n < units.len() { 1. } else { 0. };
    let over = (left - (0..n).map(|at| units[at].name * share(at)).sum::<f32>()).max(0.);
    let shares_of = (joints(&units[..n]) + rest).max(1.);
    let apart = chosen(&format!("{}-row-{ix}:{}", V::MORE, tool(&units[0]).id), over > shares_of * FLUSH);
    let moving = moving || (apart > 0. && apart < 1.);
    let (wide, from) = by_itself(over, shares_of, apart, whole_long <= wide, (wide, from));
    let space = |least: f32, grows: f32| {
        let mut d = div().flex_shrink_0().w(px(least)).h(px(1.));
        d.style().flex_grow = Some(grows);
        d
    };
    // A button's icon stands in from its edge, and a control with a border
    // does not: the rows are flush by what is seen.
    let boxed = |at: usize| units[at].at != GROUP && matches!(tool(&units[at]).face, Face::Words(..));
    let before = if boxed(0) { edge() * (1. - worded[0]) } else { edge() };
    let after = if n < units.len() || n == 0 { edge() } else if boxed(n - 1) { 0. } else { edge() + 2. * share(n - 1) };
    let mut row = h_flex().flex_shrink_0().items_center().w(px(wide + before + after)).ml(px(from - before)).when(moving, |d| d.child(next_frame()));
    for (at, u) in units[..n].iter().enumerate() {
        if at > 0 {
            row = if units[at - 1].set == u.set { row.child(space(GAP, 1.)) } else { row.child(space(hairline_w() / 2., 2.)).child(hairline(theme)).child(space(hairline_w() / 2., 2.)) };
        }
        if u.at == GROUP {
            row = row.child(group_button(v, page, of(u.set).map(|u| tool(u)).collect(), sets[u.set].hue, GROUPS[u.set.min(GROUPS.len() - 1)], theme, cx));
            continue;
        }
        let list = boxed(at).then(|| (icons[at].wide - BOX_GAP * worded[at] - GAP * (1. - worded[at]) + gives(at) * grown, worded[at]));
        row = row.child(face(v, tool(u), sets[u.set].hue, share(at), list, theme, cx));
    }
    if n < units.len() {
        // A group among them is all its tools again.
        let rest: Vec<Unit> = units[n..].iter().flat_map(|u| if u.at == GROUP { of(u.set).copied().collect() } else { vec![*u] }).collect();
        let rest: Vec<&Tool<V>> = rest.iter().map(tool).collect();
        let id = REST[ix.min(REST.len() - 1)];
        let on = if rest.iter().any(|tool| tool.lit == Lit::On) { Lit::On } else { Lit::Off };
        let live = any_live(v, &rest);
        let ids: Vec<&'static str> = rest.iter().map(|tool| tool.id).collect();
        row = row.child(space(GAP, 1.)).child(fold_button(id, "icons/ellipsis.svg", t("More"), on, live, v.anchors(), theme).when(live, |d| {
            d.on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                let under = this.anchors().borrow().get(id).copied();
                if let Some(under) = under {
                    this.drop_menu(id, under, listed(this, page, &ids), cx);
                }
            }))
        }));
    }
    row
}

/// The button that stands for several: an icon and an arrow, `group_w` wide.
#[allow(clippy::too_many_arguments)]
pub(crate) fn one_button(id: &'static str, icon: &'static str, words: SharedString, ink: Hsla, lit: Lit, live: bool, anchors: &Anchors, theme: &Theme) -> Stateful<Div> {
    strip_tool(id, icon, None, Some(words), None, ink, lit, live, theme)
        .w(px(group_w()))
        .gap(px(3.))
        .child(anchor(anchors, id))
        .child(Icon::default().path("icons/chevron-down.svg").with_size(px(9.)).text_color(theme.muted_foreground.opacity(if live { 1. } else { 0.4 })))
}

/// A page's tools and where its rows begin (`Ribbon::shown_rows`).
pub(crate) type Made<V> = (Vec<Set<V>>, Vec<usize>);

/// The tools of the page showing, made once for `all_stand` and `bar`.
pub(crate) fn made<V: Ribbon>(v: &V) -> Made<V> {
    v.shown_rows(v.kept().on)
}

/// Whether every group of the first row stands in it between two ends, as a
/// button at the least: until then what is at the ends gives way.
pub(crate) fn all_stand<V: Ribbon>((sets, starts): &Made<V>, whole: f32, ends: (f32, f32), cx: &App) -> bool {
    let units = units_of(sets, cx);
    let rows = rows_of(&starts, units.len());
    let turn = if rows.len() > 1 { step() + edge() } else { edge() };
    let Some(first) = rows.first() else { return true };
    let room = whole - ends.0 - ends.1 - turn - 1.5 * APART;
    let (units, folds) = grouped(&units[first.clone()], room);
    !folds || long(&lean(&units, units.len())) <= room
}

/// A group as one button: the icon of what is on in it, or its first tool's,
/// and what it drops has all of them by name.
fn group_button<V: Ribbon>(v: &V, page: V::Page, tools: Vec<&Tool<V>>, hue: Hue, id: &'static str, theme: &Theme, cx: &mut Context<V>) -> AnyElement {
    let on = tools.iter().find(|tool| tool.lit == Lit::On && tool.live);
    let icon = on.or(tools.first()).map_or("icons/ellipsis.svg", |tool| tool.icon);
    let live = any_live(v, &tools);
    let ids: Vec<&'static str> = tools.iter().map(|tool| tool.id).collect();
    let more = if tools.len() > 3 { "…" } else { "" };
    let words = tools.iter().take(3).map(|tool| plain(tool.words).trim_end_matches('…').to_string()).collect::<Vec<_>>().join(", ") + more;
    one_button(id, icon, words.into(), hue.ink(theme), if on.is_some() { Lit::On } else { Lit::Off }, live, v.anchors(), theme)
        .when(live, |d| {
            d.on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                let under = this.anchors().borrow().get(id).copied();
                if let Some(under) = under {
                    this.drop_menu(id, under, listed(this, page, &ids), cx);
                }
            }))
        })
        .into_any_element()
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
    rows(v, None, whole, aside, None, cx).into_any_element()
}

/// A page's tools in their order, each with how wide it is.
fn units_of<V>(sets: &[Set<V>], cx: &App) -> Vec<Unit> {
    sets.iter().enumerate().flat_map(|(set, s)| s.tools.iter().enumerate().map(move |(at, tool)| (set, at, tool))).map(|(set, at, tool)| tool.unit((set, at), cx)).collect()
}

/// Whether every tool of the first row stands between two ends with all it
/// has, its name too: until then what is at the ends gives way.
pub fn all_said<V: Ribbon>(v: &V, whole: f32, ends: (f32, f32), cx: &App) -> bool {
    let (sets, starts) = v.shown_rows(v.kept().on);
    let units = units_of(&sets, cx);
    let rows = rows_of(&starts, units.len());
    let turn = if rows.len() > 1 { step() } else { 0. };
    rows.first().is_none_or(|r| long(&units[r.clone()]) <= whole - ends.0 - ends.1 - turn - 2. * APART)
}

/// The tools of a file with one page, and what stands at the first row's two
/// ends, each with how wide it is.
pub fn bar<V: Ribbon>(v: &V, whole: f32, aside: f32, left: (AnyElement, f32), right: (AnyElement, f32), cx: &mut Context<V>) -> AnyElement {
    bar_of(v, made(v), whole, aside, left, right, cx)
}

/// The same, of tools made already (`made`).
pub(crate) fn bar_of<V: Ribbon>(v: &V, made: Made<V>, whole: f32, aside: f32, left: (AnyElement, f32), right: (AnyElement, f32), cx: &mut Context<V>) -> AnyElement {
    let end = || h_flex().absolute().top_0().h(px(first_h()));
    // The button to the other rows is the last of every file's, so it never
    // moves from one kind to the next: what stands at this end is before it, and
    // stays there where a page has no other rows.
    let before = if right.1 > 0. { step() + APART / 2. } else { 0. };
    rows(v, Some(made), whole, aside, Some((left.1, right.1)), cx).child(end().left_0().child(left.0)).child(end().right(px(before)).child(right.0)).into_any_element()
}

fn rows<V: Ribbon>(v: &V, made: Option<Made<V>>, whole: f32, aside: f32, ends: Option<(f32, f32)>, cx: &mut Context<V>) -> Div {
    let theme = cx.theme().clone();
    let kept = v.kept();
    let (page, under) = page_rows(v, kept.on, made, whole, aside, ends, &theme, cx);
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
    let leaving: Vec<_> = leaving.into_iter().enumerate().map(|(ix, (page, come))| div().id(("page-tools-leaving", ix)).absolute().inset_0().opacity(come).child(page_rows(v, page, None, whole, aside, ends, &theme, cx).0.draw())).collect();
    let going = !leaving.is_empty();
    let more = (under > 0).then(|| {
        let out = all_out();
        turn_button(V::MORE, out, if out { t("Fewer Tools") } else { t("All Tools") }, &theme)
            .absolute()
            .top(px((first_h() - button()) / 2.))
            .right_0()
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
    let set = (family.clone(), size.to_bits(), weight.0.to_bits());
    if let Some(wide) = WIDE.with(|w| w.borrow().get(&set).and_then(|all| all.get(words)).copied()) {
        return wide;
    }
    // Laid out as it will be: letters added up one by one came out short of a
    // long word, whose last one was cut.
    let run = TextRun { len: words.len(), font: Font { weight, ..font(family) }, color: Hsla::default(), background_color: None, underline: None, strikethrough: None };
    let wide = f32::from(WindowTextSystem::new(cx.text_system().clone()).layout_line(words, px(size), &[run], None).width).ceil();
    WIDE.with(|w| {
        let mut all = w.borrow_mut();
        let all = all.entry(set).or_default();
        // A count of words is another at every key: what is measured is let go of before it is a list of a day's typing.
        if all.len() >= 4000 {
            all.clear();
        }
        all.insert(words.to_string(), wide);
    });
    wide
}

/// How wide a page's name is beside its icon, with the gap between them.
fn said(words: &str, cx: &App) -> f32 {
    NAME_GAP + measure(t(words), page_words(), FontWeight::SEMIBOLD, cx)
}

/// The same of the longest name the thing's page can have, which its room is
/// kept for, and never less than the name it has: a longer one stood over
/// what is at the row's end.
fn said_own<V: Ribbon>(v: &V, cx: &App) -> f32 {
    V::THINGS.iter().copied().chain(v.thing().map(|(_, words)| words)).map(|words| said(words, cx)).fold(0., f32::max)
}

/// Which pages stand in so much `room`, an `icon` each and the button to the
/// others as wide, and how many from the first have their names, `names`
/// being how much wider than its icon each is. The one showing (`on`, none
/// where it is the thing's) always has its own, and the others have as many as
/// there is room for: none is kept free for a page that is not showing, which
/// left a third of a narrow row empty beside icons that had lost their names.
fn pages_laid(names: &[f32], on: Option<usize>, room: f32, icon: f32) -> (Vec<bool>, usize) {
    let own = on.map_or(0., |on| names[on]);
    let shown = pages_shown(names.len(), on, room - own, icon);
    if shown.contains(&false) {
        return (shown, 0);
    }
    let left = room - names.len() as f32 * icon;
    let mut said = own;
    let named = names.iter().enumerate().take_while(|(ix, name)| {
        said += if Some(*ix) == on { 0. } else { **name };
        said <= left
    }).count();
    (shown, named)
}

/// Which of `count` pages stand in so much `room`, an `icon` each and the
/// button to the others as wide: all, or the first ones, the one showing
/// (`on`) in the last one's place where it is none of them. The ones before it
/// stand where they did, whichever is turned to.
fn pages_shown(count: usize, on: Option<usize>, room: f32, icon: f32) -> Vec<bool> {
    let fit = (room / icon).max(0.) as usize;
    if fit >= count {
        return vec![true; count];
    }
    let n = fit.saturating_sub(1).max(1);
    let last = on.filter(|on| *on >= n);
    (0..count).map(|ix| if last.is_none() { ix < n } else { ix < n - 1 || Some(ix) == last }).collect()
}

/// How few of the pages stand beside the button to the others: with less room
/// one stands for them all (`Dress::One`).
const LEAST_PAGES: f32 = 1.;

/// Whether the pages have room between the two ends, dressed so, and with
/// `middle` in the middle of the row as well. The thing's page counts while
/// it is there.
pub fn fits<V: Ribbon>(v: &V, whole: f32, ends: (f32, f32), dress: Dress, middle: bool, cx: &App) -> bool {
    if dress.alone() {
        return ends.0 + one_wide(v, if dress == Dress::One { 1. } else { 0. }, cx) + APART + ends.1 <= whole;
    }
    let own = v.thing().map_or(0., |(_, words)| thing_wide(words, cx));
    if dress == Dress::Icons {
        let longest = V::PAGES.iter().map(|(.., words)| name_wide(words, cx)).fold(0., f32::max);
        return ends.0 + (LEAST_PAGES + 1.) * (icon_w() + 2. * dress.pad()) + longest + own + 2. * APART + ends.1 <= whole;
    }
    let fixed = V::PAGES.iter().map(|(.., words)| name_wide(words, cx) + 2. * dress.pad()).sum::<f32>();
    if middle {
        let x = (whole - fixed) / 2.;
        x >= ends.0 + APART && x + fixed + own + APART + ends.1 <= whole
    } else {
        ends.0 + fixed + own + 2. * APART + ends.1 <= whole
    }
}

/// How wide a page's name is, in the place of its icon.
fn name_wide(words: &str, cx: &App) -> f32 {
    measure(t(words), page_words(), FontWeight::SEMIBOLD, cx).ceil()
}

/// Before the thing's page, with a hairline in its middle; and round what is
/// in the page.
const THING_APART: f32 = 17.;
const THING_PAD: f32 = 9.;
/// Between its ground and the row's own edges.
const THING_EDGE: f32 = 5.;

/// How wide the thing's page is, with what parts it from the others.
fn thing_wide(words: &str, cx: &App) -> f32 {
    THING_APART + 2. * THING_PAD + icon_w() + NAME_GAP + name_wide(words, cx)
}

/// The pages, in a row `whole` wide with `ends` of it taken at its left
/// and its right: each its name or, with less room, its icon in the name's
/// place. Those that are always there stand in the row's middle, moved off it
/// only where an end is in the way. The page of what is chosen is told apart
/// from them at sight: after a hairline, its icon and its name in the accent on
/// a ground of it, and it never gives way. The middle is the page's,
/// `aside` of the row's.
pub fn names<V: Ribbon>(v: &V, whole: f32, aside: f32, ends: (f32, f32), dress: Dress, cx: &mut Context<V>) -> AnyElement {
    // The one over its menu and the row of them all come in for each other,
    // the one nearly gone as the other comes: the same name stands in both, a
    // little apart, and was seen twice.
    let one = chosen(&format!("{}-pages:one", V::MORE), dress.alone());
    let row = (one < 1.).then(|| each_name(v, whole, aside, ends, dress, cx));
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

fn each_name<V: Ribbon>(v: &V, whole: f32, aside: f32, ends: (f32, f32), dress: Dress, cx: &mut Context<V>) -> AnyElement {
    let theme = crate::look::on_chrome(cx.theme());
    let all = V::PAGES;
    let count = all.len();
    let kept = v.kept();
    let thing = v.thing();
    if let Some(named) = thing {
        kept.named.set(named);
    }
    let to = all.iter().position(|(page, ..)| *page == kept.on).unwrap_or(count);
    let mut glide = kept.at.get();
    glide.head(to as f32);
    kept.at.set(glide);
    let at = glide.now();
    // Short of room they begin at the row's end, with nothing before them.
    let short = dress == Dress::Icons;
    let begins = chosen(&format!("{}-pages:short", V::MORE), short);
    let from = ends.0 + APART * if ends.0 > 0. { 1. } else { 1. - begins };
    let whole_room = whole - from - APART - ends.1;
    let id = |ix: usize| SharedString::from(format!("{}-page-{ix}", V::MORE));
    // The thing's page comes and goes over a moment after the others, which
    // have the room it leaves them from the first.
    let (own_icon, own_words) = kept.named.get();
    let own = chosen(&format!("{}-pages:thing", V::MORE), thing.is_some());
    let own_wide = if own > 0. { thing_wide(own_words, cx) } else { 0. };
    let room = whole_room - if thing.is_some() { own_wide } else { 0. };
    // How much wider each name is than the icon that stands for it.
    let more_wide: Vec<f32> = all.iter().map(|(.., words)| (name_wide(words, cx) - icon_w()).max(0.)).collect();
    let tight = icon_w() + 2. * Dress::Tight.pad();
    let on = Some(to).filter(|to| *to < count);
    let laid = |room: f32| pages_laid(&more_wide, on, room, tight);
    let shown = if short { laid(room).0 } else { vec![true; count] };
    let named = kept.named((V::OWN, usize::MAX), room, |room| if short { laid(room).1 } else { count });
    let has_name = |ix: usize| ix < named || ix == to;
    let shares: Vec<f32> = (0..count).map(|ix| chosen(&format!("{}:named", id(ix)), has_name(ix))).collect();
    let rest = shown.contains(&false);
    let mut stands: Vec<f32> = (0..count).map(|ix| chosen(&format!("{}:there", id(ix)), shown[ix])).collect();
    let menu = chosen(&format!("{}-pages:rest", V::MORE), rest) * tight;
    let on_its_way = stands.iter().any(|s| *s > 0. && *s < 1.) || (menu > 0. && menu < tight) || (own > 0. && own < 1.);
    // One on its way out has what room the others leave.
    let going = |stands: &[f32], out: bool| stands.iter().enumerate().filter(|(ix, _)| shown[*ix] != out).map(|(_, s)| s * tight).sum::<f32>();
    let (stay, leave) = (going(&stands, false) + menu, going(&stands, true));
    if leave > 0. {
        let fit = ((room - stay) / leave).clamp(0., 1.);
        stands.iter_mut().enumerate().filter(|(ix, _)| !shown[*ix]).for_each(|(_, s)| *s *= fit);
    }
    // A name on its way out has what room those that stay leave it: a name
    // that stays is never cut for one that goes.
    let taken = |on: bool| (0..count).filter(|ix| has_name(*ix) == on).map(|ix| more_wide[ix] * shares[ix] * stands[ix]).sum::<f32>();
    let here = stands.iter().sum::<f32>();
    let (left, keep, gone) = ((room - here * tight - menu).max(0.), taken(true), taken(false));
    let fit = |all: f32, room: f32| if all > room { (room / all).max(0.) } else { 1. };
    let (keeps, goes) = (fit(keep, left), fit(gone, (left - keep).max(0.)));
    let moving = on_its_way || shares.iter().any(|s| *s > 0. && *s < 1.);
    // Room that is over, or too little for another name, goes round those
    // there are, as far as they stand apart at their best.
    let spare = (left - keep * keeps - gone * goes).max(0.) / (2. * here.max(1.));
    let pad = Dress::Tight.pad() + spare.min(Dress::Roomy.pad() - Dress::Tight.pad());
    let share = |ix: usize| {
        let s = shares[ix] * if has_name(ix) { keeps } else { goes };
        if s < 0.02 { 0. } else { s }
    };
    let mut each = Vec::with_capacity(count);
    let mut long = 0.;
    for ix in 0..count {
        let wide = (icon_w() + 2. * pad + more_wide[ix] * share(ix)) * stands[ix];
        each.push((long, wide));
        long += wide;
    }
    // The button to the others comes after the last there is.
    let (menu_at, fixed) = (long, long + menu);
    let long = fixed + own_wide * own;
    let middle = ((whole - fixed) / 2. + aside).min(from + whole_room - long).max(from);
    let x = (middle + (from - middle) * begins).round();
    let own_at = fixed + THING_APART * own;
    let span = |ix: usize| match each.get(ix) {
        Some((x, wide)) => (x + pad, (wide - 2. * pad).max(0.)),
        None => (own_at + THING_PAD, (own_wide - THING_APART - 2. * THING_PAD).max(0.)),
    };
    let (a, b) = (span(at.floor() as usize), span((at.ceil() as usize).min(count)));
    let way = at.fract();
    let (line_x, line_w) = (a.0 + (b.0 - a.0) * way, a.1 + (b.1 - a.1) * way);
    let words: Vec<_> = all
        .iter()
        .copied()
        .enumerate()
        .map(|(ix, (page, icon, words))| {
            let id = id(ix);
            let live = shown[ix];
            let near = (1. - (at - ix as f32).abs()).clamp(0., 1.);
            let ink = mix(theme.muted_foreground, theme.foreground, lit(&id).max(near));
            let ((x, w), share) = (each[ix], share(ix));
            let icon = turned(&id, icon, ix == to);
            let alive = (2. * stands[ix] - 1.).max(0.);
            div()
                .id(id.clone())
                .absolute()
                .top_0()
                .left(px(x))
                .w(px(w))
                .h_full()
                .whitespace_nowrap()
                .text_size(px(page_words()))
                .font_weight(FontWeight::SEMIBOLD)
                // Gone before its icon is cut by the room it still has.
                .text_color(ink.opacity(alive))
                .when(stands[ix] < 1. || (share > 0. && share < 1.), |d| d.overflow_hidden())
                .child(hover_layer(id))
                .when(live, |d| {
                    d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.kept_mut().turn(page);
                        cx.notify();
                    }))
                })
                .when(live && !has_name(ix), |d| d.managed_tooltip(move |window, cx| tip(t(words), window, cx)))
                // One comes in as the other goes, in the same place.
                .when(share < 1., |d| d.child(div().absolute().inset_0().flex().items_center().justify_center().opacity((1. - 2. * share).max(0.)).child(Icon::default().path(icon).with_size(px(icon_w())).flex_shrink_0())))
                .when(share > 0. && !words.is_empty(), |d| d.child(div().absolute().inset_0().flex().items_center().justify_center().opacity((2. * share - 1.).max(0.)).child(div().flex_shrink_0().child(t(words)))))
        })
        .collect();
    let button = (menu > 0.).then(|| {
        let list: Vec<Entry> = all.iter().copied().enumerate().filter(|(ix, _)| !shown[*ix]).map(|(ix, (_, icon, words))| Entry::choice(format!("tool:page:{ix}"), icon, t(words))).collect();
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
    let own_page = (own > 0.).then(|| {
        let id = id(count);
        let near = (1. - (at - count as f32).abs()).clamp(0., 1.);
        let live = thing.is_some();
        let icon = turned(&id, own_icon, to == count);
        // As strong as a tool that is on where it shows, and half that where it waits.
        let on = if theme.mode.is_dark() { 0.26 } else { 0.15 };
        let ground = theme.primary.opacity(on * (0.5 + 0.5 * near.max(0.6 * lit(&id))));
        div()
            .absolute()
            .top_0()
            .left(px(fixed))
            .w(px(own_wide * own))
            .h_full()
            .overflow_hidden()
            .opacity(own)
            .child(div().absolute().left(px((THING_APART / 2.).floor())).top(px((names_h() - 16.) / 2.)).w(px(1.)).h(px(16.)).bg(theme.border))
            .child(
                h_flex()
                    .id(id.clone())
                    .absolute()
                    .left(px(THING_APART))
                    .top(px(THING_EDGE))
                    .h(px(names_h() - 1. - 2. * THING_EDGE))
                    .w(px(own_wide - THING_APART))
                    .items_center()
                    .justify_center()
                    .gap(px(NAME_GAP))
                    .rounded(px(7.))
                    .bg(ground)
                    .whitespace_nowrap()
                    .text_size(px(page_words()))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.link)
                    .child(hover_layer(id))
                    .when(live, |d| {
                        d.cursor_pointer().on_click(cx.listener(|this, _, window, cx| {
                            swallow_click(window, cx);
                            this.kept_mut().turn(V::OWN);
                            cx.notify();
                        }))
                    })
                    .child(Icon::default().path(icon).with_size(px(icon_w())).flex_shrink_0())
                    .child(div().flex_shrink_0().child(t(own_words))),
            )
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
        .children(own_page)
        .child(div().absolute().bottom_0().left(px(line_x)).w(px(line_w)).h(px(LINE_H)).rounded(px(LINE_H / 2.)).bg(theme.primary))
        .when(moving || !glide.done(), |d| d.child(next_frame()))
        .into_any_element()
}

/// How wide the one that stands for them all is, `share` of its name there:
/// room for the longest, so another page's name moves nothing.
fn one_wide<V: Ribbon>(v: &V, share: f32, cx: &App) -> f32 {
    let name = V::PAGES.iter().map(|(.., words)| said(words, cx)).fold(said_own(v, cx), f32::max);
    name * share + icon_w() + 2. * Dress::One.pad() + icon_w()
}

/// The name of the page showing, over a menu of them all.
fn one_name<V: Ribbon>(v: &V, whole: f32, aside: f32, ends: (f32, f32), dress: Dress, cx: &mut Context<V>) -> AnyElement {
    let theme = crate::look::on_chrome(cx.theme());
    let share = 1. - chosen(&format!("{}-pages:mark", V::MORE), dress == Dress::Mark);
    let wide = one_wide(v, share, cx);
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

/// For a script: the rows of each page, or of the one there is, by the tool
/// each begins with, how many it has, how long it is with all it has and as
/// icons alone, and how many of them stand in it at some widths.
pub fn told<V: Ribbon>(v: &V, cx: &App) -> Vec<String> {
    let on = v.kept().on;
    let mut pages: Vec<_> = V::PAGES.iter().map(|(page, _, words)| (*page, *words)).filter(|(page, _)| *page == on || V::PAGED).collect();
    pages.extend(v.thing().map(|(_, words)| (V::OWN, words)));
    if pages.is_empty() {
        pages.push((on, "Tools"));
    }
    let row = |sets: &[Set<V>], units: &[Unit]| {
        let first = units.first().map_or("", |u| sets[u.set].tools[u.at].id);
        let at = [250., 340., 430., 590., 790., 990.].map(|room| {
            let (units, folds) = grouped(units, room);
            shown_of(&lean(&units, if folds { units.len() } else { signs_in(&units, room) }), room).to_string()
        });
        format!("{first} {} {:.0} {:.0} [{}]", units.len(), long(units), long(&lean(units, usize::MAX)), at.join(" "))
    };
    pages
        .into_iter()
        .map(|(page, words)| {
            let (sets, starts) = v.shown_rows(page);
            let units = units_of(&sets, cx);
            format!("{words}: {}", rows_of(&starts, units.len()).into_iter().map(|r| row(&sets, &units[r])).collect::<Vec<_>>().join(" | "))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{by_itself, joints, box_least, button, group_w, grouped, lean, GROUP, long, named_of, pages_laid, places, rows_of, shown_of, signs_in, starts, step, Kept, Unit, BACK, BOX_GAP, GAP};

    /// A tool by how wide it is: past a button's width it has a name, and
    /// below none it is a list as wide as that.
    fn page(sets: &[&[f32]]) -> Vec<Unit> {
        let unit = |set: usize, at: usize, wide: f32| match wide {
            w if w < 0. => Unit { set, at, wide: BOX_GAP - w, name: 0., gives: -w - box_least(-w), words: box_least(-w) + BOX_GAP - step() },
            w => Unit { set, at, wide: w, name: (w - 30.).max(0.), ..Default::default() },
        };
        sets.iter().enumerate().flat_map(|(set, each)| each.iter().enumerate().map(move |(at, wide)| unit(set, at, *wide))).collect()
    }

    /// A style, a face and a size, then what is done to words and lines.
    fn home() -> Vec<Unit> {
        page(&[&[-98., -104., -56.], &[30., 30., 30., 30., 30.], &[30.; 5], &[30.; 5], &[30.; 26]])
    }

    /// A row stands on whatever the width: narrower, its names go, then its
    /// lists narrow and stand as icons, then its groups are a button each, from
    /// the right, and only then does one go into the menu at its end; and more
    /// room never has fewer tools in it.
    #[test]
    fn a_row_gives_way_in_its_order() {
        for units in [home()[..18].to_vec(), page(&[&[90.; 6], &[110.; 5]]), page(&[&[30.; 4], &[-104., 90., 30.]])] {
            let lists = units.iter().filter(|u| super::long_words(u)).count();
            let mut had = (0, 0);
            for room in 60..1500 {
                let room = room as f32;
                let (row, folds) = grouped(&units, room);
                let signs = if folds { row.len() } else { signs_in(&row, room) };
                let small = lean(&row, signs);
                let n = shown_of(&small, room);
                assert!(folds || n == row.len(), "{room}: a tool is in the menu before its group is a button");
                assert!(!folds || long(&lean(&units, lists)) > room, "{room}: a group is a button with room for its tools");
                assert!(n == row.len() || row.iter().all(|u| u.at == GROUP), "{room}: the menu is there with a group whole");
                assert!(folds || signs == 0 || long(&lean(&units, signs - 1)) > room, "{room}: a list is an icon with room for its words");
                assert!(named_of(&units, room) == 0 || (signs == 0 && !folds), "{room}: a name is there and a list is an icon");
                assert!(long(&small[..n]) <= room, "{room}");
                // Those of the left stay whole the longest.
                assert!(row.iter().skip_while(|u| u.at != GROUP).all(|u| u.at == GROUP), "{room}: {row:?}");
                let whole = row.iter().filter(|u| u.at != GROUP).count();
                assert!(whole >= had.0 && (whole > had.0 || n >= had.1), "{room}: {whole} {n} after {had:?}");
                had = (whole, n);
            }
            assert_eq!(had, (units.len(), units.len()));
        }
        // One tool by itself is no group to fold.
        let row = page(&[&[30.; 6], &[30.]]);
        let (folded, _) = grouped(&row, 100.);
        assert_eq!(folded.iter().map(|u| u.at == GROUP).collect::<Vec<_>>(), [true, false]);
        let (folded, _) = grouped(&row, group_w() + 120.);
        assert_eq!(folded.iter().map(|u| u.at).collect::<Vec<_>>(), [0, 1, GROUP, 0]);
    }

    /// Rows begin with the tools the page names, and with the next one where
    /// such a tool stands somewhere else.
    #[test]
    fn a_page_says_where_its_rows_begin() {
        let tools = ["a", "b", "c", "d", "e"];
        let at = |breaks: &[&str], gone: &[&str]| starts(tools.into_iter(), breaks, |id| !gone.contains(&id));
        assert_eq!((at(&[], &[]), at(&["c"], &[]), at(&["c"], &["c"]), at(&["c"], &["a", "b"]), at(&["e"], &["e"])), (vec![0], vec![0, 2], vec![0, 2], vec![0], vec![0]));
        assert_eq!(rows_of(&[0, 2], 5), [0..2, 2..5]);
        assert!(at(&[], &tools).is_empty() && rows_of(&[], 0).is_empty());
    }

    /// A tool a row begins with is one there is: with its name changed the
    /// page would be one long row, and nothing would say so.
    #[test]
    fn every_row_begins_with_a_tool_there_is() {
        let of = |view: &str, parts: &[&str]| -> (Vec<String>, String) {
            let start = view.find("fn breaks(").expect("no rows are named");
            let body = &view[start..start + view[start..].find("\n    }\n").unwrap()];
            let ids = body.split('"').skip(1).step_by(2).map(str::to_string).collect();
            (ids, format!("{}{}", view.replace(body, ""), parts.concat()))
        };
        let views = [
            of(include_str!("word/tools.rs"), &[include_str!("word/more.rs"), include_str!("word/mail.rs"), include_str!("word/views.rs")]),
            of(include_str!("sheet/tools.rs"), &[include_str!("sheet/more.rs")]),
            of(include_str!("deck/tools.rs"), &[include_str!("deck/more.rs")]),
            of(include_str!("pane/bar.rs"), &[]),
        ];
        for (ids, rest) in views {
            assert!(!ids.is_empty());
            for id in ids {
                assert!(rest.contains(&format!("(\"{id}\"")) || rest.contains(&format!("\"{id}\",\n")), "{id}");
            }
        }
    }

    /// Every row begins and ends on the same two lines while there is room for
    /// the longest, and as the window is drawn in none jumps.
    #[test]
    fn a_short_row_is_not_drawn_out() {
        let row = page(&[&[30., 30.], &[30., 30., 30.]]);
        assert_eq!(joints(&row), 7.);
        // Flush, half way and by itself: in the middle of its room, or at its beginning.
        assert_eq!(by_itself(100., 7., 0., true, (400., 50.)), (400., 50.));
        assert_eq!(by_itself(242., 7., 0.5, true, (400., 50.)), (300., 100.));
        assert_eq!(by_itself(242., 7., 1., true, (400., 50.)), (200., 150.));
        assert_eq!(by_itself(242., 7., 1., false, (400., 50.)), (200., 50.));
        assert_eq!(by_itself(30., 7., 1., true, (400., 50.)), (400., 50.));
    }

    #[test]
    fn the_rows_stand_on_one_line() {
        for ends in [(super::edge(), super::edge()), (190., 120.), (40., 260.)] {
            let mut last: Option<[super::Stands; 2]> = None;
            for whole in 400..1700 {
                let whole = whole as f32;
                let now = places(800., whole, 0., ends, 34.);
                let [first, under] = now;
                assert!(first.from >= ends.0 && first.from + first.wide <= whole - ends.1 - 34. + 1. || first.wide == 0., "{whole}: {first:?}");
                assert!(under.from + under.wide <= whole && under.wide >= first.wide, "{whole}: {under:?}");
                assert!(first.wide < 800. || (first.from, first.wide) == (under.from, under.wide), "{whole}: {now:?}");
                if let Some(was) = last {
                    for (a, b) in was.iter().zip(&now) {
                        assert!((a.from - b.from).abs() <= 2. && (a.wide - b.wide).abs() <= 2., "{whole}: {a:?} {b:?}");
                    }
                }
                last = Some(now);
            }
        }
    }

    /// The names go one at a time from the right, then the tools; and
    /// all the way in no step leaves the row longer than its room.
    #[test]
    fn the_names_go_before_the_tools_do() {
        let row = page(&[&[90., 90.], &[30.], &[90., 90.], &[90.]]);
        let whole = long(&row);
        assert_eq!((named_of(&row, whole), named_of(&row, whole - 1.), named_of(&row, whole - 61.), named_of(&row, whole - 181.), named_of(&row, whole - 301.)), (6, 5, 4, 1, 0));
        let icons = lean(&row, 0);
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

    /// The page showing always has its name, the others have theirs one at a
    /// time from the left, and then the pages go into the menu, one at a time
    /// from the right.
    #[test]
    fn the_page_showing_has_its_name() {
        let names = [40., 50., 60., 45., 80., 55., 35.];
        let icon = 33.;
        let count = |shown: &[bool]| shown.iter().filter(|s| **s).count();
        let mut last: Vec<(usize, usize)> = Vec::new();
        for room in 150..700 {
            let room = room as f32;
            let laid: Vec<_> = (0..names.len()).map(|on| pages_laid(&names, Some(on), room, icon)).collect();
            for (on, (shown, named)) in laid.iter().enumerate() {
                assert!(shown[on], "{room} {on}");
                let menu = if count(shown) < names.len() { icon } else { 0. };
                let said: f32 = names[..*named].iter().sum::<f32>() + if on < *named { 0. } else { names[on] };
                let taken = count(shown) as f32 * icon + menu + said;
                assert!(taken <= room, "{room} {on}: {shown:?} {named}");
                // No page is in the menu that has room beside the others.
                assert!(menu == 0. || taken + icon > room, "{room} {on}: {shown:?}");
                // No name is gone that has room.
                assert!(menu > 0. || *named == names.len() || taken + names[*named + usize::from(*named == on)..].first().copied().unwrap_or(f32::MAX) > room, "{room} {on}: {named}");
            }
            last.push((count(&laid[0].0), laid[0].1));
        }
        assert!(last.windows(2).all(|w| w[1].0 >= w[0].0 && w[1].1 >= w[0].1), "{last:?}");
        assert_eq!(last.last(), Some(&(7, 7)));
        let shown = |on: usize| pages_laid(&names, Some(on), 185., icon).0;
        assert_eq!((shown(0), shown(5)), (vec![true, true, true, false, false, false, false], vec![true, false, false, false, false, true, false]));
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
