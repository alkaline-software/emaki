//! A notebook's code run: which kernel, which cell is at it and which wait,
//! and what each prints as it comes. Nothing is started but by a press, and
//! the kernel is gone with the pane.
//!
//! What a cell prints is held here while it runs, and written in the
//! notebook, one step of its undo, once the cell is over. Its line in the text
//! (`<!-- output name -->`) is there from the press on, so nothing moves as
//! the first of it comes, and a cell is known by that name whatever is typed
//! round it meanwhile.

use std::cell::RefCell;
use std::collections::VecDeque;

use file_core::jupyter::{Kernel, Said, Spec};
use file_core::notebook::{self, Kind};
use futures::StreamExt as _;
use serde_json::Value;

use super::*;
use crate::i18n::tf;

actions!(notebook, [RunCell, RunCellOn]);

/// The key context of a pane whose file is a notebook, over the pane's own.
pub(crate) const CONTEXT: &str = "Notebook";

/// The keys of a cell, which come before the editor's own for them.
pub(crate) fn key_bindings() -> Vec<KeyBinding> {
    let on = Some("Notebook > LiveEditor");
    vec![KeyBinding::new("shift-enter", RunCellOn, on), KeyBinding::new("secondary-enter", RunCell, on)]
}

/// How often what comes is drawn, at most.
const BREATH: Duration = Duration::from_millis(40);

/// A cell at work, or waiting to be.
#[derive(Clone, Default)]
pub(crate) struct Live {
    pub(crate) count: Option<u64>,
    pub(crate) outputs: Vec<Value>,
    /// Its code has been given to the kernel.
    pub(crate) runs: bool,
    /// What it shows is from the time before: it goes as the first new thing comes.
    pub(crate) old: bool,
}

#[derive(Default)]
pub(crate) struct Runs {
    kernel: Option<Kernel>,
    spec: Option<Spec>,
    /// The kernel has said that it can be asked.
    ready: bool,
    /// Which kernel this is, counted: what one before it still says is passed over.
    turn: usize,
    /// The cells waiting, by their names, the next first.
    waiting: VecDeque<String>,
    /// The one at work, and the request it is.
    now: Option<(String, String)>,
    live: HashMap<String, Live>,
    /// One chosen in the menu, till it is taken up.
    pub(crate) chosen: Option<String>,
    /// Counts what changed in what is drawn of them.
    rev: u64,
    /// The name of the kernel the notebook says it is run in, and of which text that was read.
    told: Option<(usize, Option<SharedString>)>,
    /// How tall what each cell printed stands, as it was last drawn at rest: it takes no less room while the cell runs again, or the page would close up and open.
    tall: Rc<RefCell<HashMap<String, f32>>>,
    /// The window it is shown in.
    window: Option<AnyWindowHandle>,
}

impl Runs {
    pub(crate) fn rev(&self) -> u64 {
        self.rev
    }

    pub(crate) fn live(&self, name: &str) -> Option<&Live> {
        self.live.get(name)
    }

    /// See `tall`.
    pub(crate) fn tall(&self) -> Rc<RefCell<HashMap<String, f32>>> {
        self.tall.clone()
    }

    /// Whether a cell is at work or waits.
    pub(crate) fn busy(&self) -> bool {
        self.now.is_some() || !self.waiting.is_empty()
    }

    pub(crate) fn there(&self) -> bool {
        self.kernel.is_some()
    }

    fn changed(&mut self) {
        self.rev += 1;
    }
}

impl Pane {
    /// Whether the file showing is a notebook whose cells can be run here.
    pub(crate) fn runs_cells(&self) -> bool {
        file_core::jupyter::HERE && doc::notebook(&self.path) && !self.reading_only && !self.looked && self.framed.is_none() && self.doc_editable()
    }

    /// Before a frame: the window it is in, and the marks on the cells' code.
    pub(crate) fn runs_sync(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !doc::notebook(&self.path) {
            return;
        }
        self.runs.window = Some(window.window_handle());
        let Some(editor) = self.doc_canvas.as_ref().map(|c| c.editor.clone()) else { return };
        let busy = self.runs_cells().then(|| {
            // Looked for in the text only while there is something to find.
            if self.runs.live.is_empty() {
                return Vec::new();
            }
            let text = editor.read(cx).text();
            notebook::cells(&text).into_iter().filter(|c| c.output.as_ref().is_some_and(|o| self.runs.live.contains_key(o))).map(|c| c.lines.start).collect()
        });
        editor.update(cx, |e, cx| e.set_code_run(busy, cx));
    }

    /// The kernel's name, for the row of tools: the one at work, or the one the notebook names.
    pub(crate) fn kernel_title(&mut self) -> Option<SharedString> {
        if let Some(spec) = &self.runs.spec {
            return Some(spec.title.clone().into());
        }
        let held = self.doc_canvas.as_ref()?.held.whole();
        let of = Arc::as_ptr(&held) as *const u8 as usize;
        if self.runs.told.as_ref().is_none_or(|(was, _)| *was != of) {
            let title = serde_json::from_str::<Value>(&held).ok().and_then(|v| v.pointer("/metadata/kernelspec/display_name")?.as_str().map(|s| SharedString::from(s.to_string())));
            self.runs.told = Some((of, title));
        }
        self.runs.told.as_ref().and_then(|(_, title)| title.clone())
    }

    /// The cell the caret is in, run; `on` goes to the next one after it, and makes one where it was the last. False where the caret is in no code, with nothing done.
    pub(crate) fn run_here(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.runs_cells() {
            return false;
        }
        let Some(editor) = self.canvas() else { return false };
        let (text, line) = {
            let e = editor.read(cx);
            (e.text(), e.caret_place().0)
        };
        let cells = notebook::cells(&text);
        let Some(at) = cells.iter().position(|c| c.lines.contains(&line)) else { return false };
        let code = cells[at].kind == Kind::Code;
        if !code && !on {
            return false;
        }
        if code {
            self.run_cells(&[at], window, cx);
        }
        if on {
            self.to_cell(at + 1, window, cx);
        }
        true
    }

    /// The cell whose code begins at a line, run, or stopped where it is at work.
    pub(crate) fn run_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.canvas().filter(|_| self.runs_cells()) else { return };
        let cells = notebook::cells(&editor.read(cx).text());
        let Some(at) = cells.iter().position(|c| c.kind == Kind::Code && c.lines.start == line) else { return };
        match cells[at].output.as_ref().filter(|o| self.runs.live.contains_key(*o)).cloned() {
            Some(name) => self.stop_cell(&name, window, cx),
            None => self.run_cells(&[at], window, cx),
        }
    }

    pub(crate) fn run_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.canvas().filter(|_| self.runs_cells()) else { return };
        let cells = notebook::cells(&editor.read(cx).text());
        let code: Vec<usize> = cells.iter().enumerate().filter(|(_, c)| c.kind == Kind::Code).map(|(i, _)| i).collect();
        self.run_cells(&code, window, cx);
    }

    /// The caret in the first line of a cell; past the last one, a new cell of code.
    fn to_cell(&mut self, place: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.canvas() else { return };
        editor.update(cx, |e, cx| {
            let text = e.text();
            let cells = notebook::cells(&text);
            let starts = |line: usize, text: &str| text.split_inclusive('\n').take(line).map(str::len).sum::<usize>();
            let at = match cells.get(place) {
                Some(cell) => {
                    let first = text.split('\n').nth(cell.lines.start).unwrap_or_default();
                    // Past the fence, or the mark a cell of words begins with.
                    let down = if cell.kind != Kind::Words { 1 } else if first == notebook::CELL { (cell.lines.len() - 1).min(2) } else { 0 };
                    starts(cell.lines.start + down, &text)
                }
                None => {
                    let lang = notebook_lang(&text);
                    let gap = if text.ends_with('\n') { "\n" } else { "\n\n" };
                    let head = format!("{gap}```{{{lang}}}\n");
                    e.apply_edits(vec![(text.len()..text.len(), format!("{head}\n```\n"))], cx);
                    text.len() + head.len()
                }
            };
            e.set_selection_bytes(at..at, cx);
            window.focus(&e.keyboard(), cx);
        });
        self.doc_changed(window, cx);
    }

    /// Cells put to be run, in their order, after those that wait already.
    fn run_cells(&mut self, places: &[usize], window: &mut Window, cx: &mut Context<Self>) {
        // What was typed last is in the notebook before its cells are looked at.
        self.doc_changed(window, cx);
        if self.runs.kernel.is_none() {
            let Some(json) = self.doc_canvas.as_ref().map(|c| c.held.whole()) else { return };
            self.runs.spec = self.kernel_for(&json, cx);
            if self.runs.spec.is_none() {
                return;
            }
        }
        let Some(canvas) = self.doc_canvas.as_mut() else { return };
        let Some(kept) = canvas.printed.as_mut() else { return };
        let editor = canvas.editor.clone();
        let text = editor.read(cx).text();
        let cells = notebook::cells(&text);
        // One that never ran has no line for what it prints yet.
        let bare: Vec<usize> = places.iter().copied().filter(|p| cells.get(*p).is_some_and(|c| c.output.is_none())).collect();
        let made = notebook::named(&canvas.held, &bare, kept);
        let mut names: HashMap<usize, String> = HashMap::new();
        let mut edits = Vec::new();
        let ends: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect();
        for (place, made) in bare.into_iter().zip(made) {
            let Some((raw, name)) = made else { continue };
            // Under its closing fence.
            let at = ends.get(cells[place].lines.end).map_or(text.len(), |at| at - 1);
            edits.push((at..at, format!("\n{}", notebook::output_line(&name))));
            kept.insert(name.clone(), raw);
            names.insert(place, name);
        }
        for place in places {
            if let Some(name) = cells.get(*place).and_then(|c| c.output.clone()) {
                names.insert(*place, name);
            }
        }
        if !edits.is_empty() {
            editor.update(cx, |e, cx| e.apply_edits(edits, cx));
            self.doc_changed(window, cx);
        }
        let kept = self.doc_canvas.as_ref().and_then(|c| c.printed.as_ref());
        for name in places.iter().filter_map(|p| names.remove(p)) {
            if self.runs.live.contains_key(&name) {
                continue;
            }
            // What it printed the last time stands till the first of the new comes, or the page would close up and open again.
            let was = kept.and_then(|k| k.get(&name)).and_then(|raw| serde_json::from_str::<Value>(raw).ok()).and_then(|c| c.get("outputs")?.as_array().cloned()).unwrap_or_default();
            self.runs.live.insert(name.clone(), Live { old: true, outputs: was, ..Default::default() });
            self.runs.waiting.push_back(name);
        }
        self.runs.changed();
        if self.runs.kernel.is_none() {
            self.start_kernel(window, cx);
        }
        self.run_next(window, cx);
        cx.notify();
    }

    /// The kernel a notebook is run in: the one chosen, or the one it names, or one of its language. None is said over the page.
    fn kernel_for(&self, json: &str, cx: &mut Context<Self>) -> Option<Spec> {
        let spec = self.runs.spec.clone().or_else(|| file_core::jupyter::of(&file_core::jupyter::all(&self.path), notebook::kernel_of(json).as_deref(), &notebook::lang_of(json)));
        if spec.is_none() {
            cx.emit(PaneEvent::Bad(tf("No Jupyter kernel for {language} was found on this computer.", &[("language", &language_name(&notebook::lang_of(json)))])));
        }
        spec
    }

    /// The kernel started.
    fn start_kernel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(json) = self.doc_canvas.as_ref().map(|c| c.held.whole()) else { return };
        let Some(spec) = self.kernel_for(&json, cx) else { return };
        let (tell, mut told) = futures::channel::mpsc::unbounded();
        let folder = self.path.parent().map(Path::to_path_buf).unwrap_or_default();
        match Kernel::start(&spec, &folder, move |said| drop(tell.unbounded_send(said))) {
            Ok(kernel) => self.runs.kernel = Some(kernel),
            Err(e) => {
                self.runs.spec = None;
                self.forget_runs(window, cx);
                cx.emit(PaneEvent::Bad(tf("{kernel} did not start: {why}", &[("kernel", &spec.title), ("why", &e)])));
                return;
            }
        }
        self.runs.window = Some(window.window_handle());
        self.runs.spec = Some(spec);
        self.runs.ready = false;
        self.runs.turn += 1;
        let turn = self.runs.turn;
        cx.spawn(async move |this, cx| {
            while let Some(first) = told.next().await {
                let mut all = vec![first];
                while let Ok(more) = told.try_recv() {
                    all.push(more);
                }
                let Ok(Some(window)) = this.read_with(cx, |this, _| this.runs.window) else { return };
                let went = window.update(cx, |_, window, cx| {
                    this.update(cx, |this, cx| {
                        if this.runs.turn == turn {
                            all.drain(..).for_each(|said| this.kernel_said(said, window, cx));
                            cx.notify();
                        }
                    })
                });
                if !matches!(went, Ok(Ok(()))) {
                    return;
                }
                cx.background_executor().timer(BREATH).await;
            }
        })
        .detach();
        self.runs.changed();
    }

    /// The next cell that waits given to the kernel, where none is at work.
    fn run_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while self.runs.ready && self.runs.now.is_none() {
            let Some(name) = self.runs.waiting.pop_front() else { return };
            let Some(source) = self.cell_named(&name, cx).map(|(_, source)| source) else {
                // Taken out while it waited.
                self.runs.live.remove(&name);
                continue;
            };
            if source.trim().is_empty() {
                self.cell_over(&name, None, Vec::new(), window, cx);
                continue;
            }
            let Some(of) = self.runs.kernel.as_ref().and_then(|k| k.run(&source)) else { return };
            if let Some(live) = self.runs.live.get_mut(&name) {
                live.runs = true;
            }
            self.runs.now = Some((name, of));
            self.runs.changed();
        }
    }

    /// Where the cell of a name is in the notebook, and its code.
    fn cell_named(&self, name: &str, cx: &App) -> Option<(usize, String)> {
        let text = self.doc_canvas.as_ref()?.editor.read(cx).text();
        notebook::cells(&text).into_iter().enumerate().find(|(_, c)| c.output.as_deref() == Some(name)).map(|(i, c)| (i, c.source))
    }

    fn kernel_said(&mut self, said: Said, window: &mut Window, cx: &mut Context<Self>) {
        self.runs.changed();
        let now = |runs: &Runs, of: &str| runs.now.as_ref().filter(|(_, o)| o == of).map(|(name, _)| name.clone());
        match said {
            Said::Ready(about) => {
                self.runs.ready = true;
                self.write_kernel(Some(&about), window, cx);
                self.run_next(window, cx);
            }
            Said::Count(of, n) => {
                if let Some(live) = now(&self.runs, &of).and_then(|name| self.runs.live.get_mut(&name)) {
                    live.count = Some(n);
                }
            }
            Said::Printed(of, output) => {
                if let Some(live) = now(&self.runs, &of).and_then(|name| self.runs.live.get_mut(&name)) {
                    if std::mem::take(&mut live.old) {
                        live.outputs.clear();
                    }
                    notebook::printed_on(&mut live.outputs, output);
                }
            }
            Said::Clear(of, wait) => {
                if let Some(live) = now(&self.runs, &of).and_then(|name| self.runs.live.get_mut(&name)) {
                    live.old = wait;
                    if !wait {
                        live.outputs.clear();
                    }
                }
            }
            Said::Again(id, new) => {
                // One shown by a cell that is over stays as it was written.
                for shown in self.runs.live.values_mut().filter(|l| !l.old).flat_map(|l| &mut l.outputs) {
                    if shown.pointer("/transient/display_id").and_then(Value::as_str) == Some(id.as_str()) {
                        shown["data"] = new["data"].clone();
                        shown["metadata"] = new["metadata"].clone();
                    }
                }
            }
            Said::Over(of, well) => {
                let Some(name) = now(&self.runs, &of) else { return };
                self.now_over(&name, window, cx);
                if !well {
                    // What waited was to go on from this one.
                    self.forget_waiting(window, cx);
                }
                self.run_next(window, cx);
            }
            Said::Gone(words) => {
                let ready = self.runs.ready;
                let title = self.runs.spec.as_ref().map(|s| s.title.clone()).unwrap_or_default();
                if let Some((name, _)) = self.runs.now.clone() {
                    self.now_over(&name, window, cx);
                }
                (self.runs.kernel, self.runs.ready) = (None, false);
                self.forget_runs(window, cx);
                if !ready {
                    // Looked for anew the next time: what it lacked may be there by then.
                    self.runs.spec = None;
                }
                let why = words.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default().trim().to_string();
                cx.emit(PaneEvent::Bad(match (ready, why.is_empty()) {
                    (false, false) => tf("{kernel} did not start: {why}", &[("kernel", &title), ("why", &why)]),
                    (false, true) => tf("{kernel} did not start.", &[("kernel", &title)]),
                    (true, _) => tf("{kernel} stopped.", &[("kernel", &title)]),
                }));
            }
        }
    }

    /// The cell at work is over: what it printed goes into the notebook.
    fn now_over(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.runs.now = None;
        let Some(live) = self.runs.live.get(name).cloned() else { return };
        self.cell_over(name, live.count, if live.old { Vec::new() } else { live.outputs }, window, cx);
    }

    fn cell_over(&mut self, name: &str, count: Option<u64>, outputs: Vec<Value>, window: &mut Window, cx: &mut Context<Self>) {
        self.doc_changed(window, cx);
        self.runs.live.remove(name);
        self.runs.changed();
        let Some((place, source)) = self.cell_named(name, cx) else { return };
        let Some(canvas) = self.doc_canvas.as_mut() else { return };
        let Some((json, raw)) = notebook::ran(&canvas.held, place, &source, count, &outputs) else { return };
        if let Some(kept) = canvas.printed.as_mut() {
            kept.insert(name.to_string(), raw);
        }
        self.doc_put(json, window, cx);
    }

    /// The kernel written down in the notebook, where it says another or none.
    fn write_kernel(&mut self, about: Option<&Value>, window: &mut Window, cx: &mut Context<Self>) {
        self.doc_changed(window, cx);
        let (Some(spec), Some(canvas)) = (&self.runs.spec, self.doc_canvas.as_ref()) else { return };
        let was = notebook::lang_of(&canvas.held);
        // One that names this kernel has what it needs: opened and run, a notebook changes in its cells alone.
        if about.is_some() && notebook::kernel_of(&canvas.held).as_deref() == Some(spec.name.as_str()) {
            return;
        }
        let Some(json) = notebook::in_kernel(&canvas.held, &spec.name, &spec.title, &spec.language, about) else { return };
        let now = notebook::lang_of(&json);
        self.doc_put(json, window, cx);
        // The cells are fenced in the kernel's language.
        if let Some(editor) = self.doc_canvas.as_ref().map(|c| c.editor.clone()).filter(|_| was != now) {
            editor.update(cx, |e, cx| {
                let text = e.text();
                let mut at = 0;
                let mut edits = Vec::new();
                for line in text.split_inclusive('\n') {
                    let ticks = line.bytes().take_while(|b| *b == b'`').count();
                    if ticks >= 3 && line[ticks..].trim_end() == format!("{{{was}}}") {
                        edits.push((at + ticks + 1..at + ticks + 1 + was.len(), now.clone()));
                    }
                    at += line.len();
                }
                e.set_notebook(Some(now.clone()));
                e.apply_edits(edits, cx);
            });
        }
    }

    /// Stops the cell at work, and takes those that wait out of their row.
    pub(crate) fn interrupt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_waiting(window, cx);
        if let Some(kernel) = self.runs.kernel.as_ref().filter(|_| self.runs.now.is_some()) {
            kernel.interrupt();
        }
        self.runs.changed();
        cx.notify();
    }

    /// One cell's own stop: at work, it is interrupted; waiting, it waits no more.
    fn stop_cell(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.runs.now.as_ref().is_some_and(|(n, _)| n == name) {
            return self.interrupt(window, cx);
        }
        self.runs.waiting.retain(|n| n != name);
        self.runs.live.remove(name);
        self.take_out(&[name.to_string()], window, cx);
        self.runs.changed();
        cx.notify();
    }

    /// The lines of cells that never came to run taken out again, where nothing was printed under them before.
    fn take_out(&mut self, names: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let Some(canvas) = self.doc_canvas.as_ref() else { return };
        let bare = |name: &String| canvas.printed.as_ref().and_then(|k| k.get(name)).is_none_or(|raw| matches!(notebook::printed(raw), (None, what) if what.is_empty()));
        let editor = canvas.editor.clone();
        let text = editor.read(cx).text();
        let edits: Vec<_> = names
            .iter()
            .filter(|n| bare(n))
            .filter_map(|n| {
                let line = format!("\n{}", notebook::output_line(n));
                text.find(&line).map(|at| (at..at + line.len(), String::new()))
            })
            .collect();
        if !edits.is_empty() {
            editor.update(cx, |e, cx| e.apply_edits(edits, cx));
            self.doc_changed(window, cx);
        }
    }

    fn forget_waiting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let names: Vec<String> = std::mem::take(&mut self.runs.waiting).into();
        for name in &names {
            self.runs.live.remove(name);
        }
        self.take_out(&names, window, cx);
        self.runs.changed();
    }

    fn forget_runs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.runs.now = None;
        self.forget_waiting(window, cx);
        self.runs.live.clear();
        self.runs.changed();
        cx.notify();
    }

    /// The kernel ended and another started, with nothing in it of what ran before.
    pub(crate) fn restart_kernel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_kernel(window, cx);
        self.start_kernel(window, cx);
    }

    fn end_kernel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((name, _)) = self.runs.now.clone() {
            self.now_over(&name, window, cx);
        }
        self.forget_runs(window, cx);
        // What it still says is another's by then.
        self.runs.turn += 1;
        (self.runs.kernel, self.runs.ready) = (None, false);
    }

    /// The kernels there are now, in a menu under their tool.
    pub(crate) fn drop_kernels(&mut self, cx: &mut Context<Self>) {
        let Some(under) = self.anchors.borrow().get("tool-kernel").copied() else { return };
        let path = self.path.clone();
        let list = cx.background_executor().spawn(async move { file_core::jupyter::all(&path) });
        cx.spawn(async move |this, cx| {
            let all = list.await;
            let _ = this.update(cx, |this, cx| {
                if all.is_empty() {
                    return cx.emit(PaneEvent::Bad(crate::i18n::t("No Jupyter kernel was found on this computer.").into()));
                }
                let held = this.doc_canvas.as_ref().map(|c| c.held.whole()).unwrap_or_default();
                let now = this.runs.spec.clone().or_else(|| file_core::jupyter::of(&all, notebook::kernel_of(&held).as_deref(), &notebook::lang_of(&held)));
                // Two of one name are told apart by where they are.
                let twice = |s: &Spec| all.iter().filter(|o| o.title == s.title).count() > 1;
                let rows = all.iter().map(|s| {
                    let words = if twice(s) { format!("{} ({})", s.title, s.name) } else { s.title.clone() };
                    crate::ribbon::row_on("kernel", Value::from(s.name.clone()), "icons/cpu.svg", words, now.as_ref() == Some(s))
                });
                cx.emit(PaneEvent::Drop("tool-kernel", under, rows.collect()));
            });
        })
        .detach();
    }

    /// A kernel chosen: the notebook is run in it from now on.
    pub(crate) fn choose_kernel(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(spec) = file_core::jupyter::all(&self.path).into_iter().find(|s| s.name == name).filter(|s| self.runs.spec.as_ref() != Some(s)) else { return };
        let ran = self.runs.there();
        self.end_kernel(window, cx);
        self.runs.spec = Some(spec);
        self.write_kernel(None, window, cx);
        // One that was there is followed by the new one; with none, the first cell run starts it.
        if ran {
            self.start_kernel(window, cx);
        }
        cx.notify();
    }
}

/// The language a text's cells are fenced in.
fn notebook_lang(text: &str) -> String {
    text.lines().filter_map(|l| l.strip_prefix("```")?.trim_start_matches('`').strip_prefix('{')?.trim_end().strip_suffix('}')).find(|l| *l != "raw").unwrap_or("python").to_string()
}

/// A language as a person writes it.
fn language_name(key: &str) -> String {
    match key {
        "ir" | "r" => "R".into(),
        "javascript" => "JavaScript".into(),
        "typescript" => "TypeScript".into(),
        "sql" => "SQL".into(),
        "csharp" | "c#" => "C#".into(),
        _ => key.chars().enumerate().map(|(i, c)| if i == 0 { c.to_ascii_uppercase() } else { c }).collect(),
    }
}

#[cfg(test)]
mod tests {
    use gpui::{KeyContext, Keymap, Keystroke};

    use super::{key_bindings, language_name, notebook_lang, CONTEXT, PANE_CONTEXT};

    #[test]
    fn a_cell_is_made_in_the_notebooks_language() {
        assert_eq!(notebook_lang("Words\n\n````{raw}\nx\n````\n\n```{julia}\n1\n```\n"), "julia");
        assert_eq!(notebook_lang("```python\n{x}\n```\n"), "python");
        assert_eq!((language_name("r"), language_name("julia"), language_name("")), ("R".into(), "Julia".into(), String::new()));
    }

    /// The two keys are a cell's in a notebook alone, and come before the editor's own there.
    #[test]
    fn the_keys_of_a_cell_are_a_notebooks() {
        let (mut plain, mut book) = (KeyContext::default(), KeyContext::default());
        plain.add(PANE_CONTEXT);
        book.add(PANE_CONTEXT);
        book.add(CONTEXT);
        let mut words = KeyContext::default();
        words.add("LiveEditor");
        let mut keys = crate::live::key_bindings();
        keys.extend(key_bindings());
        let map = Keymap::new(keys);
        for key in ["shift-enter", "secondary-enter"] {
            let typed = [Keystroke::parse(key).unwrap()];
            let first = |over: &KeyContext| map.bindings_for_input(&typed, &[over.clone(), words.clone()]).0.first().map(|b| b.action().name().to_string()).unwrap();
            assert!(first(&book).starts_with("notebook::RunCell"), "{key}: {}", first(&book));
            assert!(!first(&plain).starts_with("notebook::"), "{key}");
        }
    }
}
