//! A table in the pane: its grid is a view of its own (`sheet.rs`), and the
//! text of a comma- or tab-separated file goes between it and the code
//! editor as the file is turned from one way to the other.

use super::*;
use crate::sheet::{Read, SheetEvent, SheetPane};
use crate::written::{made, Office};

/// A table as it was read, taken by the grid that shows it.
pub(crate) type GridRead = Arc<std::sync::Mutex<Option<Read>>>;

impl Pane {
    /// The grid showing.
    pub(crate) fn grid(&self) -> Option<&Office<SheetPane>> {
        self.sheet.as_ref().filter(|_| !self.raw && self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Grid(_))))
    }

    /// What was read given to the grid, which is made for a file's first
    /// reading. One with changes in it keeps them, whatever the disk has.
    pub(crate) fn grid_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(FileBody::Grid(read)) = self.view.as_ref().map(|v| &v.body) else {
            if !matches!(self.view.as_ref().map(|v| &v.body), Some(FileBody::Reading)) {
                self.sheet = None;
            }
            return;
        };
        let read = read.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(read) = read {
            let path = self.path.clone();
            match self.sheet.clone().filter(|s| s.read(cx).path == path) {
                Some(sheet) if sheet.read(cx).dirty(cx) => {}
                Some(sheet) => sheet.update(cx, |s, cx| s.reload(read, cx)),
                None => {
                    let Some(sheet) = made(|| cx.new(|cx| SheetPane::new(&path, read, window, cx))) else { return };
                    cx.subscribe(&sheet, |_, _, said: &SheetEvent, cx| match said {
                        SheetEvent::Said(words) if !words.is_empty() => cx.emit(PaneEvent::Bad(words.clone())),
                        SheetEvent::Done(words) => cx.emit(PaneEvent::Done(words.clone())),
                        SheetEvent::SaveAs => cx.emit(PaneEvent::SaveAs),
                        _ => cx.emit(PaneEvent::Changed),
                    })
                    .detach();
                    cx.observe(&sheet, |_, _, cx| cx.notify()).detach();
                    sheet.update(cx, |s, cx| s.say_cut(cx));
                    if self.secret {
                        sheet.update(cx, |s, cx| s.asks_nobody(cx));
                    }
                    // What was typed and not saved is back.
                    if !self.raw {
                        if let Some(draft) = self.draft.take() {
                            sheet.update(cx, |s, cx| match &draft.text {
                                Typed::Copy(_, whole) => s.restored(draft.base, *whole, cx),
                                text => {
                                    s.retext(&text.to_string(), cx);
                                    s.mtime = draft.base;
                                }
                            });
                        }
                    }
                    self.sheet = Some(sheet);
                    self.focus_due = true;
                }
            }
        }
        let covered = self.covered || !self.shown || self.raw;
        if let Some(sheet) = &self.sheet {
            if sheet.read(cx).covered != covered {
                sheet.update(cx, |s, _| s.covered = covered);
            }
        }
        // As it is written, with what the grid changed in it.
        if let (Some(text), Some(ed)) = (self.grid_text.take_if(|_| self.raw && self.editor.is_some()), self.editor.as_mut()) {
            let state = ed.state.clone();
            let old = state.read(cx).value().to_string();
            if let Some((span, with)) = difference(&old, &text) {
                let caret = span.start;
                state.update(cx, |s, cx| s.replace_bytes(span, &with, caret, window, cx));
            }
        }
    }

    /// Turned to the text, or back to the grid.
    pub(crate) fn grid_turn(&mut self, raw: bool, cx: &mut Context<Self>) {
        let Some(sheet) = self.sheet.clone() else { return };
        if raw {
            sheet.update(cx, |s, cx| s.finish(cx));
            self.grid_text = sheet.read(cx).text();
        } else if let Some(ed) = self.editor.as_ref().filter(|ed| ed.saved.is_some()) {
            let (text, dirty) = (ed.state.read(cx).value().to_string(), ed.dirty(cx));
            sheet.update(cx, |s, cx| {
                s.retext(&text, cx);
                if !dirty {
                    s.settle(cx);
                }
            });
        }
    }

    /// The grid is written to its file. Whether it was.
    pub(crate) fn save_grid(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(sheet) = self.sheet.clone() else { return false };
        let (path, mtime) = (sheet.read(cx).path.clone(), sheet.read(cx).mtime);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let on_disk = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        if on_disk != mtime && self.conflict != Some(on_disk) {
            self.conflict = Some(on_disk);
            cx.emit(PaneEvent::Bad(tf("{name} changed on disk since it was opened. Save again to write over it.", &[("name", &name)])));
            cx.notify();
            return false;
        }
        self.conflict = None;
        let saved = sheet.update(cx, |s, cx| s.save(cx));
        match &saved {
            Ok(()) => self.grid_saved(&path, cx),
            // It has asked where to be saved instead.
            Err(why) if why.is_empty() => {}
            Err(why) => cx.emit(PaneEvent::Bad(tf("{name} could not be saved: {e}", &[("name", &name), ("e", why)]))),
        }
        cx.notify();
        saved.is_ok()
    }

    /// What the disk has now is what the grid has.
    pub(crate) fn grid_saved(&mut self, path: &Path, cx: &mut Context<Self>) {
        let text = self.sheet.as_ref().and_then(|s| s.read(cx).text()).filter(|t| t.len() <= PREVIEW_BYTES);
        let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
        // A file read again by its time alone would be read for nothing.
        if let Some(v) = self.view.as_mut() {
            v.mtime = mtime;
            v.source = text.clone().filter(|_| v.source.is_some());
        }
        if let Some(ed) = self.editor.as_mut() {
            (ed.saved, ed.mtime) = (text.map(Held::new), mtime);
        }
        cx.emit(PaneEvent::Changed);
    }

    /// The password typed tried on the workbook, off the main thread.
    pub(crate) fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let word = self.password_input.read(cx).value().to_string();
        let Some(path) = self.view.as_ref().filter(|v| matches!(v.body, FileBody::Locked(_)) && !word.is_empty()).map(|v| v.path.clone()) else { return };
        self.password_input.update(cx, |s, cx| s.set_value("", window, cx));
        let from = path.clone();
        let job = cx.background_executor().spawn(async move { std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::sheet::read(&from, Some(&word)))).unwrap_or_else(|_| Err(String::new())) });
        cx.spawn(async move |this, cx| {
            let got = job.await;
            let _ = this.update(cx, |this, cx| {
                let Some(v) = this.view.as_mut().filter(|v| v.path == path && matches!(v.body, FileBody::Locked(_))) else { return };
                match got {
                    Ok(read) => {
                        this.secret = true;
                        v.body = FileBody::Grid(Arc::new(std::sync::Mutex::new(Some(read))));
                        cx.emit(PaneEvent::Done(t("Saved here, this workbook no longer asks for its password.").into()));
                    }
                    Err(why) if why.contains(gridcraft_engine::io::WRONG_PASSWORD) => v.body = FileBody::Locked(true),
                    Err(why) => v.body = FileBody::None(tf("{app} cannot show this file: {why}.", &[("app", &crate::app()), ("why", &why.trim_end_matches('.'))])),
                }
                this.serial += 1;
                this.focus_due = true;
                cx.notify();
            });
        })
        .detach();
    }

    /// Where a locked workbook would stand: its password asked for.
    pub(crate) fn draw_locked(&self, wrong: bool, theme: &gpui_component::Theme) -> AnyElement {
        v_flex()
            .py(px(60.))
            .gap(px(12.))
            .items_center()
            .child(icons::icon("scenes/locked.svg", px(72.)))
            .child(div().w(px(240.)).child(gpui_component::input::Input::new(&self.password_input)))
            // Its room is there before it has anything to say.
            .child(div().h(px(18.)).text_size(px(12.)).text_color(theme.danger).when(wrong, |d| d.child(t("That is not its password."))))
            .into_any_element()
    }
}
