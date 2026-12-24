//! The file beside the conversation: a pane between the tree and it, with a
//! head of Emaki's own (the file's name, Save, Open, Reveal, Enlarge, Close)
//! over the file as the studio's panes show it and let it be written in
//! (`file_view`, one source for every product, whose `docs/` has how each
//! kind works). A picture, a video and a sound are no kind of file there and
//! are shown here.
//!
//! One file shows at a time and each folder has its own; the panes of files
//! left are kept, so one gone back to is as it was, its place, its undo and
//! what was typed.

use file_view::widgets::hover_layer;
use crate::look::over;
use std::cell::RefCell;

use file_view::pane::{Pane as FilePane, PaneEvent};
use file_view::{Kept as ToolsKept, Tools, Viewer, ViewerEvent};

use super::*;

/// The most panes kept for files that are not showing. One with changes not
/// saved is kept whatever the count.
const PANES_KEPT: usize = 12;

/// A file shown in the pane.
#[derive(Clone)]
pub(crate) struct FileView {
    pub(crate) path: PathBuf,
    /// Its path in the folder, as the head says it.
    pub(crate) rel: String,
    pub(crate) size: u64,
    pub(crate) mtime: Option<std::time::SystemTime>,
    pub(crate) shown: Shown,
}

#[derive(Clone)]
pub(crate) enum Shown {
    /// The studio's pane of it.
    Pane(Entity<FilePane>),
    /// A picture, at its own size when that fits, and its sides.
    Picture(Option<(u32, u32)>),
    /// A video or a sound, in the system's player.
    Media,
}

/// The file of a folder whose sessions are not showing.
pub(crate) struct FileLeft {
    path: PathBuf,
}

/// A pane that is made, and what is heard of it.
pub(crate) struct Open {
    pane: Entity<FilePane>,
    _heard: Subscription,
    _seen: Subscription,
}

/// What was being done when a file with changes not saved stood in its way.
#[derive(Clone)]
pub(crate) enum FileThen {
    Close,
    Open(PathBuf),
    CloseWindow,
    Quit,
}

/// The question about a file with changes not saved.
#[derive(Clone)]
pub(crate) struct FileAsk {
    pub(crate) path: PathBuf,
    pub(crate) then: FileThen,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum FileAnswer {
    Save,
    Discard,
    Cancel,
}

/// The orange an editor's tab wears for changes not saved.
fn unsaved_dot() -> Hsla {
    rgb(0xE08A3C).into()
}

/// Emaki's side of the panes.
struct Emaki;

thread_local! {
    /// How the panes were left, in `ui.json` with the window's own.
    static KEPT: RefCell<Option<ToolsKept>> = const { RefCell::new(None) };
}

pub(crate) fn tools_kept() -> ToolsKept {
    KEPT.with_borrow_mut(|k| k.get_or_insert_with(|| crate::ui_state::UiState::load().file_tools).clone())
}

impl file_view::Host for Emaki {
    fn kept(&self) -> ToolsKept {
        tools_kept()
    }

    fn keep(&self, kept: ToolsKept) {
        // Written with the window's own state, at its next writing.
        KEPT.set(Some(kept));
    }

    /// The tools most reached for: a file is beside the work here, and
    /// Sekai is where one is worked on.
    fn tools(&self) -> Tools {
        file_view::BASIC
    }

    fn open_elsewhere(&self, path: &Path) {
        crate::sys::open_path(path);
    }
}

/// The panes made ready, once as the app begins, after the toolkit and the
/// fonts and before a key of the window's is bound.
pub(crate) fn install(cx: &mut App) {
    file_view::install(Rc::new(Emaki), cx);
}

/// What of the settings the panes go by: a file's own, the face its words
/// are set in and the one behind it, and the language.
pub(crate) type GoesBy = (file_view::Settings, SharedString, gpui::FontFallbacks, &'static str);

pub(crate) fn goes_by(cfg: &emaki_core::config::AppConfig, cx: &App) -> GoesBy {
    let sizes = cfg.text_sizes();
    let files = file_view::Settings {
        preview: sizes.preview,
        editor: sizes.editor,
        raw: cfg.file_view == "raw",
        writing: cfg.check_writing.then(|| cfg.writing_language.clone()),
        formats: if cfg.format_on_save { cfg.format_langs.clone() } else { Vec::new() },
    };
    // The faces a file reads in are the conversation's.
    let face = crate::fonts::chat_family(&cfg.chat_font, cx).unwrap_or_else(|| cx.theme().font_family.clone());
    let behind = crate::fonts::cjk_fallbacks(&face, cx.global::<crate::fonts::ChatFonts>());
    (files, face, behind, crate::i18n::lang())
}

pub(crate) fn settle(cfg: &emaki_core::config::AppConfig, cx: &mut App) {
    let (files, face, behind, lang) = goes_by(cfg, cx);
    file_view::i18n::set(lang);
    file_view::fonts::set(face, behind, cx);
    file_view::pane::set(files, cx);
}

/// The drafts an Emaki from before the studio's panes left, put where those
/// look for theirs (`state/drafts.json`): once, and only what no Emaki that
/// runs still types in.
pub(crate) fn take_old_drafts() {
    let state = emaki_core::paths::state_dir();
    let (old, new) = (state.join("file_drafts.json"), state.join("drafts.json"));
    let Some(serde_json::Value::Array(rows)) = emaki_core::paths::read_json(&old) else { return };
    let live = |row: &serde_json::Value| row.get("pid").and_then(|p| p.as_u64()).is_some_and(|pid| pid != std::process::id() as u64 && emaki_core::peer::process_alive(pid as u32));
    let (theirs, ours): (Vec<_>, Vec<_>) = rows.into_iter().partition(live);
    if ours.is_empty() {
        return;
    }
    let mut all = match emaki_core::paths::read_json(&new) {
        Some(serde_json::Value::Array(rows)) => rows,
        _ => Vec::new(),
    };
    let path = |row: &serde_json::Value| row.get("path").and_then(|p| p.as_str()).map(str::to_string);
    for row in ours {
        if !all.iter().any(|had| path(had) == path(&row)) {
            all.push(row);
        }
    }
    if emaki_core::paths::write_json(&new, &serde_json::Value::Array(all)).is_ok() {
        let _ = emaki_core::paths::write_json(&old, &serde_json::Value::Array(theirs));
    }
}

fn is_svg(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

impl Workbench {
    // -- which file -----------------------------------------------------------

    pub(super) fn file_clicked(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_view.as_ref().is_some_and(|v| v.path == path) {
            self.tree.picked = Some(path.to_path_buf());
            if self.file_pane_shown() {
                self.close_file_view(cx);
            } else {
                // Folded for want of room: the click asks for it, and
                // what gives way is by the rank.
                self.side_asked(Side::File, cx);
                cx.notify();
            }
        } else {
            self.file_preview(path, window, cx);
        }
    }

    /// Shows a file between the tree and the conversation. The pane
    /// comes in motion when there was none; another file takes the place
    /// of the one showing.
    pub(crate) fn file_preview(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        // Beside another app, a file of its folder is its to show; any
        // other is the system's where the panel has no room for a pane.
        if crate::beside::open(path) {
            return;
        }
        if crate::beside::on() && self.view_w < CONVERSATION_MIN + FILE_MIN {
            crate::sys::open_path(path);
            return;
        }
        // Of a folder of checkouts, the one the file is in is the one in use.
        self.use_repo_of(path);
        if self.files_root().is_none() {
            return;
        }
        // One file shows at a time, so another takes this one's place:
        // not while this one has changes not saved.
        if self.file_view.as_ref().is_some_and(|v| v.path != path) && !self.file_guard(FileThen::Open(path.to_path_buf()), cx) {
            return;
        }
        self.tree.picked = Some(path.to_path_buf());
        let was = self.file_view.is_some();
        self.file_svg_raw = false;
        self.show_file(path, window, cx);
        self.file_serial += 1;
        if !was {
            self.file_gone = None;
            self.file_anim = Some((true, crate::workbench::turn_at(self.file_anim.map(|a| a.1), FILE_ANIM), self.file_serial));
        }
        // The file is the last to give its room up, and the files it is
        // found in, when they are what shows at the left, are next: the
        // panels that no longer fit beside them go.
        if self.files_on {
            self.side_used(Side::Left);
        }
        self.side_asked(Side::File, cx);
        // A file opened from the tree leaves the keyboard in the tree: the
        // row is still what ⌘C and ⌘V are about, until a click in the
        // file's pane takes it there. Opened any other way it has the
        // keyboard, so ⌘F finds in it with no click first.
        self.file_focus_due = !self.tree_focus.is_focused(window);
        cx.notify();
    }

    /// The pane of a file, made where there is none, with what was typed in
    /// it and not saved.
    fn pane_of(&mut self, path: &Path, draft: Option<file_view::drafts::Draft>, window: &mut Window, cx: &mut Context<Self>) -> Entity<FilePane> {
        if let Some(ix) = self.file_panes.iter().position(|o| o.pane.read(cx).path == path) {
            let open = self.file_panes.remove(ix);
            let pane = open.pane.clone();
            self.file_panes.push(open);
            return pane;
        }
        let scrollers = self.file_scrollers.clone();
        let pane = cx.new(|cx| FilePane::open(path, scrollers, draft, window, cx));
        let heard = cx.subscribe_in(&pane, window, |this, pane, ev: &PaneEvent, window, cx| this.file_heard(pane, ev, window, cx));
        let seen = cx.observe(&pane, |_, _, cx| cx.notify());
        self.file_panes.push(Open { pane: pane.clone(), _heard: heard, _seen: seen });
        // The oldest that hold nothing go.
        while self.file_panes.len() > PANES_KEPT {
            let kept: Vec<PathBuf> = self.file_view.iter().map(|v| v.path.clone()).collect();
            let Some(ix) = self.file_panes.iter().position(|o| o.pane != pane && !kept.contains(&o.pane.read(cx).path) && !o.pane.read(cx).dirty(cx)) else { break };
            self.file_panes.remove(ix);
        }
        pane
    }

    /// The files with something typed in them and not saved, from the run
    /// before: each has its pane again, so nothing of them is lost, and
    /// closing and quitting ask about them.
    pub(crate) fn drafts_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (path, draft) in file_view::drafts::load() {
            self.pane_of(&path, Some(draft), window, cx);
        }
    }

    /// The file put in the pane.
    pub(super) fn show_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.files_root() else { return };
        // A remote's large file stands empty until it is opened.
        emaki_core::remote_files::open_file(path);
        let meta = std::fs::metadata(path).ok();
        let shown = if file_view::html_web::media_kind(path).is_some() {
            Shown::Media
        } else if crate::pictures::is_picture(&path.to_string_lossy()) && !(is_svg(path) && self.file_svg_raw) {
            Shown::Picture(crate::pictures::dims(path))
        } else {
            Shown::Pane(self.pane_of(path, None, window, cx))
        };
        self.file_view = Some(FileView {
            path: path.to_path_buf(),
            rel: path.strip_prefix(&root).map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            size: meta.as_ref().map_or(0, |m| m.len()),
            mtime: meta.and_then(|m| m.modified().ok()),
            shown,
        });
    }

    /// The studio's pane showing.
    pub(crate) fn file_shown(&self) -> Option<&Entity<FilePane>> {
        match &self.file_view.as_ref()?.shown {
            Shown::Pane(pane) => Some(pane),
            _ => None,
        }
    }

    /// What a file asks of the window. Its menus and its cards are the
    /// viewer's, which hears it too.
    fn file_heard(&mut self, pane: &Entity<FilePane>, ev: &PaneEvent, window: &mut Window, cx: &mut Context<Self>) {
        let showing = self.file_shown() == Some(pane);
        match ev {
            PaneEvent::Bad(words) => self.notice = Some(Notice::error(words.clone())),
            PaneEvent::Done(words) => self.notice = Some(Notice::said(words.clone())),
            PaneEvent::Open(path) => {
                // One outside the session's folder is the system's to open.
                match self.files_root().filter(|root| path.starts_with(root)) {
                    Some(_) => self.file_preview(&path.clone(), window, cx),
                    None => crate::sys::open_path(path),
                }
            }
            PaneEvent::Moved { to } => {
                if showing {
                    let root = self.files_root();
                    if let Some(v) = self.file_view.as_mut() {
                        v.path = to.clone();
                        v.rel = root.and_then(|r| to.strip_prefix(r).ok().map(|p| p.to_string_lossy().to_string())).unwrap_or_default();
                    }
                    self.tree.picked = Some(to.clone());
                    self.tree.read_at = 0.;
                }
            }
            PaneEvent::Gone => {
                self.file_panes.retain(|o| o.pane != *pane);
                if showing {
                    self.shut_file_view(cx);
                }
            }
            PaneEvent::SaveAs => self.file_save_as(pane.clone(), None, window, cx),
            PaneEvent::Saved => {
                if let Some((waiting, then)) = self.file_after_save.take() {
                    // Not saved after all: the notice says why, and nothing
                    // goes on.
                    if waiting != *pane {
                        self.file_after_save = Some((waiting, then));
                    } else if !pane.read(cx).dirty(cx) {
                        self.file_go_on(then, window, cx);
                    }
                }
            }
            PaneEvent::Changed | PaneEvent::Menu(..) | PaneEvent::Drop(..) | PaneEvent::Watch => {}
        }
        // A save changes what git says of the folder, and the file's size.
        let dirty = pane.read(cx).dirty(cx);
        if showing && std::mem::replace(&mut self.file_was_dirty, dirty) && !dirty {
            self.tree.read_at = 0.;
            self.file_stat();
        }
        cx.notify();
    }

    /// The file's size and time as the disk has them now.
    fn file_stat(&mut self) {
        if let Some(v) = self.file_view.as_mut() {
            if let Ok(meta) = std::fs::metadata(&v.path) {
                (v.size, v.mtime) = (meta.len(), meta.modified().ok());
            }
        }
    }

    /// What the file showing asks of the window by its tools.
    pub(crate) fn file_asked(&mut self, _: Entity<Viewer>, ev: &ViewerEvent, cx: &mut Context<Self>) {
        match ev {
            ViewerEvent::Bad(words) => self.notice = Some(Notice::error(words.clone())),
            ViewerEvent::Size { written, closer } => {
                let (written, closer) = (*written, *closer);
                let whole = emaki_core::config::TextSizes::MEDIUM;
                self.set_text_size(
                    move |s| {
                        let (size, own) = if written { (&mut s.editor, whole.editor) } else { (&mut s.preview, whole.preview) };
                        *size = closer.map_or(own, |up| *size + if up { 1. } else { -1. });
                    },
                    cx,
                );
            }
        }
        cx.notify();
    }

    /// Where a file is to be written, asked in the file browser, and then what
    /// was being done when it had no place: an older `.doc`, `.xls` or `.ppt`
    /// is saved as the kind that took its place.
    fn file_save_as(&mut self, pane: Entity<FilePane>, then: Option<FileThen>, window: &mut Window, cx: &mut Context<Self>) {
        let (dir, name) = {
            let p = pane.read(cx);
            (p.path.parent().map(Path::to_path_buf).unwrap_or_default(), p.name_to_save(cx))
        };
        let ask = file_browser::Ask::new("save", file_browser::Want::Save { name }, t("Save As"), "icons/device-floppy.svg", t("Save")).takes(file_core::kinds::opens_name).start(Some(dir));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(answer) = cx.update(|_, cx| file_browser::ask(ask, cx)) else { return };
            let Ok(Some(chosen)) = answer.await else { return };
            let Some(to) = chosen.files().into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                if pane.update(cx, |p, cx| p.save_as(&to, cx)) {
                    this.tree.read_at = 0.;
                    if let Some(then) = then {
                        this.file_go_on(then, window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // -- closing, and changes not saved ---------------------------------------

    /// Closes the pane, once nothing in it is lost by it.
    pub(crate) fn close_file_view(&mut self, cx: &mut Context<Self>) {
        if !self.file_guard(FileThen::Close, cx) {
            return;
        }
        self.shut_file_view(cx);
    }

    /// The pane goes in motion, nothing asked: closed, or its file gone.
    pub(super) fn shut_file_view(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = self.file_view.take() {
            // The conversation has its room back at once, and the pane
            // goes from the width it has beside it.
            self.file_big = false;
            self.file_big_at = None;
            self.tree_focus_back = true;
            // Closed by hand, a file opens at its top again.
            self.file_panes.retain(|o| o.pane.read(cx).path != v.path || o.pane.read(cx).dirty(cx));
            self.file_gone = Some(v);
            self.file_serial += 1;
            self.file_anim = Some((false, crate::workbench::turn_at(self.file_anim.map(|a| a.1), FILE_ANIM), self.file_serial));
            file_view::drafts::soon(cx);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FILE_ANIM + Duration::from_millis(20)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.file_view.is_none() && this.file_anim.is_some_and(|(_, at, _)| at.elapsed() >= FILE_ANIM) {
                        this.file_gone = None;
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// The folder showing changed: the file shown is that folder's own,
    /// kept while another folder's session shows and back when one of
    /// this folder's does, as it was left. Nothing moves; the pane is
    /// another folder's. A file closed, or every tab of its folder closed,
    /// is forgotten.
    pub(crate) fn sync_file_root(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.files_root();
        if root == self.file_root {
            return;
        }
        match (self.file_root.take(), self.file_view.take()) {
            (Some(old), Some(v)) => {
                self.file_for.insert(old, FileLeft { path: v.path });
            }
            (Some(old), None) => {
                self.file_for.remove(&old);
            }
            _ => {}
        }
        (self.file_gone, self.file_anim) = (None, None);
        self.file_root = root.clone();
        let Some(path) = root.and_then(|r| self.file_for.get(&r)).map(|l| l.path.clone()).filter(|p| p.is_file()) else { return };
        self.tree.picked = Some(path.clone());
        self.show_file(&path, window, cx);
    }

    /// A folder none of whose tabs is open any more: its file is
    /// forgotten, and opens at its top when the folder is opened again.
    pub(crate) fn file_left_forget(&mut self, cx: &App) {
        let roots: HashSet<PathBuf> = self
            .tabs
            .iter()
            .filter_map(|k| self.refs.iter().find(|r| crate::workbench::key_of(r) == *k))
            .filter_map(|r| {
                let cwd = r.folder();
                if emaki_core::remote::is_remote(cwd) {
                    emaki_core::remote_files::copy_of(cwd)
                } else {
                    (!cwd.is_empty()).then(|| PathBuf::from(cwd))
                }
            })
            .collect();
        let gone: Vec<PathBuf> = self.file_for.iter().filter(|(root, _)| !roots.contains(*root)).map(|(_, l)| l.path.clone()).collect();
        self.file_for.retain(|root, _| roots.contains(root));
        self.file_panes.retain(|o| !gone.contains(&o.pane.read(cx).path) || o.pane.read(cx).dirty(cx));
    }

    pub(crate) fn file_dirty(&self, cx: &App) -> bool {
        self.file_shown().is_some_and(|p| p.read(cx).dirty(cx))
    }

    /// Every file with changes not saved, the one showing first.
    pub(super) fn unsaved(&self, cx: &App) -> Vec<Entity<FilePane>> {
        let shown = self.file_shown();
        let mut all: Vec<Entity<FilePane>> = self.file_panes.iter().map(|o| o.pane.clone()).filter(|p| p.read(cx).dirty(cx)).collect();
        all.sort_by_key(|p| Some(p) != shown);
        all
    }

    /// Whether `then` may go ahead. With changes not saved in the way it
    /// may not, and the question is asked instead (`render_file_ask`):
    /// for closing a file or showing another, of the file showing; for
    /// closing the window or quitting, of every file there is, one at a
    /// time. This is what an editor does, and the reason is the same:
    /// nothing typed goes without the person saying so.
    pub(crate) fn file_guard(&mut self, then: FileThen, cx: &mut Context<Self>) -> bool {
        let shown = self.file_shown().cloned();
        let pane = match &then {
            FileThen::Close | FileThen::Open(_) => shown.filter(|p| p.read(cx).dirty(cx)),
            FileThen::CloseWindow | FileThen::Quit => self.unsaved(cx).into_iter().next(),
        };
        let Some(pane) = pane else { return true };
        self.file_ask = Some(FileAsk { path: pane.read(cx).path.clone(), then });
        self.file_ask_serial += 1;
        cx.notify();
        false
    }

    /// The question's answer, and then what was being done.
    pub(crate) fn file_answer(&mut self, answer: FileAnswer, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.file_ask.take() else { return };
        cx.notify();
        let Some(pane) = self.file_panes.iter().map(|o| o.pane.clone()).find(|p| p.read(cx).path == ask.path) else { return };
        if self.file_shown() == Some(&pane) {
            self.file_focus_due = true;
        } else {
            window.focus(&self.focus_handle, cx);
        }
        match answer {
            FileAnswer::Cancel => return,
            FileAnswer::Save => {
                if pane.read(cx).saves_elsewhere(cx) {
                    self.file_save_as(pane, Some(ask.then), window, cx);
                    return;
                }
                pane.update(cx, |p, cx| {
                    p.closing = true;
                    p.save(window, cx);
                });
                // Its formatter is still at it: what was being done goes on
                // when the file is written (`PaneEvent::Saved`).
                if pane.read(cx).formatting {
                    self.file_after_save = Some((pane, ask.then));
                    return;
                }
                // Not saved after all (the file changed on disk, or could
                // not be written): the row says why, and nothing goes on.
                if pane.read(cx).dirty(cx) {
                    return;
                }
            }
            FileAnswer::Discard => pane.update(cx, |p, cx| p.revert(window, cx)),
        }
        self.file_go_on(ask.then, window, cx);
    }

    fn file_go_on(&mut self, then: FileThen, window: &mut Window, cx: &mut Context<Self>) {
        match then {
            FileThen::Close => self.close_file_view(cx),
            FileThen::Open(path) => self.file_preview(&path, window, cx),
            FileThen::CloseWindow => self.close_window(window, cx),
            FileThen::Quit => self.quit(cx),
        }
    }

    /// Quit, once no file has changes not saved.
    pub(crate) fn quit(&mut self, cx: &mut Context<Self>) {
        if self.file_guard(FileThen::Quit, cx) {
            file_view::drafts::settle(cx);
            // What the tree removed and still held is the trash's now.
            fs_flush(self.fs_journal.close());
            cx.quit();
        }
    }

    /// Close the window, once no file has changes not saved.
    pub(crate) fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Beside another app the window stays, and the host puts it away.
        if crate::beside::on() {
            crate::beside::say(crate::beside::Say::Away(true));
            return;
        }
        if self.file_guard(FileThen::CloseWindow, cx) {
            file_view::drafts::settle(cx);
            self.keep_composers(cx);
            self.close_settings(cx);
            self.save_ui_closing(window);
            window.remove_window();
        }
    }

    /// The question over the window, as an editor asks it, in the
    /// window's own card: ↩ saves, Escape cancels.
    pub(crate) fn render_file_ask(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(ask) = self.file_ask.clone() else { return div().into_any_element() };
        // The keyboard is the card's while it is up, not the editor's
        // under it.
        if !self.file_ask_focus.is_focused(window) {
            window.focus(&self.file_ask_focus, cx);
        }
        let name = ask.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        // Over the file's pane when the file is the one showing: the
        // question is that pane's. Else in the middle of the window.
        let over = self.file_pane_bounds().filter(|b| self.file_view.as_ref().is_some_and(|v| v.path == ask.path) && b.size.width > px(120.));
        let card_w = over.map(|b| (b.size.width - px(24.)).min(px(420.))).unwrap_or(px(420.));
        // Three buttons in a row, or one under another where the card
        // is too narrow for the row: a row that wrapped put one alone
        // on a line of its own.
        let stack = Self::pills_stack(&[t("Don't Save"), t("Cancel"), t("Save")], card_w.min(self.card_room(420.)) - px(32.));
        let answer = |answer: FileAnswer| {
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                swallow_click(window, cx);
                this.file_answer(answer, window, cx);
            })
        };
        div()
            .id("file-ask-overlay")
            .track_focus(&self.file_ask_focus)
            .absolute()
            .inset_0()
            .occlude()
            .bg(theme.overlay)
            .when(over.is_none(), |d| d.flex().flex_col().items_center().pt(px(120.)))
            .on_click(|_, window, cx| swallow_click(window, cx))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "enter" {
                    cx.stop_propagation();
                    this.file_answer(FileAnswer::Save, window, cx);
                }
            }))
            .child(
                v_flex()
                    .id("file-ask")
                    .on_click(|_, window, cx| swallow_click(window, cx))
                    .w(card_w)
                    .max_w(gpui::relative(0.94))
                    .map(|d| match over {
                        Some(b) => d.absolute().left(b.left() + (b.size.width - card_w) / 2.).top(b.top() + px(48.)),
                        None => d,
                    })
                    .p(px(16.))
                    .gap(px(10.))
                    .rounded(px(16.))
                    .bg(theme.popover)
                    .border_1()
                    .border_color(theme.border)
                    .shadow(float_shadow(&theme))
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(12.))
                            .items_start()
                            .child(icons::icon("scenes/unsaved.svg", px(40.)).flex_shrink_0())
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(4.))
                                    .child(div().w_full().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(tf("Do you want to save the changes you made to {name}?", &[("name", &name)])))
                                    .child(div().w_full().text_size(px(12.5)).line_height(px(19.)).text_color(theme.muted_foreground).child(t("Your changes will be lost if you don't save them."))),
                            ),
                    )
                    .child({
                        let discard = choice_pill("file-ask-discard", "icons/trash.svg", t("Don't Save"), Press::Danger, false, &theme).on_click(answer(FileAnswer::Discard));
                        let cancel = choice_pill("file-ask-cancel", "icons/close.svg", t("Cancel"), Press::Quiet, false, &theme).on_click(answer(FileAnswer::Cancel));
                        let save = choice_pill("file-ask-save", "icons/device-floppy.svg", t("Save"), Press::Primary, false, &theme).on_click(answer(FileAnswer::Save));
                        if stack {
                            v_flex().w_full().pt(px(2.)).gap(px(8.)).child(save.w_full().justify_center()).child(discard.w_full().justify_center()).child(cancel.w_full().justify_center()).into_any_element()
                        } else {
                            h_flex().w_full().pt(px(2.)).gap(px(8.)).child(discard).child(div().flex_1()).child(cancel).child(save).into_any_element()
                        }
                    })
                    .with_animation(ElementId::Name(format!("file-ask-in-{}", self.file_ask_serial).into()), Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, t| d.opacity(t).mt(px(-6. * (1. - t)))),
            )
            .into_any_element()
    }

    /// ⌘S: the file showing is written.
    pub(crate) fn save_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_viewer.update(cx, |v, cx| v.save(window, cx));
    }

    // -- as it shows ----------------------------------------------------------

    /// The file as it reads or as it is written, where it shows two ways.
    pub(crate) fn toggle_file_raw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.file_pane_shown() {
            return;
        }
        if let Some(path) = self.file_view.as_ref().map(|v| v.path.clone()).filter(|p| is_svg(p)) {
            self.file_svg_raw = !self.file_svg_raw;
            self.file_mode_serial += 1;
            self.show_file(&path, window, cx);
            cx.notify();
            return;
        }
        self.file_viewer.update(cx, |v, cx| v.toggle_raw(cx));
    }

    /// How files that show two ways open, from Settings.
    pub(crate) fn set_file_view(&mut self, raw: bool, cx: &mut Context<Self>) {
        self.cfg.app.file_view = if raw { "raw" } else { "rendered" }.into();
        self.save_app_config();
        cx.notify();
    }

    /// Where the file's pane is, for the wheel and the cards over it.
    pub(crate) fn file_pane_bounds(&self) -> Option<Bounds<Pixels>> {
        self.file_pane_shown().then(|| self.file_at.get())
    }

    /// The viewer has the file the window draws, and the keyboard goes where
    /// it is due. A file put out of sight (another page, a folded pane)
    /// leaves the window with whatever stands in it for it, a page's own web
    /// view among them. Called at every draw.
    pub(crate) fn file_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let drawn = self.page == Page::Session && self.detail.is_some() && !self.fold_file;
        let pane = self.file_drawn().filter(|_| drawn).and_then(|(v, _)| match &v.shown {
            Shown::Pane(pane) => Some(pane.clone()),
            _ => None,
        });
        if self.file_viewer.read(cx).pane() != pane.as_ref() {
            self.file_viewer.update(cx, |v, cx| v.show(pane.clone(), window, cx));
            // The keyboard is a file's where one was opened, never because
            // its folder came back.
            if let Some(pane) = &pane {
                pane.update(cx, |p, _| p.focus_due = false);
            }
        }
        if std::mem::take(&mut self.file_focus_due) && self.file_pane_shown() {
            match &pane {
                Some(pane) => pane.update(cx, |p, _| p.focus_due = true),
                None => window.focus(&self.file_focus, cx),
            }
        }
        self.file_media_sync(window, cx);
    }

    /// A video or a sound in the system's own player, a web view over the
    /// pane's room: made when one shows, told of another, put out of sight
    /// while the window draws over its pages, and let go with the file.
    fn file_media_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.file_drawn().filter(|(_, leaving)| !leaving && self.page == Page::Session && self.file_pane_shown()).and_then(|(v, _)| matches!(v.shown, Shown::Media).then(|| (v.path.clone(), v.mtime)));
        let Some((path, mtime)) = shown else {
            self.file_web = None;
            return;
        };
        let ground = {
            let c = gpui::Rgba::from(crate::look::file_ground(cx.theme()));
            format!("{:02x}{:02x}{:02x}", (c.r * 255.).round() as u8, (c.g * 255.).round() as u8, (c.b * 255.).round() as u8)
        };
        let page = file_view::html_web::Page::Media { video: file_view::html_web::media_kind(&path) == Some(true), ground };
        let root = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let over = self.over_page();
        match self.file_web.as_mut() {
            Some(web) => web.load(&path, page, mtime),
            None => self.file_web = file_view::html_web::Web::open(window, &path, page, mtime, &root, |_| {}),
        }
        if let Some(web) = self.file_web.as_mut() {
            if web.is_shown() == over {
                web.show(!over);
            }
        }
    }

    /// The file's pane in the row beside the conversation, or none:
    /// between the tree and the conversation, widening in and narrowing
    /// out as the panels at its sides do.
    pub(crate) fn render_file_pane(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.page != Page::Session || self.detail.is_none() || self.fold_file {
            return None;
        }
        let live = self.file_anim.filter(|(_, at, _)| at.elapsed() < FILE_ANIM);
        let (v, leaving) = self.file_drawn()?;
        let w = self.file_pane_w();
        let play = live.map(|(opening, at, _)| (opening, at));
        Some(
            div()
                .h_full()
                .flex_shrink_0()
                .overflow_hidden()
                .child(gpui_base::ElementExt::text_selection_region(div().h_full().child(self.file_pane(v, w, leaving, window, cx)), crate::workbench::SELECT_FILE))
                // Off the change's own clock with no id, as `panel_in`.
                .map(|d| match play {
                    Some((opening, at)) => {
                        let t = Workbench::amount_of(opening, crate::workbench::run(at, FILE_ANIM).0);
                        d.w((w * t).round()).opacity(t).child(crate::workbench::next_frame())
                    }
                    None => d,
                })
                .into_any_element(),
        )
    }

    /// The pane: a head naming the file, with what can be done with it,
    /// over the file.
    fn file_pane(&self, v: &FileView, w: Pixels, leaving: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let name = v.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let folder = v.rel.strip_suffix(&name).unwrap_or("").trim_end_matches(['/', '\\']).to_string();
        let (open, reveal, more) = (v.path.clone(), v.path.clone(), v.path.clone());
        let big = self.file_big;
        let dirty = !leaving && self.file_dirty(cx);
        let svg = is_svg(&v.path);
        // What the head's row takes with the name whole, to tell whether Open
        // and Reveal stand by themselves.
        let compact = f32::from(w) < 6.6 * name.chars().count() as f32 + if dirty { 270. } else { 210. } + if svg { 60. } else { 0. };
        let tool = |id: &'static str, icon: Icon, words: &'static str| {
            div().id(id).flex_shrink_0().child(Button::new(SharedString::from(format!("{id}-b"))).ghost().xsmall().icon(icon.with_size(px(14.)))).managed_tooltip(move |window, cx| crate::workbench::tip(words, window, cx))
        };
        // An SVG has the two ways its text and its drawing are; every other
        // file's are in its row of tools.
        let modes = svg.then(|| {
            let turn = |id: &'static str, icon: &'static str, words: String, on: bool| {
                div()
                    .id(id)
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_color(if on { theme.foreground } else { theme.muted_foreground })
                    .when(on, |d| d.bg(theme.foreground.opacity(0.08)))
                    .managed_tooltip(move |window, cx| crate::workbench::tip(words.clone(), window, cx))
                    .child(Icon::default().path(icon).with_size(px(14.)))
            };
            let raw = self.file_svg_raw;
            h_flex()
                .flex_shrink_0()
                .gap(px(2.))
                .child(turn("file-svg-drawn", if raw { "icons/eye.svg" } else { "icons/on/eye.svg" }, crate::shortcuts::keyed(t("Rendered (⌘⇧V)"), "raw"), !raw).when(raw, |d| d.on_click(cx.listener(|this, _, window, cx| this.toggle_file_raw(window, cx)))))
                .child(turn("file-svg-raw", if raw { "icons/on/file-code.svg" } else { "icons/file-code.svg" }, crate::shortcuts::keyed(t("Raw (⌘⇧V)"), "raw"), raw).when(!raw, |d| d.on_click(cx.listener(|this, _, window, cx| this.toggle_file_raw(window, cx)))))
        });
        let body = match &v.shown {
            // The room is the pane less its edge and the head.
            Shown::Pane(pane) if self.file_viewer.read(cx).pane() == Some(pane) => {
                let covered = self.over_page();
                let h = f32::from(self.file_at.get().size.height).max(120.);
                self.file_viewer.update(cx, |viewer, cx| viewer.draw(f32::from(w) - 1., h, covered, window, cx))
            }
            Shown::Pane(_) => div().into_any_element(),
            Shown::Picture(size) => self.file_picture(v, *size, w, cx),
            Shown::Media => div()
                .relative()
                .size_full()
                .when_some(self.file_web.as_ref().filter(|_| !leaving), |d, web| {
                    let place = web.placer();
                    d.child(canvas(move |bounds, _, _| place(bounds), |_, _, _, _| {}).absolute().inset_0())
                })
                .into_any_element(),
        };
        let at = self.file_at.clone();
        let entity = cx.entity().downgrade();
        v_flex()
            .id("file-pane")
            .w(w)
            .h_full()
            .flex_shrink_0()
            .bg(crate::look::file_ground(&theme))
            // Its edge by the conversation's.
            .map(|d| if self.files_right() { d.border_l_1() } else { d.border_r_1() })
            .border_color(theme.border)
            .when(!leaving, |d| d.track_focus(&self.file_focus))
            .on_click(|_, window, cx| swallow_click(window, cx))
            .child(
                h_flex()
                    .h(HEAD_H)
                    .flex_shrink_0()
                    .pl(px(12.))
                    .pr(px(6.))
                    .gap(px(7.))
                    .items_center()
                    .bg(theme.muted.opacity(0.3))
                    .border_t_1()
                    .when(!matches!(v.shown, Shown::Pane(_)), |d| d.border_b_1())
                    .border_color(theme.border)
                    .child(crate::assets::file_icon(&name, theme.mode.is_dark(), px(16.)).flex_shrink_0())
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(7.))
                            .items_baseline()
                            // The name before the folder, which takes what
                            // is left; with no folder to say, all of it.
                            .child(div().flex_shrink_0().when(!folder.is_empty(), |d| d.max_w(relative(0.6))).max_w_full().truncate().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).child(name.clone()))
                            .child(div().min_w_0().truncate().font_family(theme.mono_font_family.clone()).text_size(px(10.5)).text_color(theme.muted_foreground).child(folder))
                            // The size is the file's on disk: not said of one
                            // with changes not saved, where Save stands instead.
                            .when(!dirty && !compact, |d| d.child(div().flex_shrink_0().text_size(px(10.5)).text_color(theme.muted_foreground).child(human_size(v.size)))),
                    )
                    .when(dirty, |d| {
                        let save = |this: &mut Self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
                            swallow_click(window, cx);
                            this.save_file(window, cx)
                        };
                        let button = if compact {
                            Button::new("file-save").ghost().small().icon(Icon::default().path("icons/device-floppy.svg")).on_click(cx.listener(save)).into_any_element()
                        } else {
                            crate::branches::small_pill("file-save", "icons/device-floppy.svg", t("Save"), Press::Quiet, false, &theme).on_click(cx.listener(save)).into_any_element()
                        };
                        d.child(div().id("file-save-tip").flex_shrink_0().managed_tooltip(|window, cx| crate::workbench::tip(t("Save (⌘S)"), window, cx)).child(button))
                    })
                    .children(modes)
                    .when(!leaving, |d| {
                        // In a narrow pane Open and Reveal are one More
                        // button's list, the two the file's row in the
                        // tree has.
                        let ways = if compact {
                            let path = more.clone();
                            h_flex().child(tool("file-more", Icon::new(IconName::Ellipsis), t("More")).on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                                swallow_click(window, cx);
                                this.open_menu(e.position(), vec![(t("Open"), MenuDo::File(FileDo::Open, path.clone())), (t(crate::sys::REVEAL_LABEL), MenuDo::File(FileDo::Reveal, path.clone()))], cx);
                            })))
                        } else {
                            h_flex()
                                .gap(px(7.))
                                .child(tool("file-open", Icon::default().path("icons/external-link.svg"), t("Open with default app")).on_click(move |_, _, _| crate::sys::open_path(&open)))
                                .child(tool("file-reveal", Icon::default().path("icons/folder-open.svg"), t(crate::sys::REVEAL_LABEL)).on_click(move |_, _, _| crate::sys::reveal_path(&reveal)))
                        };
                        d.child(ways.flex_shrink_0())
                            .child(tool("file-enlarge", Icon::default().path(if big { "icons/minimize.svg" } else { "icons/maximize.svg" }), if big { t("Restore") } else { t("Enlarge") }).on_click(cx.listener(|this, _, window, cx| {
                                swallow_click(window, cx);
                                this.file_enlarge(window, cx)
                            })))
                            // The close button, as an editor's tab has it: with
                            // changes not saved it is an orange dot, and the
                            // cross again under the pointer.
                            .child({
                                let hover_bg = theme.secondary_hover;
                                div()
                                    .id("file-close")
                                    .child(hover_layer("file-close"))
                                    .relative()
                                    .size(px(24.))
                                    .flex_shrink_0()
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .lights("file-close", hover_bg)
                                    .managed_tooltip(move |window, cx| crate::workbench::tip(if dirty { t("Close (⌘W), not saved") } else { t("Close (⌘W)") }, window, cx))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        swallow_click(window, cx);
                                        this.close_file_view(cx)
                                    }))
                                    .child(div().flex().items_center().justify_center().when(dirty, |d| d.opacity(over("file-close"))).child(Icon::new(IconName::Close).with_size(px(14.))))
                                    .when(dirty, |d| d.child(div().absolute().inset_0().flex().items_center().justify_center().opacity(1. - over("file-close")).child(div().size(px(8.)).rounded_full().bg(unsaved_dot()))))
                            })
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    // Where the file's room is, for what is laid out in it at
                    // the next draw.
                    .child(
                        canvas(
                            move |b, _, cx| {
                                if at.replace(b) != b {
                                    let _ = entity.update(cx, |_, cx| cx.notify());
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(body),
            )
            .into_any_element()
    }

    /// A picture at its own size when that fits, never larger, on the pane.
    fn file_picture(&self, v: &FileView, size: Option<(u32, u32)>, w: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let room = (f32::from(w) - 2. * FILE_PAD.0 - 1.).max(120.);
        let quiet = |words: String| div().text_size(px(12.)).text_color(theme.muted_foreground).child(words);
        // A picture gpui does not read is drawn from the PNG made of it, once
        // there is one (`pictures::picture_source`).
        let Some(from) = self.picture_source(&v.path, cx) else {
            return v_flex().py(px(60.)).items_center().child(quiet(t("Drawing the picture…").into())).into_any_element();
        };
        let size = size.or_else(|| crate::pictures::dims(&from));
        let (pw, ph) = match size {
            Some((iw, ih)) if iw > 0 && ih > 0 => {
                let pw = room.min(iw as f32);
                (pw, pw * ih as f32 / iw as f32)
            }
            _ => (room, room * 0.75),
        };
        // One read while the file was still being written failed, and gpui
        // keeps that for the path: it is read again here (`picture_tick`),
        // and says so meanwhile.
        let failed = self.picture_failed.clone();
        let (shown, ink) = (v.path.clone(), theme.muted_foreground);
        let gave_up = self.picture_read.get(&v.path).is_some_and(|(_, tries)| *tries >= PICTURE_TRIES);
        let fallback = move || {
            failed.borrow_mut().replace(shown.clone());
            div().size_full().flex().items_center().justify_center().text_size(px(12.5)).text_color(ink).child(if gave_up { t("This picture could not be read.") } else { t("Reading the picture…") }).into_any_element()
        };
        // An SVG is drawn from its text and not by its path: gpui keeps a
        // picture read by path under that path, so one written again went on
        // showing as it was.
        let source: ImageSource = match is_svg(&v.path).then(|| std::fs::read(&v.path).ok()).flatten() {
            Some(bytes) => self.file_svg(&v.path, v.mtime, bytes).into(),
            None => from.into(),
        };
        let path = v.path.clone();
        div()
            .id("file-picture")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.file_picture_scroll)
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, _, cx| this.open_menu(e.position, vec![(t("Copy Image"), MenuDo::CopyImage(crate::workbench::Pic::File(path.clone())))], cx)))
            .child(
                v_flex()
                    .px(px(FILE_PAD.0))
                    .py(px(FILE_PAD.1))
                    .items_center()
                    .gap(px(8.))
                    .child(img(crate::pictures::through(&self.file_pictures, source, 0)).w(px(pw)).h(px(ph)).object_fit(ObjectFit::Contain).rounded(px(6.)).with_fallback(fallback))
                    .children(size.map(|(w, h)| quiet(format!("{w} × {h}")))),
            )
            .into_any_element()
    }

    /// An SVG's bytes as one picture for as long as its file is the same.
    fn file_svg(&self, path: &Path, mtime: Option<std::time::SystemTime>, bytes: Vec<u8>) -> Arc<gpui::Image> {
        let mut kept = self.file_svg_kept.borrow_mut();
        match kept.as_ref() {
            Some((p, at, image)) if p == path && *at == mtime => image.clone(),
            _ => {
                let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, bytes));
                *kept = Some((path.to_path_buf(), mtime, image.clone()));
                image
            }
        }
    }

    /// The window's clock: a picture or a player's file changed on the disk
    /// is read again, and one that is gone closes. A pane's own file is told
    /// of by the system (`Viewer`).
    pub(super) fn file_tick(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.file_view.as_mut().filter(|v| !matches!(v.shown, Shown::Pane(_))) else { return };
        match std::fs::metadata(&v.path) {
            Ok(meta) => {
                let now = meta.modified().ok();
                if now != v.mtime {
                    (v.mtime, v.size) = (now, meta.len());
                    if let Shown::Picture(size) = &mut v.shown {
                        *size = crate::pictures::dims(&v.path);
                    }
                    cx.notify();
                }
            }
            Err(_) => {
                let path = v.path.clone();
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(400)).await;
                    let _ = this.update(cx, |this, cx| {
                        if this.file_view.as_ref().is_some_and(|v| v.path == path) && !path.exists() {
                            this.shut_file_view(cx);
                        }
                    });
                })
                .detach();
            }
        }
    }

    /// What was open under a path that is gone goes with it, with what was
    /// typed in it and not saved.
    pub(super) fn file_forget(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.file_panes.retain(|o| !o.pane.read(cx).path.starts_with(path));
        if self.file_view.as_ref().is_some_and(|v| v.path.starts_with(path)) {
            self.shut_file_view(cx);
        }
    }

    /// What was at one path is at another: the panes of the files under it
    /// follow, and what is typed in them with them.
    pub(super) fn file_follow(&mut self, now: &dyn Fn(&Path) -> Option<PathBuf>, cx: &mut Context<Self>) {
        for pane in self.file_panes.iter().map(|o| o.pane.clone()).collect::<Vec<_>>() {
            if let Some(to) = now(&pane.read(cx).path) {
                pane.update(cx, |p, cx| p.moved(to, cx));
            }
        }
        let root = self.files_root();
        if let Some(v) = self.file_view.as_mut() {
            if let Some(to) = now(&v.path) {
                v.rel = root.and_then(|r| to.strip_prefix(r).ok().map(|p| p.to_string_lossy().to_string())).unwrap_or_default();
                v.path = to;
            }
        }
    }

    /// Where the system's web view stands in the window for the file showing:
    /// a page of HTML's, or the player's.
    pub(super) fn file_web_at(&self, cx: &App) -> Option<Bounds<Pixels>> {
        self.file_web.as_ref().and_then(|w| w.placed_at()).or_else(|| self.file_shown()?.read(cx).web_at())
    }

    /// The tree scrolled from one place to another over a moment, a frame at
    /// a time: a scroll a click starts is drawn. A newer one takes over.
    pub(super) fn tree_glide(&mut self, from: Pixels, to: Pixels, cx: &mut Context<Self>) {
        const LONG: Duration = Duration::from_millis(280);
        self.tree_glides += 1;
        let serial = self.tree_glides;
        cx.spawn(async move |this, cx| {
            let start = std::time::Instant::now();
            loop {
                cx.background_executor().timer(Duration::from_millis(8)).await;
                let (t, runs) = file_view::widgets::run(start, LONG);
                let going = this.update(cx, |this, cx| {
                    if this.tree_glides != serial {
                        return false;
                    }
                    this.files_scroll.set_offset(point(px(0.), from + (to - from) * t));
                    cx.notify();
                    runs
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// What stands over the window for the file: its menus and its cards.
    pub(crate) fn file_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.file_viewer.read(cx).pane().is_none() || self.file_ask.is_some() {
            return Vec::new();
        }
        self.file_viewer.update(cx, |v, cx| v.over(window, cx))
    }

    /// One step of a probe's for the file: the viewer's own, or a press or a
    /// key in the window.
    pub(crate) fn file_step(&mut self, what: String, with: String, window: &mut Window, cx: &mut Context<Self>) {
        let viewer = self.file_viewer.clone();
        window.defer(cx, move |window, cx| match what.as_str() {
            "key" => {
                for stroke in with.split(' ').filter_map(|k| Keystroke::parse(k).ok()) {
                    window.dispatch_keystroke(stroke, cx);
                }
            }
            what if viewer.update(cx, |v, cx| v.step(what, &with, window, cx)) => {}
            what => file_view::press(what, &with.split(',').filter_map(|n| n.trim().parse().ok()).collect::<Vec<f32>>(), window, cx),
        });
    }

    /// Escape with the keyboard in the file: a menu of its goes, or what is
    /// chosen in it is let go. False where the keyboard is elsewhere.
    pub(crate) fn file_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.file_shown().is_none() || !self.file_focus.contains_focused(window, cx) {
            return false;
        }
        self.file_viewer.update(cx, |v, cx| v.escape(window, cx));
        true
    }

    /// ⌘F with the keyboard in the file is that file's find.
    pub(crate) fn file_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.file_shown().is_none() || !self.file_pane_shown() || !self.file_focus.contains_focused(window, cx) {
            return false;
        }
        self.file_viewer.update(cx, |v, cx| v.find(false, window, cx));
        true
    }

    /// A file Discard put back, or took away: what was typed in it goes, and
    /// it is read anew.
    pub(super) fn file_put_back(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.file_panes.retain(|o| o.pane.read(cx).path != path);
        if self.file_view.as_ref().is_some_and(|v| v.path == path) {
            self.file_view = None;
            if path.exists() {
                self.file_probe = Some(path.to_path_buf());
            }
        }
    }

    // -- the structure at the files panel's foot ------------------------------

    pub(super) fn file_structure_let_go(&mut self) {
        if self.file_structure_drag.take().is_some() {
            self.save_ui(true);
        }
    }
}
