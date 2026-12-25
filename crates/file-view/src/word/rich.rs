//! What is on the system's clipboard beside words: a copy as other apps
//! write it (HTML, RTF), and this one's for them. The toolkit's clipboard
//! has words and pictures alone.

use super::*;
use wordcraft_doc::edit::Fragment;
use wordcraft_doc::Document;

/// A copy with its looks. Either is empty where there is none.
#[derive(Clone, Default, Debug)]
pub struct Rich {
    pub html: String,
    pub rtf: String,
}

/// More than so many paragraphs are written for the other apps off the main
/// thread.
const SHORT: usize = 300;

thread_local! {
    /// A script's run has a clipboard of its own, and its looks are here, by
    /// the words they are of.
    static OWN: RefCell<Option<(String, Rich)>> = const { RefCell::new(None) };
}

fn owned() -> bool {
    std::env::var_os("GPUI_OWN_PASTEBOARD").is_some()
}

/// What is copied, as a document of its own written the two ways.
fn written(piece: Fragment, from: &Document) -> Rich {
    let mut doc = from.clone();
    doc.body = piece.blocks.into_iter().map(Arc::new).collect();
    let as_file = |name: &str| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| wordcraft_engine::io::save_bytes(name, &doc))).ok().and_then(Result::ok).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
    Rich { html: as_file("a.html"), rtf: as_file("a.rtf") }
}

/// What was copied put on the clipboard with its looks, beside the words that
/// were just put there.
pub(super) fn put(words: &str, piece: Fragment, from: Document, cx: &mut Context<WordPane>) {
    let words = words.to_string();
    if piece.blocks.len() <= SHORT {
        return give(words, written(piece, &from), None);
    }
    let count = crate::sys::clipboard_count();
    cx.spawn(async move |_, cx| {
        let rich = cx.background_executor().spawn(async move { written(piece, &from) }).await;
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
pub(super) fn taken(words: Option<&str>) -> Option<Rich> {
    let rich = if owned() { OWN.with(|o| o.borrow().clone()).filter(|(of, _)| Some(of.as_str()) == words)?.1 } else { let (html, rtf) = crate::sys::clipboard_looks(); Rich { html, rtf } };
    (!rich.html.trim().is_empty() || !rich.rtf.trim().is_empty()).then_some(rich)
}

/// For a script: the clipboard as another app leaves it, from a file of HTML
/// or RTF, with the words beside.
pub fn copied_elsewhere(file: &Path, words: &str, cx: &mut App) {
    let Ok(text) = std::fs::read_to_string(file) else { return };
    cx.write_to_clipboard(ClipboardItem::new_string(words.to_string()));
    let rich = if file.extension().is_some_and(|e| e == "rtf") { Rich { rtf: text, ..Default::default() } } else { Rich { html: text, ..Default::default() } };
    give(words.to_string(), rich, None);
}

impl Rich {
    /// The cells it is, where it is a table alone.
    pub(super) fn table(&self) -> Option<(Fragment, Document)> {
        let read = |name: &str, text: &str| std::panic::catch_unwind(|| wordcraft_engine::io::open_bytes(name, text.as_bytes())).ok()?.ok();
        let doc = read("a.html", &self.html).filter(|_| !self.html.is_empty()).or_else(|| read("a.rtf", &self.rtf).filter(|_| !self.rtf.is_empty()))?;
        let piece = Fragment { blocks: doc.body.iter().map(|b| (**b).clone()).collect(), parts: Default::default() };
        super::cells::one_table(&piece)?;
        Some((piece, doc))
    }

    /// The ways to paste it, the best first. Office's own HTML names its
    /// pictures by files of its own and its RTF has them in it.
    pub(super) fn ways(&self) -> Vec<Value> {
        let html = (!self.html.trim().is_empty()).then(|| json!({"as": "html", "html": self.html}));
        let rtf = (!self.rtf.trim().is_empty()).then(|| json!({"as": "rtf", "rtf": self.rtf}));
        let office = self.html.contains("urn:schemas-microsoft-com:office");
        let (first, then) = if office { (rtf, html) } else { (html, rtf) };
        first.into_iter().chain(then).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{written, Rich};
    use serde_json::json;
    use wordcraft_doc::{Block, Document, StoryRef};
    use wordcraft_engine::{Selection, Session};

    fn pasted(rich: &Rich, way: usize) -> Session {
        let mut s = Session::new(Document::new());
        s.run("edit.pasteSpecial", &rich.ways()[way]).unwrap();
        s
    }

    /// Bold words, a heading, a list and a table go to another app and come
    /// back as they were, either way they are written.
    #[test]
    fn what_is_copied_is_written_with_its_looks() {
        let mut s = Session::new(Document::new());
        s.run("text.insert", &json!({"text": "Title"})).unwrap();
        s.run("para.style", &json!({"style": "Heading1"})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("format.bold", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "Bold 中文"})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("insert.table", &json!({"rows": 2, "cols": 2})).unwrap();
        s.run("text.insert", &json!({"text": "Cell"})).unwrap();
        s.sel = Selection { anchor: s.doc.start_of(StoryRef::Body), focus: s.doc.end_of(StoryRef::Body) };
        s.run("edit.copy", &json!({})).unwrap();
        let rich = written(s.clipboard.clone().unwrap(), &s.doc);
        assert!(rich.html.contains("charset") && rich.rtf.starts_with("{\\rtf"));
        for way in 0..2 {
            let back = pasted(&rich, way);
            let first = back.doc.body[0].as_para().unwrap();
            assert_eq!((first.text.as_str(), first.props.style.as_deref()), ("Title", Some("Heading1")), "{way}");
            let bold = back.doc.body[1].as_para().unwrap();
            assert_eq!((bold.text.as_str(), bold.props_of_char(0).bold), ("Bold 中文", Some(true)), "{way}");
            assert!(back.doc.body.iter().any(|b| matches!(&**b, Block::Table(t) if t.rows.len() == 2)), "{way}");
        }
    }

    /// A browser's copy, with what it says of itself round it.
    #[test]
    fn a_web_pages_words_keep_their_looks() {
        let rich = Rich { html: "<meta charset='utf-8'><h2 style=\"color: rgb(0,0,0)\">Head</h2><p>One <strong>two</strong> <a href=\"https://a.b/\">three</a></p><ul><li>four</li></ul>".into(), rtf: String::new() };
        let s = pasted(&rich, 0);
        let paras: Vec<_> = s.doc.body.iter().filter_map(|b| b.as_para()).filter(|p| !p.text.is_empty()).collect();
        assert_eq!(paras.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["Head", "One two three", "four"]);
        assert_eq!(paras[1].props_of_char(4).bold, Some(true));
        assert_eq!(paras[1].props_of_char(8).link.as_deref(), Some("https://a.b/"));
        assert!(paras[2].props.numbering.is_some_and(|n| n.num != 0));
    }
}
