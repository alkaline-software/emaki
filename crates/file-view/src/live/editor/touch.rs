//! A finger in the words on an iPhone and an iPad, as the system's own text
//! views have it (`docs/touch.md`). A finger held on the words picks up the
//! caret, the loupe over it, and lets it go where it lifts; in a text that
//! takes no change it takes the word and runs by words. The selection's two
//! ends have handles a finger drags. A double or a triple tap, a hold or a
//! handle let go, and a tap on the caret where it stands bring the system's
//! edit menu (`crate::touch`). A hold on a link, a box, a table's handle or
//! what is drawn over its lines is the menu a right click opens.
//!
//! Beside the pointer's listeners these are more, put down where a finger works
//! the window and nowhere else (`listen`, `Editor::settle_menu`).

use gpui::*;
use gpui_component::input;

use super::super::lines::{Pos, Sel};
use super::{CaretAt, Editor, EditorEvent, Grain, MenuIssue};
use crate::touch::{self, Choice};

/// What the editor keeps of a finger.
#[derive(Default)]
pub(super) struct Finger {
    grab: Option<Grab>,
    /// The edit menu is to be shown at the next frame, and the selection the
    /// one that shows is for.
    wanted: bool,
    shown_for: Option<Sel>,
    /// Waits for what is chosen in it.
    heard: Option<Task<()>>,
    /// One thing was taken whole with the keyboard away: it stays away till the
    /// words are pressed.
    quiet: bool,
    /// The product's own choices at a caret, and the language the words are
    /// checked in, for a word the system's checker marked.
    own: Vec<crate::Choice>,
    language: String,
}

/// What a finger has hold of.
#[derive(Clone, Copy, Debug)]
enum Grab {
    /// A held finger: the caret under it, or, where the words take no change,
    /// the selection by words from the word it landed on.
    Hold { word: Option<(Pos, Pos)> },
    /// An end of the selection, the finger this far under the middle of its
    /// line: the end goes by what is under the handle.
    Start { dy: f32 },
    End { dy: f32 },
}

/// How far from a handle's knob a finger takes it.
const REACH: f32 = 24.;
/// A knob's size, as the system draws a selection's handles.
const KNOB: f32 = 10.;

impl Editor {
    /// The product's own choices in the system's menu at a caret, and the
    /// language the words are checked in.
    pub(crate) fn set_edit_menu(&mut self, own: Vec<crate::Choice>, language: &str) {
        self.finger.own = own;
        if self.finger.language != language {
            self.finger.language = language.to_string();
        }
    }

    /// Whether the system's keyboard is to be out for the words.
    pub(super) fn wants_keys(&self) -> bool {
        touch::ON && !self.locked() && !self.finger.quiet
    }

    /// Asks for it: a press landed in the words.
    pub(super) fn call_keys(&mut self, window: &mut Window) {
        self.finger.quiet = false;
        if !self.locked() {
            window.request_virtual_keyboard();
        }
    }

    /// One thing is taken by a finger: no keyboard comes for it.
    pub(super) fn keep_quiet(&mut self) {
        self.finger.quiet |= touch::ON && !self.focused;
    }

    /// The keyboard went elsewhere: what brings it back is asked anew.
    pub(super) fn loud(&mut self) {
        self.finger.quiet = false;
    }

    /// What is selected, or the caret, in the window.
    pub(crate) fn chosen_box(&self) -> Option<Bounds<Pixels>> {
        let (a, b) = self.sel.range();
        self.painted.then(|| self.box_of(a, b)).flatten()
    }

    fn box_of(&self, a: Pos, b: Pos) -> Option<Bounds<Pixels>> {
        let (ca, cb) = (self.caret_at(a)?, self.caret_at(b)?);
        let (x0, x1) = (ca.x.min(cb.x), ca.x.max(cb.x).max(ca.x.min(cb.x) + 2.));
        let (top, foot) = (ca.bar_y, cb.bar_y + cb.bar_h);
        Some(Bounds::new(point(self.origin.x + px(x0), self.origin.y + px(top)), size(px(x1 - x0), px(foot - top))))
    }

    /// The selection's two handles in the window: each end's bar, the start's
    /// knob over it and the end's under it. One thing taken whole is ringed,
    /// and has no ends to drag.
    pub(super) fn handle_bars(&self) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
        if !self.focused || self.sel.is_caret() || self.picked().is_some() {
            return None;
        }
        let (a, b) = self.sel.range();
        let bar = |c: CaretAt| Bounds::new(point(self.origin.x + px(c.x - 1.), self.origin.y + px(c.bar_y)), size(px(2.), px(c.bar_h)));
        Some((bar(self.caret_at(a)?), bar(self.caret_at(b)?)))
    }

    /// The mark the caret stands in.
    fn mark_here(&self) -> Option<MenuIssue> {
        self.sel.is_caret().then(|| self.issue_at(self.doc.offset_of(self.sel.head))).flatten()
    }

    /// Where the edit menu points: the selection, the caret, or the mark the
    /// caret is in.
    fn menu_box(&self) -> Option<Bounds<Pixels>> {
        match self.mark_here() {
            Some(i) => self.box_of(self.doc.pos_of(i.range.start), self.doc.pos_of(i.range.end)),
            None => self.chosen_box(),
        }
    }

    /// What the menu offers here.
    fn menu_choices(&self, pastes: bool) -> Vec<Choice> {
        let end = self.doc.end();
        let how = Offered { caret: self.sel.is_caret(), all: self.sel.range() == (Pos::default(), end), blank: end == Pos::default(), writes: !self.locked(), pastes };
        let mark = self.mark_here().map(|mut mark| {
            // Asked about one word, as its menu opens (`proof::Marked::fixes`).
            if mark.spelling && mark.fixes.is_empty() && mark.rule.is_empty() {
                mark.fixes = crate::sys::spelling_fixes(&mark.words, &self.finger.language);
            }
            mark
        });
        choices(mark, how, &self.finger.own)
    }

    /// At each frame: the menu asked for is shown, and the one that shows
    /// follows what it stands over, or goes when that changed.
    pub(super) fn settle_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finger.grab.is_some() || !self.focused {
            self.menu_goes();
            self.finger.wanted &= self.focused;
            return;
        }
        if std::mem::take(&mut self.finger.wanted) {
            let pastes = !self.locked() && cx.read_from_clipboard().is_some();
            let choices = self.menu_choices(pastes);
            let Some(at) = self.menu_box().filter(|_| !choices.is_empty()) else { return };
            self.finger.shown_for = Some(self.sel);
            self.finger.heard = touch::edit_menu(window, at, choices).map(|told| {
                cx.spawn_in(window, async move |this, cx| {
                    if let Ok(choice) = told.await {
                        let _ = this.update_in(cx, |e, window, cx| e.chose(choice, window, cx));
                    }
                })
            });
            return;
        }
        match self.finger.shown_for {
            Some(sel) if sel != self.sel => self.menu_goes(),
            Some(_) => {
                if let Some(at) = self.menu_box() {
                    touch::edit_menu_follow(at);
                }
            }
            None => {}
        }
    }

    fn menu_goes(&mut self) {
        if self.finger.shown_for.take().is_some() {
            touch::edit_menu_hide();
        }
    }

    /// A choice of the menu: the words' own are done here, and the rest is told
    /// to the view around the editor.
    fn chose(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.finger.shown_for = None;
        match choice {
            // As the keys have them, for what hears them before the words do (a
            // picture on the clipboard).
            Choice::Cut => window.dispatch_action(Box::new(input::Cut), cx),
            Choice::Copy => window.dispatch_action(Box::new(input::Copy), cx),
            Choice::Paste => window.dispatch_action(Box::new(input::Paste), cx),
            Choice::Select => {
                let (a, b) = self.word_near(self.sel.head);
                self.sel = Sel { anchor: a, head: b };
                self.finger.wanted = true;
            }
            Choice::SelectAll => {
                self.select_all(&input::SelectAll, window, cx);
                self.finger.wanted = true;
            }
            Choice::Fix(with) => {
                if let Some(issue) = self.mark_here() {
                    self.fix_issue(issue.range, &with, cx);
                }
            }
            Choice::Learn | Choice::Ignore | Choice::Own(_) => cx.emit(EditorEvent::Chose(choice, self.mark_here())),
        }
        cx.notify();
    }

    /// Where a second tap, or a third, goes: where the first one did, the
    /// selection being `before` now. The marks round the caret come out at the
    /// first, and the words move from under the finger.
    pub(super) fn first_tap(&self, p: Pos, before: Sel) -> Pos {
        let at = before.range().0;
        if at.line == p.line { at } else { p }
    }

    /// The word a finger means at `p`: the one there, or the nearest on the line
    /// where it is on a space or a mark.
    pub(super) fn word_near(&self, p: Pos) -> (Pos, Pos) {
        let there = self.grain_range(p, Grain::Word);
        if self.doc.slice(there.0, there.1).chars().any(char::is_alphanumeric) {
            return there;
        }
        let Some(near) = letter_near(self.doc.line(p.line), p.col) else { return there };
        self.grain_range(Pos::new(p.line, near), Grain::Word)
    }

    /// A tap that placed the selection, which was `before`: a double or a
    /// triple one asks for the menu; one on the caret where it stood shows the
    /// menu or puts it away, and so does one in a marked word; any other puts
    /// it away.
    pub(super) fn tapped(&mut self, taps: usize, before: Sel, was_focused: bool) {
        let same = self.sel == before;
        if taps > 1 {
            self.finger.wanted = true;
        } else if (was_focused && same && self.sel.is_caret()) || self.mark_here().is_some() {
            if same && touch::edit_menu_shown() {
                self.menu_goes();
            } else {
                self.finger.wanted = true;
            }
        } else {
            self.menu_goes();
        }
    }

    /// The caret's bar at `p`, in the window.
    fn bar_at(&self, p: Pos) -> Option<Bounds<Pixels>> {
        let c = self.caret_at(p)?;
        Some(Bounds::new(point(self.origin.x + px(c.x), self.origin.y + px(c.bar_y)), size(px(2.), px(c.bar_h))))
    }

    /// A finger held at (`x`, `y`) from the element's top left: the words' when
    /// it is on words and nothing else, which it then takes.
    fn hold_begins(&mut self, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.finger.grab.is_some() || self.control_at(x, y).is_some() || self.hit(x, y).is_some() {
            return false;
        }
        let Some(p) = self.pos_at(x, y, &self.cache.borrow()) else { return false };
        if self.whole_line(p.line) || self.shut_piece_at(p.line).is_some() {
            return false;
        }
        if !self.focus.is_focused(window) {
            window.focus(&self.focus, cx);
        }
        self.call_keys(window);
        self.one_caret();
        self.finger.wanted = false;
        self.pressed_link = None;
        self.link_from = None;
        self.preferred_x = None;
        if self.locked() {
            let (a, b) = self.word_near(p);
            self.sel = Sel { anchor: a, head: b };
            self.finger.grab = Some(Grab::Hold { word: Some((a, b)) });
        } else {
            self.sel = Sel::caret(self.past_stop(p, true));
            self.finger.grab = Some(Grab::Hold { word: None });
        }
        self.fresh = false;
        self.kick_blink(cx);
        cx.emit(EditorEvent::Moved);
        cx.notify();
        true
    }

    /// A finger that lands at (`x`, `y`): on a handle it takes that end, the
    /// nearer of the two.
    fn drag_begins(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        if self.finger.grab.is_some() || self.handle_bars().is_none() {
            return false;
        }
        let (a, b) = self.sel.range();
        let (Some(ca), Some(cb)) = (self.caret_at(a), self.caret_at(b)) else { return false };
        let near = |at: f32, down: f32| (x - at).hypot(y - down);
        let from_start = near(ca.x, (ca.bar_y - KNOB / 2.).max(y.min(ca.bar_y + ca.bar_h)));
        let from_end = near(cb.x, (cb.bar_y + cb.bar_h + KNOB / 2.).min(y.max(cb.bar_y)));
        if from_start.min(from_end) > REACH {
            return false;
        }
        self.finger.grab = Some(if from_start < from_end { Grab::Start { dy: ca.bar_y + ca.bar_h / 2. - y } } else { Grab::End { dy: cb.bar_y + cb.bar_h / 2. - y } });
        cx.notify();
        true
    }

    /// The finger that has hold moved to (`x`, `y`).
    fn grab_moves(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(grab) = self.finger.grab else { return };
        let dy = match grab {
            Grab::Start { dy } | Grab::End { dy } => dy,
            Grab::Hold { .. } => 0.,
        };
        let Some(p) = self.pos_at(x, (y + dy).max(0.), &self.cache.borrow()) else { return };
        let sel = match grab {
            // What is one thing is passed over, the caret where it was.
            Grab::Hold { word: None } if self.whole_line(p.line) || self.shut_piece_at(p.line).is_some() => return,
            Grab::Hold { word: None } => Sel::caret(self.past_stop(p, true)),
            Grab::Hold { word: Some((a, b)) } => {
                let (from, to) = self.grain_range(p, Grain::Word);
                let (anchor, head) = if from < a { (b, from) } else { (a, to.max(b)) };
                Sel { anchor, head: self.held_to(anchor, head) }
            }
            // An end does not pass the other: the selection keeps a letter.
            Grab::Start { .. } => {
                let end = self.sel.range().1;
                if p >= end {
                    return;
                }
                Sel { anchor: end, head: self.held_to(end, p) }
            }
            Grab::End { .. } => {
                let start = self.sel.range().0;
                if p <= start {
                    return;
                }
                Sel { anchor: start, head: self.held_to(start, p) }
            }
        };
        if sel != self.sel {
            self.sel = sel;
            self.seek = super::Seek::Caret;
            self.kick_blink(cx);
            cx.emit(EditorEvent::Moved);
            cx.notify();
        }
    }

    /// The end or the caret under the finger, for the loupe.
    fn grabbed(&self) -> Option<Bounds<Pixels>> {
        let (a, b) = self.sel.range();
        self.bar_at(match self.finger.grab? {
            Grab::Start { .. } => a,
            Grab::End { .. } => b,
            Grab::Hold { .. } => self.sel.head,
        })
    }

    /// The finger that had hold lifted: the menu over what it left.
    fn grab_ends(&mut self, cx: &mut Context<Self>) -> bool {
        if self.finger.grab.take().is_none() {
            return false;
        }
        self.finger.wanted = true;
        cx.notify();
        true
    }
}

/// What the selection is, for its menu.
#[derive(Clone, Copy, Default)]
struct Offered {
    caret: bool,
    /// All of the text is selected, or there is none.
    all: bool,
    blank: bool,
    /// The words take a change, and there is something to paste.
    writes: bool,
    pastes: bool,
}

/// The menu's choices, as the system's own text views order them: in a mark,
/// what could stand there and what settles the word, and nothing else, as a
/// right click on one.
fn choices(mark: Option<MenuIssue>, how: Offered, own: &[crate::Choice]) -> Vec<Choice> {
    if let Some(mark) = mark {
        let mut all: Vec<_> = mark.fixes.into_iter().take(5).map(Choice::Fix).collect();
        all.extend(mark.spelling.then_some(Choice::Learn));
        all.push(Choice::Ignore);
        return all;
    }
    let Offered { caret, all, blank, writes, pastes } = how;
    let mut out = Vec::new();
    out.extend((!caret && writes).then_some(Choice::Cut));
    out.extend((!caret).then_some(Choice::Copy));
    if caret && !blank {
        out.extend([Choice::Select, Choice::SelectAll]);
    }
    out.extend((pastes && writes).then_some(Choice::Paste));
    out.extend((!caret && !all).then_some(Choice::SelectAll));
    if caret && writes {
        out.extend(own.iter().cloned().map(Choice::Own));
    }
    out
}

/// The byte of the letter nearest `col` in a line, the one before it where two
/// are as near.
fn letter_near(line: &str, col: usize) -> Option<usize> {
    let letter = |c: &(usize, char)| c.1.is_alphanumeric();
    let back = line[..col].char_indices().rev().find(letter).map(|(at, c)| (col - at - c.len_utf8(), at));
    let on = line[col..].char_indices().find(letter).map(|(at, _)| (at, col + at));
    [back, on].into_iter().flatten().min_by_key(|(far, _)| *far).map(|(_, at)| at)
}

/// The finger's listeners for an editor painted at `bounds`: a hold in the words
/// (`hitbox`), and a drag of a handle anywhere in `wide`, a knob standing a
/// little past the words.
pub(super) fn listen(editor: Entity<Editor>, bounds: Bounds<Pixels>, hitbox: Hitbox, wide: Hitbox, window: &mut Window) {
    let local = move |p: Point<Pixels>| (f32::from(p.x - bounds.origin.x), f32::from(p.y - bounds.origin.y));
    let goes = move |ed: &Entity<Editor>, phase: TouchPhase, at: Point<Pixels>, window: &mut Window, cx: &mut App| {
        let (x, y) = local(at);
        let done = ed.update(cx, |e, cx| match phase {
            TouchPhase::Moved => {
                e.grab_moves(x, y, cx);
                false
            }
            _ => e.grab_ends(cx),
        });
        let held = ed.read(cx).grabbed();
        if held.is_some() || done {
            touch::loupe(window, held.map(|c| (at, c)));
        }
    };
    let begun = |ed: &Entity<Editor>, at: Point<Pixels>, window: &mut Window, cx: &mut App| {
        touch::loupe(window, ed.read(cx).grabbed().map(|c| (at, c)));
        window.prevent_default();
        cx.stop_propagation();
    };
    let ed = editor.clone();
    window.on_mouse_event(move |ev: &LongPressEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
        } else if ev.phase != TouchPhase::Started {
            goes(&ed, ev.phase, ev.position, window, cx);
        } else if !window.default_prevented() && hitbox.is_hovered(window) {
            let (x, y) = local(ev.start_position);
            if ed.update(cx, |e, cx| e.hold_begins(x, y, window, cx)) {
                begun(&ed, ev.start_position, window, cx);
            }
        }
    });
    window.on_mouse_event(move |ev: &TouchDragEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
        } else if ev.phase != TouchPhase::Started {
            goes(&editor, ev.phase, ev.position, window, cx);
        } else if !window.default_prevented() && wide.is_hovered(window) {
            let (x, y) = local(ev.start_position);
            if editor.update(cx, |e, cx| e.drag_begins(x, y, cx)) {
                begun(&editor, ev.start_position, window, cx);
            }
        }
    });
}

/// The selection's handles, as the system draws them: a bar at each end as tall
/// as the caret, a round knob over the start and under the end.
pub(super) fn paint_handles((a, b): (Bounds<Pixels>, Bounds<Pixels>), ink: Hsla, window: &mut Window) {
    for (bar, top) in [(a, true), (b, false)] {
        window.paint_quad(fill(bar, ink));
        let y = if top { bar.top() - px(KNOB / 2. - 1.) } else { bar.bottom() + px(KNOB / 2. - 1.) };
        let knob = Bounds::centered_at(point(bar.center().x, y), size(px(KNOB), px(KNOB)));
        window.paint_quad(fill(knob, ink).corner_radii(px(KNOB / 2.)));
    }
}

#[cfg(test)]
mod tests {
    use super::{choices, letter_near, Offered};
    use crate::live::MenuIssue;
    use crate::touch::Choice::{self, *};
    use core::prelude::v1::test;

    #[test]
    fn a_finger_beside_a_word_takes_the_nearest() {
        let line = "Some **bold**, 世界";
        // On a space, on a mark that has just come out, past the last mark.
        assert_eq!(letter_near(line, 4), Some(3));
        assert_eq!(letter_near(line, 6), Some(7));
        assert_eq!(letter_near(line, 12), Some(10));
        assert_eq!(letter_near(line, line.len()), Some(line.len() - 3));
        assert_eq!((letter_near("", 0), letter_near("* - *", 2)), (None, None));
    }

    #[test]
    fn the_menu_has_what_can_be_done() {
        let own = [crate::Choice { id: "insert", icon: "", words: "Insert…".into() }];
        let caret = Offered { caret: true, writes: true, pastes: true, ..Default::default() };
        assert_eq!(choices(None, caret, &own), [Select, SelectAll, Paste, Own(own[0].clone())]);
        assert_eq!(choices(None, Offered { blank: true, all: true, ..caret }, &own), [Paste, Own(own[0].clone())]);
        let words = Offered { writes: true, ..Default::default() };
        assert_eq!(choices(None, words, &own), [Cut, Copy, SelectAll]);
        assert_eq!(choices(None, Offered { all: true, ..words }, &own), [Cut, Copy]);
        // Words that take no change are copied, and nothing is put in them.
        assert_eq!(choices(None, Offered { writes: false, pastes: true, ..words }, &own), [Copy, SelectAll]);
    }

    #[test]
    fn in_a_mark_the_corrections_are_the_menu() {
        let mark = |spelling| MenuIssue { range: 0..4, words: "teh".into(), fixes: vec!["the".into(); 7], spelling, rule: String::new() };
        let at = Offered { caret: true, writes: true, pastes: true, ..Default::default() };
        let fixes = vec![Fix("the".into()); 5];
        assert_eq!(choices(Some(mark(true)), at, &[]), [fixes.clone(), vec![Learn, Ignore]].concat());
        assert_eq!(choices(Some(mark(false)), at, &[]), [fixes, vec![Choice::Ignore]].concat());
    }
}
