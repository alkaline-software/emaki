//! A note that writes itself down (`Page::saves`): a while after the first
//! change since the last writing, as another file shows, and whenever the
//! product asks (`Pane::write_now`). A keystroke does not put it off, so typing
//! without a pause is one writing each such while and no more words than that
//! are only in the window.
//!
//! What another program wrote meanwhile is joined with what was typed here
//! (`file_core::merge`): no word of either is lost and nothing is asked. The
//! same note in two windows is one text: what is typed in one is in the other.

use super::*;

impl Pane {
    /// Whether the file is a note that writes itself down.
    pub(crate) fn writes_itself(&self) -> Option<Duration> {
        let after = crate::host().and_then(|h| h.page().saves)?;
        (self.framed.is_none() && self.untitled.is_none() && self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Markdown(_)))).then_some(after)
    }

    /// The text changed by the person's hand.
    pub(crate) fn changed_here(&mut self, cx: &mut Context<Self>) {
        let Some(after) = self.writes_itself() else { return };
        // The same note in another window has the change at once.
        let (me, path) = (cx.entity_id(), self.path.clone());
        if let Some(text) = self.editor.as_ref().map(|ed| ed.state.read(cx).text().clone()) {
            cx.defer(move |cx| {
                for pane in super::all(cx).into_iter().filter(|p| p.entity_id() != me) {
                    pane.update(cx, |p, cx| {
                        if p.framed.is_none() && p.path == path && p.editor.is_some() {
                            p.taken = Some(text.to_string());
                            cx.notify();
                        }
                    });
                }
            });
        }
        if self.write_due.is_none() {
            self.write_due = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(after).await;
                let _ = this.update(cx, |this, cx| this.write_now(cx));
            }));
        }
    }

    /// The note written now, where it has changes: as its tab is left or
    /// closed, as the window is left for another app, before the app ends. It
    /// waits for nothing and asks nothing. False where it could not be, which
    /// is said.
    pub fn write_now(&mut self, cx: &mut Context<Self>) -> bool {
        self.write_due = None;
        if self.writes_itself().is_none() || !self.dirty(cx) {
            return true;
        }
        match self.write_itself(cx) {
            Ok(()) => true,
            Err(e) => {
                cx.emit(PaneEvent::Bad(tf("{name} could not be saved: {e}", &[("name", &self.name()), ("e", &e)])));
                false
            }
        }
    }

    fn write_itself(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(ed) = self.editor.as_ref() else { return Ok(()) };
        let (mut path, mtime, state) = (ed.path.clone(), ed.mtime, ed.state.clone());
        let (saved, mut text) = (ed.saved.as_ref().map(Held::whole).unwrap_or_default(), state.read(cx).value().to_string());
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
        let on_disk = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        if on_disk.is_some() && on_disk != mtime {
            let theirs = std::fs::read(&path).ok().and_then(file_core::coding::read).map(|(_, text)| text);
            if let Some(theirs) = theirs {
                let (joined, _) = file_core::merge::merge(&saved, &text, &theirs);
                if joined != text {
                    self.taken = Some(joined.clone());
                    text = joined;
                }
            }
        }
        let (bytes, coding) = coding.write(&text);
        // Whole or not at all: a sync reads the old note or the new one.
        file_core::paths::write_atomic(&path, &bytes).map_err(|e| e.to_string())?;
        self.conflict = None;
        self.reads += 1;
        self.reading = false;
        self.put(written_view(&path, &text, coding), cx);
        let want = self.editor_want();
        if let Some(ed) = self.editor.as_mut() {
            ed.saved = Some(Held::new(text.as_str()));
            ed.mtime = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
            if let Some(want) = want.filter(|w| w.path == ed.path) {
                ed.key = want.key;
            }
        }
        self.read_base(path.clone(), cx);
        crate::ask_host(crate::Asked::Written { file: path }, cx);
        cx.emit(PaneEvent::Changed);
        cx.notify();
        Ok(())
    }

    /// A text joined with this one, or typed in another window, taken into the
    /// editor as one step of its undo, with the caret by the words it was in.
    pub(crate) fn take_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.taken.take() else { return };
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        let old = state.read(cx).value().to_string();
        if let Some((span, with)) = difference(&old, &text) {
            state.update(cx, |s, cx| s.carry_edit(span, &with, window, cx));
        }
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
        let (joined, _) = file_core::merge::merge(&saved, &mine, disk);
        (ed.saved, ed.mtime, ed.key) = (Some(Held::new(disk)), mtime, key.to_string());
        self.taken = Some(joined);
        self.take_in(window, cx);
        self.changed_here(cx);
        true
    }
}
