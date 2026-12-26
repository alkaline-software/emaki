//! The spelling of a whole file, gone through one mark after another: from the caret to the next word that is marked, on to the end and round to the beginning, with a card there that has the suggestions and what can be done with it. What is marked is what the wavy lines are under (`crate::proof`), and nothing is sent anywhere.
//!
//! A document of any kind is a `Spells`: it gives its blocks in the order they are read, goes to a place in one and writes there. The rest is here.

use std::ops::Range;
use std::time::Duration;

use file_core::check::Kind;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{Input, InputState};
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};

use super::card::{self, Drops, Shell};
use crate::i18n::{phrase, t};
use crate::proof::{self, Block, Marked, Stays};
use crate::widgets::{choice_pill, swallow_click, Lights as _, Press};

/// The tool of the Review page, as Word names it and as Excel and PowerPoint do.
pub const REVIEW: (&str, &str) = ("icons/text-spellcheck.svg", phrase("Spelling & Grammar (F7)"));
pub const REVIEW_SHORT: (&str, &str) = ("icons/text-spellcheck.svg", phrase("Spelling (F7)"));

const CONTEXT: &str = "PartSpell";

actions!(part_spell, [NextStop, LastStop, PressStop]);

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("tab", NextStop, Some(CONTEXT)), KeyBinding::new("shift-tab", LastStop, Some(CONTEXT)), KeyBinding::new("enter", PressStop, Some(CONTEXT))]
}

/// How many blocks are read at a time: the first mark of a long document is not waited on by its end.
const AT_ONCE: usize = 32;
/// What a place gone to takes to be drawn, before the card can stand by it.
const DRAWN: Duration = Duration::from_millis(40);

const WIDE: f32 = 320.;
const ROW: f32 = 26.;
/// The suggestions there is room for: Harper gives three of an English word, and the system's checker five (`Marked::fixes`).
const ROWS: (usize, usize) = (3, 5);
const SAID: f32 = 36.;
/// How tall the card is but for its suggestions.
const REST: f32 = 10. + SAID + 8. + 30. + 8. + 8. + 28. + 8. + 28. + 10. + 2.;

/// What the person chose for the mark the card is about.
#[derive(Clone, Debug, PartialEq)]
pub enum SpellEvent {
    Change(String),
    ChangeAll(String),
    IgnoreOnce,
    IgnoreAll,
    Learn,
}

/// What of a mark the card shows.
#[derive(Clone, Debug, Default, PartialEq)]
struct Shown {
    /// The words round it, and which of them it is.
    said: String,
    at: Range<usize>,
    grammar: bool,
    fixes: Vec<String>,
}

/// The words of a sentence round a mark, no more than there is room for: a letter of Chinese takes two.
fn round(text: &str, at: &Range<usize>) -> (String, Range<usize>) {
    const BEFORE: usize = 34;
    const AFTER: usize = 40;
    let wide = |c: char| if crate::fonts::is_cjk(c) { 2 } else { 1 };
    let words = &text[at.clone()];
    let mut room = BEFORE;
    let mut from = at.start;
    for (i, c) in text[..at.start].char_indices().rev() {
        if c == '\n' || room < wide(c) {
            break;
        }
        room -= wide(c);
        from = i;
    }
    let mut room = AFTER;
    let mut to = at.end;
    for (i, c) in text[at.end..].char_indices() {
        if c == '\n' || room < wide(c) {
            break;
        }
        room -= wide(c);
        to = at.end + i + c.len_utf8();
    }
    // From the beginning of a word and to the end of one, where the cut is in one of letters with spaces between.
    let cut = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() && !crate::fonts::is_cjk(c));
    if cut(text[..from].chars().next_back()) {
        from = text[from..at.start].find(' ').map_or(from, |i| from + i + 1);
    }
    if cut(text[to..].chars().next()) {
        to = text[at.end..to].rfind(' ').map_or(to, |i| at.end + i);
    }
    let more = |on: bool| if on { "…" } else { "" };
    let first = text[..from].chars().any(|c| !c.is_whitespace()) && !text[..from].ends_with('\n');
    let last = text[to..].chars().any(|c| !c.is_whitespace()) && !text[to..].starts_with('\n');
    let head = format!("{}{}", more(first), text[from..at.start].trim_start());
    let said = format!("{head}{words}{}{}", text[at.end..to].trim_end(), more(last)).replace(['\t', '\u{b}', '\u{a0}'], " ");
    (said.clone(), if said.is_char_boundary(head.len()) && said.is_char_boundary(head.len() + words.len()) { head.len()..head.len() + words.len() } else { 0..0 })
}

pub struct SpellCard {
    shell: Shell,
    focus: FocusHandle,
    /// What has the keyboard while ⇥ is on a button.
    feet: FocusHandle,
    typed: Entity<InputState>,
    of: Shown,
    /// How many suggestions there is room for, the same for as long as the card is out: a button pressed again and again stays under the pointer.
    rows: usize,
    /// The suggestion the field has.
    lit: Option<usize>,
    /// Which of the buttons ⇥ is on, and none while it is the field.
    stop: Option<usize>,
    /// The next mark is looked for: nothing here is of one that is there.
    busy: bool,
}

impl EventEmitter<SpellEvent> for SpellCard {}

impl Drops for SpellCard {
    fn shell(&mut self) -> &mut Shell {
        &mut self.shell
    }
}

/// The buttons, as they stand and as ⇥ goes along them.
const FEET: [(&str, &str, &str); 5] = [
    ("spell-once", "icons/eye-off.svg", phrase("Ignore Once")),
    ("spell-all", "icons/eye-off.svg", phrase("Ignore All")),
    ("spell-learn", "icons/plus.svg", phrase("Learn|spelling")),
    ("spell-change-all", "icons/replace-all.svg", phrase("Change All|spelling")),
    ("spell-change", "icons/check.svg", phrase("Change|spelling")),
];

impl SpellCard {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed = cx.new(|cx| InputState::new(window, cx));
        SpellCard { shell: Shell::default(), focus: cx.focus_handle(), feet: cx.focus_handle(), typed, of: Shown::default(), rows: ROWS.0, lit: None, stop: None, busy: false }
    }

    pub fn is_out(&self) -> bool {
        self.shell.is_out()
    }

    /// The card about this mark, out where it was not.
    fn show(&mut self, text: &str, mark: &Marked, by: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (said, at) = round(text, &mark.issue.range);
        let fixes = mark.fixes();
        self.of = Shown { said, at, grammar: mark.issue.kind == Kind::Grammar, fixes };
        (self.busy, self.stop) = (false, None);
        let rows = if file_core::check::is_english(mark.language) { ROWS.0 } else { ROWS.1 };
        self.rows = if self.is_out() { self.rows.max(rows) } else { rows };
        if !self.is_out() {
            card::drop_card(self, self.beside(by, window), window, cx);
        }
        self.stand(by, window);
        let first = self.of.fixes.first().cloned();
        self.take(first.as_ref().map(|_| 0), first.unwrap_or_else(|| mark.words.clone()), window, cx);
        self.typed.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        cx.notify();
    }

    fn take(&mut self, lit: Option<usize>, words: String, window: &mut Window, cx: &mut Context<Self>) {
        self.lit = lit;
        self.typed.update(cx, |s, cx| s.set_value(words, window, cx));
        cx.notify();
    }

    fn tall(&self) -> f32 {
        REST + ROW * self.rows as f32
    }

    /// Where it drops from, for words that stand here: under them, or over them where there is no room under.
    fn beside(&self, by: Bounds<Pixels>, window: &Window) -> Bounds<Pixels> {
        let room = window.viewport_size().height;
        let under = by.bottom() + px(4. + self.tall() + 8.) <= room;
        if under || by.top() < px(self.tall() + 12.) { by } else { Bounds::new(point(by.left(), by.top() - px(self.tall() + 8.)), size(by.size.width, px(0.))) }
    }

    /// The words it is about stand here now: it stays where it is while it leaves them in sight.
    fn stand(&mut self, by: Bounds<Pixels>, window: &Window) {
        let Some(from) = self.shell.under() else { return };
        let room = window.viewport_size();
        let wide = px(card::width(WIDE, window));
        let at = point(from.left().min(room.width - wide - px(8.)).max(px(8.)), (from.bottom() + px(4.)).min(room.height - px(self.tall() + 8.)).max(px(8.)));
        if Bounds::new(at, size(wide, px(self.tall()))).intersects(&by.dilate(px(2.))) {
            let to = self.beside(by, window);
            self.shell.stand_under(to);
        }
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        card::put_away(self, window, cx);
    }

    fn live(&self, nth: usize) -> bool {
        // What is taught and what is changed everywhere is a word; a mark of the grammar is of one place.
        !self.busy && !(self.of.grammar && matches!(nth, 2 | 3))
    }

    fn press(&mut self, nth: usize, cx: &mut Context<Self>) {
        if !self.live(nth) {
            return;
        }
        let with = self.typed.read(cx).value().to_string();
        cx.emit(match nth {
            0 => SpellEvent::IgnoreOnce,
            1 => SpellEvent::IgnoreAll,
            2 => SpellEvent::Learn,
            3 => SpellEvent::ChangeAll(with),
            _ => SpellEvent::Change(with),
        });
    }

    /// ⇥ goes from the field to each of the buttons that can be pressed, and round.
    fn step(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut stops: Vec<Option<usize>> = vec![None];
        stops.extend((0..FEET.len()).filter(|n| self.live(*n)).map(Some));
        let here = stops.iter().position(|s| *s == self.stop).unwrap_or(0);
        self.stop = stops[(here + if on { 1 } else { stops.len() - 1 }) % stops.len()];
        match self.stop {
            None => self.typed.update(cx, |s, cx| {
                s.focus(window, cx);
                s.select_all(window, cx);
            }),
            Some(_) => window.focus(&self.feet, cx),
        }
        cx.notify();
    }

    /// The arrows go along the suggestions from the field, and along the buttons once ⇥ is on one.
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &e.keystroke.modifiers;
        if m.platform || m.control || m.alt || m.shift {
            return;
        }
        match (e.keystroke.key.as_str(), self.stop) {
            (key @ ("up" | "down"), None) => {
                let Some(last) = self.of.fixes.len().checked_sub(1) else { return cx.stop_propagation() };
                let to = match self.lit {
                    None => 0,
                    Some(l) if key == "down" => (l + 1).min(last),
                    Some(l) => l.saturating_sub(1),
                };
                let words = self.of.fixes[to].clone();
                self.take(Some(to), words, window, cx);
                self.typed.update(cx, |s, cx| s.select_all(window, cx));
            }
            ("left", Some(_)) => self.step(false, window, cx),
            ("right", Some(_)) => self.step(true, window, cx),
            ("space", Some(n)) => self.press(n, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for SpellCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if card::away(self) {
            return div().into_any_element();
        }
        let theme = cx.theme().clone();
        let ink = if self.of.grammar { theme.info } else { theme.danger };
        // As wide as its widest row of buttons, in whichever language.
        let row = |from: usize, to: usize| FEET[from..to].iter().map(|f| crate::ribbon::measure(t(f.2), 12.5, FontWeight::NORMAL, cx) + 12. * 2. + 14. + 6. + 2.).sum::<f32>() + 6. * (to - from - 1) as f32;
        let wide = card::width(WIDE.max(row(0, 3) + 22.).max(row(3, 5) + 22.), window);
        let typed = self.typed.read(cx).value().to_string();
        let mark = HighlightStyle { color: Some(ink), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
        let said = StyledText::new(self.of.said.clone()).with_highlights((!self.of.at.is_empty()).then(|| (self.of.at.clone(), mark)));
        let none = self.of.fixes.is_empty();
        let rows = self.of.fixes.iter().take(self.rows).enumerate().map(|(n, with)| {
            let lit = self.lit == Some(n) && typed == *with;
            let light = format!("spell-fix-{n}");
            let words = with.clone();
            h_flex()
                .id(SharedString::from(light.clone()))
                .h(px(ROW))
                .px(px(8.))
                .gap(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .lights_or(light, lit, theme.foreground.opacity(0.07), theme.primary.opacity(0.12))
                .child(div().flex_1().min_w_0().truncate().child(proof::said(with)))
                .when(lit, |d| d.child(Icon::default().path("icons/check.svg").with_size(px(13.)).text_color(theme.primary)))
                .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                    swallow_click(window, cx);
                    this.stop = None;
                    this.take(Some(n), words.clone(), window, cx);
                    this.typed.update(cx, |s, cx| s.focus(window, cx));
                    // Two presses take it, as in a dialog's list.
                    if e.click_count() > 1 {
                        this.press(4, cx);
                    }
                }))
        });
        let rows: Vec<AnyElement> = rows.map(IntoElement::into_any_element).collect();
        let foot = |n: usize| {
            let (id, icon, words) = FEET[n];
            let live = self.live(n);
            let pill = choice_pill(id, icon, t(words), if n == 4 { Press::Primary } else { Press::Quiet }, !live, &theme);
            let on = self.stop == Some(n);
            div()
                .relative()
                .child(pill.when(live, |d| {
                    d.on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.press(n, cx);
                    }))
                }))
                .when(on, |d| d.child(div().absolute().inset(px(-3.)).rounded_full().border_2().border_color(theme.primary.opacity(0.55))))
        };
        let body = v_flex()
            .w(px(wide))
            .h(px(self.tall() - 2.))
            .p(px(10.))
            .gap(px(8.))
            .track_focus(&self.feet)
            .key_context(CONTEXT)
            .capture_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &NextStop, window, cx| this.step(true, window, cx)))
            .on_action(cx.listener(|this, _: &LastStop, window, cx| this.step(false, window, cx)))
            .on_action(cx.listener(|this, _: &PressStop, _, cx| this.press(this.stop.unwrap_or(4), cx)))
            .child(div().h(px(SAID)).px(px(2.)).overflow_hidden().line_height(px(SAID / 2.)).child(said))
            .child(div().h(px(30.)).child(Input::new(&self.typed).small().focus_bordered(true)))
            .child(v_flex().h(px(ROW * self.rows as f32)).children(rows).when(none, |d| d.child(div().h(px(ROW)).px(px(8.)).flex().items_center().text_color(theme.muted_foreground).child(t("No spelling found")))))
            .child(h_flex().gap(px(6.)).justify_end().children((0..3).map(foot)))
            .child(h_flex().gap(px(6.)).justify_end().children((3..5).map(foot)));
        let focus = self.focus.clone();
        card::render(self, &focus, body, window, cx)
    }
}

// -- a document gone through ------------------------------------------------------

/// What a document keeps of it.
pub struct Speller<A> {
    pub card: Entity<SpellCard>,
    /// The mark the card is about, with the words of its block.
    on: Option<(A, String, Marked)>,
    /// Counts what was asked for, so an answer that is late is let go.
    asked: usize,
    _heard: Subscription,
}

impl<A> Speller<A> {
    pub fn new<V: Spells<At = A>>(window: &mut Window, cx: &mut Context<V>) -> Self {
        let card = cx.new(|cx| SpellCard::new(window, cx));
        cx.observe(&card, |_, _, cx| cx.notify()).detach();
        let _heard = cx.subscribe_in(&card, window, |this: &mut V, _, e: &SpellEvent, window, cx| this.spell_act(e.clone(), window, cx));
        Speller { card, on: None, asked: 0, _heard }
    }

    pub fn is_out(&self, cx: &App) -> bool {
        self.card.read(cx).is_out()
    }
}

/// A document whose spelling can be gone through.
pub trait Spells: Sized + 'static {
    /// A place words are in: a paragraph, a cell, a paragraph of a shape.
    type At: Clone + PartialEq + Stays + 'static;

    fn speller(&mut self) -> &mut Speller<Self::At>;
    /// Every block of the document in the order it is read, `own` being the language of one that says none.
    fn spell_blocks(&mut self, own: &'static str, cx: &mut Context<Self>) -> Vec<(Self::At, Block)>;
    /// Which of them the caret is in or before, and where in it.
    fn spell_from(&self, blocks: &[(Self::At, Block)], window: &Window, cx: &App) -> (usize, usize);
    /// Its words chosen and brought into view.
    fn spell_go(&mut self, at: &Self::At, words: Range<usize>, window: &mut Window, cx: &mut Context<Self>);
    /// Where the words chosen stand in the window, as they were last drawn.
    fn spell_spot(&mut self, window: &Window, cx: &App) -> Option<Bounds<Pixels>>;
    /// `with` in the place of each of these, as one step to undo. Whether it was done.
    fn spell_change(&mut self, these: Vec<(Self::At, Marked)>, with: &str, window: &mut Window, cx: &mut Context<Self>) -> bool;
    /// A word said over the document; `wrong` where something did not go.
    fn spell_say(&mut self, words: String, wrong: bool, cx: &mut Context<Self>);

    /// The tool's press and its key: from the caret to the next mark, or, the card out already, away.
    fn spell_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.speller().is_out(cx) {
            return self.spell_close(window, cx);
        }
        self.spell_next(None, window, cx);
    }

    fn spell_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let own = self.speller();
        own.asked += 1;
        own.on = None;
        own.card.clone().update(cx, |c, cx| c.close(window, cx));
    }

    /// Called as the document is drawn: the card keeps clear of its words.
    fn spell_stand(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.speller().is_out(cx) {
            if let Some(by) = self.spell_spot(window, cx) {
                self.speller().card.clone().update(cx, |c, _| c.stand(by, window));
            }
        }
    }

    /// The next mark after a place, or after the caret, round to where it began. Blocks are read as they are come to.
    fn spell_next(&mut self, after: Option<(Self::At, usize)>, window: &mut Window, cx: &mut Context<Self>) {
        let own = proof::language_asked(cx);
        let blocks = self.spell_blocks(own, cx);
        let from = after.and_then(|(at, byte)| Some((blocks.iter().position(|(a, _)| *a == at)?, byte)));
        let (first, byte) = from.unwrap_or_else(|| self.spell_from(&blocks, window, cx));
        let s = self.speller();
        s.asked += 1;
        let asked = s.asked;
        s.card.clone().update(cx, |c, cx| {
            c.busy = true;
            cx.notify();
        });
        let turns = turns(blocks.len(), first, byte);
        cx.spawn_in(window, async move |this, cx| {
            for some in turns.chunks(AT_ONCE) {
                let fresh = cx.update(|_, cx| some.iter().map(|(n, _)| &blocks[*n].1).filter(|b| !b.is_blank() && proof::known(b.key(), cx).is_none()).cloned().collect::<Vec<_>>()).unwrap_or_default();
                if !fresh.is_empty() {
                    proof::read(fresh, cx).await;
                }
                let found = cx
                    .update(|_, cx| {
                        some.iter().find_map(|(n, within)| {
                            let (at, b) = &blocks[*n];
                            let mark = proof::marked_in(at.stays(), b, cx)?.into_iter().find(|m| within.contains(&m.issue.range.start))?;
                            Some((at.clone(), b.text.clone(), mark))
                        })
                    })
                    .ok()
                    .flatten();
                let Some((at, text, mark)) = found else { continue };
                let gone = this.update_in(cx, |this, window, cx| {
                    let there = this.speller().asked == asked;
                    if there {
                        this.spell_go(&at, mark.issue.range.clone(), window, cx);
                    }
                    there
                });
                if !gone.unwrap_or(false) {
                    return;
                }
                cx.background_executor().timer(DRAWN).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.speller().asked != asked {
                        return;
                    }
                    let middle = window.viewport_size();
                    let by = this.spell_spot(window, cx).unwrap_or_else(|| Bounds::new(point(middle.width / 2. - px(WIDE / 2.), middle.height / 3.), Size::default()));
                    let s = this.speller();
                    s.on = Some((at, text.clone(), mark.clone()));
                    s.card.clone().update(cx, |c, cx| c.show(&text, &mark, by, window, cx));
                    cx.notify();
                });
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                if this.speller().asked == asked {
                    this.spell_close(window, cx);
                    this.spell_say(t("The spelling check is complete. There are no mistakes.").into(), false, cx);
                }
            });
        })
        .detach();
    }

    fn spell_act(&mut self, e: SpellEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((at, text, mark)) = self.speller().on.take() else { return };
        let end = mark.issue.range.end;
        let kept = match e {
            SpellEvent::Change(with) => {
                let to = mark.issue.range.start + with.len();
                let done = self.spell_change(vec![(at.clone(), mark)], &with, window, cx);
                return self.spell_next(Some((at, if done { to } else { end })), window, cx);
            }
            SpellEvent::ChangeAll(with) => return self.spell_change_all(at, mark, with, window, cx),
            SpellEvent::IgnoreOnce => {
                proof::ignore_once(at.stays(), &text, &mark.issue, cx);
                Ok(())
            }
            SpellEvent::IgnoreAll => proof::ignore(mark.issue.kind, &mark.issue.rule, &mark.words, cx),
            SpellEvent::Learn => proof::learn(&mark.words, cx),
        };
        if let Err(e) = kept {
            self.spell_say(proof::unkept(e), true, cx);
        }
        self.spell_next(Some((at, end)), window, cx);
    }

    /// Every place with the same word marked, the ones not read yet read first.
    fn spell_change_all(&mut self, at: Self::At, mark: Marked, with: String, window: &mut Window, cx: &mut Context<Self>) {
        let own = proof::language_asked(cx);
        let blocks: Vec<(Self::At, Block)> = self.spell_blocks(own, cx).into_iter().filter(|(_, b)| b.text.contains(&mark.words)).collect();
        let s = self.speller();
        s.asked += 1;
        let asked = s.asked;
        cx.spawn_in(window, async move |this, cx| {
            let fresh = cx.update(|_, cx| blocks.iter().map(|(_, b)| b).filter(|b| proof::known(b.key(), cx).is_none()).cloned().collect::<Vec<_>>()).unwrap_or_default();
            if !fresh.is_empty() {
                proof::read(fresh, cx).await;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                if this.speller().asked != asked {
                    return;
                }
                let mut before = 0;
                let mut these = Vec::new();
                for (a, b) in &blocks {
                    for m in proof::marked_in(a.stays(), b, cx).unwrap_or_default().into_iter().filter(|m| m.issue.kind == Kind::Spelling && m.words == mark.words) {
                        before += usize::from(*a == at && m.issue.range.start < mark.issue.range.start);
                        these.push((a.clone(), m));
                    }
                }
                let n = these.len();
                let by = with.len() as isize - mark.words.len() as isize;
                let to = (mark.issue.range.start as isize + before as isize * by).max(0) as usize + with.len();
                let done = this.spell_change(these, &with, window, cx);
                if done && n > 1 {
                    this.spell_say(crate::i18n::count(n, "{n} place changed.", "{n} places changed."), false, cx);
                }
                this.spell_next(Some((at, if done { to } else { mark.issue.range.end })), window, cx);
            });
        })
        .detach();
    }
}

/// The blocks from one of them on and round to it again, each with the bytes a mark may begin in: what of the first is before the caret comes last.
fn turns(n: usize, first: usize, byte: usize) -> Vec<(usize, Range<usize>)> {
    if n == 0 {
        return Vec::new();
    }
    let (first, byte) = if first < n { (first, byte) } else { (0, 0) };
    let mut out = vec![(first, byte..usize::MAX)];
    out.extend((first + 1..n).chain(0..first).map(|k| (k, 0..usize::MAX)));
    if byte > 0 {
        out.push((first, 0..byte));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    // Not the toolkit's own of the name.
    use core::prelude::v1::test;

    #[test]
    fn it_goes_round_to_where_it_began() {
        assert_eq!(turns(3, 1, 4), [(1, 4..usize::MAX), (2, 0..usize::MAX), (0, 0..usize::MAX), (1, 0..4)]);
        assert_eq!(turns(1, 0, 0), [(0, 0..usize::MAX)]);
        // Past the last of them it is from the beginning.
        assert_eq!(turns(2, 2, 9), [(0, 0..usize::MAX), (1, 0..usize::MAX)]);
        assert!(turns(0, 0, 0).is_empty());
    }

    #[test]
    fn the_words_round_a_mark_are_whole() {
        let text = "This review covers the first six months of the buoy in the feild, and it is a long sentence that goes on past the card's edge.";
        let at = text.find("feild").unwrap();
        let (said, on) = round(text, &(at..at + 5));
        assert_eq!(&said[on], "feild");
        assert!(said.starts_with('…') && said.ends_with('…'), "{said}");
        for w in said.trim_matches('…').split(' ').filter(|w| !w.is_empty()) {
            assert!(text.contains(w), "{w}: {said}");
        }
        let (said, on) = round("a tset", &(2..6));
        assert_eq!((said.as_str(), on), ("a tset", 2..6));
        let (said, on) = round("这是一个很长很长的句子里面有一个 wrod 写错了，后面还有很多很多很多很多很多很多很多的字没有写完", &(49..53));
        assert!(!on.is_empty(), "{said}");
    }
}
