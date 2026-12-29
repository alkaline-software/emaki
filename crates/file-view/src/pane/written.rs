//! How a text is written on the disk, its encoding and its line breaks, and
//! whether its long lines are folded in the window: said at the right end of
//! the tools' row of a file shown as it is written, and changed in the menu
//! that drops from there. A change is written at once where nothing else in
//! the file waits to be saved, and with the next save where something does.

use super::*;

use file_core::coding::{self, Coding, Ends};

use crate::menu::Entry;

/// Whether long lines are folded, in every file and window.
pub(crate) fn wraps() -> bool {
    !crate::kept().unwrapped.unwrap_or(false)
}

/// Long lines folded or not from now on, in every file open.
pub(crate) fn turn_wrap(window: &mut Window, cx: &mut App) {
    let wrap = !wraps();
    crate::on(|k| k.unwrapped = Some(!wrap));
    for pane in all(cx) {
        if let Some(state) = pane.read(cx).editor.as_ref().filter(|ed| !plain::is_plain(&ed.path) || ed.lined_up).map(|ed| ed.state.clone()) {
            state.update(cx, |s, cx| s.set_soft_wrap(wrap, window, cx));
        }
        pane.update(cx, |_, cx| cx.notify());
    }
}

fn ends_name(coding: Coding, text: &str) -> &'static str {
    match coding.ends() {
        Ends::CrLf => "CRLF",
        Ends::Cr => "CR",
        // Several ways in one file.
        Ends::Kept if text.contains('\r') => "CRLF, LF",
        Ends::Kept => "LF",
    }
}

impl Pane {
    /// Its encoding and its line breaks, for a text shown as it is written.
    pub(crate) fn written_how(&self) -> Option<(Coding, &'static str)> {
        let v = self.view.as_ref().filter(|v| v.source.is_some() && matches!(v.body, FileBody::Code(..) | FileBody::Markdown(_) | FileBody::Html(_)))?;
        let ed = self.editor.as_ref().filter(|ed| ed.saved.is_some() && self.writes_here() && ed.path == v.path)?;
        let ends = if v.coding.ends() == Ends::Kept { ends_name(v.coding, &ed.saved.as_ref()?.whole()) } else { ends_name(v.coding, "") };
        Some((v.coding, ends))
    }

    /// The menu under that place.
    pub(crate) fn written_menu(&self, under: Bounds<Pixels>, cx: &mut Context<Self>) {
        let Some((_, ends)) = self.written_how() else { return };
        let row = |id: &str, icon: &'static str, label: &str, chosen: bool| Entry::Choice { id: id.to_string().into(), icon, label: label.to_string().into(), picture: false, chosen };
        let mut rows = Vec::new();
        // A page of words has its lines folded always.
        if !self.plain_page() || self.editor.as_ref().is_some_and(|ed| ed.lined_up) {
            rows.extend([row("wrap", "icons/text-wrap.svg", t("Wrap Lines"), wraps()), Entry::Rule]);
        }
        rows.extend([("CRLF", "Windows"), ("LF", "macOS, Linux"), ("CR", "Mac OS 9")].map(|(name, whose)| row(name, "icons/key-return.svg", &format!("{name} ({whose})"), ends == name)));
        rows.push(Entry::Rule);
        // What is not saved would be lost to a file read anew.
        if !self.dirty(cx) && self.untitled.is_none() {
            rows.push(row("read", "icons/eye.svg", t("Read with Encoding…"), false));
        }
        rows.push(row("write", "icons/device-floppy.svg", t("Save with Encoding…"), false));
        cx.emit(PaneEvent::Drop("written", under, rows));
    }

    /// A choice of it, and of the two lists of encodings it leads to.
    pub(crate) fn written_pick(&mut self, id: &str, under: Option<Bounds<Pixels>>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(now) = self.view.as_ref().map(|v| v.coding) else { return };
        match id.split_once(':') {
            Some(("read", choice)) => self.read_as(choice, cx),
            Some(("write", choice)) => {
                if let Some(to) = now.in_encoding(choice) {
                    self.write_as(to, window, cx);
                }
            }
            _ => match id {
                "wrap" => turn_wrap(window, cx),
                "CRLF" => self.write_as(now.in_ends(Ends::CrLf), window, cx),
                "CR" => self.write_as(now.in_ends(Ends::Cr), window, cx),
                "LF" => self.write_as(now.in_ends(Ends::Kept), window, cx),
                way => {
                    let icon = if way == "read" { "icons/eye.svg" } else { "icons/device-floppy.svg" };
                    let rows = coding::choices().map(|c| Entry::Choice { id: format!("{way}:{c}").into(), icon, label: c.into(), picture: false, chosen: now.choice() == c }).collect();
                    if let Some(under) = under {
                        cx.emit(PaneEvent::Drop("written", under, rows));
                    }
                }
            },
        }
        cx.notify();
    }

    /// The file written this way from now on.
    fn write_as(&mut self, to: Coding, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editor.as_ref() else { return };
        let (dirty, state) = (ed.dirty(cx), ed.state.clone());
        let text = state.read(cx).value().to_string();
        if !to.has_all(&text) {
            cx.emit(PaneEvent::Bad(tf("{name} has characters {encoding} cannot write.", &[("name", &self.name()), ("encoding", &to.choice())])));
            return;
        }
        // A file whose breaks are written several ways has them one way now.
        let plain = coding::plain_ends(&text).into_owned();
        if let Some((span, with)) = difference(&text, &plain) {
            state.update(cx, |s, cx| {
                let caret = coding::plain_place(&text, s.cursor());
                s.replace_bytes(span, &with, caret, window, cx);
            });
        }
        let Some(v) = self.view.as_mut() else { return };
        if v.coding == to && text == plain {
            return;
        }
        v.coding = to;
        if self.untitled.is_none() && !dirty {
            self.write_typed(plain, Ok(None), window, cx);
        }
    }

    /// The file read again in an encoding of the person's choosing: what it
    /// was taken for was a guess.
    fn read_as(&mut self, choice: &str, cx: &mut Context<Self>) {
        if self.dirty(cx) {
            return;
        }
        let path = self.path.clone();
        let read = std::fs::read(&path).map_err(|e| e.to_string());
        let (Ok(bytes), Some(to)) = (read, Coding::default().in_encoding(choice)) else { return };
        let (coding, text, bad) = to.read(&bytes);
        if bad {
            cx.emit(PaneEvent::Bad(tf("{name} is not written in {encoding}.", &[("name", &self.name()), ("encoding", &choice)])));
            return;
        }
        // Another reading may be as long as the last: the key is no sign.
        if let Some(ed) = self.editor.as_mut() {
            ed.key.clear();
        }
        self.reads += 1;
        self.reading = false;
        self.put(written_view(&path, &text, coding), cx);
        self.serial += 1;
        cx.notify();
    }
}
