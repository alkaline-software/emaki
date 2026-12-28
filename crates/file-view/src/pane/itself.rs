//! A note that writes itself down (`Page::saves`): a while after the first
//! change since the last writing, as another file shows, and whenever the
//! product asks (`Pane::write_now`). A keystroke does not put it off, so typing
//! without a pause is one writing each such while and no more words than that
//! are only in the window.
//!
//! What another program wrote meanwhile is joined with what was typed here
//! (`file_core::merge`): no word of either is lost and nothing is asked. The
//! same note in two windows is one text: what is typed in one is in the other.

use super::given::From;
use super::*;

impl Pane {
    /// Whether the file is a note that writes itself down.
    pub(crate) fn writes_itself(&self) -> Option<Duration> {
        let after = crate::host().and_then(|h| h.page().saves)?;
        (self.framed.is_none() && !self.looked && self.untitled.is_none() && self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Markdown(_)))).then_some(after)
    }

    /// The text changed by the person's hand.
    pub(crate) fn changed_here(&mut self, cx: &mut Context<Self>) {
        let Some(after) = self.writes_itself() else { return };
        // The same note in another window has the change at once.
        let (me, path) = (cx.entity_id(), self.path.clone());
        let took = self.took.take();
        if let Some(text) = self.text(cx).filter(|text| took.as_ref() != Some(text)) {
            cx.defer(move |cx| {
                for pane in super::all(cx).into_iter().filter(|p| p.entity_id() != me) {
                    pane.update(cx, |p, cx| {
                        if p.framed.is_none() && p.path == path && p.text(cx).is_some_and(|had| had != text) {
                            p.let_go = false;
                            p.take(text.clone(), From::Typed, cx);
                        }
                    });
                }
            });
        }
        if self.write_due.is_none() {
            self.write_in(after, cx);
        }
    }

    fn write_in(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.write_due = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |this, cx| {
                // Letters an input method is still making a word of are not
                // written, and neither is a note whose newest words are on
                // their way here: a while on, each is.
                if this.composing(cx) || this.away() {
                    return this.write_in(after, cx);
                }
                this.write_now(cx);
            });
        }));
    }

    /// Whether an input method has letters in the making in it.
    pub(crate) fn composing(&self, cx: &App) -> bool {
        self.editor.as_ref().is_some_and(|ed| ed.state.read(cx).composing()) || self.doc_canvas.as_ref().is_some_and(|c| c.editor.read(cx).composing())
    }

    /// Whether the file has words of another device's that are not on this one
    /// yet: they are asked for, and joined when they have come.
    fn away(&self) -> bool {
        let Some(mtime) = self.editor.as_ref().map(|ed| ed.mtime) else { return false };
        let on_disk = std::fs::metadata(&self.path).ok().and_then(|m| m.modified().ok());
        if on_disk.is_none() || on_disk == mtime || crate::notes().at_hand(&self.path) {
            return false;
        }
        if let Some(host) = crate::host() {
            host.bring(&self.path);
        }
        true
    }

    /// The note written now, where it has changes: as its tab is left or
    /// closed, as the window is left for another app, before the app ends. It
    /// waits for nothing and asks nothing. False where it could not be, which
    /// is said.
    pub fn write_now(&mut self, cx: &mut Context<Self>) -> bool {
        match self.write(cx) {
            Ok(()) => true,
            Err(e) => {
                cx.emit(PaneEvent::Bad(tf("{name} could not be saved: {e}", &[("name", &self.name()), ("e", &e)])));
                false
            }
        }
    }

    /// The same, saying nothing: why it could not be, for a product that asks
    /// before it closes (`Pane::let_changes_go`). A file a person saves is let
    /// be, and `dirty` still says so.
    pub fn write(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        self.write_due = None;
        if self.writes_itself().is_none() || !self.dirty(cx) {
            return Ok(());
        }
        self.write_itself(cx)
    }

    fn write_itself(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let (Some(saved), Some(mut text)) = (self.text_saved(), self.text(cx)) else { return Ok(()) };
        // One that waits behind the file showing may have no editor yet.
        let (mut path, mtime) = match (&self.editor, &self.view) {
            (Some(ed), _) => (ed.path.clone(), ed.mtime),
            (None, Some(v)) => (v.path.clone(), v.mtime),
            _ => return Ok(()),
        };
        if !path.exists() {
            if let Some(to) = self.where_it_went(&path) {
                self.moved(to.clone(), cx);
                path = to;
            } else if path.parent().is_none_or(|dir| !dir.is_dir()) {
                // A folder another program took away is not made again to hold
                // a note that was in it.
                return Err(t("Its folder is no longer there.").into());
            }
        }
        let coding = self.view.as_ref().map(|v| v.coding).unwrap_or_default();
        if self.away() {
            return Err(t("What another device wrote in it is still on its way here.").into());
        }
        // The disk looked at, joined with and written while nothing else
        // writes it, so nothing there goes unread.
        let host = crate::host();
        let was_there = path.exists();
        let (mut there, mut said, mut joined, mut wrote) = (false, false, None, None);
        let mut turn = || {
            let on_disk = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
            // Moved while this waited: the next writing follows it.
            if was_there && on_disk.is_none() {
                return;
            }
            let mut was = saved.clone();
            if on_disk.is_some() && on_disk != mtime {
                let theirs = std::fs::read(&path).ok().and_then(file_core::coding::read).map(|(_, text)| text);
                if let Some(theirs) = theirs {
                    let base = host.as_ref().and_then(|h| h.began(&path, &saved, &theirs)).unwrap_or_else(|| saved.clone());
                    let (both, _) = file_core::merge::merge(&base, &text, &theirs);
                    there = both == theirs;
                    said = !there && *theirs != *saved;
                    if both != text {
                        joined = Some(both.clone());
                        text = both;
                    }
                    was = theirs.into();
                }
            }
            let (bytes, coding) = coding.write(&text);
            // Whole or not at all: a sync reads the old note or the new one.
            // Another window's may be there already.
            let done = if there { Ok(()) } else { file_core::paths::write_atomic(&path, &bytes).map_err(|e| e.to_string()) };
            if let (Ok(()), false, Some(host)) = (&done, there, &host) {
                host.wrote(&path, &was, on_disk, &text);
            }
            wrote = Some(done.map(|_| (coding, std::fs::metadata(&path).ok().and_then(|m| m.modified().ok()))));
        };
        match &host {
            Some(host) => host.alone(&path, &mut turn),
            None => turn(),
        }
        if let Some(joined) = joined {
            self.take(joined, From::Else, cx);
        }
        let (coding, now) = wrote.unwrap_or_else(|| Err(t("Another program is writing it.").into()))?;
        self.has_been_written(&path, &text, coding, now, cx);
        // In another window it is as the disk has it from now on as well: read
        // from the disk, what was typed there since was joined with itself.
        let (me, at, words) = (cx.entity_id(), path.clone(), text.clone());
        cx.defer(move |cx| {
            for pane in super::all(cx).into_iter().filter(|p| p.entity_id() != me) {
                pane.update(cx, |p, cx| {
                    if p.path == at && p.writes_itself().is_some() {
                        p.has_been_written(&at, &words, coding, now, cx);
                    }
                });
            }
        });
        if said {
            crate::ask_host(crate::Asked::Joined { file: path.clone() }, cx);
        }
        if !there {
            crate::ask_host(crate::Asked::Written { file: path }, cx);
        }
        cx.emit(PaneEvent::Changed);
        cx.notify();
        Ok(())
    }

    /// The file holds `text` now, by this window's writing or another's, and
    /// `at` is when it was written: a later time on it is another's.
    fn has_been_written(&mut self, path: &Path, text: &str, coding: file_core::coding::Coding, at: Option<std::time::SystemTime>, cx: &mut Context<Self>) {
        // One that waits with no editor yet has what is to come from its text.
        if self.editor.is_none() && self.text(cx).as_deref() != Some(text) {
            return;
        }
        self.conflict = None;
        self.reads += 1;
        self.reading = false;
        self.put(FileView { mtime: at, ..written_view(path, text, coding) }, cx);
        let want = self.editor_want();
        match self.editor.as_mut() {
            Some(ed) => {
                ed.saved = Some(Held::new(text));
                ed.mtime = at;
                if let Some(want) = want.filter(|w| w.path == ed.path) {
                    ed.key = want.key;
                }
            }
            // The file as it was read is the text now, and nothing is to come.
            None => self.taken = None,
        }
        self.read_base(path.to_path_buf(), cx);
        cx.notify();
    }

    /// A text joined with this one, or typed in another window, taken into the
    /// editor as one step of its undo, with the caret by the words it was in.
    pub(crate) fn take_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.taken.is_none() {
            return;
        }
        // Nothing is put among letters an input method is making a word of.
        if self.composing(cx) {
            return;
        }
        // It waits for the editor of a file not drawn yet.
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        let Some(given::Taken { base, text, from }) = self.taken.take() else { return };
        self.took = Some(text.clone());
        let (old, as_it_was) = (state.read(cx).value().to_string(), base.is(state.read(cx).text()));
        let text = if as_it_was { text } else { file_core::merge::merge(&base, &old, &text).0 };
        match from {
            From::Typed => {
                if let Some((span, with)) = difference(&old, &text) {
                    state.update(cx, |s, cx| s.carry_edit(span, &with, window, cx));
                }
            }
            From::Made => self.change_by_words(&text, window, cx),
            From::Else => {
                self.foreign_due = true;
                self.change_by_words(&text, window, cx);
            }
        }
    }

    /// The editor's text made into another, one step of its undo, each change
    /// where it is: the caret and what is selected stay by their words.
    pub(super) fn change_by_words(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        state.update(cx, |s, cx| {
            let edits = file_core::merge::edits(&s.value(), text);
            if edits.is_empty() {
                return;
            }
            let (chosen, back) = (s.selected_range(), s.is_selection_reversed());
            let end = file_core::merge::carried(chosen.end, &edits);
            let start = if chosen.is_empty() { end } else { file_core::merge::carried(chosen.start + 1, &edits).saturating_sub(1).min(end) };
            s.begin_undo_group();
            for (span, with) in edits.iter().rev() {
                let at = s.cursor();
                s.replace_bytes(span.clone(), with, at, window, cx);
            }
            s.set_selected_range_with_direction(start..end, back, cx);
            s.end_undo_group();
        });
    }

    /// The disk has another text than the one the changes here were made to:
    /// the two joined, where the note writes itself down. Whether it did.
    pub(super) fn join_disk(&mut self, disk: &str, mtime: Option<std::time::SystemTime>, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.writes_itself().is_none() {
            return false;
        }
        let Some(ed) = self.editor.as_mut() else { return false };
        let saved = ed.saved.as_ref().map(Held::whole).unwrap_or_default();
        let mine = ed.state.read(cx).value().to_string();
        let base = crate::host().and_then(|h| h.began(&self.path, &saved, disk));
        let (joined, _) = file_core::merge::merge(base.as_deref().unwrap_or(&saved), &mine, disk);
        if joined != disk && *disk != *saved {
            crate::ask_host(crate::Asked::Joined { file: self.path.clone() }, cx);
        }
        (ed.saved, ed.mtime, ed.key) = (Some(Held::new(disk)), mtime, key.to_string());
        self.take(joined, From::Else, cx);
        self.take_in(window, cx);
        self.changed_here(cx);
        true
    }
}
