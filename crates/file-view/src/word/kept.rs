//! What is in the document's file, beside what is here: whether the two are
//! the same, a header made only by going into one, and what a file has that
//! the engine leaves out as it reads it.

use std::io::Read as _;

use wordcraft_doc::Document;

use super::*;

/// The mark a document read with something left out has among its kept
/// parts, on its way to its pane.
pub(super) const LEFT_OUT: &str = "studio:left-out";

/// A header or footer made as it was gone into: the document before it, and
/// just after.
pub(super) struct NewHeader {
    pub(super) before: Document,
    pub(super) made: Document,
}

/// Whether two documents are one and the same: their paragraphs are shared
/// until they are changed, so those are told by where they are.
fn same(a: &Document, b: &Document) -> bool {
    let shared = |a: &wordcraft_doc::Blocks, b: &wordcraft_doc::Blocks| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b));
    if !shared(&a.body, &b.body) || a.parts.len() != b.parts.len() || !a.parts.iter().zip(&b.parts).all(|((i, a), (j, b))| i == j && a.kind == b.kind && a.body == b.body && shared(&a.blocks, &b.blocks)) {
        return false;
    }
    a.last_section == b.last_section && a.settings == b.settings && a.styles == b.styles && a.numbering == b.numbering && a.comments == b.comments && a.sources == b.sources && a.revisions == b.revisions && a.custom_props == b.custom_props && a.media.len() == b.media.len()
}

impl WordPane {
    /// Whether nothing is in the document that is not in its file.
    pub(super) fn as_in_file(&self) -> bool {
        let doc = &self.session.doc;
        same(doc, &self.in_file) || self.new_header.as_ref().is_some_and(|h| same(doc, &h.made) && same(&h.before, &self.in_file))
    }

    /// A header gone into and left with nothing in it was never there.
    pub(super) fn drop_new_header(&mut self) {
        if let Some(h) = self.new_header.take_if(|h| same(&self.session.doc, &h.made)) {
            let dirty = self.session.dirty && !same(&h.before, &self.in_file);
            self.session.doc = h.before;
            self.session.touch();
            self.session.dirty = dirty;
        }
    }

    /// The document put as it is without a header that has nothing in it
    /// yet, to be written; `with_new_header` puts it back.
    pub(super) fn without_new_header(&mut self) -> Option<Document> {
        let h = self.new_header.as_ref().filter(|h| same(&self.session.doc, &h.made))?;
        Some(std::mem::replace(&mut self.session.doc, h.before.clone()))
    }

    pub(super) fn with_new_header(&mut self, made: Option<Document>) {
        let (Some(mut made), Some(h)) = (made, self.new_header.as_mut()) else { return };
        // The save has written down when it was.
        made.core = self.session.doc.core.clone();
        h.before = std::mem::replace(&mut self.session.doc, made.clone());
        h.made = made;
    }
}

/// Whether a file has words or things in it that the engine passes over as
/// it reads: the headers, equations and boxes of an .odt or an .rtf, the
/// indents and the line spacing, and in an .odt its styles by name.
/// Written over, they would be gone.
pub(super) fn left_out(path: &Path, bytes: &[u8]) -> bool {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "rtf" => rtf_left_out(bytes),
        "odt" => odt_left_out(bytes),
        _ => false,
    }
}

/// Whether a document has what an .odt or an .rtf is not written with here:
/// headers, boxes and drawings, equations and what is said about it.
pub(super) fn more_than_plain(doc: &Document) -> bool {
    use wordcraft_doc::{InlineObject, StoryRef};
    let heads = doc.sections().iter().any(|(_, s)| [&s.headers, &s.footers].iter().any(|h| h.default.is_some() || h.first.is_some() || h.even.is_some()));
    heads
        || !doc.comments.is_empty()
        || doc.para_paths(StoryRef::Body).iter().filter_map(|path| doc.para(StoryRef::Body, path)).any(|p| {
            p.objects.iter().any(|o| matches!(o, InlineObject::Shape { .. } | InlineObject::Group { .. } | InlineObject::Graphic { .. } | InlineObject::Equation { .. }))
        })
}

fn odt_left_out(bytes: &[u8]) -> bool {
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return false };
    let mut part = |name: &str| {
        let mut text = String::new();
        let _ = zip.by_name(name).ok()?.take(256 << 20).read_to_string(&mut text);
        Some(text)
    };
    // Another program's has styles by name, indents and room between its
    // lines, and what is written here has none of them.
    if !part("meta.xml").unwrap_or_default().contains("<meta:generator>WordCraft</meta:generator>") {
        return true;
    }
    let body = part("content.xml").unwrap_or_default();
    const PASSED: [&str; 7] = ["<office:annotation", "<text:tracked-changes", "<draw:text-box", "<draw:object", "<draw:custom-shape", "<draw:g ", "<text:table-of-content"];
    if PASSED.iter().any(|tag| body.contains(tag)) {
        return true;
    }
    // A header or a footer with something in it.
    let styles = part("styles.xml").unwrap_or_default();
    ["header", "footer"].iter().any(|kind| {
        styles.match_indices(&format!("<style:{kind}")).any(|(at, open)| {
            let rest = &styles[at + open.len()..];
            // `style:header-style` is how one looks, and one closed at once has nothing in it.
            let Some(end) = rest.find('>').filter(|_| !rest.starts_with("-style") && !rest.starts_with("-footer")) else { return false };
            let inside = rest[end + 1..].split(&format!("</style:{kind}")).next().unwrap_or("");
            !rest[..end].ends_with('/') && (inside.contains("<text:page-") || inside.contains("<draw:") || inside.split('<').any(|t| t.split_once('>').is_some_and(|(_, words)| !words.trim().is_empty())))
        })
    })
}

fn rtf_left_out(bytes: &[u8]) -> bool {
    /// Passed over where there is anything in them, and passed over at all.
    const WITH_WORDS: [&[u8]; 9] = [b"header", b"headerl", b"headerr", b"headerf", b"footer", b"footerl", b"footerr", b"footerf", b"annotation"];
    const AT_ALL: [&[u8]; 4] = [b"object", b"shp", b"mmath", b"do"];
    /// How a paragraph stands, passed over where it is more than none.
    const MEASURES: [&[u8]; 4] = [b"li", b"ri", b"fi", b"sl"];
    let word = |at: usize| {
        let rest = &bytes[at + 1..];
        &rest[..rest.iter().position(|c| !c.is_ascii_alphabetic()).unwrap_or(rest.len())]
    };
    // Whether the paragraph stands in from the side, and is a list's line,
    // whose place is its list's.
    let (mut stands, mut listed) = (false, false);
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'\\' {
            at += 1;
            continue;
        }
        let name = word(at);
        // What styles and lists are like is said before the words.
        if matches!(name, b"stylesheet" | b"listtable") {
            at += group_end(&bytes[at..]);
            continue;
        }
        let more = bytes.get(at + 1 + name.len()..).and_then(|r| r.iter().find(|c| **c != b'-')).is_some_and(|c| matches!(c, b'1'..=b'9'));
        match name {
            b"pard" => (stands, listed) = (false, false),
            b"ls" => listed = true,
            _ if MEASURES.contains(&name) => stands |= more,
            b"par" | b"cell" if stands && !listed => return true,
            _ => {}
        }
        if AT_ALL.contains(&name) || (WITH_WORDS.contains(&name) && has_words(&bytes[at + 1 + name.len()..])) {
            return true;
        }
        // An escaped sign is one, and no word's beginning.
        at += name.len().max(1) + 1;
    }
    false
}

/// How far it is to the end of the group these bytes are in.
fn group_end(bytes: &[u8]) -> usize {
    let (mut at, mut deep) = (0, 0);
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 1,
            b'{' => deep += 1,
            b'}' if deep == 0 => return at,
            b'}' => deep -= 1,
            _ => {}
        }
        at += 1;
    }
    bytes.len()
}

/// Whether anything is to be read before the end of the group these bytes
/// are in.
fn has_words(bytes: &[u8]) -> bool {
    let (mut at, mut deep) = (0, 0);
    while at < bytes.len() {
        match bytes[at] {
            b'{' => deep += 1,
            b'}' if deep == 0 => return false,
            b'}' => deep -= 1,
            b'\\' => {
                let rest = &bytes[at + 1..];
                let name = rest.iter().position(|c| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
                // A letter by its number, a page's number, a field, a picture.
                if rest.first() == Some(&b'\'') || matches!(&rest[..name], b"u" | b"chpgn" | b"field" | b"pict") {
                    return true;
                }
                let end = rest[name..].iter().position(|c| !(c.is_ascii_digit() || *c == b'-')).unwrap_or(0);
                // The space after a control word is its end.
                at += name.max(1) + end + usize::from(name > 0 && rest.get(name + end) == Some(&b' '));
            }
            c if !c.is_ascii_whitespace() => return true,
            _ => {}
        }
        at += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{left_out, more_than_plain, odt_left_out, rtf_left_out, same, Document, Path};
    use serde_json::json;
    use wordcraft_engine::Session;

    #[test]
    fn what_a_file_has_that_is_not_read_is_known() {
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/documents");
        for name in ["annual-report.odt"] {
            if let Ok(bytes) = std::fs::read(samples.join(name)) {
                assert!(left_out(Path::new(name), &bytes), "{name}");
            }
        }
        assert!(!rtf_left_out(br"{\rtf1 One{\footnote Two}\par}"));
        assert!(rtf_left_out(br"{\rtf1 {\header \pard\qc Top\par}One\par}"));
        assert!(rtf_left_out(br"{\rtf1 \pard\li720 One\par}"));
        assert!(!rtf_left_out(br"{\rtf1{\stylesheet{\s1\li720 A;}}\pard\li0\sl0 One\par\pard\ls1\li720\fi-360 Two\par}"));
        assert!(!rtf_left_out(br"{\rtf1\headery720\footery720 {\header \pard\qc \par}One \\footnote\par}"));
        // What the engine writes itself, it reads whole.
        let mut s = Session::new(Document::new());
        s.run("text.insert", &json!({"text": "One"})).unwrap();
        s.run("insert.table", &json!({"rows": 2, "cols": 2})).unwrap();
        assert!(!rtf_left_out(&wordcraft_engine::io::save_bytes("a.rtf", &s.doc).unwrap()));
        assert!(!odt_left_out(&wordcraft_engine::io::save_bytes("a.odt", &s.doc).unwrap()));
    }

    /// A comment written into an .odt here is not lost in it either.
    #[test]
    fn what_is_written_here_and_not_kept_by_the_file_is_known() {
        let mut s = Session::new(Document::from_text("One"));
        assert!(!more_than_plain(&s.doc));
        s.run("references.footnote", &json!({"text": "Two"})).unwrap();
        assert!(!more_than_plain(&s.doc));
        s.run("insert.closeHeader", &json!({})).unwrap();
        s.run("select.all", &json!({})).unwrap();
        s.run("review.newComment", &json!({"text": "Three"})).unwrap();
        assert!(more_than_plain(&s.doc));
    }

    #[test]
    fn undone_to_what_is_in_the_file_is_the_same() {
        let mut s = Session::new(Document::from_text("One\nTwo"));
        let file = s.doc.clone();
        s.run("text.insert", &json!({"text": "A"})).unwrap();
        assert!(!same(&s.doc, &file));
        s.run("edit.undo", &json!({})).unwrap();
        assert!(same(&s.doc, &file));
    }
}
