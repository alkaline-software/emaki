//! Words put into another language by the Mac itself (`crate::hear`): nothing is sent anywhere. A card under the tool has the language they are in, the one they are to be in, and what they are in that, to be copied or to take their place. Where the system has no such thing there is no tool.
//!
//! A document of any kind is a `Translates`: it gives its words, paragraph by paragraph, and takes the new ones back. The rest is here.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};

use super::card::{self, Drops, Shell};
use crate::hear::{self, Language, Why};
use crate::i18n::{phrase, t, tf};
use crate::scroll::Scrollers;
use crate::widgets::{choice_pill, swallow_click, Lights as _, Press};

/// The tool of the Review page.
pub const REVIEW: (&str, &str) = ("icons/translate.svg", phrase("Translate"));

const CONTEXT: &str = "PartTranslate";

actions!(part_translate, [NextStop, LastStop, PressStop]);

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("tab", NextStop, Some(CONTEXT)), KeyBinding::new("shift-tab", LastStop, Some(CONTEXT)), KeyBinding::new("enter", PressStop, Some(CONTEXT))]
}

/// Whether there is such a tool here.
pub fn ready() -> bool {
    hear::turns()
}

/// How many letters are given to the translator at a time, so what comes of a long text is seen as it comes.
const AT_ONCE: usize = 500;
/// How many letters of the new words the card shows. All of them are copied, and all of them take the old ones' place.
const SHOWN: usize = 6000;
const WIDE: f32 = 380.;
const ROW: f32 = 28.;
/// The room of the words, or of the languages in their place: whole rows of those.
const ROOM: f32 = ROW * 7.;
/// Where the system has its languages for translating.
const PANE: &str = "x-apple.systempreferences:com.apple.Localization-Settings.extension";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    From,
    Into,
}

/// How the work stands.
#[derive(Clone, Debug, PartialEq)]
enum Stands {
    Working,
    Done,
    /// What is wrong, and whether it is a language the Mac has not got.
    Wrong(SharedString, bool),
}

pub enum TranslateEvent {
    /// The new words take the old ones' place.
    Replace,
    /// They go into a document of their own.
    Apart,
}

pub struct TranslateCard {
    shell: Shell,
    focus: FocusHandle,
    /// What in it hears its keys.
    keys: FocusHandle,
    texts: Vec<String>,
    turned: Vec<String>,
    /// What of them is shown.
    said: SharedString,
    from: Option<String>,
    into: String,
    all: Vec<Language>,
    stands: Stands,
    /// The languages are out in place of the words, for one side, and the one the arrows are on.
    picking: Option<(Side, usize)>,
    /// Which of the controls ⇥ is on.
    stop: usize,
    /// It can make a document of its own out of the words, and these are all of them.
    able: bool,
    apart: bool,
    copied: bool,
    asked: usize,
    scroll: ScrollHandle,
    list: ScrollHandle,
}

impl EventEmitter<TranslateEvent> for TranslateCard {}

impl Drops for TranslateCard {
    fn shell(&mut self) -> &mut Shell {
        &mut self.shell
    }
}

/// The language to put words into that are in `from`: the one last chosen, the window's, another the person reads, English, one of those most are written in, or the first the Mac has, whichever is another than theirs.
fn first_into(from: Option<&str>, last: Option<&str>, own: &str, reads: &[String], all: &[Language]) -> String {
    let other = |id: &str| from.is_none_or(|f| !hear::same_tongue(f, id));
    let here = |id: &str| all.iter().find(|l| l.here && hear::same_tongue(&l.id, id));
    let wanted: Vec<&str> = last.into_iter().chain([own]).chain(reads.iter().map(String::as_str)).chain(["en", "zh-Hans", "es", "fr", "de"]).collect();
    let found = wanted.iter().copied().filter(|id| other(id)).find_map(here).or_else(|| all.iter().find(|l| l.here && other(&l.id)));
    found.map(|l| l.id.clone()).unwrap_or_else(|| wanted.iter().copied().find(|id| other(id)).unwrap_or("zh-Hans").to_string())
}

/// Texts in lots of so many letters, each at least one.
fn lots(texts: &[String], most: usize) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    let mut had = 0;
    for (n, text) in texts.iter().enumerate() {
        let long = text.chars().count();
        match out.last_mut() {
            Some(r) if had + long <= most => {
                r.end = n + 1;
                had += long;
            }
            _ => {
                out.push(n..n + 1);
                had = long;
            }
        }
    }
    out
}

impl TranslateCard {
    pub fn new(apart: bool, _: &mut Window, cx: &mut Context<Self>) -> Self {
        TranslateCard { shell: Shell::default(), focus: cx.focus_handle(), keys: cx.focus_handle(), texts: Vec::new(), turned: Vec::new(), said: SharedString::default(), from: None, into: String::new(), all: Vec::new(), stands: Stands::Working, picking: None, stop: 0, able: apart, apart, copied: false, asked: 0, scroll: ScrollHandle::new(), list: ScrollHandle::new() }
    }

    pub fn is_out(&self) -> bool {
        self.shell.is_out()
    }

    pub fn name(&self, scrollers: &Scrollers) {
        if self.is_out() {
            scrollers.name_over(if self.picking.is_some() { &self.list } else { &self.scroll });
        }
    }

    /// Drops it from under a tool for these words, which are the document's all where `whole`, or puts it away.
    pub fn open(&mut self, texts: Vec<String>, whole: bool, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if !card::drop_card(self, under, window, cx) {
            return;
        }
        window.focus(&self.keys, cx);
        self.from = hear::language_of(&texts.join("\n"));
        (self.texts, self.turned, self.said, self.picking, self.copied) = (texts, Vec::new(), SharedString::default(), None, false);
        (self.stands, self.stop, self.apart) = (Stands::Working, 1, self.able && whole);
        self.asked += 1;
        let asked = self.asked;
        let from = self.from.clone().unwrap_or_else(|| "en".into());
        cx.spawn(async move |this, cx| {
            let all = hear::into(&from).await;
            let _ = this.update(cx, |this, cx| {
                if this.asked != asked {
                    return;
                }
                this.into = first_into(this.from.as_deref(), crate::kept().translate.as_deref(), crate::i18n::lang(), &hear::read_here(), &all);
                this.all = all;
                this.work(cx);
            });
        })
        .detach();
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.asked += 1;
        card::put_away(self, window, cx);
    }

    /// The words put into the language chosen, a lot after another.
    fn work(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        let asked = self.asked;
        (self.turned, self.said, self.copied) = (Vec::new(), SharedString::default(), false);
        self.scroll.set_offset(Point::default());
        cx.notify();
        let Some(from) = self.from.clone() else {
            self.stands = Stands::Wrong(t("Choose the language these words are in.").into(), false);
            return;
        };
        if let Some(l) = self.all.iter().find(|l| l.id == self.into && !l.here) {
            self.stands = Stands::Wrong(tf("{language} is not on this Mac", &[("language", &hear::said(&l.id))]).into(), true);
            return;
        }
        self.stands = Stands::Working;
        let (texts, into) = (self.texts.clone(), self.into.clone());
        cx.spawn(async move |this, cx| {
            for lot in lots(&texts, AT_ONCE) {
                let some = hear::turned(texts[lot].to_vec(), &from, &into).await;
                let on = this.update(cx, |this, cx| {
                    if this.asked != asked {
                        return false;
                    }
                    cx.notify();
                    match some {
                        Ok(some) => {
                            for text in some {
                                if this.said.len() < SHOWN {
                                    let more: String = text.chars().take(SHOWN).collect();
                                    this.said = if this.said.is_empty() { more.into() } else { format!("{}\n{more}", this.said).into() };
                                }
                                this.turned.push(text);
                            }
                            true
                        }
                        Err(why) => {
                            let lacks = why == Why::Into;
                            this.stands = Stands::Wrong(if lacks { this.lacking() } else { t("These words could not be translated.").into() }, lacks);
                            false
                        }
                    }
                });
                if !on.unwrap_or(false) {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                if this.asked == asked {
                    this.stands = Stands::Done;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Which of the two languages the Mac has not got.
    fn lacking(&self) -> SharedString {
        let into = self.all.iter().any(|l| l.id == self.into && l.here);
        let of = if into { self.from.as_deref().unwrap_or("en") } else { &self.into };
        tf("{language} is not on this Mac", &[("language", &hear::said(of))]).into()
    }

    /// The new words, once there are all of them, and the language they are in.
    pub fn made(&self) -> Option<(Vec<String>, String)> {
        (self.stands == Stands::Done).then(|| (self.turned.clone(), self.into.clone()))
    }

    /// The languages of a side, those the Mac has first.
    fn listed(&self, side: Side) -> Vec<Language> {
        let mut all = self.all.clone();
        if side == Side::From {
            all.retain(|l| l.here);
            // The list is of what these words can be put into, which leaves out their own.
            let own = self.from.clone().unwrap_or_else(|| "en".into());
            if !all.iter().any(|l| l.id == own) {
                all.insert(0, Language { id: own, here: true });
            }
        }
        all
    }

    fn pick(&mut self, side: Side, cx: &mut Context<Self>) {
        self.stop = usize::from(side == Side::Into);
        let now = match side {
            Side::From => self.from.clone().unwrap_or_default(),
            Side::Into => self.into.clone(),
        };
        let at = self.listed(side).iter().position(|l| l.id == now).unwrap_or(0);
        self.picking = if self.picking.is_some_and(|(s, _)| s == side) { None } else { Some((side, at)) };
        self.bring(side, at);
        cx.notify();
    }

    /// The row of a language in sight: the head over those the Mac has not got is a row too.
    fn bring(&self, side: Side, at: usize) {
        let head = side == Side::Into && self.listed(side).get(at).is_some_and(|l| !l.here);
        self.list.scroll_to_item(at + usize::from(head));
    }

    fn chosen(&mut self, side: Side, at: usize, cx: &mut Context<Self>) {
        let Some(l) = self.listed(side).get(at).cloned() else { return };
        self.picking = None;
        match side {
            Side::From => {
                let same = hear::same_tongue(&l.id, &self.into);
                self.from = Some(l.id.clone());
                // What they can be put into goes by what they are in.
                self.asked += 1;
                let asked = self.asked;
                self.stands = Stands::Working;
                cx.spawn(async move |this, cx| {
                    let all = hear::into(&l.id).await;
                    let _ = this.update(cx, |this, cx| {
                        if this.asked == asked {
                            if same {
                                this.into = first_into(this.from.as_deref(), crate::kept().translate.as_deref(), crate::i18n::lang(), &hear::read_here(), &all);
                            }
                            this.all = all;
                            this.work(cx);
                        }
                    });
                })
                .detach();
            }
            Side::Into => {
                self.into = l.id.clone();
                if l.here {
                    crate::on(|k| k.translate = Some(l.id.clone()));
                }
                self.work(cx);
            }
        }
        cx.notify();
    }

    /// The controls in the order ⇥ goes along them: the two languages, then the buttons that can be pressed.
    fn stops(&self) -> Vec<usize> {
        let done = self.stands == Stands::Done && self.picking.is_none();
        let mut out = vec![0, 1];
        if matches!(self.stands, Stands::Wrong(_, true)) && self.picking.is_none() {
            out.push(2);
        }
        if done {
            out.push(3);
            out.extend(self.apart.then_some(4));
            out.push(5);
        }
        out
    }

    fn step(&mut self, on: bool, cx: &mut Context<Self>) {
        let all = self.stops();
        let here = all.iter().position(|s| *s == self.stop).unwrap_or(0);
        self.stop = all[(here + if on { 1 } else { all.len() - 1 }) % all.len()];
        cx.notify();
    }

    fn press(&mut self, stop: usize, cx: &mut Context<Self>) {
        if let Some((side, at)) = self.picking.filter(|_| stop < 2) {
            return self.chosen(side, at, cx);
        }
        if !self.stops().contains(&stop) {
            return;
        }
        match stop {
            0 => self.pick(Side::From, cx),
            1 => self.pick(Side::Into, cx),
            2 => cx.open_url(PANE),
            3 => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.turned.join("\n")));
                self.copied = true;
                cx.notify();
            }
            4 => cx.emit(TranslateEvent::Apart),
            _ => cx.emit(TranslateEvent::Replace),
        }
    }

    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let m = &e.keystroke.modifiers;
        if m.platform || m.control || m.alt || m.shift {
            return;
        }
        match (e.keystroke.key.as_str(), self.picking) {
            (key @ ("up" | "down"), Some((side, at))) => {
                let last = self.listed(side).len().saturating_sub(1);
                let to = if key == "down" { (at + 1).min(last) } else { at.saturating_sub(1) };
                self.picking = Some((side, to));
                self.bring(side, to);
                cx.notify();
            }
            // From a language the arrow down has the list out, as in every menu.
            ("down", None) if self.stop < 2 => self.press(self.stop, cx),
            ("left", None) => self.step(false, cx),
            ("right", None) => self.step(true, cx),
            ("space", _) => self.press(self.stop, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for TranslateCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if card::away(self) {
            return div().into_any_element();
        }
        let theme = cx.theme().clone();
        let wide = card::width(WIDE, window);
        let ring = |on: bool| on.then(|| div().absolute().inset(px(-3.)).rounded(px(9.)).border_2().border_color(theme.primary.opacity(0.55)));
        let field = |side: Side, stop: usize| {
            let id = match side {
                Side::From => self.from.clone(),
                Side::Into => Some(self.into.clone()).filter(|i| !i.is_empty()),
            };
            let words: SharedString = id.map_or_else(|| t("Language").to_string(), |id| hear::said(&id)).into();
            let key = format!("translate-side-{stop}");
            let out = self.picking.is_some_and(|(s, _)| s == side);
            div().relative().flex_1().min_w_0().child(
                h_flex()
                    .id(SharedString::from(key.clone()))
                    .h(px(28.))
                    .pl(px(9.))
                    .pr(px(7.))
                    .gap(px(5.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme.foreground.opacity(0.16))
                    .cursor_pointer()
                    .lights_or(key, out, theme.foreground.opacity(0.06), theme.primary.opacity(0.12))
                    .child(div().flex_1().min_w_0().truncate().child(words))
                    .child(Icon::default().path("icons/chevron-down.svg").with_size(px(12.)).text_color(theme.muted_foreground))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.pick(side, cx);
                    })),
            )
            .children(ring(self.stop == stop && self.picking.is_none()))
        };
        let head = h_flex().gap(px(8.)).child(field(Side::From, 0)).child(Icon::default().path("icons/arrow-right.svg").with_size(px(14.)).text_color(theme.muted_foreground)).child(field(Side::Into, 1));
        let middle = match self.picking {
            Some((side, at)) => {
                let now = match side {
                    Side::From => self.from.clone().unwrap_or_default(),
                    Side::Into => self.into.clone(),
                };
                let mut rows: Vec<AnyElement> = Vec::new();
                let mut apart = false;
                for (n, l) in self.listed(side).into_iter().enumerate() {
                    if !l.here && !std::mem::replace(&mut apart, true) {
                        rows.push(div().h(px(ROW)).flex_shrink_0().px(px(8.)).flex().items_center().text_size(px(11.5)).text_color(theme.muted_foreground).child(t("Not on This Mac")).into_any_element());
                    }
                    let light = format!("translate-row-{n}");
                    rows.push(
                        h_flex()
                            .id(SharedString::from(light.clone()))
                            .h(px(ROW))
                            .flex_shrink_0()
                            .px(px(8.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .lights_or(light, n == at, theme.foreground.opacity(0.07), theme.primary.opacity(0.12))
                            .child(div().flex_1().min_w_0().truncate().when(!l.here, |d| d.text_color(theme.muted_foreground)).child(hear::said(&l.id)))
                            .when(l.id == now, |d| d.child(Icon::default().path("icons/check.svg").with_size(px(13.)).text_color(theme.primary)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                swallow_click(window, cx);
                                this.chosen(side, n, cx);
                            }))
                            .into_any_element(),
                    );
                }
                div().relative().h(px(ROOM)).child(v_flex().id("translate-list").size_full().overflow_y_scroll().track_scroll(&self.list).children(rows)).vertical_scrollbar(&self.list)
            }
            None => {
                let words = match &self.stands {
                    Stands::Wrong(why, lacks) => v_flex()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        .text_color(theme.muted_foreground)
                        .child(div().px(px(16.)).text_center().child(why.clone()))
                        .when(*lacks, |d| {
                            d.child(
                                div()
                                    .relative()
                                    .child(choice_pill("translate-get", "icons/external-link.svg", t("Translation Languages…"), Press::Quiet, false, &theme).on_click(cx.listener(|this, _, window, cx| {
                                        swallow_click(window, cx);
                                        this.press(2, cx);
                                    })))
                                    .children((self.stop == 2).then(|| div().absolute().inset(px(-3.)).rounded_full().border_2().border_color(theme.primary.opacity(0.55)))),
                            )
                        })
                        .into_any_element(),
                    _ => div().id("translate-words").size_full().overflow_y_scroll().track_scroll(&self.scroll).px(px(3.)).text_size(px(13.)).line_height(px(ROOM / 10.)).child(self.said.clone()).into_any_element(),
                };
                div().relative().h(px(ROOM)).child(words).vertical_scrollbar(&self.scroll)
            }
        };
        let done = self.stands == Stands::Done && self.picking.is_none();
        let foot = |stop: usize, id: &'static str, icon: &'static str, words: &'static str, kind: Press| {
            let pill = choice_pill(id, icon, t(words), kind, !done, &theme).when(done, |d| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    this.press(stop, cx);
                }))
            });
            div().relative().child(pill).children((self.stop == stop && done).then(|| div().absolute().inset(px(-3.)).rounded_full().border_2().border_color(theme.primary.opacity(0.55))))
        };
        // How far a long text has come.
        let far = (self.stands == Stands::Working && self.texts.len() > 1).then(|| format!("{}%", self.turned.len() * 100 / self.texts.len()));
        let feet = h_flex()
            .gap(px(6.))
            .justify_end()
            .flex_wrap()
            .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(theme.muted_foreground).children(far))
            .child(foot(3, "translate-copy", if self.copied { "icons/check.svg" } else { "icons/copy.svg" }, phrase("Copy"), Press::Quiet))
            .children(self.apart.then(|| foot(4, "translate-apart", "icons/file-plus.svg", phrase("New Document"), Press::Quiet)))
            .child(foot(5, "translate-replace", "icons/replace.svg", phrase("Replace"), Press::Primary));
        let body = v_flex()
            .w(px(wide))
            .p(px(10.))
            .gap(px(10.))
            .track_focus(&self.keys)
            .key_context(CONTEXT)
            .capture_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &NextStop, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &LastStop, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &PressStop, _, cx| this.press(this.stop, cx)))
            .child(head)
            .child(middle)
            .child(feet);
        let focus = self.focus.clone();
        card::render(self, &focus, body, window, cx)
    }
}

// -- a document's words ------------------------------------------------------------

/// A stretch of a document's words that is put into another language by itself, and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Stretch<P> {
    pub at: P,
    pub words: String,
}

/// The stretches of a paragraph that are words: what stands among them that is none (a picture, a note's number, a tab, a line's end) stays where it is.
pub fn stretches(text: &str, within: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut from = within.start;
    let mut take = |from: usize, to: usize| {
        let part = &text[from..to];
        let (a, b) = (part.len() - part.trim_start().len(), part.trim_end().len());
        if a < b && part.chars().any(char::is_alphabetic) {
            out.push(from + a..from + b);
        }
    };
    for (i, c) in text[within.clone()].char_indices() {
        if matches!(c, '\u{fffc}' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}') {
            take(from, within.start + i);
            from = within.start + i + c.len_utf8();
        }
    }
    take(from, within.end);
    out
}

pub struct Translator<P> {
    pub card: Entity<TranslateCard>,
    of: Vec<Stretch<P>>,
    _heard: Subscription,
}

impl<P: Clone + 'static> Translator<P> {
    pub fn new<V: Translates<Place = P>>(window: &mut Window, cx: &mut Context<V>) -> Self {
        let card = cx.new(|cx| TranslateCard::new(V::APART, window, cx));
        cx.observe(&card, |_, _, cx| cx.notify()).detach();
        let _heard = cx.subscribe_in(&card, window, |this: &mut V, card, e: &TranslateEvent, window, cx| {
            let Some((words, into)) = card.read(cx).made() else { return };
            let of = std::mem::take(&mut this.translator().of);
            card.update(cx, |c, cx| c.close(window, cx));
            let new: Vec<(Stretch<P>, String)> = of.into_iter().zip(words).collect();
            match e {
                TranslateEvent::Replace => this.turned_put(new, &into, window, cx),
                TranslateEvent::Apart => this.turned_apart(new, &into, window, cx),
            }
        });
        Translator { card, of: Vec::new(), _heard }
    }

    pub fn is_out(&self, cx: &App) -> bool {
        self.card.read(cx).is_out()
    }
}

pub trait Translates: Sized + 'static {
    type Place: Clone + 'static;
    /// Whether what comes of it can be a document of its own.
    const APART: bool = false;

    fn translator(&mut self) -> &mut Translator<Self::Place>;
    /// The words chosen, or, with none chosen, all of them, a paragraph at a time, and whether it is all.
    fn to_turn(&mut self, window: &Window, cx: &mut Context<Self>) -> (Vec<Stretch<Self::Place>>, bool);
    /// The new words in the place of the old, as one step to undo.
    fn turned_put(&mut self, new: Vec<(Stretch<Self::Place>, String)>, into: &str, window: &mut Window, cx: &mut Context<Self>);
    fn turned_apart(&mut self, _: Vec<(Stretch<Self::Place>, String)>, _: &str, _: &mut Window, _: &mut Context<Self>) {}
    /// Said over the document.
    fn turn_say(&mut self, words: String, cx: &mut Context<Self>);

    /// The tool's press.
    fn turn_words(&mut self, under: Option<Bounds<Pixels>>, window: &mut Window, cx: &mut Context<Self>) {
        if self.translator().is_out(cx) {
            let card = self.translator().card.clone();
            return card.update(cx, |c, cx| c.close(window, cx));
        }
        let (of, whole) = self.to_turn(window, cx);
        if of.is_empty() {
            return self.turn_say(t("There are no words to translate.").into(), cx);
        }
        let texts = of.iter().map(|s| s.words.clone()).collect();
        let own = self.translator();
        own.of = of;
        // A tool with no place of its own in the row has the card in the middle.
        let middle = Bounds::new(point((window.viewport_size().width - px(WIDE)) / 2., window.viewport_size().height / 5.), Size::default());
        own.card.clone().update(cx, |c, cx| c.open(texts, whole, under.unwrap_or(middle), window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Not the toolkit's own of the name.
    use core::prelude::v1::test;

    #[test]
    fn what_is_no_word_stays_where_it_is() {
        let text = " One\u{fffc} two three\t12\n四 ";
        let words: Vec<&str> = stretches(text, 0..text.len()).into_iter().map(|r| &text[r]).collect();
        assert_eq!(words, ["One", "two three", "四"]);
        assert_eq!(stretches("One two", 4..7), vec![4..7]);
        assert!(stretches("12 %", 0..4).is_empty());
    }

    #[test]
    fn a_long_text_goes_in_lots() {
        let all: Vec<String> = [5, 5, 30, 2, 2].map(|n| "a".repeat(n)).into();
        assert_eq!(lots(&all, 10), [0..2, 2..3, 3..5]);
        assert!(lots(&[], 10).is_empty());
    }

    #[test]
    fn the_language_to_be_in_is_another() {
        let of = |id: &str, here| Language { id: id.into(), here };
        let all = [of("de", false), of("en", true), of("zh", true), of("zh-TW", true)];
        assert_eq!(first_into(Some("en"), None, "zh-Hans", &[], &all), "zh");
        assert_eq!(first_into(Some("zh-Hans"), Some("zh"), "zh-Hans", &[], &all), "en");
        assert_eq!(first_into(Some("en"), Some("zh-TW"), "en", &[], &all), "zh-TW");
        assert_eq!(first_into(Some("en"), Some("de"), "en", &[], &all), "zh");
        assert_eq!(first_into(Some("en"), None, "en", &["en-US".into(), "zh-Hant-TW".into()], &all), "zh-TW");
    }
}
