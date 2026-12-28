//! Writing the file back: the save, what is asked of one the disk has
//! newer, and what was typed and not saved, kept for the next launch.

use super::*;

/// What was typed into a file's editor and not saved, and the time on
/// the file it was typed over, so a save still knows a file that has
/// changed since.
#[derive(Clone)]
pub struct Draft {
    pub(crate) text: Typed,
    pub(crate) base: Option<std::time::SystemTime>,
}

/// A draft's text as its editor or its grid has it, shared and not copied:
/// it is made one text on the thread that writes it down.
#[derive(Clone)]
pub(crate) enum Typed {
    Rope(ropey::Rope),
    Text(Arc<str>),
    /// A Word document, a workbook or a deck as it stands, or a text too
    /// long for the list (`APART`).
    Office(Arc<Office>),
    /// One of those as the last run left it: its file in `copies`, and
    /// whether it has all that its own file has (`Office::whole`).
    Copy(Arc<str>, bool),
}

/// An Office file's draft is a file of its own kind in `copies`, written as
/// a save would write it, off the window's thread. `write` holds the document
/// as it stood, which its engine shares with the one still written in.
pub(crate) struct Office {
    ext: String,
    /// False for a deck with parts the engine could not tell apart: they are
    /// missing from the copy, so it never goes over the file.
    whole: bool,
    write: Box<dyn Fn() -> Result<Vec<u8>, String> + Send + Sync>,
    /// The long text this is the draft of, where it is one's.
    text: Option<Typed>,
    done: std::sync::OnceLock<Option<Wrote>>,
}

/// The copy written, and how long the next one waits after it.
pub(crate) struct Wrote {
    file: Arc<str>,
    at: std::time::Instant,
    rest: Duration,
}

impl Office {
    pub(crate) fn new(ext: &str, whole: bool, write: impl Fn() -> Result<Vec<u8>, String> + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { ext: ext.into(), whole, write: Box::new(write), text: None, done: Default::default() })
    }

    /// A long text's draft.
    fn of_text(text: Typed) -> Arc<Self> {
        let words = text.clone();
        Arc::new(Self { ext: TEXT.into(), whole: true, write: Box::new(move || Ok(words.to_string().into_bytes())), text: Some(text), done: Default::default() })
    }

    /// The document as a file of its fullest kind. Slow for a long one.
    pub(crate) fn bytes(&self) -> Result<Vec<u8>, String> {
        (self.write)()
    }

    /// Writes the copy, once. Slow for a long document.
    fn settle(&self) -> Option<&Wrote> {
        self.done
            .get_or_init(|| {
                let began = std::time::Instant::now();
                // The writers are the engines', and one that cannot take a
                // document must not take the app with it.
                let bytes = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.write)())).ok()?.ok()?;
                // The time is in the name since a process may have the number
                // of the one whose copies it took up.
                static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                let file = format!("{}-{at}-{}.{}", std::process::id(), MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed), self.ext);
                held().insert(file.clone());
                std::fs::create_dir_all(copies()).ok()?;
                // Named by the list only once it is whole, so one cut short
                // is never read.
                std::fs::write(copies().join(&file), &bytes).ok()?;
                Some(Wrote { file: file.into(), at: std::time::Instant::now(), rest: rest_after(began.elapsed(), bytes.len()) })
            })
            .as_ref()
    }

    /// The copy, where it is written already, and how long until the next
    /// one is due.
    pub(crate) fn settled(&self) -> Option<Duration> {
        let wrote = self.done.get()?.as_ref()?;
        Some(wrote.rest.saturating_sub(wrote.at.elapsed()))
    }
}

impl Drop for Office {
    fn drop(&mut self) {
        if let Some(Some(wrote)) = self.done.get() {
            held().remove(&*wrote.file);
        }
    }
}

/// The copies this copy has a draft for in memory. One may be written and
/// not named in the list yet, or not at the moment, so the sweep passes it by.
fn held() -> std::sync::MutexGuard<'static, std::collections::HashSet<String>> {
    static HELD: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::LazyLock::new(Default::default);
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

/// A text longer than this is a draft in a file of its own. The list is
/// written whole each second someone types in any file, and a table of 170 MB
/// went to the disk with it every time.
const APART: usize = 1_000_000;
const TEXT: &str = "text";

/// A draft follows a document closely while it is light to write, and a deck
/// of photographs is not written to the disk whole each second someone types
/// in it: writing takes a twentieth of the time at most, and four megabytes a
/// second.
fn rest_after(took: Duration, bytes: usize) -> Duration {
    (took * 20).max(Duration::from_secs_f64(bytes as f64 / 4e6)).min(Duration::from_secs(120))
}

/// Where the Office files' drafts are, beside the list that names them.
pub(crate) fn copies() -> PathBuf {
    file_core::paths::state_dir().join("drafts")
}

impl Default for Typed {
    fn default() -> Self {
        Typed::Text(Arc::default())
    }
}

impl Typed {
    /// Whether two are one text, by what they share.
    fn same_words(&self, other: &Typed) -> bool {
        match (self, other) {
            (Typed::Rope(a), Typed::Rope(b)) => super::same_rope(a, b),
            (Typed::Text(a), Typed::Text(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl std::fmt::Display for Typed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Typed::Rope(rope) => rope.chunks().try_for_each(|c| f.write_str(c)),
            Typed::Text(text) => f.write_str(text),
            Typed::Office(_) | Typed::Copy(..) => Ok(()),
        }
    }
}

impl Draft {
    /// Whether this is that one, by what they share: two never told apart
    /// are written once more than they need to be.
    pub(crate) fn is(&self, other: &Draft) -> bool {
        self.base == other.base
            && match (&self.text, &other.text) {
                (Typed::Office(a), Typed::Office(b)) => Arc::ptr_eq(a, b),
                (Typed::Copy(a, _), Typed::Copy(b, _)) => a == b,
                (a, b) => a.same_words(b),
            }
    }

    /// A long text put in a file of its own: the one written last where that
    /// holds the same words.
    fn apart(mut self, last: Option<&Draft>) -> Draft {
        let long = match &self.text {
            Typed::Rope(rope) => rope.len() > APART,
            Typed::Text(text) => text.len() > APART,
            _ => false,
        };
        if long {
            let had = last.and_then(|l| match &l.text {
                Typed::Office(o) if o.text.as_ref().is_some_and(|t| t.same_words(&self.text)) => Some(o.clone()),
                _ => None,
            });
            self.text = Typed::Office(had.unwrap_or_else(|| Office::of_text(self.text)));
        }
        self
    }

    /// Whether this is a long text's that was written a moment ago, so that
    /// nothing newer is written yet.
    fn rests(&self) -> bool {
        matches!(&self.text, Typed::Office(o) if o.text.is_some() && o.settled().is_some_and(|rest| !rest.is_zero()))
    }

    /// A file of its own with a newer thing to write than the one written
    /// last, within that one's rest: it stays as it was written, and how long
    /// until it may be written is said. One of a file saved since is no longer
    /// what to come back to, and waits for nothing.
    pub(crate) fn held_by(&mut self, last: &Draft) -> Option<Duration> {
        let (Typed::Office(new), Typed::Office(old)) = (&self.text, &last.text) else { return None };
        // A long table is not asked for its words while it rests, so it is the
        // last one with or without newer ones (`Pane::unsaved`).
        if self.base != last.base || (Arc::ptr_eq(new, old) && old.text.is_none()) {
            return None;
        }
        let rest = old.settled().filter(|rest| !rest.is_zero())?;
        *self = last.clone();
        Some(rest)
    }

    /// Whether this can be put in the list at once: an Office file not
    /// written yet is as it was last written, if it was.
    pub(crate) fn written_or(&mut self, last: Option<&Draft>) -> bool {
        let Typed::Office(new) = &self.text else { return true };
        // A text takes no longer than its bytes do.
        if new.settled().is_some() || (new.text.is_some() && new.settle().is_some()) {
            return true;
        }
        match last.filter(|l| matches!(&l.text, Typed::Office(old) if old.settled().is_some()) || matches!(l.text, Typed::Copy(..))) {
            Some(last) => {
                *self = last.clone();
                true
            }
            None => false,
        }
    }

    /// The Office file this is, to be read in the file's place.
    pub(crate) fn copy(&self) -> Option<PathBuf> {
        match &self.text {
            Typed::Copy(file, _) => Some(copies().join(&**file)),
            _ => None,
        }
    }
}

/// An Office draft that could not be read back is left where it is, under a
/// name nothing takes away, and the person is told where.
pub(crate) fn unread(copy: &Path) -> PathBuf {
    let to = copy.with_file_name(format!("unread-{}", copy.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
    match std::fs::rename(copy, &to) {
        Ok(()) => to,
        Err(_) => copy.to_path_buf(),
    }
}

pub(crate) fn drafts_path() -> PathBuf {
    file_core::paths::state_dir().join("drafts.json")
}

/// Whether a row of `state/drafts.json` is another copy's that is
/// running now: its drafts are its own, still being typed in, and
/// neither taken up here nor written over. A row with no writer is from
/// a copy from before rows had one: another copy's while one runs
/// (`others_running`), which may be that one, else no one's.
pub(crate) fn row_is_live_other(row: &serde_json::Value, own: u32, alive: &dyn Fn(u32) -> bool, others_running: bool) -> bool {
    match row.get("pid").and_then(|p| p.as_u64()) {
        Some(pid) => u32::try_from(pid).is_ok_and(|pid| pid != own && alive(pid)),
        None => others_running,
    }
}

/// The drafts this launch takes up: those of a copy that is no longer
/// running, which ended with no moment to ask (`keep_drafts`). Another
/// copy running now beside this one (the installed app beside a build)
/// writes to the same file, and its drafts are not left over: taken up,
/// a file saved there later showed here as not saved, with the older
/// words.
pub(crate) fn drafts_left(rows: &[serde_json::Value], own: u32, alive: &dyn Fn(u32) -> bool, others_running: bool) -> HashMap<PathBuf, Draft> {
    rows.iter()
        .filter(|row| !row_is_live_other(row, own, alive, others_running))
        .filter_map(|row| {
            let path = PathBuf::from(row.get("path")?.as_str()?);
            let base = row.get("secs").and_then(|s| s.as_u64()).map(|secs| std::time::UNIX_EPOCH + Duration::new(secs, row.get("nanos").and_then(|n| n.as_u64()).unwrap_or(0) as u32));
            let mut words = None;
            if let Some(file) = row.get("copy").and_then(|f| f.as_str()) {
                let file = Path::new(file).file_name()?.to_str()?;
                if Path::new(file).extension().is_some_and(|e| e == TEXT) {
                    words = Some(std::fs::read_to_string(copies().join(file)).ok()?);
                }
                if words.is_none() {
                    return copies().join(file).is_file().then(|| (path, Draft { text: Typed::Copy(file.into(), row.get("whole").and_then(|w| w.as_bool()).unwrap_or(true)), base }));
                }
            }
            let text = match words {
                Some(words) => words,
                None => row.get("text")?.as_str()?.to_string(),
            };
            // One the file already holds is nothing to save: the app was
            // quit between the save and the next writing of this list.
            if std::fs::read(&path).is_ok_and(|on_disk| file_core::coding::holds(&on_disk, &text)) {
                return None;
            }
            Some((path, Draft { text: Typed::Text(text.into()), base }))
        })
        .collect()
}

/// A row of the drafts file as who wrote it and the file it is for.
pub(crate) fn row_key(row: &serde_json::Value) -> (Option<u64>, Option<String>) {
    (row.get("pid").and_then(|p| p.as_u64()), row.get("path").and_then(|p| p.as_str()).map(str::to_string))
}

/// What `state/drafts.json` is written as: this copy's drafts, each
/// with its writer, and every other row but those this launch took up.
/// Another copy's are its own to change, and one that ended left its
/// own for its next launch: written over here, a build relaunched
/// beside the installed app lost what it had kept.
pub(crate) fn drafts_rows(all: &HashMap<PathBuf, Draft>, on_disk: &[serde_json::Value], own: u32, taken: &[(Option<u64>, Option<String>)]) -> Vec<serde_json::Value> {
    let mut rows: Vec<serde_json::Value> = on_disk.iter().filter(|row| row_key(row).0 != Some(own as u64) && !taken.contains(&row_key(row))).cloned().collect();
    rows.extend(all.iter().filter_map(|(path, d)| {
        let since = d.base.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        let mut row = serde_json::json!({ "path": path.to_string_lossy(), "secs": since.map(|s| s.as_secs()), "nanos": since.map(|s| s.subsec_nanos()), "pid": own });
        let copy = match &d.text {
            Typed::Copy(file, whole) => Some((file.clone(), *whole)),
            Typed::Office(o) => match o.settle() {
                Some(wrote) => Some((wrote.file.clone(), o.whole)),
                // One that could not be written leaves the one before it.
                None => return on_disk.iter().find(|r| r.get("copy").is_some() && row_key(r) == (Some(own as u64), Some(path.to_string_lossy().to_string()))).cloned(),
            },
            _ => None,
        };
        match copy {
            Some((file, whole)) => {
                row["copy"] = file.to_string().into();
                row["whole"] = whole.into();
            }
            None => row["text"] = d.text.to_string().into(),
        }
        Some(row)
    }));
    rows
}

/// The copies no row names any more, of this copy or of one that has ended:
/// another one running may be about to name its own.
fn sweep(rows: &[serde_json::Value], own: u32, alive: &dyn Fn(u32) -> bool) {
    let named: Vec<&str> = rows.iter().filter_map(|r| r.get("copy")?.as_str()).collect();
    for file in std::fs::read_dir(copies()).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().to_string();
        let Some(by) = name.split_once('-').and_then(|(pid, _)| pid.parse::<u32>().ok()) else { continue };
        if !named.contains(&name.as_str()) && (by == own || !alive(by)) && !held().contains(&name) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

impl Pane {
    /// ⌘S: what is in the file's editor goes to the file. A file that
    /// was written by someone else since it was read here (the agent,
    /// most often) is not written over at the first asking: the row
    /// under the composer says so, and a second ⌘S does it.
    ///
    /// A language with a formatter is put in its form first
    /// (`file_core::format`: R, by Air), in the editor as one step of
    /// undo and then on disk. A file its formatter cannot read is saved
    /// as it is, and the row says why it was not formatted.
    /// The Word document showing is written to its file. Whether it was.
    pub(crate) fn save_word(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pane) = self.word.clone() else { return false };
        let (path, mtime) = (pane.read(cx).path.clone(), pane.read(cx).mtime);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let on_disk = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        if on_disk != mtime && self.conflict != Some(on_disk) {
            self.conflict = Some(on_disk);
            cx.emit(PaneEvent::Bad(tf("{name} changed on disk since it was opened. Save again to write over it.", &[("name", &name)])));
            cx.notify();
            return false;
        }
        self.conflict = None;
        let saved = pane.update(cx, |pane, cx| pane.save(cx));
        if let Err(why) = &saved {
            cx.emit(PaneEvent::Bad(tf("{name} could not be saved: {e}", &[("name", &name), ("e", why)])));
        }
                cx.notify();
        saved.is_ok()
    }

    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.looked {
            return;
        }
        // One with no place yet asks for it, and so does one of a kind that
        // is only read, once it has changes.
        // Words still in a cell go in first; the workbook may refuse them.
        if self.grid().cloned().is_some_and(|g| !g.update(cx, |g, cx| g.finish(cx))) {
            return;
        }
        if self.untitled.is_some() || (self.written_as(cx).is_some() && self.dirty(cx)) {
            if self.word.as_ref().is_some_and(|w| w.read(cx).left_out()) {
                let name = self.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                cx.emit(PaneEvent::Bad(tf("Saved over, {name} would lose headers, equations or its layout. Save it under another name.", &[("name", &name)])));
            }
            cx.emit(PaneEvent::SaveAs);
            return;
        }
        if self.word.as_ref().is_some_and(|w| w.read(cx).dirty()) && self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Word)) {
            self.save_word(cx);
            return;
        }
        if let Some(grid) = self.grid().cloned() {
            if grid.read(cx).dirty(cx) {
                self.save_grid(cx);
            }
            return;
        }
        if let Some(deck) = self.deck() {
            if deck.read(cx).dirty() {
                self.save_deck(cx);
            }
            return;
        }
        if let Some(reader) = self.reader.clone() {
            if reader.read(cx).dirty() {
                self.save_pdf(cx);
            }
            return;
        }
        if self.formatting {
            return;
        }
        let Some(ed) = self.editor.as_ref().filter(|ed| ed.dirty(cx)) else { return };
        let (path, text, lang) = (ed.path.clone(), ed.state.read(cx).value().to_string(), ed.lang);
        // Moved a moment ago, it is written where it went.
        if !path.exists() {
            if let Some(to) = self.where_it_went(&path) {
                self.moved(to, cx);
            }
        }
        // Off in Settings, a file is saved as typed. On, its formatter
        // runs on a thread of its own and the file is written when it
        // answers: a program can take seconds.
        let on = self.cfg.formats.clone();
        if !file_core::format::listed(lang).is_some_and(|l| on.iter().any(|k| k == l.key)) {
            self.write_typed(text, Ok(None), window, cx);
            return;
        }
        self.formatting = true;
        let typed = text.clone();
        let forming = cx.background_executor().spawn(async move { formatted(lang, &path, &text, &on) });
        cx.spawn_in(window, async move |this, cx| {
            let formed = forming.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.formatting = false;
                this.write_typed(typed, formed, window, cx);
                cx.emit(PaneEvent::Saved);
            });
        })
        .detach();
    }

    /// The formatter there is for what is in the editor, by its key.
    pub(crate) fn form_key(&self) -> Option<&'static str> {
        self.editor.as_ref().filter(|ed| ed.saved.is_some()).and_then(|ed| file_core::format::listed(ed.lang)).map(|l| l.key)
    }

    /// The text put in its formatter's form where it stands, with no save,
    /// as one step of undo.
    pub(crate) fn form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.form_key().filter(|_| !self.formatting) else { return };
        let Some(ed) = self.editor.as_ref() else { return };
        let (path, text, lang) = (ed.path.clone(), ed.state.read(cx).value().to_string(), ed.lang);
        self.formatting = true;
        let typed = text.clone();
        let forming = cx.background_executor().spawn(async move { formatted(lang, &path, &text, &[key.to_string()]) });
        cx.spawn_in(window, async move |this, cx| {
            let formed = forming.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.formatting = false;
                if let Err(why) = this.take_form(&typed, formed, window, cx) {
                    let name = this.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    cx.emit(PaneEvent::Bad(tf("{name} could not be tidied up: {why}.", &[("name", &name), ("why", &why)])));
                }
                cx.emit(PaneEvent::Changed);
                cx.notify();
            });
        })
        .detach();
    }

    /// A formatter's answer taken into the editors, where what it was given
    /// still stands: text typed since is let be. The text as it is after.
    fn take_form(&mut self, typed: &str, formed: Result<Option<String>, String>, window: &mut Window, cx: &mut Context<Self>) -> Result<Option<String>, String> {
        let Some(ed) = self.editor.as_ref() else { return Ok(None) };
        let text = ed.state.read(cx).value().to_string();
        if text != typed {
            return Ok(None);
        }
        let Some(formed) = formed? else { return Ok(None) };
        // The caret goes with the words it was in, and only the stretch
        // that differs is written.
        let formed = file_core::coding::keep_ends(&text, &formed);
        ed.state.update(cx, |s, cx| {
            let caret = file_core::format::carry_caret(&text, &formed, s.cursor());
            if let Some((span, with)) = difference(&text, &formed) {
                s.replace_bytes(span, &with, caret, window, cx);
            }
        });
        if let Some(editor) = self.rendered() {
            let plain = file_core::coding::plain_ends;
            editor.update(cx, |e, cx| {
                let caret = file_core::format::carry_caret(&plain(&text), &plain(&formed), e.caret_byte());
                e.replace_text_quietly(&formed, false, cx);
                e.carry_selection(caret..caret, cx);
            });
            if let Some(c) = self.doc_canvas.as_mut() {
                c.held = Held::new(formed.as_str());
            }
        }
        Ok(Some(formed))
    }

    /// The editor's text written to its file, in its formatter's form
    /// where `formed` has it for `typed`, the text the formatter was
    /// given. Text typed since is written as it is, unformatted: the next
    /// save forms it.
    pub(super) fn write_typed(&mut self, typed: String, formed: Result<Option<String>, String>, window: &mut Window, cx: &mut Context<Self>) {
        let (unformatted, formed) = match self.take_form(&typed, formed, window, cx) {
            Ok(formed) => (None, formed),
            Err(why) => (Some(why), None),
        };
        let Some(ed) = self.editor.as_ref() else { return };
        let path = ed.path.clone();
        let text = formed.unwrap_or_else(|| ed.state.read(cx).value().to_string());
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let on_disk = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        // One that is gone is written anew: there is nothing to write over.
        if on_disk.is_some() && on_disk != ed.mtime && self.conflict != Some(on_disk) {
            self.conflict = Some(on_disk);
            cx.emit(PaneEvent::Bad(tf("{name} changed on disk since it was opened. Save again to write over it.", &[("name", &name)])));
            cx.notify();
            return;
        }
        let coding = self.view.as_ref().map(|v| v.coding).unwrap_or_default();
        let (bytes, coding) = coding.write(&text);
        // Written in place, so the file keeps its permissions.
        if let Err(e) = std::fs::write(&path, bytes) {
            cx.emit(PaneEvent::Bad(tf("{name} could not be saved: {e}", &[("name", &name), ("e", &e)])));
            cx.notify();
            return;
        }
        self.conflict = None;
        // What is typed from here on is a step of undo of its own, so one
        // step back is the file as saved.
        if let Some(ed) = self.editor.as_ref() {
            ed.state.update(cx, |s, _| s.end_undo_step());
        }
        // Put here and now, not as `show_file` reads: what follows takes
        // the editor's key from the file as saved, and a key from before
        // it would make the editor again.
        self.reads += 1;
        self.reading = false;
        self.put(written_view(&path, &text, coding), cx);
        // The editor is the one for what the file now holds: it is not
        // made again, and the caret and the undo history stay.
        let want = self.editor_want();
        if let Some(ed) = self.editor.as_mut() {
            ed.saved = Some(Held::new(text.as_str()));
            ed.mtime = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
            if let Some(want) = want.filter(|w| w.path == ed.path) {
                ed.key = want.key;
            }
        }
        self.read_base(path.clone(), cx);
        cx.emit(PaneEvent::Changed);
        if let Some(why) = unformatted {
            cx.emit(PaneEvent::Bad(tf("{name} is saved but not formatted: {why}.", &[("name", &name), ("why", &why)])));
        }
        cx.notify();
    }

    /// The PDF showing is written to its file. Whether it was.
    pub(crate) fn save_pdf(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(reader) = self.reader.clone() else { return false };
        let path = self.path.clone();
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let on_disk = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        if !reader.read(cx).stands() && self.conflict != Some(on_disk) {
            self.conflict = Some(on_disk);
            cx.emit(PaneEvent::Bad(tf("{name} changed on disk since it was opened. Save again to write over it.", &[("name", &name)])));
            cx.notify();
            return false;
        }
        self.conflict = None;
        let saved = reader.update(cx, |r, cx| r.save(cx));
        if let Err(why) = &saved {
            cx.emit(PaneEvent::Bad(tf("{name} could not be saved: {e}", &[("name", &name), ("e", why)])));
        }
        cx.notify();
        saved.is_ok()
    }

    /// The file written at another path, which it is from now on. Whether
    /// it was.
    pub fn save_as(&mut self, to: &Path, cx: &mut Context<Self>) -> bool {
        if self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Word)) {
            let Some(pane) = self.word.clone() else { return false };
            let saved = pane.update(cx, |w, cx| w.save_as(to, cx));
            if let Err(e) = saved {
                self.could_not(to, &e, cx);
                return false;
            }
            self.untitled = None;
            self.moved(to.to_path_buf(), cx);
            return true;
        }
        // A table shown as its text is written by its grid too, which knows
        // each kind of file.
        if self.raw && self.sheet.is_some() && self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Grid(_))) {
            self.grid_turn(false, cx);
        }
        if let Some(grid) = self.sheet.clone().filter(|_| self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Grid(_)))) {
            if !grid.update(cx, |g, cx| g.finish(cx)) {
                return false;
            }
            if let Err(e) = grid.update(cx, |s, cx| s.save_as(to, cx)) {
                self.could_not(to, &e, cx);
                return false;
            }
            // Another kind of file is a copy, and this one stays.
            if grid.read(cx).path == to {
                self.untitled = None;
                self.moved(to.to_path_buf(), cx);
                self.grid_saved(to, cx);
            } else {
                cx.emit(PaneEvent::Done(tf("Saved a copy as {name}.", &[("name", &to.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())])));
            }
            cx.notify();
            return true;
        }
        if let Some(reader) = self.reader.clone().filter(|r| r.read(cx).dirty()) {
            if let Err(e) = reader.update(cx, |r, cx| r.save_as(to, cx)) {
                self.could_not(to, &e, cx);
                return false;
            }
            self.moved(to.to_path_buf(), cx);
            return true;
        }
        if let Some(deck) = self.deck().cloned() {
            if let Err(e) = deck.update(cx, |d, cx| d.save_as(to, cx)) {
                self.could_not(to, &e, cx);
                return false;
            }
            self.untitled = None;
            self.moved(to.to_path_buf(), cx);
            return true;
        }
        let coding = self.view.as_ref().map(|v| v.coding).unwrap_or_default();
        let typed = self.editor.as_ref().filter(|ed| ed.saved.is_some()).map(|ed| ed.state.read(cx).value().to_string());
        let wrote = match &typed {
            Some(text) => {
                let (bytes, coding) = coding.write(text);
                std::fs::write(to, bytes).map(|_| Some(coding))
            }
            None => std::fs::copy(&self.path, to).map(|_| None),
        };
        let coding = match wrote {
            Ok(coding) => coding,
            Err(e) => {
                self.could_not(to, &e.to_string(), cx);
                return false;
            }
        };
        let untitled = self.untitled.take().is_some();
        let lang = |p: &Path| file_core::files::lang_for_path(&p.to_string_lossy());
        let same = lang(&self.path) == lang(to) && !untitled;
        self.moved(to.to_path_buf(), cx);
        if !same {
            // Another kind of file now: its colors, its ways to show.
            (self.editor, self.doc_canvas) = (None, None);
        } else if let Some(ed) = self.editor.as_mut() {
            ed.saved = Some(Held::of(ed.state.read(cx).text()));
            ed.mtime = std::fs::metadata(to).ok().and_then(|m| m.modified().ok());
        }
        self.reads += 1;
        self.reading = false;
        self.put(typed.zip(coding).map_or_else(|| read_file_safe(to), |(text, coding)| written_view(to, &text, coding)), cx);
        if let (Some(want), Some(ed)) = (self.editor_want(), self.editor.as_mut()) {
            ed.key = want.key;
        }
        cx.emit(PaneEvent::Changed);
        cx.notify();
        true
    }

    fn could_not(&self, path: &Path, why: &str, cx: &mut Context<Self>) {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        cx.emit(PaneEvent::Bad(tf("{name} could not be saved: {e}", &[("name", &name), ("e", &why)])));
    }

    /// What was typed is dropped: the editor goes back to what the file
    /// holds, as one step, so even this can be undone while it shows.
    pub fn revert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft = None;
        self.reader = None;
        self.deck = Default::default();
        if self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Word)) {
            self.word = None;
            self.word_scroll = None;
            return;
        }
        self.sheet = None;
        if let Some((state, saved)) = self.editor.as_ref().and_then(|ed| Some((ed.state.clone(), ed.saved.as_ref()?.whole()))) {
            state.update(cx, |s, cx| {
                let len = s.text().len();
                s.replace_bytes(0..len, &saved, 0, window, cx);
            });
            cx.emit(PaneEvent::Changed);
        }
    }

    /// What is typed and not saved, for the drafts; `last` is what was
    /// written down of this file last.
    pub(crate) fn unsaved(&self, last: Option<&Draft>, cx: &App) -> Option<Draft> {
        if let Some(word) = self.word_here().map(|w| w.read(cx)).filter(|w| w.dirty()) {
            return Some(Draft { text: Typed::Office(word.draft()), base: word.mtime });
        }
        if let Some(deck) = self.deck().map(|d| d.read(cx)).filter(|d| d.dirty()) {
            return Some(Draft { text: Typed::Office(deck.draft()?), base: deck.mtime });
        }
        if let Some(reader) = self.reader.as_ref().map(|r| r.read(cx)).filter(|r| r.dirty()) {
            return match reader.draft().filter(|_| !reader.restoring()) {
                Some(kept) => Some(Draft { text: Typed::Office(kept), base: reader.mtime() }),
                None => self.draft.clone(),
            };
        }
        if let Some(grid) = self.grid().map(|g| g.read(cx)).filter(|g| g.dirty(cx)) {
            if grid.data.book().is_some() {
                // One that opened with a password is not written down
                // without it.
                return (!self.secret).then(|| Some(Draft { text: Typed::Office(grid.draft(cx)?), base: grid.mtime })).flatten();
            }
            // A long one's words are put together only to be written.
            if let Some(last) = last.filter(|l| l.base == grid.mtime && l.rests()) {
                return Some(last.clone());
            }
            return grid.text_typed(cx).map(|text| Draft { text: Typed::Text(text), base: grid.mtime }.apart(last));
        }
        if self.let_go {
            return None;
        }
        if let Some(taken) = &self.taken {
            let base = self.editor.as_ref().map_or_else(|| self.view.as_ref().and_then(|v| v.mtime), |ed| ed.mtime);
            return self.dirty(cx).then(|| Draft { text: Typed::Text(taken.text.as_str().into()), base }.apart(last));
        }
        // Under a grid the editor has the text as it last showed it.
        if let Some(ed) = self.editor.as_ref().filter(|ed| self.grid().is_none() && ed.dirty(cx)) {
            return Some(Draft { text: Typed::Rope(ed.state.read(cx).text().clone()), base: ed.mtime }.apart(last));
        }
        self.draft.clone().map(|d| d.apart(last))
    }

    /// Whether the file has changes that are not saved.
    pub fn dirty(&self, cx: &App) -> bool {
        if let Some(grid) = self.grid() {
            return grid.read(cx).dirty(cx);
        }
        let typed = match &self.taken {
            Some(taken) => self.text_saved().is_none_or(|saved| *saved != *taken.text),
            None => self.editor.as_ref().is_some_and(|ed| ed.dirty(cx)),
        };
        typed && !self.let_go || self.draft.is_some() || self.word.as_ref().is_some_and(|w| w.read(cx).dirty()) || self.deck().is_some_and(|d| d.read(cx).dirty()) || self.reader.as_ref().is_some_and(|r| r.read(cx).dirty())
    }
}

/// Whether another copy of the app is running on this machine now. Off Unix none is
/// known.
fn other_running() -> bool {
    cfg!(unix) && file_core::process::command("pgrep").args(["-x", crate::app()]).output().is_ok_and(|o| o.status.success())
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 is sent to nothing; it only asks.
    i32::try_from(pid).is_ok_and(|pid| unsafe { libc::kill(pid, 0) } == 0)
}

#[cfg(not(unix))]
fn alive(_: u32) -> bool {
    false
}

/// The rows this launch took up (`load_drafts`): written again as this
/// copy's, so they leave the file under their old writer.
static TAKEN: std::sync::OnceLock<Vec<(Option<u64>, Option<String>)>> = std::sync::OnceLock::new();

/// The drafts kept from the last run. Nothing is looked for, and no
/// process run, where there are none.
pub fn load_drafts() -> HashMap<PathBuf, Draft> {
    let Some(serde_json::Value::Array(rows)) = file_core::paths::read_json(&drafts_path()) else { return HashMap::new() };
    if rows.is_empty() {
        return HashMap::new();
    }
    let (own, others) = (std::process::id(), other_running());
    let _ = TAKEN.set(rows.iter().filter(|row| !row_is_live_other(row, own, &alive, others)).map(row_key).collect());
    drafts_left(&rows, own, &alive, others)
}

/// The drafts are written one writing after another, on whatever thread, and
/// one asked for before the last that was written is let go: words the
/// person threw away do not come back from a writing that was still on its
/// way.
static WRITTEN: std::sync::Mutex<u64> = std::sync::Mutex::new(0);

/// A turn at writing the drafts, taken as what is to be written is.
pub(crate) fn drafts_turn() -> u64 {
    static TURNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    TURNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// This copy's drafts written down.
///
/// An Office file's copy is written first, before the turn is held: a long
/// one takes a moment, and the window's own thread may want the turn.
pub(crate) fn write_drafts(turn: u64, all: &HashMap<PathBuf, Draft>) -> std::io::Result<()> {
    for draft in all.values() {
        if let Typed::Office(office) = &draft.text {
            office.settle();
        }
    }
    let mut last = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    if turn < *last {
        return Ok(());
    }
    *last = turn;
    let on_disk = match file_core::paths::read_json(&drafts_path()) {
        Some(serde_json::Value::Array(rows)) => rows,
        _ => Vec::new(),
    };
    let rows = drafts_rows(all, &on_disk, std::process::id(), TAKEN.get().map(Vec::as_slice).unwrap_or_default());
    let rows = serde_json::Value::Array(rows);
    file_core::paths::write_json(&drafts_path(), &rows)?;
    sweep(rows.as_array().map(Vec::as_slice).unwrap_or_default(), std::process::id(), &alive);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Draft, Office, Typed, copies, drafts_left, drafts_path, drafts_turn, rest_after, write_drafts};
    use crate::pane::{FileBody, read_drafted};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::time::Duration;
    use serde_json::json;

    /// A change in a kind's own pane is told on: let be, its draft waited
    /// for something else in the window to be said.
    #[test]
    fn every_kind_says_it_changed() {
        for src in [include_str!("../pane.rs"), include_str!("deck.rs"), include_str!("grid.rs")] {
            assert!(!src.contains(concat!("Dirty", " => {}")));
        }
    }

    /// The data folder is the whole process's, so what writes in it is one
    /// test.
    #[test]
    fn an_office_file_comes_back_as_it_was_left() {
        let home = std::env::temp_dir().join(format!("file-view-drafts-{}", std::process::id()));
        // SAFETY: the one test here that writes in the data folder.
        file_core::install(file_core::Product { name: "Files", version: "0", root: || std::env::temp_dir().join(format!("file-view-drafts-{}", std::process::id())) });
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files");
        let own = std::process::id();
        let gone = |_: u32| false;
        let on_disk = || match file_core::paths::read_json(&drafts_path()) {
            Some(serde_json::Value::Array(rows)) => rows,
            _ => Vec::new(),
        };
        let files = || std::fs::read_dir(copies()).into_iter().flatten().flatten().count();
        let kept = |path: &Path| drafts_left(&on_disk(), own + 1, &gone, false).remove(path).and_then(|d| d.copy()).expect("a copy");

        // A Word document written in, and a workbook.
        let word = samples.join("business-letter.docx");
        let mut session = wordcraft_engine::Session::new(crate::word::read(&word).unwrap());
        session.run("text.insert", &json!({"text": "Left here"})).unwrap();
        let doc = session.doc.clone();
        let words = Office::new("docx", true, move || wordcraft_engine::io::save_bytes("a.docx", &doc));

        let book = samples.join("financial-model-five-year.xlsx");
        let Ok(crate::sheet::Read::Book(b, _)) = crate::sheet::read(&book, None) else { panic!() };
        let wb = b.wb.clone();
        let cells = Office::new("xlsx", true, move || gridcraft_engine::io::save_bytes(&wb, "a.xlsx").map_err(|e| e.to_string()));

        let mut all: HashMap<PathBuf, Draft> = [(&word, words), (&book, cells)].into_iter().map(|(path, o)| (path.clone(), Draft { text: Typed::Office(o), base: None })).collect();
        write_drafts(drafts_turn(), &all).unwrap();
        assert_eq!(files(), 2);
        let doc = crate::word::read(&kept(&word)).unwrap();
        assert!(doc.plain_text(wordcraft_doc::StoryRef::Body).contains("Left here"));
        assert!(crate::sheet::read(&kept(&book), None).is_ok());

        // Written again unchanged, the copies are the same ones.
        let was = kept(&word);
        write_drafts(drafts_turn(), &all).unwrap();
        assert_eq!(kept(&word), was);

        // One that cannot be written leaves the one before it.
        let bad = Office::new("docx", true, || panic!("the engine's"));
        all.insert(word.clone(), Draft { text: Typed::Office(bad), base: None });
        write_drafts(drafts_turn(), &all).unwrap();
        assert_eq!(kept(&word), was);

        // Saved or thrown away, its copy goes with it.
        all.remove(&word);
        write_drafts(drafts_turn(), &all).unwrap();
        assert!(!was.exists());
        assert_eq!(files(), 1);

        // One that cannot be read back is left under another name, which no
        // sweep takes, and the file itself is read.
        let copy = kept(&book);
        std::fs::write(&copy, "cut short").unwrap();
        let (view, left) = read_drafted(&book, Some(copy.clone()), None);
        assert!(matches!(view.body, FileBody::Grid(_)));
        assert!(left.as_ref().is_some_and(|l| l.is_file()) && !copy.exists());
        all.clear();
        write_drafts(drafts_turn(), &all).unwrap();
        assert!(left.unwrap().is_file());

        // A long text is in a file of its own, once for the same words, waits
        // out its rest before the next, and comes back as the text it was. A
        // short one is in the list.
        let table = home.join("long.csv");
        let long: std::sync::Arc<str> = "a,b\n".repeat(1_500_000).into();
        let typed = |text: &std::sync::Arc<str>, last: Option<&Draft>, base| Draft { text: Typed::Text(text.clone()), base }.apart(last);
        let first = typed(&long, None, None);
        assert!(typed(&"a,b\n".into(), None, None).copy().is_none() && first.is(&typed(&long, Some(&first), None)));
        all.insert(table.clone(), first.clone());
        write_drafts(drafts_turn(), &all).unwrap();
        assert!(std::fs::metadata(drafts_path()).unwrap().len() < 1000 && first.rests());
        let newer: std::sync::Arc<str> = format!("{long}c,d\n").into();
        assert!(typed(&newer, Some(&first), None).held_by(&first).is_some());
        assert!(typed(&newer, Some(&first), Some(std::time::UNIX_EPOCH)).held_by(&first).is_none(), "the file was saved since");
        let mut asked = typed(&newer, Some(&first), None);
        assert!(asked.written_or(Some(&first)), "written there and then as the app ends");
        all.insert(table.clone(), asked);
        write_drafts(drafts_turn(), &all).unwrap();
        let back = drafts_left(&on_disk(), own + 1, &gone, false).remove(&table).unwrap();
        assert!(back.text.to_string() == *newer);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// A file read, one word typed in it and saved, twice: nothing but the
    /// word is other than it was.
    #[test]
    fn a_save_writes_the_file_as_it_was_written() {
        let dir = std::env::temp_dir().join(format!("file-view-saves-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let save = |path: &Path, view: &crate::pane::FileView, text: &str| {
            let (bytes, coding) = view.coding.write(text);
            std::fs::write(path, bytes).unwrap();
            crate::pane::written_view(path, text, coding)
        };
        for (name, bytes, typed, want) in [
            ("a.txt", &b"one\r\ntwo\r\n"[..], "\u{e9}", &b"\xc3\xa9one\r\ntwo\r\n"[..]),
            ("a.md", b"# one\r\rtwo\r", "x", b"x# one\r\rtwo\r"),
            ("b.txt", b"na\xefve \r\n", "cr\u{e9}\u{e9}e cr\u{e9}\u{e9}e ", b"cr\xe9\xe9e cr\xe9\xe9e na\xefve \r\n"),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            let view = crate::pane::read_file(&path);
            let source = view.source.clone().unwrap();
            assert!(!source.contains('\r'), "{name}");
            let text = format!("{typed}{source}");
            let again = save(&path, &save(&path, &view, &text), &text);
            assert_eq!(std::fs::read(&path).unwrap(), want, "{name}");
            assert_eq!((again.source.as_deref(), again.coding), (Some(text.as_str()), view.coding));
        }
        // One cut in a character is read, and never written.
        let path = dir.join("cut.log");
        std::fs::write(&path, &"第一行\n第二行".as_bytes()[..18]).unwrap();
        let view = crate::pane::read_file(&path);
        assert!(view.source.is_none() && matches!(view.body, FileBody::Code(ref text, ..) if text.starts_with("第一行")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_long_document_rests_between_its_copies() {
        assert!(rest_after(Duration::from_millis(5), 30_000) < Duration::from_secs(1));
        assert_eq!(rest_after(Duration::from_millis(400), 100_000), Duration::from_secs(8));
        assert_eq!(rest_after(Duration::from_millis(400), 80_000_000), Duration::from_secs(20));
        assert_eq!(rest_after(Duration::from_secs(60), 1), Duration::from_secs(120));
    }
}
