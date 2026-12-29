//! What is copied in a Word document, and pasted in the same one, in
//! another in any window, or as words anywhere else. The clipboard holds the
//! words and the number of the copy; the copy itself is kept here, with the
//! document it is of, whose pictures, lists and styles go with it.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use wordcraft_doc::edit::Fragment;
use wordcraft_doc::numbering::{AbstractNum, Num};
use wordcraft_doc::{Block, Document, InlineObject, Paragraph, Part};

use super::*;

struct Copied {
    number: u64,
    pane: EntityId,
    fragment: Fragment,
    from: Document,
}

static COPIED: Mutex<Option<Copied>> = Mutex::new(None);
static COUNT: AtomicU64 = AtomicU64::new(1);

impl WordPane {
    pub(super) fn copy(&mut self, cut: bool, cx: &mut Context<Self>) {
        if self.session.sel.is_collapsed() {
            return;
        }
        // As it is before a cut takes it out.
        let from = self.session.doc.clone();
        if !self.run(if cut { "edit.cut" } else { "edit.copy" }, json!({}), cx) {
            return;
        }
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        if let Some(fragment) = self.session.clipboard.clone() {
            *COPIED.lock().unwrap_or_else(|p| p.into_inner()) = Some(Copied { number, pane: cx.entity_id(), fragment, from });
        }
        cx.write_to_clipboard(ClipboardItem::new_string_with_json_metadata(self.session.clipboard_text.clone(), json!({"studio-word": number, "pid": std::process::id()})));
        let copied = COPIED.lock().unwrap_or_else(|p| p.into_inner()).as_ref().filter(|c| c.number == number).map(|c| (c.fragment.clone(), c.from.clone()));
        if let Some((fragment, from)) = copied {
            rich::put(&self.session.clipboard_text, fragment, from, cx);
        }
    }

    /// What the system holds is pasted: what was copied in a document as it
    /// was, a picture as one, and words as words.
    pub(super) fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        let mark = item.entries().iter().find_map(|e| match e {
            ClipboardEntry::String(s) => s.metadata_json::<Value>(),
            _ => None,
        });
        let number = mark.filter(|m| m["pid"] == json!(std::process::id())).and_then(|m| m["studio-word"].as_u64());
        let ours = COPIED.lock().unwrap_or_else(|p| p.into_inner()).as_ref().filter(|c| Some(c.number) == number).map(|c| (c.pane, c.fragment.clone(), c.from.clone()));
        if let Some((pane, mut fragment, from)) = ours {
            if pane == cx.entity_id() {
                self.settle_composing();
                if self.paste_cells(&fragment) {
                    return self.after(cx);
                }
                self.make_room(&fragment);
                self.session.clipboard = Some(fragment);
                self.run("edit.paste", json!({}), cx);
                return;
            }
            self.settle_composing();
            let mut with = self.session.doc.clone();
            let notes = moved_in(&mut with, &mut fragment, &from);
            let pasted = self.paste_cells(&fragment) || {
                self.make_room(&fragment);
                self.session.clipboard = Some(fragment);
                self.session.run("edit.paste", &json!({})).is_ok()
            };
            if pasted {
                // What it refers to comes in with it, in the paste's own step of undo.
                let doc = &mut self.session.doc;
                (doc.media, doc.numbering, doc.styles) = (with.media, with.numbering, with.styles);
                doc.parts.extend(notes);
                self.session.touch();
            }
            return self.after(cx);
        }
        // Pictures copied in the Finder go in as pictures, where their names went in as words.
        if let Some(files) = item.entries().iter().find_map(|e| match e {
            ClipboardEntry::ExternalPaths(files) => Some(files.paths().to_vec()),
            _ => None,
        }).filter(|files| files.iter().any(|f| crate::pane::is_picture(f))) {
            return self.put_files(&files, cx);
        }
        // A picture copied elsewhere goes in as one.
        if let Some(picture) = item.entries().iter().find_map(|e| match e {
            ClipboardEntry::Image(image) => Some(image.clone()),
            _ => None,
        }) {
            self.put_picture(picture.bytes(), "", cx);
            return;
        }
        // Another app's words with their looks. What holds nothing to paste, or is not read, goes in as words.
        let depth = self.session.undo_depth();
        let rich = crate::looks::taken(item.text().as_deref());
        // A spreadsheet's cells go in a table's own.
        if let Some((mut fragment, from)) = rich.as_ref().filter(|_| self.in_table()).and_then(|r| r.table()) {
            let mut with = self.session.doc.clone();
            let _ = moved_in(&mut with, &mut fragment, &from);
            if self.paste_cells(&fragment) {
                let doc = &mut self.session.doc;
                (doc.media, doc.numbering, doc.styles) = (with.media, with.numbering, with.styles);
                self.session.touch();
                return self.after(cx);
            }
        }
        for way in rich.map(|r| r.ways()).unwrap_or_default() {
            self.clear_cells();
            let was = self.session.doc.clone();
            if self.run("edit.pasteSpecial", way, cx) {
                if self.session.doc.plain_text(self.session.sel.focus.story) != was.plain_text(self.session.sel.focus.story) || self.session.doc.media.len() > was.media.len() {
                    return;
                }
                if self.session.undo_depth() > depth {
                    self.session.undo();
                }
            }
        }
        self.paste_words(item.text(), cx);
    }

    /// Words as the paragraph they come into is written.
    pub(super) fn paste_words(&mut self, text: Option<String>, cx: &mut Context<Self>) {
        let Some(text) = text else { return };
        self.clear_cells();
        self.keep_mark();
        self.run("edit.pasteText", json!({ "text": text }), cx);
    }

    /// What is chosen as what comes in takes its place: cells emptied, and a paragraph's end left where no other comes.
    fn make_room(&mut self, fragment: &Fragment) {
        self.clear_cells();
        if matches!(fragment.blocks[..], [Block::Para(_)]) {
            self.keep_mark();
        }
    }
}

fn each(b: &mut Block, f: &mut dyn FnMut(&mut Paragraph), tables: &mut dyn FnMut(&mut wordcraft_doc::Table)) {
    match b {
        Block::Para(p) => f(p),
        Block::Table(t) => {
            tables(t);
            for cell in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                for b in &mut cell.blocks {
                    each(Arc::make_mut(b), f, tables);
                }
            }
        }
    }
}

/// What goes from one document to another with the paragraphs that use it.
struct Moving<'a> {
    from: &'a Document,
    to: &'a mut Document,
    media: BTreeMap<String, String>,
    lists: BTreeMap<u32, u32>,
    notes: BTreeMap<u32, Part>,
    numbered: BTreeMap<u32, u32>,
    /// The number the notes' parts begin at, past what a paste numbers itself.
    next: u32,
}

/// A fragment copied in one document made another's: its pictures and lists
/// under names of that one's, its styles brought where there is none of the
/// name, and what refers to the document it is of left there. Returns the
/// stories of its notes, by their new numbers.
fn moved_in(to: &mut Document, fragment: &mut Fragment, from: &Document) -> BTreeMap<u32, Part> {
    let next = to.parts.keys().next_back().copied().unwrap_or(0) + 100_000;
    let mut m = Moving { from, to, media: BTreeMap::new(), lists: BTreeMap::new(), notes: BTreeMap::new(), numbered: BTreeMap::new(), next };
    for b in &mut fragment.blocks {
        m.block(b);
    }
    for part in fragment.parts.values_mut() {
        for b in &mut part.blocks {
            m.block(Arc::make_mut(b));
        }
    }
    m.notes
}

impl Moving<'_> {
    fn block(&mut self, b: &mut Block) {
        let mut styles = Vec::new();
        each(b, &mut |p| self.para(p), &mut |t| styles.extend(t.props.style.clone()));
        for id in styles {
            self.style(&id);
        }
    }

    fn para(&mut self, p: &mut Paragraph) {
        // Words struck out by a tracked change stay behind, and the rest is plain.
        let mut at = p.len();
        for i in (0..p.runs.len()).rev() {
            let from = at - p.runs[i].len;
            if p.runs[i].props.del.is_some() {
                let _ = p.delete(from, at);
            }
            at = from;
        }
        for off in p.object_offsets().into_iter().rev() {
            if matches!(p.object_at(off), Some(InlineObject::CommentStart { .. } | InlineObject::CommentEnd { .. } | InlineObject::PermStart { .. } | InlineObject::PermEnd { .. })) {
                let _ = p.delete(off, off + wordcraft_doc::para::OBJ.len_utf8());
            }
        }
        for run in &mut p.runs {
            (run.props.ins, run.props.fmt_change) = (None, None);
        }
        (p.mark.ins, p.mark.del, p.section) = (None, None, None);
        for o in &mut p.objects {
            self.object(o);
        }
        if let Some(n) = p.props.numbering.as_mut().filter(|n| n.num != 0) {
            n.num = self.list(n.num);
        }
        for id in p.runs.iter().filter_map(|r| r.props.style.clone()).chain(p.props.style.clone()).collect::<Vec<_>>() {
            self.style(&id);
        }
        p.touch();
    }

    fn object(&mut self, o: &mut InlineObject) {
        match o {
            InlineObject::Image { media, ole, .. } => {
                // The file inside a picture is one of the other document's parts.
                *ole = None;
                if let Some(bytes) = self.from.media.get(media) {
                    let ext = media.rsplit_once('.').map_or("png", |(_, e)| e);
                    let to = &mut self.to;
                    *media = self.media.entry(media.clone()).or_insert_with(|| to.add_media(bytes.to_vec(), ext)).clone();
                }
            }
            InlineObject::Group { children, .. } => children.iter_mut().for_each(|c| self.object(&mut c.obj)),
            InlineObject::NoteRef { id, .. } => {
                // A note begins with its own number, which is a reference to itself.
                if let Some(to) = self.numbered.get(id) {
                    *id = *to;
                    return;
                }
                let Some(part) = self.from.parts.get(id) else { return };
                let (mut part, to) = (part.clone(), self.next);
                self.next += 1;
                self.numbered.insert(*id, to);
                *id = to;
                for b in &mut part.blocks {
                    self.block(Arc::make_mut(b));
                }
                self.notes.insert(to, part);
            }
            _ => {}
        }
    }

    fn list(&mut self, num: u32) -> u32 {
        if let Some(to) = self.lists.get(&num) {
            return *to;
        }
        let Some(n) = self.from.numbering.nums.iter().find(|n| n.id == num) else { return 0 };
        let Some(a) = self.from.numbering.abstracts.iter().find(|a| a.id == n.abstract_id) else { return 0 };
        let to = &mut self.to.numbering;
        let abstract_id = to.abstracts.iter().map(|a| a.id + 1).max().unwrap_or(0);
        let id = to.nums.iter().map(|n| n.id + 1).max().unwrap_or(1);
        to.abstracts.push(AbstractNum { id: abstract_id, ..a.clone() });
        to.nums.push(Num { id, abstract_id, ..n.clone() });
        self.lists.insert(num, id);
        id
    }

    fn style(&mut self, id: &str) {
        if self.to.styles.get(id).is_some() {
            return;
        }
        let Some(mut style) = self.from.styles.get(id).cloned() else { return };
        let based = style.based_on.clone();
        if let Some(n) = style.para.numbering.as_mut().filter(|n| n.num != 0) {
            n.num = self.list(n.num);
        }
        self.to.styles.upsert(style);
        if let Some(based) = based {
            self.style(&based);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{moved_in, Block, Document, InlineObject};
    use serde_json::json;
    use wordcraft_doc::StoryRef;
    use wordcraft_engine::Session;

    /// Bold words, a list, a picture and a note go into another document
    /// whole, and none of it takes the place of that one's own.
    #[test]
    fn what_is_copied_goes_into_another_document_whole() {
        let mut one = Session::new(Document::new());
        let picture = include_bytes!("../../tests/files/picture.png");
        one.run("para.numbering", &json!({})).unwrap();
        one.run("text.insert", &json!({"text": "Counted"})).unwrap();
        one.run("caret.docEnd", &json!({})).unwrap();
        one.run("insert.picture", &json!({"data": gridcraft_engine::io::base64_encode(picture), "alt": ""})).unwrap();
        one.run("caret.docEnd", &json!({})).unwrap();
        one.run("references.footnote", &json!({"text": "Under it"})).unwrap();
        one.sel = wordcraft_engine::Selection { anchor: one.doc.start_of(StoryRef::Body), focus: one.doc.end_of(StoryRef::Body) };
        one.run("format.bold", &json!({})).unwrap();
        one.run("edit.copy", &json!({})).unwrap();
        let mut two = Session::new(Document::new());
        two.run("para.numbering", &json!({})).unwrap();
        two.run("text.insert", &json!({"text": "Its own"})).unwrap();
        let own = two.doc.para(StoryRef::Body, &wordcraft_doc::Path::top(0)).unwrap().props.numbering.unwrap().num;
        let mut fragment = one.clipboard.clone().unwrap();
        let mut to = two.doc.clone();
        let notes = moved_in(&mut to, &mut fragment, &one.doc);
        let Block::Para(p) = &fragment.blocks[0] else { panic!() };
        assert!(p.props_of_char(0).bold == Some(true));
        let num = p.props.numbering.unwrap().num;
        assert!(num != own && to.numbering.nums.iter().any(|n| n.id == num));
        let media = p.objects.iter().find_map(|o| if let InlineObject::Image { media, .. } = o { Some(media) } else { None }).unwrap();
        assert_eq!(to.media[media].as_slice(), picture);
        let note = p.objects.iter().find_map(|o| if let InlineObject::NoteRef { id, .. } = o { Some(id) } else { None }).unwrap();
        assert!(notes.contains_key(note));
    }
}
