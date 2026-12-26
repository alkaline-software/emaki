//! What comes next as a person writes, asked of whoever the product has for it, for every editor there is. One that lays its words out itself (rendered text, a Word page, a slide) holds a `Gray` and is a `Grays`; a field of the toolkit's (the raw editor, a cell, a slide's notes, a comment) has the toolkit's inline completion and is asked for by `Raw` or `Field`. With nobody set, nothing is asked and nothing drawn. (`docs/editor.md`, What comes next)

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use futures::channel::oneshot::Receiver;
use gpui::{App, Context, Task, WeakEntity, Window};
use gpui_component::input::{CompletionProvider, Rope};

use crate::pane::Pane;

/// How long typing rests before anything is asked.
pub(crate) const REST: Duration = Duration::from_millis(300);
/// How much of a text either side of the caret is handed over, in bytes: more than is ever sent.
const NEAR: usize = 24 * 1024;

/// A caret in a file, with the words on either side of it.
#[derive(Debug, Clone, Default)]
pub struct Place {
    pub name: String,
    pub lang: String,
    pub before: String,
    pub after: String,
}

/// Who says what comes next.
pub trait Suggest: 'static {
    /// Whether a file may be asked about, by its name and how many bytes it is.
    fn takes(&self, path: &Path, bytes: usize) -> bool;

    /// What comes next there, none where there is nothing to show. It is sent whenever it is known, from any thread.
    fn next(&self, place: Place) -> Receiver<Option<String>>;

    /// What was asked last is wanted no more.
    fn leave(&self);

    /// A letter was typed in a file that may be asked about: a question comes when typing rests.
    fn ready(&self);
}

thread_local! {
    static WHO: RefCell<Option<Rc<dyn Suggest>>> = const { RefCell::new(None) };
}

/// Who says what comes next from now on, in every pane; none turns it off.
pub fn set(who: Option<Rc<dyn Suggest>>) {
    let was = WHO.with(|w| std::mem::replace(&mut *w.borrow_mut(), who));
    if let Some(was) = was {
        was.leave();
    }
}

pub(crate) fn who() -> Option<Rc<dyn Suggest>> {
    WHO.with(|w| w.borrow().clone())
}

/// A question under way, wanted no more once this is dropped.
pub(crate) struct Asked {
    said: Receiver<Option<String>>,
    who: Rc<dyn Suggest>,
    over: bool,
}

impl Asked {
    pub(crate) async fn said(mut self) -> Option<String> {
        let said = (&mut self.said).await;
        self.over = true;
        said.ok().flatten()
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        if !self.over {
            self.who.leave();
        }
    }
}

/// What a file is written in, as a person names it.
fn lang_of(path: &Path) -> String {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "qmd" | "rmd" => "quarto".into(),
        _ => match file_core::files::lang_for_path(&path.to_string_lossy()) {
            "" => if ext.is_empty() { "text".into() } else { ext },
            lang => lang.into(),
        },
    }
}

/// What is handed over of a caret's place: what it is written in, how long the text is (never the file, which in a document is larger than its words), and the words on either side.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Near {
    /// None is by the file's name.
    pub lang: Option<&'static str>,
    pub bytes: usize,
    pub before: String,
    pub after: String,
}

/// What comes next asked at a caret; none where nobody is asked or the file is not one to ask about.
pub(crate) fn ask(path: &Path, near: Near) -> Option<Asked> {
    let who = who().filter(|w| w.takes(path, near.bytes))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let said = who.next(Place { name, lang: near.lang.map_or_else(|| lang_of(path), str::to_string), before: near.before, after: near.after });
    Some(Asked { said, who, over: false })
}

/// The words standing in gray in an editor, or asked for, and the place they are for.
pub(crate) struct Gray<At> {
    words: String,
    at: Option<At>,
    /// Where the view stood when they were first seen or waited for: how far it was scrolled, none while it goes to another size, and how large all was.
    view: Option<(Option<[f32; 2]>, f32)>,
    /// Held for as long as they are waited for: let go, the question is stopped.
    _task: Option<Task<()>>,
}

impl<At> Default for Gray<At> {
    fn default() -> Self {
        Gray { words: String::new(), at: None, view: None, _task: None }
    }
}

/// An editor that lays the gray words out itself.
pub(crate) trait Grays: Sized + 'static {
    /// A place of the caret in one state of the text: with either gone, so are the words.
    type At: Clone + PartialEq + 'static;

    fn gray(&self) -> &Gray<Self::At>;
    fn gray_mut(&mut self) -> &mut Gray<Self::At>;
    /// Where they may stand now: the caret's place, none with a selection, letters being composed, or a text that is only read.
    fn gray_place(&self) -> Option<Self::At>;
    /// The file they are asked about.
    fn gray_file(&self) -> Option<PathBuf>;
    /// What is sent, gathered once typing has rested.
    fn gray_near(&self) -> Option<Near>;
    /// What of an answer is shown here.
    fn gray_kept(&self, words: String) -> String {
        words
    }

    /// The words, while they are for the caret where it is.
    fn gray_words(&self) -> Option<&str> {
        let gray = self.gray();
        (!gray.words.is_empty() && gray.at.is_some() && gray.at == self.gray_place()).then_some(gray.words.as_str())
    }

    /// The words, and any on their way, put away. Whether there was either.
    fn gray_gone(&mut self) -> bool {
        self.gray_mut().at.is_some() && {
            *self.gray_mut() = Gray::default();
            true
        }
    }

    /// The same where they are for a place that is no more.
    fn gray_settle(&mut self) {
        if self.gray().at.is_some() && self.gray().at != self.gray_place() {
            self.gray_gone();
        }
    }

    /// The view as it is drawn now: scrolled since, by whatever hand, the words go. Another size of the same place is no scroll, nor is what the frame after it puts right.
    fn gray_viewed(&mut self, at: [f32; 2], size: f32) {
        let gray = self.gray_mut();
        if gray.at.is_none() {
            return;
        }
        match gray.view {
            Some((_, of)) if (of - size).abs() > 1e-4 => gray.view = Some((None, size)),
            Some((Some(was), _)) => {
                if was.iter().zip(at).any(|(a, b)| (a - b).abs() > 0.5) {
                    self.gray_gone();
                }
            }
            _ => gray.view = Some((Some(at), size)),
        }
    }

    /// What is left of the words once `typed` is put in at the caret, where they begin with it.
    fn gray_rest(&self, typed: &str) -> Option<String> {
        let rest = self.gray_words().filter(|_| !typed.is_empty())?.strip_prefix(typed)?;
        (!rest.is_empty()).then(|| rest.to_string())
    }

    /// Words put where the caret is now.
    fn gray_stand(&mut self, words: String) {
        *self.gray_mut() = Gray { words, at: self.gray_place(), view: None, _task: None };
    }

    /// After words typed: the rest of what stood there where they were its own, else what comes next is asked when typing rests.
    fn gray_after(&mut self, rest: Option<String>, cx: &mut Context<Self>) {
        match rest {
            Some(rest) => self.gray_stand(rest),
            None => self.ask_next(cx),
        }
    }

    fn ask_next(&mut self, cx: &mut Context<Self>) {
        self.gray_gone();
        let Some(who) = who() else { return };
        let (Some(at), Some(path)) = (self.gray_place(), self.gray_file()) else { return };
        if !who.takes(&path, 0) {
            return;
        }
        who.ready();
        let task = cx.spawn({
            let at = at.clone();
            async move |this, cx| {
                cx.background_executor().timer(REST).await;
                let asked = this.update(cx, |e, _| (e.gray_place().as_ref() == Some(&at)).then(|| ask(&path, e.gray_near()?)).flatten());
                let Ok(Some(asked)) = asked else { return };
                let Some(words) = asked.said().await else { return };
                let _ = this.update(cx, |e, cx| {
                    if e.gray_place().as_ref() == Some(&at) {
                        // The task is this one, and is over.
                        let words = e.gray_kept(words);
                        e.gray_mut().words = words;
                        cx.notify();
                    }
                });
            }
        });
        *self.gray_mut() = Gray { words: String::new(), at: Some(at), view: None, _task: Some(task) };
    }

    /// What a key takes of the words, and what it leaves: all of them, or the next one alone.
    fn gray_taken(&self, whole: bool) -> Option<(String, String)> {
        let words = self.gray_words()?;
        let (taken, rest) = words.split_at(if whole { words.len() } else { gpui_base::input::next_word(words) });
        Some((taken.to_string(), rest.to_string()))
    }
}

/// The words of one paragraph, line or cell alone: a document's next paragraph is not guessed at.
pub(crate) fn one_line(words: &str) -> &str {
    words.split(['\n', '\r']).next().unwrap_or("").trim_end()
}

/// The two sides of a caret in a text of paragraphs, gathered from it outwards and no farther than is ever sent.
pub(crate) struct Sides {
    pub before: String,
    pub after: String,
}

impl Sides {
    /// The caret's own paragraph, cut at it.
    pub fn new(before: &str, after: &str) -> Sides {
        Sides { before: before.into(), after: after.into() }
    }

    /// A paragraph over what there is, `mark` between them. False once there is enough.
    pub fn over(&mut self, words: &str, mark: char) -> bool {
        self.before.insert(0, mark);
        self.before.insert_str(0, words);
        self.before.len() < NEAR
    }

    pub fn under(&mut self, words: &str, mark: char) -> bool {
        self.after.push(mark);
        self.after.push_str(words);
        self.after.len() < NEAR / 4
    }
}

/// What a plain field of the toolkit's asks: its pane says what is sent, by the field's words and the caret in them.
pub(crate) struct Field<P> {
    pane: WeakEntity<P>,
    near: fn(&P, &str, usize, &App) -> Option<(PathBuf, Near)>,
}

impl<P: 'static> Field<P> {
    pub(crate) fn new(pane: WeakEntity<P>, near: fn(&P, &str, usize, &App) -> Option<(PathBuf, Near)>) -> Option<Rc<dyn CompletionProvider>> {
        Some(Rc::new(Field { pane, near }))
    }
}

fn no_list() -> Task<anyhow::Result<lsp_types::CompletionResponse>> {
    Task::ready(Ok(lsp_types::CompletionResponse::Array(Vec::new())))
}

fn answers(words: Option<String>) -> lsp_types::InlineCompletionResponse {
    lsp_types::InlineCompletionResponse::Array(words.into_iter().map(|insert_text| lsp_types::InlineCompletionItem { insert_text, filter_text: None, range: None, command: None, insert_text_format: None }).collect())
}

impl<P: 'static> CompletionProvider for Field<P> {
    fn completions(&self, _: &Rope, _: usize, _: lsp_types::CompletionContext, _: &mut Window, _: &mut App) -> Task<anyhow::Result<lsp_types::CompletionResponse>> {
        no_list()
    }

    fn inline_completion(&self, text: &Rope, at: usize, _: lsp_types::InlineCompletionContext, _: &mut Window, cx: &mut App) -> Task<anyhow::Result<lsp_types::InlineCompletionResponse>> {
        let near = who().filter(|_| at <= text.len()).and_then(|_| self.pane.read_with(cx, |p, cx| (self.near)(p, &text.to_string(), at, cx)).ok().flatten());
        let Some(asked) = near.and_then(|(path, near)| ask(&path, near)) else { return Task::ready(Ok(answers(None))) };
        cx.spawn(async move |_| Ok(answers(asked.said().await.map(|w| one_line(&w).to_string()).filter(|w| !w.is_empty()))))
    }

    /// Asked for as a letter is typed, which is when whoever answers may make ready.
    fn inline_completion_debounce(&self) -> Duration {
        if let Some(who) = who() {
            who.ready();
        }
        REST
    }

    fn is_completion_trigger(&self, _: usize, _: &str, _: &mut App) -> bool {
        false
    }
}

/// The part of a text near a place in it, before it and after it.
pub(crate) fn near(text: &str, at: usize) -> (String, String) {
    let mut from = at.saturating_sub(NEAR);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    let mut to = (at + NEAR / 4).min(text.len());
    while !text.is_char_boundary(to) {
        to -= 1;
    }
    (text[from..at].to_string(), text[at..to].to_string())
}

/// The raw editor's side: the toolkit's own inline completion, asked of the same.
pub(crate) struct Raw(pub(crate) WeakEntity<Pane>);

impl CompletionProvider for Raw {
    fn completions(&self, _: &Rope, _: usize, _: lsp_types::CompletionContext, _: &mut Window, _: &mut App) -> Task<anyhow::Result<lsp_types::CompletionResponse>> {
        no_list()
    }

    fn inline_completion(&self, text: &Rope, at: usize, _: lsp_types::InlineCompletionContext, _: &mut Window, cx: &mut App) -> Task<anyhow::Result<lsp_types::InlineCompletionResponse>> {
        let none = || Task::ready(Ok(answers(None)));
        // The file the editor is of, which is held whole and can be saved.
        let path = self.0.read_with(cx, |p, _| p.editor.as_ref().filter(|ed| ed.saved.is_some()).map(|ed| ed.path.clone())).ok().flatten();
        let Some(path) = path.filter(|_| at <= text.len()) else { return none() };
        let from = text.ceil_char_boundary(at.saturating_sub(NEAR));
        let to = text.floor_char_boundary((at + NEAR / 4).min(text.len()));
        let plain = |s: String| if s.contains('\r') { s.replace("\r\n", "\n") } else { s };
        let near = Near { lang: None, bytes: text.len(), before: plain(text.slice(from..at).to_string()), after: plain(text.slice(at..to).to_string()) };
        let Some(asked) = ask(&path, near) else { return none() };
        cx.spawn(async move |_| Ok(answers(asked.said().await)))
    }

    fn inline_completion_debounce(&self) -> Duration {
        REST
    }

    fn is_completion_trigger(&self, _: usize, typed: &str, _: &mut App) -> bool {
        if !typed.is_empty() {
            if let Some(who) = who() {
                who.ready();
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_near_a_place_are_whole_characters() {
        let text = "字".repeat(NEAR);
        let at = text.len() / 2 / 3 * 3;
        let (before, after) = near(&text, at);
        assert!(before.len() <= NEAR && before.len() > NEAR - 3 && after.len() <= NEAR / 4);
        assert_eq!(near("ab", 1), ("a".into(), "b".into()));
        assert_eq!(near("", 0), (String::new(), String::new()));
    }

    struct Pen(Gray<usize>, usize);

    impl Grays for Pen {
        type At = usize;
        fn gray(&self) -> &Gray<usize> {
            &self.0
        }
        fn gray_mut(&mut self) -> &mut Gray<usize> {
            &mut self.0
        }
        fn gray_place(&self) -> Option<usize> {
            Some(self.1)
        }
        fn gray_file(&self) -> Option<PathBuf> {
            None
        }
        fn gray_near(&self) -> Option<Near> {
            None
        }
    }

    #[test]
    fn gray_words_are_for_one_place_in_one_view() {
        let mut pen = Pen(Gray::default(), 3);
        pen.gray_stand(" and more".into());
        assert_eq!((pen.gray_rest(" and"), pen.gray_rest("x"), pen.gray_rest(" and more")), (Some(" more".into()), None, None));
        assert_eq!(pen.gray_taken(false), Some((" and".into(), " more".into())));
        // Made larger, with the place put right in the next frame, they stand; scrolled, they go.
        for (at, size, stand) in [(0., 1., true), (0., 1., true), (-90., 1.5, true), (-60., 1.5, true), (-60., 1.5, true), (-80., 1.5, false)] {
            pen.gray_viewed([0., at], size);
            assert_eq!(pen.gray_words().is_some(), stand, "{at} {size}");
        }
        pen.gray_stand("more".into());
        pen.1 = 4;
        assert_eq!(pen.gray_words(), None);
        pen.gray_settle();
        pen.1 = 3;
        assert_eq!(pen.gray_words(), None);
    }

    #[test]
    fn a_file_is_named_by_what_it_is_written_in() {
        for (name, lang) in [("a.qmd", "quarto"), ("a.Rmd", "quarto"), ("a.rs", "rust"), ("LICENSE", "text"), ("a.txt", "txt")] {
            assert_eq!(lang_of(Path::new(name)), lang, "{name}");
        }
    }
}
