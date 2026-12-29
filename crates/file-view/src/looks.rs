//! What is on the system's clipboard beside words: a copy as other apps write
//! it (HTML, RTF), and this one's for them. The toolkit's clipboard has words
//! and pictures alone.

use std::cell::RefCell;
use std::path::Path;

use gpui::{App, ClipboardItem, Context};

/// A copy with its looks. Either is empty where there is none.
#[derive(Clone, Default, Debug)]
pub struct Rich {
    pub html: String,
    pub rtf: String,
}

thread_local! {
    /// A script's run has a clipboard of its own, and its looks are here, by
    /// the words they are of.
    static OWN: RefCell<Option<(String, Rich)>> = const { RefCell::new(None) };
}

/// On a Mac alone: an iPhone's clipboard in a simulator is nobody's.
fn owned() -> bool {
    cfg!(not(target_os = "ios")) && std::env::var_os("GPUI_OWN_PASTEBOARD").is_some()
}

impl Rich {
    fn is_empty(&self) -> bool {
        self.html.trim().is_empty() && self.rtf.trim().is_empty()
    }

    /// Its HTML, or what its RTF is as HTML where an app gives no other.
    pub(crate) fn into_html(self) -> Option<String> {
        if !self.html.trim().is_empty() {
            return Some(self.html);
        }
        #[cfg(feature = "office")]
        if !self.rtf.trim().is_empty() {
            let read = || {
                let doc = wordcraft_engine::io::open_bytes("a.rtf", self.rtf.as_bytes()).ok()?;
                String::from_utf8(wordcraft_engine::io::save_bytes("a.html", &doc).ok()?).ok()
            };
            return std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok().flatten();
        }
        None
    }
}

/// Looks put beside the words that were just copied: now where they are `short`,
/// and else off the window's thread, once they are made.
pub(crate) fn put_soon<T: 'static>(words: String, short: bool, make: impl FnOnce() -> Rich + Send + 'static, cx: &mut Context<T>) {
    if short {
        return give(words, make(), None);
    }
    let count = crate::sys::clipboard_count();
    cx.spawn(async move |_, cx| {
        let rich = cx.background_executor().spawn(async move { make() }).await;
        // Something else may have been copied by then.
        cx.update(|_| give(words, rich, Some(count)));
    })
    .detach();
}

/// Looks put beside the words on the clipboard, if it is still as it was.
fn give(words: String, rich: Rich, was: Option<isize>) {
    if owned() {
        OWN.with(|o| *o.borrow_mut() = Some((words, rich)));
    } else if was.is_none_or(|was| was == crate::sys::clipboard_count()) {
        crate::sys::put_clipboard_looks(&rich.html, &rich.rtf);
    }
}

/// The looks of the words now on the clipboard, by whichever app.
pub(crate) fn taken(words: Option<&str>) -> Option<Rich> {
    let rich = if owned() {
        OWN.with(|o| o.borrow().clone()).filter(|(of, _)| Some(of.as_str()) == words)?.1
    } else {
        let (html, rtf) = crate::sys::clipboard_looks();
        Rich { html, rtf }
    };
    (!rich.is_empty()).then_some(rich)
}

/// For a script: the clipboard as another app leaves it, from a file of HTML
/// or RTF, with the words beside.
pub fn copied_elsewhere(file: &Path, words: &str, cx: &mut App) {
    let Ok(text) = std::fs::read_to_string(file) else { return };
    cx.write_to_clipboard(ClipboardItem::new_string(words.to_string()));
    let rich = if file.extension().is_some_and(|e| e == "rtf") { Rich { rtf: text, ..Default::default() } } else { Rich { html: text, ..Default::default() } };
    give(words.to_string(), rich, None);
}

/// And what it holds of looks, for a script to print.
pub fn said() -> Option<String> {
    OWN.with(|o| o.borrow().as_ref().map(|(_, r)| if r.html.is_empty() { r.rtf.clone() } else { r.html.clone() }))
}
