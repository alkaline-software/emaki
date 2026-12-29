//! What the disk has of a file that is open: another version than the one the
//! changes here were made to, or nothing any more. Both are said at the
//! window's foot as they come to be, before any save, and the file's words stay
//! on the screen. A save that would write over another version asks first, in a
//! card over the window with a name to each way out, and no key pressed twice
//! writes over anything. A file that is gone is written again by a save, where
//! it was.

use std::io::{Read as _, Seek as _, SeekFrom};
use std::time::{Instant, SystemTime};

use super::*;
use crate::office_ui::PutAway;
use crate::viewer::{foot_control, Viewer, FOOT_BUTTON};
use crate::widgets::tip;
use gpui_component::tooltip::ManagedTooltipExt as _;

const CONTEXT: &str = "DiskAsk";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", PutAway, Some(CONTEXT))]);
}

/// How the disk stands to what is in the pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnDisk {
    #[default]
    Same,
    /// Changed by another program since the changes here, not saved, were
    /// begun.
    Newer,
    /// Not there any more.
    Gone,
}

/// The question a save asks: the version it would write over, and since when it
/// stands.
pub(crate) struct Clash {
    there: SystemTime,
    since: Instant,
    focus: FocusHandle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Keeps {
    /// Mine, under another name: neither version is lost.
    Both,
    Mine,
    Disks,
    /// Nothing is done.
    Neither,
}

fn written_at(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

/// The version on the disk (`there`), where it is another than the one the
/// changes here were `made_to`: none where there are no changes, and any there
/// is where they were made to a file that was not there.
fn another(there: Option<SystemTime>, made_to: Option<Option<SystemTime>>) -> Option<SystemTime> {
    there.filter(|there| made_to.is_some_and(|base| base != Some(*there)))
}

/// A file written once more where it was: by what the system still has of it,
/// `held` open since before it went, or by its own `words`. It has the time and
/// the rights it had, being the same file.
fn again(path: &Path, held: Option<&std::fs::File>, words: impl FnOnce() -> Option<Vec<u8>>, at: Option<SystemTime>) -> Option<std::io::Result<()>> {
    let kept = held.and_then(|mut file| {
        let mut bytes = Vec::new();
        file.seek(SeekFrom::Start(0)).ok()?;
        file.read_to_end(&mut bytes).ok()?;
        Some((bytes, file.metadata().ok().map(|m| m.permissions())))
    });
    let (bytes, may) = kept.or_else(|| Some((words()?, None)))?;
    let write = || {
        std::fs::write(path, bytes)?;
        if let Some(at) = at {
            let _ = std::fs::File::options().write(true).open(path).and_then(|f| f.set_modified(at));
        }
        if let Some(may) = may {
            let _ = std::fs::set_permissions(path, may);
        }
        Ok(())
    };
    Some(write())
}

impl Pane {
    pub fn on_disk(&self, cx: &App) -> OnDisk {
        match (self.gone, self.newer) {
            (true, _) => OnDisk::Gone,
            (_, true) if self.dirty(cx) => OnDisk::Newer,
            _ => OnDisk::Same,
        }
    }

    /// Whether a save stopped to ask which version is to be kept.
    pub fn asks_which(&self) -> bool {
        self.clash.is_some()
    }

    /// When the version what is written here was made to was written: none where
    /// nothing is written here.
    fn made_to(&self, cx: &App) -> Option<Option<SystemTime>> {
        if let Some(draft) = &self.draft {
            return Some(draft.base);
        }
        if let Some(word) = self.word_here() {
            return Some(word.read(cx).mtime);
        }
        if let Some(deck) = self.deck() {
            return Some(deck.read(cx).mtime);
        }
        if let Some(grid) = self.grid() {
            return Some(grid.read(cx).mtime);
        }
        self.editor.as_ref().map(|ed| ed.mtime)
    }

    /// The version on the disk, where it is not the one the changes here were
    /// made to.
    fn other_there(&self, cx: &App) -> Option<SystemTime> {
        let there = written_at(&self.path).filter(|_| self.untitled.is_none());
        match (&self.reader, self.deck()) {
            (Some(reader), _) => there.filter(|_| !reader.read(cx).stands()),
            // One still being written is ours.
            (_, Some(deck)) if deck.read(cx).saving() => None,
            _ => another(there, self.made_to(cx)),
        }
    }

    /// How the disk stands is looked at, and told of where it changed.
    pub(super) fn look_at_disk(&mut self, cx: &mut Context<Self>) {
        // A note that writes itself down joins the two.
        let newer = self.writes_itself().is_none() && self.dirty(cx) && self.other_there(cx).is_some();
        let gone = self.gone && !self.path.exists();
        if (newer, gone) != (self.newer, self.gone) {
            (self.newer, self.gone) = (newer, gone);
            cx.emit(PaneEvent::Changed);
            cx.notify();
        }
    }

    /// The file written once more with the words it had, by a sync or a `touch`:
    /// the changes here were made to those, and there is nothing to ask.
    pub(super) fn same_words(&mut self, view: &FileView, cx: &App) {
        let same = |ed: &&mut FileEditor| ed.path == view.path && ed.mtime != view.mtime && ed.dirty(cx) && ed.saved.as_ref().zip(view.source.as_ref()).is_some_and(|(saved, disk)| **saved == **disk);
        let key = self.editor_want().map(|want| want.key);
        if let (Some(ed), Some(key)) = (self.editor.as_mut().filter(same), key) {
            (ed.mtime, ed.key) = (view.mtime, key);
        }
    }

    /// The file is not there, and went nowhere it could be followed to.
    pub(super) fn is_gone(&mut self, cx: &mut Context<Self>) {
        if !self.gone && !self.path.exists() {
            self.gone = true;
            cx.emit(PaneEvent::Changed);
            cx.notify();
        }
    }

    /// Whether a save would write over a version nobody here has seen, which is
    /// asked about: what may be written over is the version the person was told
    /// of, and a newer one is asked about again.
    pub(super) fn stopped(&mut self, cx: &mut Context<Self>) -> bool {
        let there = self.other_there(cx).filter(|there| self.over != Some(*there));
        self.over = None;
        let Some(there) = there else {
            self.newer = false;
            return false;
        };
        self.clash = Some(Clash { there, since: Instant::now(), focus: cx.focus_handle() });
        self.newer = true;
        cx.emit(PaneEvent::Changed);
        cx.notify();
        true
    }

    /// The question answered.
    pub(crate) fn keeps(&mut self, what: Keeps, window: &mut Window, cx: &mut Context<Self>) {
        let Some(clash) = self.clash.take() else { return };
        self.focus_due = true;
        cx.notify();
        if what != Keeps::Mine {
            self.closing = false;
        }
        match what {
            Keeps::Both => return cx.emit(PaneEvent::SaveAs),
            Keeps::Mine => {
                self.over = Some(clash.there);
                match self.editor.as_ref().filter(|_| !self.dirty(cx)).map(|ed| ed.state.read(cx).value().to_string()) {
                    // Its encoding or its line breaks alone are another.
                    Some(text) => self.write_typed(text, Ok(None), window, cx),
                    None => self.save(window, cx),
                }
                // The formatter is at it, or it changed once more meanwhile.
                if self.formatting || self.asks_which() {
                    return;
                }
            }
            Keeps::Disks => self.take_disks(window, cx),
            Keeps::Neither => {}
        }
        // What waited for the save goes on, or is let be.
        cx.emit(PaneEvent::Saved);
    }

    /// The same for a script: `both`, `mine`, `disk` or nothing.
    pub fn keep_version(&mut self, which: &str, window: &mut Window, cx: &mut Context<Self>) {
        let what = match which {
            "both" => Keeps::Both,
            "mine" => Keeps::Mine,
            "disk" => Keeps::Disks,
            _ => Keeps::Neither,
        };
        self.keeps(what, window, cx);
    }

    /// What is here gives way to what the disk has. In a text that is one step
    /// of its undo, so what was written can still be had back.
    fn take_disks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.newer = false;
        (self.draft, self.taken) = (None, None);
        let path = self.path.clone();
        match self.editor.as_mut().filter(|ed| ed.saved.is_some()) {
            Some(ed) if self.sheet.is_none() => ed.saved = Some(Held::of(ed.state.read(cx).text())),
            _ => {
                self.revert(window, cx);
                self.editor = None;
                self.serial += 1;
            }
        }
        self.read(&path, cx);
        cx.emit(PaneEvent::Changed);
        cx.notify();
    }

    /// A save finds the file gone: its folder is made again where that went
    /// too, and a file with no changes here is put back as it was. Whether that
    /// was all there was to do.
    pub(super) fn put_back(&mut self, cx: &mut Context<Self>) -> bool {
        if self.path.exists() || self.untitled.is_some() || self.reading {
            return false;
        }
        // Moved a moment ago, it is written where it went.
        if let Some(to) = self.where_it_went(&self.path) {
            self.moved(to, cx);
            return false;
        }
        if let Some(folder) = self.path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if self.dirty(cx) {
            return false;
        }
        let held = self.held.as_ref().filter(|(path, _)| *path == self.path).map(|(_, file)| file);
        let view = self.view.as_ref();
        match again(&self.path, held, || view.and_then(|v| Some(v.coding.write(v.source.as_ref()?).0)), view.and_then(|v| v.mtime)) {
            Some(Ok(())) => {}
            Some(Err(e)) => {
                self.could_not(&self.path.clone(), &e.to_string(), cx);
                return true;
            }
            // Its own kind writes it whole.
            None => {
                let _ = if self.word_here().is_some() {
                    self.save_word(cx)
                } else if self.grid().is_some() {
                    self.save_grid(cx)
                } else if self.deck().is_some() {
                    self.save_deck(cx)
                } else {
                    self.reader.is_some() && self.save_pdf(cx)
                };
            }
        }
        self.gone = !self.path.exists();
        self.tick(cx);
        cx.emit(PaneEvent::Changed);
        cx.notify();
        true
    }

    /// The file has another name here: its tab was given one. Of another kind by
    /// it, it is read as that, with what was typed.
    pub fn renamed(&mut self, to: PathBuf, cx: &mut Context<Self>) {
        let kind = |p: &Path| p.extension().map(|e| e.to_string_lossy().to_lowercase());
        let other = kind(&self.path) != kind(&to);
        let typed = self.editor.as_ref().filter(|ed| ed.dirty(cx) && self.grid().is_none()).map(|ed| Draft { text: Typed::Rope(ed.state.read(cx).text().clone()), base: ed.mtime });
        let dirty = self.dirty(cx);
        self.moved(to.clone(), cx);
        if !other || dirty && typed.is_none() {
            return;
        }
        (self.editor, self.doc_canvas, self.sheet, self.reader) = (None, None, None, None);
        (self.word, self.word_scroll, self.deck) = (None, None, Default::default());
        self.draft = typed;
        self.raw = self.cfg.raw;
        self.serial += 1;
        self.focus_due = true;
        self.read(&to, cx);
        cx.emit(PaneEvent::Changed);
    }

    /// Whether it may have another name now: a save under way is written to the
    /// old one.
    pub fn may_be_renamed(&self, cx: &App) -> bool {
        self.has_a_name(cx) && self.path.is_file()
    }

    /// The same by what is known of it, with no look at the disk: for what asks
    /// at every frame.
    pub fn has_a_name(&self, cx: &App) -> bool {
        self.untitled.is_none() && !self.gone && !self.formatting && !self.deck().is_some_and(|d| d.read(cx).saving())
    }

    /// The keyboard is about to be another's for a moment, a question's or a
    /// name's: where it was in the words, it goes back there
    /// (`Pane::focus_due`).
    pub fn lends_keys(&mut self, window: &Window, cx: &App) {
        self.wrote_here |= self.canvas().is_some_and(|e| e.read(cx).keyboard().is_focused(window));
        (self.focus_due, self.lent) = (false, true);
    }

    /// The question, over the whole window, the keyboard its own.
    pub(crate) fn draw_clash(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let focus = self.clash.as_ref()?.focus.clone();
        if !focus.is_focused(window) {
            self.lends_keys(window, cx);
            window.focus(&focus, cx);
        }
        let clash = self.clash.as_ref()?;
        let theme = cx.theme().clone();
        let (come, moving) = crate::widgets::run(clash.since, crate::widgets::MENU_IN);
        let way = |id: &'static str, icon: &'static str, words: &'static str, press: Press, keeps: Keeps, cx: &mut Context<Self>| {
            choice_pill(id, icon, words, press, false, &theme).on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                this.keeps(keeps, window, cx);
            }))
        };
        // One under another: side by side they had no room in German or French.
        let ways = v_flex()
            .w_full()
            .gap(px(8.))
            .child(way("clash-both", "icons/copy-plus.svg", t("Save Mine Under Another Name…"), Press::Primary, Keeps::Both, cx).w_full().justify_center())
            .child(way("clash-mine", "icons/device-floppy.svg", t("Keep My Version"), Press::Quiet, Keeps::Mine, cx).w_full().justify_center())
            .child(way("clash-disk", "icons/refresh.svg", t("Use the Version on Disk"), Press::Quiet, Keeps::Disks, cx).w_full().justify_center())
            .child(way("clash-leave", "icons/close.svg", t("Cancel"), Press::Quiet, Keeps::Neither, cx).w_full().justify_center());
        let card = v_flex()
            .id("clash")
            .w(px(400.))
            .max_w(relative(0.94))
            .p(px(16.))
            .gap(px(14.))
            .rounded(px(16.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow(float_shadow(&theme))
            .text_color(theme.popover_foreground)
            .child(
                h_flex().w_full().gap(px(12.)).items_start().child(icons::icon("scenes/unsaved.svg", px(48.)).flex_shrink_0()).child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(6.))
                        .child(div().w_full().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(tf("{name} was changed by another program", &[("name", &self.name())])))
                        .child(div().w_full().text_size(px(12.5)).line_height(px(19.)).text_color(theme.muted_foreground).child(t("You have changes here that are not saved. Which version do you want to keep?"))),
                ),
            )
            .child(ways);
        Some(
            div()
                .id("clash-over")
                .key_context(CONTEXT)
                .track_focus(&clash.focus)
                .absolute()
                .inset_0()
                .occlude()
                .bg(theme.overlay)
                .opacity(come)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .on_click(|_, window, cx| swallow_click(window, cx))
                .on_action(cx.listener(|this, _: &PutAway, window, cx| this.keeps(Keeps::Neither, window, cx)))
                .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                    if e.keystroke.key == "enter" && !e.is_held {
                        cx.stop_propagation();
                        this.keeps(Keeps::Both, window, cx);
                    }
                }))
                .child(card)
                .when(moving, |d| d.child(crate::widgets::next_frame()))
                .into_any_element(),
        )
    }
}

/// The foot's words, and the gap between a sign and them (`viewer/foot.rs`).
const WORDS: f32 = crate::touch::by(11.5, 15.);
const APART: f32 = 5.;

impl Viewer {
    /// What the foot says of the disk, and how wide that is, `share` of the way
    /// from its sign to its words.
    pub(crate) fn disk_said(&self, share: f32, cx: &App) -> Option<(OnDisk, f32)> {
        let on = self.pane()?.read(cx).on_disk(cx);
        let words = match on {
            OnDisk::Same => return None,
            OnDisk::Newer => t("Changed on disk"),
            OnDisk::Gone => t("No longer on disk"),
        };
        let wide = crate::ribbon::measure(words, WORDS, FontWeight::NORMAL, cx) + APART + 8.;
        Some((on, FOOT_BUTTON + wide * share))
    }

    /// How much of the foot that takes, `gap` before it: with its words, and
    /// without.
    pub(crate) fn disk_wide(&self, gap: f32, cx: &App) -> (f32, f32) {
        let wide = |share: f32| self.disk_said(share, cx).map_or(0., |(_, wide)| wide + gap);
        (wide(1.), wide(0.))
    }

    /// It at the foot: a file changed elsewhere is asked about by a press, as by
    /// a save.
    pub(crate) fn disk_piece(&self, share: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (on, wide) = self.disk_said(share, cx)?;
        let theme = crate::look::on_chrome(cx.theme());
        let (icon, words) = match on {
            OnDisk::Newer => ("icons/refresh.svg", t("Changed on disk")),
            _ => ("icons/trash.svg", t("No longer on disk")),
        };
        let asks = on == OnDisk::Newer;
        Some(
            foot_control("foot-disk", asks, &theme)
                .w(px(wide))
                .overflow_hidden()
                .pl(px(4.5))
                .gap(px(APART))
                .text_color(theme.foreground)
                .child(Icon::default().path(icon).with_size(px(13.)).flex_shrink_0().text_color(theme.warning))
                .when(share > 0., |d| d.child(div().opacity(share).child(words)))
                .when(share > 0. && share < 1., |d| d.child(crate::widgets::next_frame()))
                .when(share < 1., |d| d.managed_tooltip(move |window, cx| tip(words, window, cx)))
                .when(asks, |d| {
                    d.on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.save(window, cx);
                    }))
                })
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{again, another};
    use std::time::{Duration, SystemTime};

    /// Asked about is a version the changes were not made to, and no other.
    #[test]
    fn only_another_version_is_asked_about() {
        let at = |s: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        assert_eq!(another(Some(at(9)), Some(Some(at(9)))), None);
        assert_eq!(another(Some(at(9)), Some(Some(at(5)))), Some(at(9)));
        // An older one put back is another too.
        assert_eq!(another(Some(at(3)), Some(Some(at(5)))), Some(at(3)));
        // Gone: a save writes over nothing.
        assert_eq!(another(None, Some(Some(at(5)))), None);
        // Written here while it was gone, and there again.
        assert_eq!(another(Some(at(9)), Some(None)), Some(at(9)));
        assert_eq!(another(Some(at(9)), None), None);
    }

    /// A deleted file is written again byte for byte, from what the system has
    /// of it while it is held open, with its time; without that, from its words.
    #[test]
    fn a_deleted_file_is_put_back_as_it_was() {
        let dir = std::env::temp_dir().join(format!("file-view-gone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.bin");
        let bytes: Vec<u8> = (0..200_000u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(at).unwrap();
        let held = std::fs::File::open(&path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o750)).unwrap();
            for _ in 0..2 {
                std::fs::remove_file(&path).unwrap();
                again(&path, Some(&held), || None, Some(at)).unwrap().unwrap();
                assert!(std::fs::read(&path).unwrap() == bytes);
                let meta = std::fs::metadata(&path).unwrap();
                assert_eq!((meta.modified().unwrap(), meta.permissions().mode() & 0o777), (at, 0o750));
            }
        }
        drop(held);
        std::fs::remove_file(&path).unwrap();
        again(&path, None, || Some(b"words".to_vec()), None).unwrap().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"words");
        assert!(again(&path, None, || None, None).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
