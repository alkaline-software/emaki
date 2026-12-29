//! The spelling and grammar of a file of prose, in both its editors:
//! markdown, Quarto, LaTeX, Typst and plain text. The check and its words
//! are `proof.rs`'s; here is what of a file is prose, and its marks put
//! under the words as they are written and as they read.
//!
//! A file is read by the same analysis its rendered editor draws it by
//! (`live::prose`), so what that knows as code, a formula, a command or a
//! mark is not checked, whichever way the file shows. A file of code is
//! not checked at all.

use std::ops::Range;
use std::path::Path;

use gpui::*;
use gpui_component::input::EditorState;
use file_core::check::{self, Issue, Kind};
use file_core::tongue::{self, Told};

use crate::live;
use crate::menu::MenuDo;
use crate::pane::{dialect_of, Held, Pane, PaneEvent};
use crate::parts::spell::{Speller, Spells};
use crate::proof::{self, Block, Marked, CHECK_AFTER, CHECK_WORD_AFTER};

/// Past this many bytes a file is not checked.
const CHECK_MOST: usize = 2_000_000;

/// What the words of a file are marked up in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Written {
    /// Nothing: its lines are its words.
    Plain,
    Markdown,
    Of(live::Dialect),
}

/// How a file of prose is written, by its extension; none for any other.
pub(crate) fn is_checked(path: &Path) -> bool {
    written(path).is_some()
}

fn written(path: &Path) -> Option<Written> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "md" | "markdown" | "mdown" | "mkd" | "qmd" | "rmd" => Some(Written::Markdown),
        "txt" | "text" => Some(Written::Plain),
        "tex" | "typ" => dialect_of(path).map(Written::Of),
        _ => None,
    }
}

/// A file's text with all that is not prose blanked, and its blocks, each
/// with where it begins. A block's lines are one text in it: a line that
/// ends in a comma goes on in the next, which begins with no capital.
///
/// Where `language` is to be told, each is in the one it was found to be in, and
/// what the whole was is given too. One in a language there is no check for is
/// blank.
fn blocks(text: &str, how: Written, language: &'static str) -> (String, Vec<(usize, Block)>, Option<Told>) {
    let (mask, mut all) = parts(text, how, language);
    if !proof::is_auto(language) {
        return (mask, all, None);
    }
    let masks: Vec<&str> = all.iter().map(|(_, b)| b.mask()).collect();
    let (told, each) = tongue::tell(&masks, proof::here(), crate::sys::tongue_of);
    for ((_, b), language) in all.iter_mut().zip(each) {
        match language {
            Some(language) => b.language = language,
            None => b.blank(0..b.text.len()),
        }
    }
    (mask, all, Some(told))
}

fn parts(text: &str, how: Written, language: &'static str) -> (String, Vec<(usize, Block)>) {
    let on = |s: &str| s.replace('\n', " ");
    let analysis = match how {
        Written::Plain => {
            let mut out = Vec::new();
            let mut at = 0;
            for part in text.split("\n\n") {
                // A long one in pieces, so a word written in it has its own
                // read again and no more.
                let mut head = true;
                for (r, whole) in check::pieces(part) {
                    let words = on(&part[r.clone()]);
                    let mut block = Block::masked(words.clone(), words, language, true);
                    block.head = head;
                    out.push((at + r.start, block));
                    head = whole;
                }
                at += part.len() + 2;
            }
            return (text.to_string(), out);
        }
        Written::Markdown => live::analyze_with(text, true),
        Written::Of(dialect) => live::analyze_dialect(text, dialect),
    };
    let (mut mask, runs) = live::prose(text, &analysis);
    if how == Written::Markdown {
        for r in attributes(text) {
            proof::blank(&mut mask, r);
        }
    }
    let out = runs
        .into_iter()
        .filter_map(|run| {
            let r = run.start..run.start + run.text.len();
            Some((run.start, Block::masked(on(text.get(r.clone())?), on(mask.get(r)?), language, run.sentences)))
        })
        .collect();
    (mask, out)
}

/// What Pandoc and Quarto write in braces, which markdown takes for words: a
/// heading's or a span's attributes (`{#sec-one .wide}`), a shortcode
/// (`{{< video … >}}`), and a fenced div's line whole.
fn attributes(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with(":::") {
            out.push(at..at + line.len());
        } else {
            let mut from = 0;
            while let Some(open) = line[from..].find('{').map(|i| i + from) {
                let own = line[open + 1..].starts_with(['.', '#', '{', '=', '-']);
                let Some(close) = line[open..].find('}').map(|i| i + open) else { break };
                let end = close + line[close..].bytes().take_while(|b| *b == b'}').count();
                if own || line[open..close].contains('=') {
                    out.push(at + open..at + end);
                }
                from = end;
            }
        }
        at += line.len();
    }
    out
}

impl Pane {
    /// How the file in the editor is written, where it is checked.
    fn checking(&self, cx: &App) -> Option<(Written, &'static str)> {
        let how = self.editor.as_ref().filter(|ed| ed.saved.is_some()).and_then(|ed| written(&ed.path))?;
        Some((how, self.speaks(cx)?))
    }

    /// The language the file is checked in as asked: its own choice before the
    /// setting's. None where nothing is checked.
    pub(crate) fn speaks(&self, cx: &App) -> Option<&'static str> {
        proof::language(cx).map(|own| self.tongue.unwrap_or(own))
    }

    /// What it was told to be in, where that is to be told.
    pub(crate) fn told(&self) -> Option<&Told> {
        self.editor.as_ref()?.told.as_ref()
    }

    /// This file is in that language, whatever others are.
    pub(crate) fn speak(&mut self, language: &'static str, cx: &mut Context<Self>) {
        self.tongue = Some(language);
        if let Some(ed) = &mut self.editor {
            (ed.told, ed.check_rev) = (None, 0);
        }
        cx.notify();
    }

    /// Whether what is written here is English, for the capital of a lone "i".
    pub(crate) fn writes_english(&self) -> bool {
        let own = self.tongue.unwrap_or_else(|| check::choice(self.cfg.writing.as_deref().unwrap_or(check::AUTO.0)));
        if !proof::is_auto(own) {
            return check::is_english(own);
        }
        // Until the text says, the person's own language does.
        self.told().map_or_else(|| proof::here().languages.first().is_none_or(|l| check::is_english(l)), |t| t.check.is_some_and(check::is_english))
    }

    /// One change of the file's text by the person's hand: the marks
    /// move with the words until the text is checked again.
    pub(crate) fn writing_changed(&mut self, state: &Entity<EditorState>, cx: &mut Context<Self>) {
        let checking = self.checking(cx).is_some();
        let Some(ed) = self.editor.as_mut().filter(|ed| ed.state == *state) else { return };
        if ed.issues_for.is(state.read(cx).text()) {
            return;
        }
        if !checking || state.read(cx).text().len() > CHECK_MOST {
            return self.check_soon(cx);
        }
        let new = Held::of(state.read(cx).text());
        ed.issues = check::carry(&ed.issues_for, &new, &ed.issues);
        ed.issues_for = new;
        ed.check_at_caret = false;
        self.mark_writing(cx);
        self.check_soon(cx);
    }

    /// A capital given at the keystroke in a note as it is written, as it is
    /// given in it as it reads.
    pub(crate) fn raw_capital(&mut self, state: &Entity<EditorState>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.by_raw() || !crate::page().capitals || !self.doc_writable() || self.path.extension().is_some_and(|e| e == "tex" || e == "typ") {
            return;
        }
        let Some(ed) = self.editor.as_ref().filter(|ed| ed.state == *state) else { return };
        let was = ed.issues_for.whole();
        let (now, caret) = {
            let s = state.read(cx);
            if !s.selected_range().is_empty() || s.composing() {
                return;
            }
            (s.text().to_string(), s.selected_range().start)
        };
        let english = self.writes_english();
        let mut typed = self.capitals;
        let fix = typed.after(&was, &now, caret, english, |at| {
            let a = crate::live::analyze_with(&now, true);
            let line = now[..at].matches('\n').count();
            !a.lines.get(line).is_some_and(|l| l.is_code())
        });
        self.capitals = typed;
        if let Some((range, with)) = fix {
            let after = caret + with.len() - range.len();
            state.update(cx, |s, cx| s.replace_bytes(range, &with, after, window, cx));
            self.capitals = Default::default();
        }
    }

    /// The file's text was set from outside a keystroke (formatted at a
    /// save, a draft back), so what was marked was another text's; or a word
    /// was taught in some tab, or the settings changed. Run at every draw.
    pub(crate) fn writing_sync(&mut self, cx: &mut Context<Self>) {
        let checking = self.checking(cx).is_some();
        let rev = proof::rev(cx);
        let Some(ed) = self.editor.as_mut() else { return };
        // Compared where it stands, as this runs at every draw: a copy of
        // the file here was two, at each frame of a scroll.
        let same = ed.issues_for.is(ed.state.read(cx).text());
        if same && (ed.check_rev == rev || !checking && ed.issues.is_empty()) {
            return;
        }
        if !same {
            // This text has no marks until its check answers.
            ed.issues.clear();
            ed.issues_for = Held::unread(ed.state.read(cx).text());
        }
        self.check_soon(cx);
    }

    /// Checks the file's text once the typing has paused, off the main
    /// thread. The word being typed is marked a little later than the rest.
    pub(crate) fn check_soon(&mut self, cx: &mut Context<Self>) {
        let checking = self.checking(cx);
        let rev = proof::rev(cx);
        let Some(ed) = self.editor.as_mut() else { return };
        ed.check_serial += 1;
        // The one before reads no more.
        ed.check = None;
        ed.check_rev = rev;
        let serial = ed.check_serial;
        let state = ed.state.clone();
        let rope = state.read(cx).text().clone();
        let Some((how, language)) = checking.filter(|_| rope.len() <= CHECK_MOST && !rope.chunks().all(|c| c.trim().is_empty())) else {
            // Nothing in it is marked, and nothing was copied to know it.
            let had = !ed.issues.is_empty() || ed.spell_marks.is_some();
            ed.issues.clear();
            ed.issues_for = Held::unread(&rope);
            if had {
                self.mark_writing(cx);
            }
            return;
        };
        let held = Held::of(&rope);
        let text = held.whole();
        let check = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CHECK_AFTER).await;
            let same = |this: &Self| this.editor.as_ref().is_some_and(|ed| ed.state == state && ed.check_serial == serial);
            if !this.read_with(cx, |this, _| same(this)).unwrap_or(false) {
                return;
            }
            let own = text.clone();
            let (mask, blocks, told) = cx.background_spawn(async move { blocks(&own, how, language) }).await;
            let fresh = cx.update(|cx| blocks.iter().filter(|(_, b)| !b.is_blank() && proof::known(b.key(), cx).is_none()).map(|(_, b)| b.clone()).collect::<Vec<_>>());
            if !fresh.is_empty() {
                proof::read(fresh, cx).await;
            }
            let shown = this.update(cx, |this, cx| {
                if !same(this) {
                    return false;
                }
                let found: Vec<Issue> = blocks
                    .iter()
                    .filter_map(|(at, b)| Some((at, b, proof::known(b.key(), cx)?)))
                    .flat_map(|(at, b, found)| found.iter().filter(|i| !proof::is_let_be(0, &b.text, i, cx)).map(|i| Issue { range: i.range.start + at..i.range.end + at, ..i.clone() }).collect::<Vec<_>>())
                    .collect();
                let kept = proof::keep(&mask, found, cx);
                let rev = proof::rev(cx);
                if let Some(ed) = this.editor.as_mut() {
                    ed.issues = kept;
                    ed.issues_for = held;
                    ed.check_rev = rev;
                    ed.spoken = blocks.iter().map(|(at, b)| (*at, (!b.is_blank()).then_some(b.language))).collect();
                    // The foot says what it is in.
                    if told.is_some() && ed.told != told {
                        ed.told = told;
                        cx.notify();
                    }
                }
                this.mark_writing(cx);
                true
            });
            if !shown.unwrap_or(false) {
                return;
            }
            cx.background_executor().timer(CHECK_WORD_AFTER).await;
            let _ = this.update(cx, |this, cx| {
                if same(this) {
                    if let Some(ed) = this.editor.as_mut() {
                        ed.check_at_caret = true;
                    }
                    this.mark_writing(cx);
                }
            });
        });
        if let Some(ed) = self.editor.as_mut() {
            ed.check = Some(check);
        }
    }

    /// The marks: a wavy underline, red for a
    /// spelling and blue for the grammar, with nothing on hover, and the
    /// corrections on the right click. They are the editor's decorations,
    /// not its diagnostics: a diagnostic brought up a card at the pointer
    /// that said Harper's words, went as the pointer moved to it, and
    /// narrowed the editor while it was up. They are set again from the
    /// issues at every change, since the editor keeps them as bytes of
    /// the text they were set on. The rendered editor draws the same ones.
    pub(crate) fn mark_writing(&mut self, cx: &mut Context<Self>) {
        let rendered = self.rendered();
        let Some(ed) = self.editor.as_mut() else { return };
        let shown: Vec<Issue> = if ed.issues_for.is(ed.state.read(cx).text()) {
            let caret = rendered.as_ref().map_or_else(|| ed.state.read(cx).cursor(), |e| crate::sublime::own_range(&ed.issues_for, &e.read(cx).selection_bytes()).end);
            ed.issues.iter().filter(|i| proof::shows(i) && (i.kind == Kind::Grammar || ed.check_at_caret || i.range.end != caret)).cloned().collect()
        } else {
            Vec::new()
        };
        // None on what an input method is composing: pinyin is no word yet.
        let composing = ed.state.read(cx).composing_range().filter(|_| rendered.is_none());
        let shown: Vec<Issue> = shown.into_iter().filter(|i| composing.as_ref().is_none_or(|c| i.range.end <= c.start || c.end <= i.range.start)).collect();
        let marks: Vec<_> = shown.iter().map(|i| proof::decoration(i, cx)).collect();
        match &ed.spell_marks {
            Some(set) => set.set(marks, cx),
            None if marks.is_empty() => {}
            None => ed.spell_marks = Some(ed.state.update(cx, |s, cx| s.create_decorations_collection(marks, cx))),
        }
        if let Some(editor) = rendered {
            let same = editor.read(cx).text() == *file_core::coding::plain_ends(&ed.issues_for);
            // Asked once of the whole text, not once a mark.
            let shown: Vec<Issue> = match ed.issues_for.contains('\r') {
                true => shown.into_iter().map(|i| Issue { range: crate::sublime::plain_range(&ed.issues_for, &i.range), ..i }).collect(),
                false => shown,
            };
            editor.update(cx, |e, cx| e.set_issues(if same { shown } else { Vec::new() }, cx));
            self.mark_pieces(cx);
        }
    }

    /// The mark at a byte of the file's text, as its menu needs it.
    fn marked(&self, byte: usize, cx: &App) -> Option<Marked> {
        let (_, asked) = self.checking(cx)?;
        let ed = self.editor.as_ref().filter(|ed| ed.issues_for.is(ed.state.read(cx).text()))?;
        let issue = ed.issues.iter().find(|i| proof::shows(i) && i.range.start <= byte && byte <= i.range.end)?;
        let own = ed.spoken.iter().take_while(|(at, _)| *at <= issue.range.start).last().and_then(|(_, l)| *l);
        let language = own.or_else(|| ed.told.as_ref()?.check).unwrap_or(if proof::is_auto(asked) { "en-US" } else { asked });
        Some(Marked { words: ed.issues_for.get(issue.range.clone())?.to_string(), issue: issue.clone(), language })
    }

    /// What could stand in place of the marked words under a point of
    /// the editor, as its menu's first choices.
    pub(crate) fn corrections(&self, at: Point<Pixels>, cx: &App) -> Vec<(&'static str, MenuDo)> {
        let Some(byte) = self.editor.as_ref().map(|ed| ed.state.read(cx).offset_at(at)) else { return Vec::new() };
        self.corrections_at(byte, cx)
    }

    pub(crate) fn corrections_at(&self, byte: usize, cx: &App) -> Vec<(&'static str, MenuDo)> {
        self.marked(byte, cx).map(|m| m.items()).unwrap_or_default()
    }

    /// A correction chosen from the menu goes where the marked words
    /// were, as one step for undo.
    pub(crate) fn fix(&mut self, range: Range<usize>, with: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(deck) = self.deck().cloned() {
            return deck.update(cx, |d, cx| d.fix(&with, window, cx));
        }
        let rendered = self.rendered();
        let Some(ed) = self.editor.as_ref() else { return };
        if !ed.issues_for.is(ed.state.read(cx).text()) || ed.issues_for.get(range.clone()).is_none() {
            return;
        }
        if let Some(editor) = rendered {
            let range = crate::sublime::plain_range(&ed.issues_for, &range);
            return editor.update(cx, |e, cx| {
                e.fix_issue(range, &with, cx);
                window.focus(&e.focus_handle(cx), cx);
            });
        }
        let caret = range.start + with.len();
        ed.state.update(cx, |s, cx| {
            s.replace_bytes(range, &with, caret, window, cx);
            s.focus(window, cx);
        });
    }

    /// A word taught or ignored: every tab's marks follow at its next draw
    /// (`proof::rev`). What went wrong keeping it is said.
    pub(crate) fn word_kept(&mut self, kept: std::io::Result<()>, cx: &mut Context<Self>) {
        if let Err(e) = kept {
            cx.emit(PaneEvent::Bad(proof::unkept(e)));
        }
        cx.notify();
    }
}

impl Pane {
    /// F7, for whatever shows: what is misspelled gone through from the caret.
    pub(crate) fn check_spelling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reads() {
            return;
        }
        if let Some(word) = self.word_here() {
            word.update(cx, |w, cx| w.spell_turn(window, cx));
        } else if let Some(grid) = self.grid().cloned() {
            grid.update(cx, |g, cx| g.spell_turn(window, cx));
        } else if let Some(deck) = self.deck().cloned() {
            deck.update(cx, |d, cx| d.spell_turn(window, cx));
        } else if self.editor.as_ref().is_some_and(|ed| ed.saved.is_some() && written(&ed.path).is_some() && ed.state.read(cx).text().len() <= CHECK_MOST) {
            self.spell_turn(window, cx);
        }
    }
}

/// A file of prose, in the editor it shows in: a place is where its paragraph begins.
impl Spells for Pane {
    type At = usize;

    fn speller(&mut self) -> &mut Speller<usize> {
        &mut self.spell
    }

    fn spell_blocks(&mut self, own: &'static str, cx: &mut Context<Self>) -> Vec<(usize, Block)> {
        let Some(ed) = self.editor.as_ref() else { return Vec::new() };
        let Some(how) = written(&ed.path) else { return Vec::new() };
        blocks(&Held::of(ed.state.read(cx).text()).whole(), how, self.tongue.unwrap_or(own)).1
    }

    fn spell_from(&self, blocks: &[(usize, Block)], _: &Window, cx: &App) -> (usize, usize) {
        let Some(ed) = self.editor.as_ref() else { return (0, 0) };
        let at = match self.rendered() {
            Some(e) => crate::sublime::own_range(&Held::of(ed.state.read(cx).text()), &e.read(cx).selection_bytes()).start,
            None => ed.state.read(cx).selected_range().start,
        };
        let n = blocks.iter().position(|(from, b)| from + b.text.len() >= at).unwrap_or(0);
        (n, blocks.get(n).map_or(0, |(from, _)| at.saturating_sub(*from)))
    }

    fn spell_go(&mut self, at: &usize, words: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        let words = at + words.start..at + words.end;
        let rendered = self.rendered();
        let Some(ed) = self.editor.as_ref() else { return };
        match rendered {
            Some(e) => {
                let words = crate::sublime::plain_range(&Held::of(ed.state.read(cx).text()), &words);
                e.update(cx, |e, cx| e.set_selection_bytes(words, cx));
            }
            None => ed.state.update(cx, |s, cx| s.set_selected_range(words, cx)),
        }
        cx.notify();
    }

    fn spell_spot(&mut self, _: &Window, cx: &App) -> Option<Bounds<Pixels>> {
        if let Some(e) = self.rendered() {
            return e.read(cx).caret_bounds();
        }
        let s = self.editor.as_ref()?.state.read(cx);
        s.range_to_bounds(&s.selected_range())
    }

    fn spell_change(&mut self, these: Vec<(usize, Marked)>, with: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let rendered = self.rendered();
        let Some(ed) = self.editor.as_ref() else { return false };
        let held = Held::of(ed.state.read(cx).text());
        let mut places: Vec<Range<usize>> = these.iter().map(|(at, m)| (at + m.issue.range.start..at + m.issue.range.end, &m.words)).filter(|(r, words)| held.get(r.clone()).as_deref() == Some(words.as_str())).map(|(r, _)| r).collect();
        places.sort_by_key(|r| r.start);
        let (Some(first), Some(last)) = (places.first().cloned(), places.last().cloned()) else { return false };
        // All that lies between the first and the last goes in as one change, which is one step to undo.
        let mut new = String::new();
        let mut from = first.start;
        for r in &places {
            new.push_str(&held.get(from..r.start).unwrap_or_default());
            new.push_str(with);
            from = r.end;
        }
        let whole = first.start..last.end;
        if let Some(e) = rendered {
            let whole = crate::sublime::plain_range(&held, &whole);
            let new = file_core::coding::plain_ends(&new).into_owned();
            e.update(cx, |e, cx| e.fix_issue(whole, &new, cx));
            return true;
        }
        let caret = whole.start + new.len();
        ed.state.update(cx, |s, cx| s.replace_bytes(whole, &new, caret, window, cx));
        true
    }

    fn spell_say(&mut self, words: String, wrong: bool, cx: &mut Context<Self>) {
        cx.emit(if wrong { PaneEvent::Bad(words) } else { PaneEvent::Done(words) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Not the toolkit's own of the name.
    use core::prelude::v1::test;

    /// The words marked in a file of this name.
    fn marked(name: &str, text: &str) -> Vec<String> {
        let (mask, blocks, _) = blocks(text, written(Path::new(name)).unwrap(), "en-US");
        let mut found = Vec::new();
        for (at, b) in blocks {
            found.extend(b.read_now().into_iter().map(|i| Issue { range: i.range.start + at..i.range.end + at, ..i }));
        }
        check::keep(&mask, found, &Default::default(), &Default::default()).iter().filter(|i| proof::shows(i)).map(|i| text[i.range.clone()].to_string()).collect()
    }

    #[test]
    fn a_line_that_goes_on_is_no_mistake() {
        assert_eq!(marked("a.md", "This sentense has $x_i$ in it.\n"), ["sentense"]);
        assert_eq!(marked("a.md", "This has a mistake,\nover two lines, and so\nit goes.\n"), Vec::<String>::new());
    }

    #[test]
    fn code_is_checked_in_no_kind_of_file() {
        let md = "---\ntitle: A tset\n---\n\n# Notes on skipy {#sec-notse .wdie}\n\nCall `lodd_data` and `qeury`, then readd.\n\n```r\nplto(mtcras)\n```\n\n~~~\nanohter blokc\n~~~\n\n    indnted code\n\n::: {.callout-ntoe}\nIt is fien.\n:::\n\n{{< vidoe clip.mp4 >}}\n\n<!-- a coment -->\n\n$$\nalhpa\n$$\n";
        assert_eq!(marked("a.qmd", md), ["skipy", "readd", "fien"]);
        let tex = "\\documentclass{artcle}\n\\usepackage{hyperrfe}\n\\begin{document}\n\\section{A tset}\nWe use \\texttt{nmupy} and \\verb|skipy| or \\lstinline{nmupy} to laod it \\cite{smtih2020}.\n\n\\begin{verbatim}\nanohter blokc\n\\end{verbatim}\n\n\\begin{lstlisting}[language=Python]\nimprot this\n\\end{lstlisting}\n\n$\\alhpa$ is fien.\n\\end{document}\n";
        assert_eq!(marked("a.tex", tex), ["tset", "laod", "fien"]);
        let lines = "\\begin{document}\n\\section{Introducton}\nThis sentense has a mistake, and \\texttt{numpy_arrray} has none.\nCall \\verb|sckit_lern| or \\lstinline{pandsa} here. See \\cite{smth2020} and $x_{idx} = \\alpha$.\n\\end{document}\n";
        assert_eq!(marked("a.tex", lines), ["Introducton", "sentense"]);
        let typ = "#import \"tmeplate.typ\": conf\n#set text(fnot: \"Arail\")\n\n= A tset\n\nWe use `nmupy` and #raw(\"skipy\") to laod it @smtih2020.\n\n```python\nimprot this\n```\n\n// a coment\nIt is fien.\n";
        assert_eq!(marked("a.typ", typ), ["tset", "laod", "fien"]);
        assert_eq!(marked("a.txt", "We laod `skipy` here.\n\n```\nanohter blokc\n```\n\nIt is fien."), ["laod", "fien"]);
        for code in ["a.py", "a.R", "a.json", "a.csv", "a.html", "a.bib"] {
            assert_eq!(written(Path::new(code)), None, "{code}");
        }
    }
}
