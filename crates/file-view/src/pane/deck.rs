//! A PowerPoint deck in the pane: the file read off the main thread and
//! given a pane of its own to be written in (`deck.rs`), as a Word
//! document is.

use super::*;
use crate::deck::{DeckEvent, DeckPane, Opened};
use crate::written::{made, Office};

/// The pane's deck, and one read that is yet to be given a pane, which is
/// made with the window at hand (`Pane::sync`).
#[derive(Default)]
pub(crate) struct DeckHere {
    pub(crate) pane: Option<Office<DeckPane>>,
    due: Option<(PathBuf, Option<Opened>)>,
}

impl Pane {
    /// The deck, while it is what the pane shows.
    pub(crate) fn deck(&self) -> Option<&Office<DeckPane>> {
        self.deck.pane.as_ref().filter(|_| self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Deck)))
    }

    /// A new deck with no file yet.
    pub(crate) fn new_deck(&mut self, path: &Path) {
        self.deck = DeckHere { pane: None, due: Some((path.to_path_buf(), None)) };
    }

    /// One showing already stays, with what was written in it; when the
    /// file has changed on the disk and nothing here is unsaved, it is read
    /// again.
    pub(crate) fn show_deck(&mut self, path: &Path, cx: &mut Context<Self>) {
        let on_disk = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
        match self.deck.pane.as_ref().map(|d| d.read(cx)).filter(|d| d.path == path).map(|d| (d.dirty(), d.mtime)) {
            Some((dirty, mtime)) if dirty || mtime == on_disk => return,
            Some(_) => {}
            None => self.deck = DeckHere::default(),
        }
        let (path, copy) = (path.to_path_buf(), self.draft.as_ref().and_then(Draft::copy));
        cx.spawn(async move |this, cx| {
            let from = path.clone();
            let (got, lost) = cx.background_executor().spawn(async move { drafted(copy, &from, crate::deck::read) }).await;
            let _ = this.update(cx, |this, cx| {
                this.lost(&path, lost, cx);
                if !this.view.as_ref().is_some_and(|v| v.path == path) {
                    return;
                }
                match got {
                    Ok(opened) => this.deck.due = Some((path, Some(opened))),
                    Err(why) => {
                        this.deck = DeckHere::default();
                        if let Some(v) = this.view.as_mut() {
                            v.body = FileBody::None(tf("{app} cannot show this file: {why}.", &[("app", &crate::app()), ("why", &why)]));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The deck read put in its pane, and the pane told its room.
    pub(crate) fn sync_deck(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((path, opened)) = self.deck.due.take() {
            match (self.deck.pane.clone().filter(|d| d.read(cx).path == path), opened) {
                (Some(pane), Some(opened)) => pane.update(cx, |d, cx| d.reload(opened, cx)),
                (_, opened) => {
                    let Some(pane) = made(|| cx.new(|cx| DeckPane::new(&path, opened, window, cx))) else { return };
                    cx.subscribe(&pane, |_, _, said: &DeckEvent, cx| {
                        match said {
                            DeckEvent::Done(words) => cx.emit(PaneEvent::Done(words.clone())),
                            DeckEvent::Said(words) => cx.emit(PaneEvent::Bad(words.clone())),
                            DeckEvent::Menu(at, items) => cx.emit(PaneEvent::Menu(*at, items.clone())),
                            DeckEvent::Dirty => cx.emit(PaneEvent::Changed),
                        }
                        cx.notify();
                    })
                    .detach();
                    cx.observe(&pane, |_, _, cx| cx.notify()).detach();
                    if let Some(draft) = self.draft.take() {
                        pane.update(cx, |d, cx| d.restored(draft.base, matches!(draft.text, Typed::Copy(_, false)), cx));
                    }
                    self.deck.pane = Some(pane);
                    self.focus_due = true;
                }
            }
        }
        let room = self.room;
        if let Some(deck) = self.deck() {
            deck.update(cx, |d, _| d.room = room);
        }
    }

    /// The deck is written to its file. Whether it was.
    pub(crate) fn save_deck(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(deck) = self.deck().cloned() else { return false };
        let (path, mtime) = (deck.read(cx).path.clone(), deck.read(cx).mtime);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let on_disk = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        // A save still being written may have changed it already.
        if on_disk != mtime && self.conflict != Some(on_disk) && !deck.read(cx).saving() {
            self.conflict = Some(on_disk);
            cx.emit(PaneEvent::Bad(tf("{name} changed on disk since it was opened. Save again to write over it.", &[("name", &name)])));
            cx.notify();
            return false;
        }
        self.conflict = None;
        let to_the_end = std::mem::take(&mut self.closing);
        let saved = deck.update(cx, |d, cx| d.save(to_the_end, cx));
        if let Err(why) = &saved {
            cx.emit(PaneEvent::Bad(tf("{name} could not be saved: {e}", &[("name", &name), ("e", why)])));
        }
        cx.notify();
        saved.is_ok()
    }
}
