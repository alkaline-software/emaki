//! What a product does to an open file from outside of what shows it: its text
//! read and changed, a place in it shown, a link asked for in a sheet of the
//! product's. None of it is asked of a file on its own.

use std::ops::Range;

use super::*;
use crate::live::LinkAsk;

/// A text to be taken into the editor at the next draw, and the one it was
/// made from: what was typed between the two is joined with it.
pub(super) struct Taken {
    pub(super) base: Held,
    pub(super) text: String,
    pub(super) from: From,
}

/// Whose a text to be taken in is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum From {
    /// Typed in another window: it goes on the step of undo it is typed in.
    Typed,
    /// Made by the product: a step of undo of its own.
    Made,
    /// Another device's or another program's: no step of this hand's.
    Else,
}

/// The two sides of a text that stands beside itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    /// As it reads.
    Words,
    /// As it is written.
    Written,
}

/// Stretches of a text put in the place of others, all at once: none that
/// begins past it, over an earlier one or inside a character.
fn put_in(text: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|(r, _)| (r.start, r.end));
    let (mut out, mut done) = (String::with_capacity(text.len()), 0);
    for (r, with) in edits {
        let r = r.start..r.end.min(text.len());
        if r.start < done || r.start > r.end || !text.is_char_boundary(r.start) || !text.is_char_boundary(r.end) {
            continue;
        }
        out.push_str(&text[done..r.start]);
        out.push_str(&with);
        done = r.end;
    }
    out + &text[done..]
}

impl Pane {
    /// The text as it is here, typed and not yet written with the rest. None
    /// for a kind that is no text, and while the file is still being read.
    pub fn text(&self, cx: &App) -> Option<String> {
        if let Some(taken) = &self.taken {
            return Some(taken.text.clone());
        }
        if let Some(ed) = self.editor.as_ref().filter(|ed| ed.path == self.path && ed.saved.is_some()) {
            return Some(ed.state.read(cx).value().to_string());
        }
        let v = self.view.as_ref()?;
        let source = v.source.as_ref()?;
        // What the last run left unsaved is not in an editor before it is drawn.
        Some(match &self.draft {
            Some(d) if matches!(d.text, Typed::Rope(_) | Typed::Text(_)) => v.coding.plain_text(&d.text.to_string()),
            _ => source.to_string(),
        })
    }

    /// The text as the file has it, as far as is known here.
    pub(super) fn text_saved(&self) -> Option<Arc<str>> {
        match self.editor.as_ref().filter(|ed| ed.path == self.path) {
            Some(ed) => ed.saved.as_ref().map(Held::whole),
            None => self.view.as_ref()?.source.clone(),
        }
    }

    /// Stretches of the text (`text`, by its bytes) put in the place of others:
    /// one step of undo and a change like any other, in a file that shows or
    /// one that waits behind it. False where there is no text to change.
    pub fn edit(&mut self, edits: Vec<(Range<usize>, String)>, cx: &mut Context<Self>) -> bool {
        let Some(now) = self.text(cx).filter(|_| self.framed.is_none() && !self.looked) else { return false };
        let text = put_in(&now, edits);
        if text != now {
            self.let_go = false;
            self.take(text, From::Made, cx);
            self.changed_here(cx);
            cx.emit(PaneEvent::Changed);
        }
        true
    }

    /// Another text for this one, from the next draw on.
    pub(super) fn take(&mut self, text: String, from: From, cx: &mut Context<Self>) {
        match &mut self.taken {
            Some(taken) => (taken.text, taken.from) = (text, taken.from.max(from)),
            None => {
                let base = match self.editor.as_ref() {
                    Some(ed) => Held::of(ed.state.read(cx).text()),
                    None => Held::new(self.text(cx).unwrap_or_default()),
                };
                self.taken = Some(Taken { base, text, from });
            }
        }
        cx.notify();
    }

    /// The changes here are let go of, for a note that could not be written and
    /// is to be closed all the same: nothing of it is dirty, nor written, nor
    /// kept for the next launch, until it is typed in again.
    pub fn let_changes_go(&mut self, cx: &mut Context<Self>) {
        (self.write_due, self.draft, self.let_go) = (None, None, true);
        cx.emit(PaneEvent::Changed);
        cx.notify();
    }

    /// What is selected in the window, or the caret: a menu a finger asks for
    /// drops from there.
    pub fn caret_box(&self, cx: &App) -> Option<Bounds<Pixels>> {
        self.canvas().and_then(|e| e.read(cx).chosen_box())
    }

    /// A stretch of the text (`text`, by its bytes) brought into view and
    /// selected, a picture or a frame there as the one thing it is, with the
    /// keyboard in the words. A file just opened goes there once it is drawn.
    pub fn show_place(&mut self, at: Range<usize>, cx: &mut Context<Self>) {
        self.place_due = Some((at, std::time::Instant::now()));
        cx.notify();
    }

    /// Goes there. Called at every draw.
    pub(super) fn place_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((at, since)) = self.place_due.clone() else { return };
        if since.elapsed() > heads::PART_WAIT {
            self.place_due = None;
            return;
        }
        let text = self.editor.as_ref().filter(|_| self.taken.is_none()).map(|ed| ed.state.clone());
        let Some(state) = text.filter(|_| self.showing()) else { return window.request_animation_frame() };
        self.place_due = None;
        self.focus_due = false;
        match self.rendered() {
            Some(editor) => {
                let own = state.read(cx).value().to_string();
                let at = crate::sublime::plain_range(&own, &at);
                editor.update(cx, |e, cx| e.show_place(at, window, cx));
            }
            None => state.update(cx, |s, cx| {
                s.set_selected_range(at, cx);
                s.focus(window, cx);
            }),
        }
    }

    /// It takes no change and is read, or is written in again: turned by the
    /// product, whose own words over it go by `reads`. `edit` still changes it.
    pub fn set_reading(&mut self, on: bool, cx: &mut Context<Self>) {
        // One that is only looked at is read whatever the product's notes are.
        let on = on || self.looked;
        if self.reading_only != on {
            self.reading_only = on;
            // What stands in it is made again, with nothing to change on it.
            if let Some(canvas) = self.doc_canvas.as_mut() {
                canvas.made = None;
            }
            cx.notify();
        }
    }

    pub fn reads(&self) -> bool {
        self.reading_only
    }

    /// How large its words are as they read and as they are written, in points,
    /// where that is not the settings': a note in a window of its own.
    pub fn set_size(&mut self, sizes: Option<(f32, f32)>, cx: &mut Context<Self>) {
        if self.sizes != sizes {
            self.sizes = sizes;
            let settings = cx.default_global::<Panes>().settings.clone();
            self.cfg = self.sized(&settings);
            cx.notify();
        }
    }

    pub(super) fn sized(&self, settings: &Rc<Settings>) -> Rc<Settings> {
        let (preview, editor) = self.sizes.unwrap_or((settings.preview, settings.editor));
        let (preview, editor) = (zoom::sized(preview, self.larger), zoom::sized(editor, self.larger));
        if (preview, editor) == (settings.preview, settings.editor) {
            return settings.clone();
        }
        Rc::new(Settings { preview, editor, ..(**settings).clone() })
    }

    /// How much of the page's foot something of the product's covers, over it: the
    /// caret keeps clear of it.
    pub fn set_covered(&mut self, foot: f32, cx: &mut Context<Self>) {
        if self.foot_covered != foot {
            self.foot_covered = foot;
            cx.notify();
        }
    }

    /// The window it was drawn in is gone, and it may be drawn in another.
    pub fn window_gone(&mut self, cx: &mut Context<Self>) {
        self.write_now(cx);
        if let Some(canvas) = &self.doc_canvas {
            canvas.editor.update(cx, |e, _| e.window_gone());
        }
    }

    /// A tab put away and kept: what its pictures take in memory and on the GPU
    /// goes, and is made again as it shows. One that is dropped needs none of it.
    pub fn let_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pictures = crate::pictures::Kept::new(cx);
        let Some(canvas) = self.doc_canvas.as_mut() else { return };
        // A player in it with the keyboard gives it back.
        let held = canvas.editor.read(cx).focus_handle(cx).contains_focused(window, cx) && !canvas.editor.read(cx).keyboard().is_focused(window);
        canvas.let_figures_go();
        canvas.made = None;
        canvas.editor.update(cx, |e, cx| e.set_pieces(Vec::new(), cx));
        if held {
            window.focus(&self.focus, cx);
        }
    }

    // -- the keyboard ---------------------------------------------------------------

    /// The keyboard in the words, whatever the file would do as it opens: once
    /// they are drawn, where they are not yet.
    pub fn focus_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.rendered() {
            Some(editor) => {
                (self.focus_due, self.hand_beside) = (false, false);
                let focus = editor.read(cx).keyboard();
                window.focus(&focus, cx);
            }
            None => (self.focus_due, self.wrote_here) = (true, true),
        }
        cx.notify();
    }

    /// Which side of the text has the keyboard now.
    pub fn keyboard(&self, window: &Window, cx: &App) -> Option<Side> {
        if self.editor.as_ref().is_some_and(|ed| gpui::Focusable::focus_handle(ed.state.read(cx), cx).is_focused(window)) {
            return Some(Side::Written);
        }
        self.doc_canvas.as_ref().filter(|c| c.editor.read(cx).keyboard().is_focused(window)).map(|_| Side::Words)
    }

    /// The keyboard to one side of a text that stands beside itself
    /// (`set_beside`), with the caret at the place it has in the other.
    pub fn turn_hand(&mut self, to: Side, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(editor), Some(state)) = (self.rendered(), self.editor.as_ref().map(|ed| ed.state.clone())) else { return };
        let own = state.read(cx).value().to_string();
        match to {
            Side::Written if self.has_beside() => {
                let at = crate::sublime::own_range(&own, &editor.read(cx).selection_bytes());
                self.hand_beside = true;
                state.update(cx, |s, cx| {
                    s.set_selected_range(at, cx);
                    s.focus(window, cx);
                });
            }
            Side::Written => {}
            Side::Words => {
                let at = crate::sublime::plain_range(&own, &state.read(cx).selected_range());
                self.hand_beside = false;
                editor.update(cx, |e, cx| {
                    e.set_selection_bytes(at, cx);
                    window.focus(&e.keyboard(), cx);
                });
            }
        }
        cx.notify();
    }

    // -- the find, driven by the product's own bar --------------------------------

    /// Looked for in the file, from where the caret is: the product's own bar
    /// has the words, and the pane's card stays in. A file still being read or
    /// not drawn yet is looked through once it is.
    pub fn find_words(&mut self, words: &str, cx: &mut Context<Self>) {
        if self.finder.open && self.finder.asked.is_none() {
            self.find_end(cx);
            self.finder.open = false;
        }
        self.finder.asked = Some(words.to_string());
        if std::mem::replace(&mut self.finder.open, true) {
            return self.find_run(cx);
        }
        self.finder.from_here = true;
        cx.notify();
    }

    /// How many there are, and which it is on from 1; 0 while it is on none.
    pub fn found(&self, cx: &App) -> (usize, usize) {
        let found = self.found_now(cx);
        (found.count, found.at)
    }

    /// The find over. The keyboard stays where it is.
    pub fn find_ends(&mut self, cx: &mut Context<Self>) {
        if self.finder.asked.take().is_some() {
            self.find_end(cx);
            self.finder.open = false;
            cx.notify();
        }
    }

    // -- the find's own card, worked by the product -----------------------------

    /// ⌘F, and ⌥⌘F with `replace`: the card out with the words selected in its
    /// field, else those last looked for, and the keyboard there. Asked again from
    /// that field it goes, as the button does. In every kind of file.
    pub fn find_card(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.find_key(replace, window, cx);
    }

    /// The card out for these words, the page at the first of them and the keyboard
    /// where it is: a text opened from a search. One still being read is looked
    /// through once it is.
    pub fn find_card_for(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.find_end(cx);
        (self.finder.open, self.finder.asked) = (false, None);
        self.finder.words.clone().update(cx, |s, cx| s.set_value(words.to_string(), window, cx));
        (self.finder.open, self.finder.from_here) = (true, true);
        cx.notify();
    }

    /// Whether the card is out.
    pub fn find_card_out(&self, cx: &App) -> bool {
        self.finding(cx)
    }

    /// The card away, as another file comes to the front. The keyboard is left alone
    /// unless it was in the card.
    pub fn find_card_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.text_card_out() && !self.text_find_held(window, cx) {
            self.find_end(cx);
            self.finder.open = false;
            cx.notify();
        } else if self.finding(cx) {
            self.find_shut(window, cx);
        }
    }

    // -- a link, asked for in a sheet -------------------------------------------

    /// What a link's sheet is filled from: the link the selection is in, or the
    /// words selected on one line, which begin a new one. None where no link
    /// can be.
    pub fn link_ask(&mut self, cx: &mut Context<Self>) -> Option<LinkAsk> {
        self.asked_of_words(|e| e.link_ask(), cx)
    }

    /// The sheet's answer: `[words](href)` where it was asked for, one step of
    /// undo, the caret after it and the keyboard in the words. With no address
    /// it is the words alone, with no words the address alone.
    pub fn put_link(&mut self, ask: &LinkAsk, words: &str, href: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.done_to_words(|e, cx| e.put_link(ask, words, href, cx), window, cx);
    }
}

impl Pane {
    /// A step of a script's on the text itself; false where it is none of these.
    /// `where`, `sel` and `text` say where the caret is, what ⌘C would copy and
    /// what there is, and `carets` the text with every caret in it as a bar; `caret=<line>`, `cell=<table>,<row>,<col>`,
    /// `table=<what>,<table>,<row>,<col>` (what a table's menu does) and
    /// `thing=<line>,<what>` (what a picture's or a card's does) act on it, and
    /// `ime=<letters>` and `imeput=<word>` are an input method's.
    pub fn step(&mut self, what: &str, with: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if what == "carets" {
            let (mut text, mut all) = match (self.rendered(), self.editor.as_ref()) {
                (Some(e), _) => (e.read(cx).text(), e.read(cx).selections_bytes()),
                (None, Some(ed)) => (ed.state.read(cx).value().to_string(), ed.state.read(cx).selections()),
                _ => return true,
            };
            let main = all[0].0.clone();
            all.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
            let few = text.len() < 2000;
            for (r, back) in &all {
                let (open, close) = if r.is_empty() { ("", "|") } else if *back { ("<|", ">") } else { ("<", "|>") };
                if few {
                    text.insert_str(r.end, close);
                    text.insert_str(r.start, open);
                }
            }
            eprintln!("carets {with} {} main {main:?}{}", all.len(), if few { format!("\n{text}\n--") } else { String::new() });
            return true;
        }
        let Some(editor) = self.rendered() else { return false };
        let of: Vec<&str> = with.split(',').map(str::trim).collect();
        let n = |ix: usize| of.get(ix).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
        let word = |ix: usize| -> &'static str { of.get(ix).map_or("", |w| Box::leak(w.to_string().into_boxed_str())) };
        match what {
            "where" => {
                let e = editor.read(cx);
                eprintln!("where {:?} {:?} scroll {} keys {}", e.caret_place(), e.selection_bytes(), f32::from(self.scroll.offset().y), gpui::Focusable::focus_handle(e, cx).is_focused(window));
            }
            "sel" => eprintln!("sel {:?}", editor.read(cx).copied_text()),
            "text" => eprintln!("text<<<{}>>>", self.text(cx).unwrap_or_default()),
            "caret" => editor.update(cx, |e, cx| e.go_to_line(n(0), cx)),
            "cell" => editor.update(cx, |e, cx| {
                let (at, _) = e.cell_span(crate::live::CellAt { table: n(0), row: n(1), col: n(2) });
                e.caret_to(at, window, cx);
            }),
            "table" => editor.update(cx, |e, cx| e.table_do(word(0), crate::live::CellAt { table: n(1), row: n(2), col: n(3) }, cx)),
            "thing" => self.thing_do(word(1), &n(0).to_string(), window, cx),
            // Letters an input method is making a word of, and the word put in.
            "ime" => editor.update(cx, |e, cx| gpui::EntityInputHandler::replace_and_mark_text_in_range(e, None, with, None, window, cx)),
            "imeput" => editor.update(cx, |e, cx| gpui::EntityInputHandler::replace_text_in_range(e, None, with, window, cx)),
            _ => return false,
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn stretches_are_put_in_all_at_once() {
        let text = "See [[a]] and ![[a]] é.";
        assert_eq!(put_in(text, vec![(17..18, "bb".into()), (6..7, "bb".into())]), "See [[bb]] and ![[bb]] é.");
        // One over another, inside a letter or past the end is left out.
        assert_eq!(put_in(text, vec![(4..9, "x".into()), (6..7, "y".into()), (22..22, "z".into()), (90..91, "w".into())]), "See x and ![[a]] é.");
        assert_eq!(put_in("ab", vec![(2..9, "c".into())]), "abc");
    }
}
