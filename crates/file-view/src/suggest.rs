//! What comes next as a person writes, asked of whoever the product has for it, for the rendered editor and the raw one. How each shows it is its own (`live/editor/ghost.rs`; the toolkit's inline completion). With nobody set, nothing is asked and nothing drawn. (`docs/editor.md`, What comes next)

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use futures::channel::oneshot::Receiver;
use gpui::{App, Task, WeakEntity, Window};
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

/// What comes next asked at a caret; none where nobody is asked or the file is not one to ask about.
pub(crate) fn ask(path: &Path, bytes: usize, before: String, after: String) -> Option<Asked> {
    let who = who().filter(|w| w.takes(path, bytes))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let said = who.next(Place { name, lang: lang_of(path), before, after });
    Some(Asked { said, who, over: false })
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
        Task::ready(Ok(lsp_types::CompletionResponse::Array(Vec::new())))
    }

    fn inline_completion(&self, text: &Rope, at: usize, _: lsp_types::InlineCompletionContext, _: &mut Window, cx: &mut App) -> Task<anyhow::Result<lsp_types::InlineCompletionResponse>> {
        let none = || Task::ready(Ok(lsp_types::InlineCompletionResponse::Array(Vec::new())));
        // The file the editor is of, which is held whole and can be saved.
        let path = self.0.read_with(cx, |p, _| p.editor.as_ref().filter(|ed| ed.saved.is_some()).map(|ed| ed.path.clone())).ok().flatten();
        let Some(path) = path.filter(|_| at <= text.len()) else { return none() };
        let from = text.ceil_char_boundary(at.saturating_sub(NEAR));
        let to = text.floor_char_boundary((at + NEAR / 4).min(text.len()));
        let plain = |s: String| if s.contains('\r') { s.replace("\r\n", "\n") } else { s };
        let Some(asked) = ask(&path, text.len(), plain(text.slice(from..at).to_string()), plain(text.slice(at..to).to_string())) else { return none() };
        cx.spawn(async move |_| {
            let found = asked.said().await;
            Ok(lsp_types::InlineCompletionResponse::Array(found.into_iter().map(|insert_text| lsp_types::InlineCompletionItem { insert_text, filter_text: None, range: None, command: None, insert_text_format: None }).collect()))
        })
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

    #[test]
    fn a_file_is_named_by_what_it_is_written_in() {
        for (name, lang) in [("a.qmd", "quarto"), ("a.Rmd", "quarto"), ("a.rs", "rust"), ("LICENSE", "text"), ("a.txt", "txt")] {
            assert_eq!(lang_of(Path::new(name)), lang, "{name}");
        }
    }
}
