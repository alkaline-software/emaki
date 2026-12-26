//! Two documents in one: another's blocks taken in with what they need (its pictures, notes, lists, styles and changes), the two compared, and their changes combined.
//!
//! The engine's own compare put the other's blocks in as they were: a picture or a note in them was then looked for among this document's, by a name that is another's here.

use std::collections::BTreeMap;

use wordcraft_doc::props::PropChange;
use wordcraft_doc::{para_block, Block, Blocks, CharProps, Document, InlineObject, Paragraph, Part, Revision, RevisionKind, StoryRef};
use wordcraft_engine::{p, CmdError, CmdResult, CommandSpec, Selection, Session};

use super::*;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("review.compare", "Compare Documents", "Review › Compare", |s, v| {
            let mut other = open(v)?;
            // What was still undecided in either is taken as it reads.
            settled(&mut other);
            let mut own = std::mem::take(&mut s.doc);
            settled(&mut own);
            s.doc = own;
            joined(s, other, v, false)
        })
        .params(r#"{"path": string, "author"?: string}"#),
        CommandSpec::new("review.combine", "Combine Documents", "Review › Compare", |s, v| {
            let other = open(v)?;
            joined(s, other, v, true)
        })
        .params(r#"{"path": string, "author"?: string}"#),
        CommandSpec::new("insert.textFromFile", "Text from File", "Insert › Text › Object", |s, v| {
            let other = open(v)?;
            let mut blocks: Vec<Block> = taken(&mut s.doc, &other).iter().map(|b| (**b).clone()).collect();
            // Its last paragraph's end is this document's own.
            if matches!(blocks.last(), Some(Block::Para(p)) if p.is_empty()) && blocks.len() > 1 {
                blocks.pop();
            }
            let at = wordcraft_engine::cmd::delete_selection(s)?;
            let end = s.doc.insert_fragment(&at, &wordcraft_doc::edit::Fragment { blocks, ..Default::default() })?;
            s.sel = Selection::caret(end);
            Ok(json!({}))
        })
        .params(r#"{"path": string}"#),
    ]
}

fn open(v: &Value) -> Result<Document, CmdError> {
    let path = p::req_str(v, "path")?;
    wordcraft_engine::io::open_path(std::path::Path::new(path)).map_err(CmdError::Failed)
}

fn settled(doc: &mut Document) {
    let mut s = Session::new(std::mem::take(doc));
    let _ = s.run("review.acceptAll", &json!({}));
    *doc = s.doc;
}

// -- taken in

/// Another's blocks, as they are to be in this document: every number and name in them that is of its own changed for one of this one's, and what they name put in.
pub(super) fn taken(doc: &mut Document, other: &Document) -> Blocks {
    let mut blocks = other.body.clone();
    let mut with = Taking { kept: BTreeMap::new(), media: BTreeMap::new(), parts: BTreeMap::new(), comments: BTreeMap::new(), nums: BTreeMap::new(), revs: doc.revisions.len() as u32 };
    doc.revisions.extend(other.revisions.iter().cloned());
    for style in &other.styles.styles {
        if doc.styles.get(&style.id).is_none() {
            doc.styles.upsert(style.clone());
        }
    }
    with.blocks(doc, other, &mut blocks, 0);
    // The last of its paragraphs has no section to end here.
    blocks
}

/// A list of the other's under a number of this document's: its own where this one has the very same under it.
fn own_list(doc: &mut Document, other: &Document, num: u32) -> Option<u32> {
    let of = |d: &Document, id: u32| d.numbering.nums.iter().find(|n| n.id == id).and_then(|n| Some((n.clone(), d.numbering.abstracts.iter().find(|a| a.id == n.abstract_id)?.clone())));
    let (mut own, mut kind) = of(other, num)?;
    if of(doc, num).is_some_and(|(n, a)| n.start_overrides == own.start_overrides && a.levels == kind.levels) {
        return Some(num);
    }
    kind.id = doc.numbering.abstracts.iter().map(|a| a.id + 1).max().unwrap_or(0);
    own.id = doc.numbering.nums.iter().map(|n| n.id + 1).max().unwrap_or(1);
    own.abstract_id = kind.id;
    let to = own.id;
    doc.numbering.abstracts.push(kind);
    doc.numbering.nums.push(own);
    Some(to)
}

struct Taking {
    /// The parts of the other's package taken in, each by the name it has here.
    kept: BTreeMap<String, String>,
    media: BTreeMap<String, String>,
    parts: BTreeMap<u32, u32>,
    comments: BTreeMap<u32, u32>,
    nums: BTreeMap<u32, u32>,
    revs: u32,
}

impl Taking {
    fn blocks(&mut self, doc: &mut Document, other: &Document, blocks: &mut Blocks, deep: usize) {
        if deep > 24 {
            return;
        }
        for block in blocks {
            match Arc::make_mut(block) {
                Block::Para(p) => {
                    // Its sections have headers of its own.
                    p.section = None;
                    self.paragraph(doc, other, p, deep);
                }
                Block::Table(t) => {
                    for cell in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                        self.blocks(doc, other, &mut cell.blocks, deep + 1);
                    }
                }
            }
        }
    }

    fn paragraph(&mut self, doc: &mut Document, other: &Document, p: &mut Paragraph, deep: usize) {
        let revs = self.revs;
        let marks = |c: &mut CharProps| {
            (c.ins, c.del) = (c.ins.map(|r| r + revs), c.del.map(|r| r + revs));
            if let Some(f) = &mut c.fmt_change {
                f.rev += revs;
            }
        };
        p.runs.iter_mut().for_each(|r| marks(&mut r.props));
        marks(&mut p.mark);
        if let Some(f) = &mut p.props.fmt_change {
            f.rev += revs;
        }
        p.props.num_change = None;
        if let Some(n) = p.props.numbering.as_mut().filter(|n| n.num != 0) {
            n.num = self.list(doc, other, n.num);
        }
        for o in &mut p.objects {
            self.object(doc, other, o, deep);
        }
        p.touch();
    }

    fn list(&mut self, doc: &mut Document, other: &Document, num: u32) -> u32 {
        if let Some(had) = self.nums.get(&num) {
            return *had;
        }
        let to = own_list(doc, other, num).unwrap_or(num);
        self.nums.insert(num, to);
        to
    }

    fn part(&mut self, doc: &mut Document, other: &Document, id: u32, deep: usize) -> Option<u32> {
        if let Some(had) = self.parts.get(&id) {
            return Some(*had);
        }
        let part = other.parts.get(&id)?;
        let to = doc.add_part(part.kind, Blocks::new());
        self.parts.insert(id, to);
        let mut blocks = part.blocks.clone();
        self.blocks(doc, other, &mut blocks, deep + 1);
        doc.parts.insert(to, Part { kind: part.kind, blocks, body: wordcraft_doc::TextBody { next: None, ..part.body } });
        Some(to)
    }

    fn comment(&mut self, doc: &mut Document, other: &Document, id: u32, deep: usize) -> u32 {
        if let Some(had) = self.comments.get(&id) {
            return *had;
        }
        let to = doc.comments.keys().next_back().map_or(0, |k| k + 1);
        self.comments.insert(id, to);
        if let Some(own) = other.comments.get(&id) {
            if let Some(part) = self.part(doc, other, own.part, deep) {
                doc.comments.insert(to, wordcraft_doc::Comment { part, parent: None, ..own.clone() });
                if let Some(parent) = own.parent {
                    let parent = self.comment(doc, other, parent, deep);
                    if let Some(c) = doc.comments.get_mut(&to) {
                        c.parent = Some(parent);
                    }
                }
            }
        }
        to
    }

    /// A picture of the other's by the name it has here.
    fn picture(&mut self, doc: &mut Document, other: &Document, media: &mut String) {
        if let Some(had) = self.media.get(media) {
            *media = had.clone();
        } else if let Some(bytes) = other.media.get(media) {
            let (stem, ext) = media.rsplit_once('.').map_or((media.as_str(), "png"), |m| m);
            // The same picture is the same under whichever name.
            let same = doc.media.iter().find(|(_, b)| b.len() == bytes.len() && *b == bytes).map(|(name, _)| name.clone());
            let mut name = same.unwrap_or_else(|| media.clone());
            let mut n = 1;
            while doc.media.get(&name).is_some_and(|b| b != bytes) {
                n += 1;
                name = format!("{stem}-{n}.{ext}");
            }
            doc.media.insert(name.clone(), bytes.clone());
            self.media.insert(std::mem::replace(media, name.clone()), name);
        }
    }

    /// Markup of the other's with its parts, and what those name in their turn, in this document's package.
    fn embedded(&mut self, doc: &mut Document, other: &Document, of: Option<Arc<wordcraft_doc::graphic::Embedded>>) -> Option<Arc<wordcraft_doc::graphic::Embedded>> {
        let mut of = (*of?).clone();
        for r in of.refs.iter_mut().filter(|r| !r.external) {
            r.target = self.packed(doc, other, &r.target, 0)?;
        }
        Some(Arc::new(of))
    }

    fn packed(&mut self, doc: &mut Document, other: &Document, name: &str, deep: usize) -> Option<String> {
        use crate::parts::take::KEPT;
        if let Some(had) = self.kept.get(name) {
            return Some(had.clone());
        }
        let bytes = other.passthrough.get(name).filter(|_| deep < 6)?.clone();
        let (stem, ext) = name.rsplit_once('.').unwrap_or((name, "bin"));
        let mut to = name.to_string();
        let mut n = 1;
        while doc.passthrough.contains_key(&to) {
            n += 1;
            to = format!("{stem}-{n}.{ext}");
        }
        doc.passthrough.insert(to.clone(), bytes);
        self.kept.insert(name.into(), to.clone());
        let list = other.passthrough.get(KEPT).map(|l| String::from_utf8_lossy(l).into_owned()).unwrap_or_default();
        let mut lines = String::new();
        for line in list.lines() {
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["P", of, kind] if of == name => lines.push_str(&format!("P\t{to}\t{kind}\n")),
                ["R", of, id, kind, target, "I"] if of == name => {
                    if let Some(target) = self.packed(doc, other, target, deep + 1) {
                        lines.push_str(&format!("R\t{to}\t{id}\t{kind}\t{target}\tI\n"));
                    }
                }
                ["R", of, id, kind, target, out] if of == name => lines.push_str(&format!("R\t{to}\t{id}\t{kind}\t{target}\t{out}\n")),
                _ => {}
            }
        }
        let had = doc.passthrough.get(KEPT).map(|l| String::from_utf8_lossy(l).into_owned()).unwrap_or_default();
        doc.passthrough.insert(KEPT.into(), Arc::new(format!("{had}{lines}").into_bytes()));
        Some(to)
    }

    fn object(&mut self, doc: &mut Document, other: &Document, o: &mut InlineObject, deep: usize) {
        // Its own markup, with the parts that names.
        if let Some(f) = o.float_mut() {
            if let Some(mut kept) = f.kept.as_deref().cloned() {
                (kept.props, kept.fill, kept.click) = (self.embedded(doc, other, kept.props.take()), self.embedded(doc, other, kept.fill.take()), self.embedded(doc, other, kept.click.take()));
                f.kept = Some(Arc::new(kept));
            }
            if let Some(mut own) = f.other.as_deref().cloned() {
                let whole = own.whole.take();
                own.whole = whole.and_then(|(w, like)| Some((self.embedded(doc, other, Some(w))?, like)));
                f.other = self.embedded(doc, other, Some(own.graphic.clone())).map(|graphic| Arc::new(wordcraft_doc::drawn::Other { graphic, ..own }));
            }
        }
        match o {
            InlineObject::Graphic { graphic, .. } => {
                let mut own = (**graphic).clone();
                own.source = self.embedded(doc, other, own.source.take());
                for item in &mut own.items {
                    if let wordcraft_doc::graphic::GraphicItem::Image { media, .. } = item {
                        self.picture(doc, other, media);
                    }
                }
                *graphic = Arc::new(own);
            }
            InlineObject::Image { media, ole, .. } => {
                *ole = self.embedded(doc, other, ole.take());
                self.picture(doc, other, media);
            }
            InlineObject::Shape { story, extra, .. } => {
                (extra.start, extra.end, extra.id) = (None, None, 0);
                *story = story.and_then(|id| self.part(doc, other, id, deep));
            }
            InlineObject::Group { children, .. } => children.iter_mut().for_each(|c| self.object(doc, other, &mut c.obj, deep + 1)),
            InlineObject::NoteRef { id, .. } => {
                if let Some(to) = self.part(doc, other, *id, deep) {
                    *id = to;
                }
            }
            InlineObject::CommentStart { id } | InlineObject::CommentEnd { id } => *id = self.comment(doc, other, *id, deep),
            _ => {}
        }
    }
}

// -- compared

/// What of two is the same and what is not, as steps through both.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Same,
    Gone,
    New,
}

/// The longest run of the same in both. Where the two are so large that all pairs would take long, those that are in each once lead, and between them the same is tried.
fn steps<T: PartialEq + std::hash::Hash + Eq>(a: &[T], b: &[T]) -> Vec<Step> {
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (am, bm) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let mut out = vec![Step::Same; head];
    if am.is_empty() || bm.is_empty() {
        out.extend(std::iter::repeat_n(Step::Gone, am.len()).chain(std::iter::repeat_n(Step::New, bm.len())));
    } else if am.len() * bm.len() <= 4_000_000 {
        let w = bm.len() + 1;
        let mut best = vec![0u32; (am.len() + 1) * w];
        for i in (0..am.len()).rev() {
            for j in (0..bm.len()).rev() {
                best[i * w + j] = if am[i] == bm[j] { best[(i + 1) * w + j + 1] + 1 } else { best[(i + 1) * w + j].max(best[i * w + j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < am.len() || j < bm.len() {
            if i < am.len() && j < bm.len() && am[i] == bm[j] {
                out.push(Step::Same);
                (i, j) = (i + 1, j + 1);
            } else if j == bm.len() || (i < am.len() && best[(i + 1) * w + j] >= best[i * w + j + 1]) {
                out.push(Step::Gone);
                i += 1;
            } else {
                out.push(Step::New);
                j += 1;
            }
        }
    } else {
        let mut count: HashMap<&T, (usize, usize, usize, usize)> = HashMap::new();
        for (i, x) in am.iter().enumerate() {
            let c = count.entry(x).or_default();
            (c.0, c.2) = (c.0 + 1, i);
        }
        for (j, y) in bm.iter().enumerate() {
            let c = count.entry(y).or_default();
            (c.1, c.3) = (c.1 + 1, j);
        }
        let mut leads: Vec<(usize, usize)> = count.values().filter(|c| (c.0, c.1) == (1, 1)).map(|c| (c.2, c.3)).collect();
        leads.sort_unstable();
        // Of those that are in each once, as many as go on in both.
        let mut kept: Vec<(usize, usize)> = Vec::new();
        for lead in leads {
            if kept.last().is_none_or(|l| l.1 < lead.1) {
                kept.push(lead);
            }
        }
        if kept.is_empty() {
            out.extend(std::iter::repeat_n(Step::Gone, am.len()).chain(std::iter::repeat_n(Step::New, bm.len())));
        } else {
            let (mut i, mut j) = (0, 0);
            for (x, y) in kept {
                out.extend(steps(&am[i..x], &bm[j..y]));
                out.push(Step::Same);
                (i, j) = (x + 1, y + 1);
            }
            out.extend(steps(&am[i..], &bm[j..]));
        }
    }
    out.extend(std::iter::repeat_n(Step::Same, tail));
    out
}

/// Who changed it: the marks its changes have.
struct By {
    ins: u32,
    del: u32,
    fmt: u32,
    combine: bool,
}

fn joined(s: &mut Session, other: Document, v: &Value, combine: bool) -> CmdResult {
    let who = |d: &Document| if d.core.last_modified_by.trim().is_empty() { d.core.creator.clone() } else { d.core.last_modified_by.clone() };
    let author = p::str(v, "author").map(String::from).filter(|a| !a.trim().is_empty()).unwrap_or_else(|| who(&other));
    let author = if author.trim().is_empty() { s.author.clone() } else { author };
    let blocks = taken(&mut s.doc, &other);
    let date = format!("{}Z", chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S"));
    let at = s.doc.revisions.len() as u32;
    for kind in [RevisionKind::Insert, RevisionKind::Delete, RevisionKind::Format] {
        s.doc.revisions.push(Revision::new(kind, author.clone(), date.clone()));
    }
    let by = By { ins: at, del: at + 1, fmt: at + 2, combine };
    s.doc.body = of_blocks(&s.doc.body, &blocks, &by, 0);
    s.doc.ensure_nonempty();
    s.touch();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    Ok(json!({ "author": author }))
}

/// A paragraph's words before any change in it that is undecided.
fn before(p: &Paragraph) -> String {
    let mut out = String::new();
    let mut at = 0;
    for r in &p.runs {
        if r.props.ins.is_none() {
            out.push_str(p.text.get(at..at + r.len).unwrap_or(""));
        }
        at += r.len;
    }
    out
}

fn said(b: &Block, by: &By, deep: usize) -> String {
    match b {
        Block::Para(p) if by.combine => before(p),
        Block::Para(p) => {
            let things: String = p.objects.iter().map(|o| match o { InlineObject::Image { media, .. } => media.as_str(), InlineObject::Equation { linear, .. } => linear.as_str(), _ => "" }).collect();
            format!("{}{things}", p.text)
        }
        Block::Table(t) if deep < 16 => format!("\u{1}{}", t.rows.iter().map(|r| r.cells.iter().map(|c| c.blocks.iter().map(|b| said(b, by, deep + 1)).collect::<Vec<_>>().join("\n")).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\u{2}")),
        Block::Table(_) => String::new(),
    }
}

/// Whether all of it is put in by an undecided change.
fn all_new(b: &Block) -> bool {
    matches!(b, Block::Para(p) if !p.text.is_empty() && before(p).is_empty())
}

fn marked(b: &Block, f: &dyn Fn(&mut CharProps), deep: usize) -> Arc<Block> {
    let mut b = b.clone();
    match &mut b {
        Block::Para(p) => {
            let len = p.len();
            let _ = p.format(0, len, f);
            f(&mut p.mark);
        }
        Block::Table(t) if deep < 16 => t.rows.iter_mut().flat_map(|r| &mut r.cells).for_each(|c| c.blocks = c.blocks.iter().map(|b| marked(b, f, deep + 1)).collect()),
        Block::Table(_) => {}
    }
    Arc::new(b)
}

fn of_blocks(a: &Blocks, b: &Blocks, by: &By, deep: usize) -> Blocks {
    let of = |x: &Blocks| x.iter().map(|b| said(b, by, deep)).collect::<Vec<_>>();
    let (ka, kb) = (of(a), of(b));
    let steps = steps(&ka, &kb);
    let (mut i, mut j, mut k) = (0, 0, 0);
    let mut out = Blocks::new();
    while k < steps.len() {
        if steps[k] == Step::Same {
            out.push(of_two(&a[i], &b[j], by, deep));
            (i, j, k) = (i + 1, j + 1, k + 1);
            continue;
        }
        let run = steps[k..].iter().take_while(|s| **s != Step::Same).count();
        let gone = steps[k..k + run].iter().filter(|s| **s == Step::Gone).count();
        let (mut ga, mut gb): (Vec<_>, Vec<_>) = (a[i..i + gone].iter().collect(), b[j..j + run - gone].iter().collect());
        if by.combine {
            // Each one's own new paragraphs stand as they are.
            out.extend(ga.iter().filter(|x| all_new(x)).map(|x| (*x).clone()));
            ga.retain(|x| !all_new(x));
            out.extend(gb.iter().filter(|x| all_new(x)).map(|x| (*x).clone()));
            gb.retain(|x| !all_new(x));
        }
        for n in 0..ga.len().max(gb.len()) {
            match (ga.get(n), gb.get(n)) {
                (Some(x), Some(y)) if like(x, y, by) => out.push(of_two(x, y, by, deep)),
                (x, y) => {
                    out.extend(x.map(|x| marked(x, &|c| if c.ins.is_none() { c.del = c.del.or(Some(by.del)) }, 0)));
                    out.extend(y.map(|y| marked(y, &|c| if c.del.is_none() { c.ins = c.ins.or(Some(by.ins)) }, 0)));
                }
            }
        }
        (i, j, k) = (i + gone, j + run - gone, k + run);
    }
    out
}

/// Whether two that are not the same are one changed: paragraphs that share some words, tables of one shape.
fn like(a: &Block, b: &Block, by: &By) -> bool {
    match (a, b) {
        (Block::Para(x), Block::Para(y)) => {
            let (x, y) = if by.combine { (before(x), before(y)) } else { (x.text.clone(), y.text.clone()) };
            let words = words(&x);
            x.trim().is_empty() || y.trim().is_empty() || words.iter().filter(|w| w.trim().chars().count() > 1 || !w.is_ascii()).any(|w| y.contains(w.trim()) && !w.trim().is_empty())
        }
        (Block::Table(x), Block::Table(y)) => x.rows.len() == y.rows.len() && x.rows.iter().zip(&y.rows).all(|(r, q)| r.cells.len() == q.cells.len()),
        _ => false,
    }
}

fn of_two(a: &Arc<Block>, b: &Arc<Block>, by: &By, deep: usize) -> Arc<Block> {
    match (&**a, &**b) {
        (Block::Para(x), Block::Para(y)) => {
            let mut p = if by.combine { both(x, y) } else { changed(x, y, by) };
            // The section it ends is this document's.
            p.section = x.section.clone();
            para_block(p)
        }
        (Block::Table(x), Block::Table(y)) if deep < 16 && x.rows.len() == y.rows.len() => {
            let mut t = x.clone();
            for (row, new) in t.rows.iter_mut().zip(&y.rows) {
                for (cell, new) in row.cells.iter_mut().zip(&new.cells) {
                    cell.blocks = of_blocks(&cell.blocks, &new.blocks, by, deep + 1);
                }
            }
            Arc::new(Block::Table(t))
        }
        _ => a.clone(),
    }
}

/// A text cut into its words and what is between them, a letter of Chinese or Japanese by itself.
fn words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    let kind = |c: char| if c.is_alphanumeric() && (c as u32) < 0x2E80 { 1 } else if c == ' ' { 2 } else { 0 };
    let mut last: Option<char> = None;
    for (i, c) in text.char_indices() {
        if last.is_some_and(|l| kind(l) != kind(c) || kind(c) == 0) {
            out.push(&text[from..i]);
            from = i;
        }
        last = Some(c);
    }
    if from < text.len() {
        out.push(&text[from..]);
    }
    out
}

/// Some of a paragraph, with its objects.
fn piece(p: &Paragraph, from: usize, to: usize) -> Paragraph {
    let mut out = p.clone();
    let _ = out.delete(to, out.len());
    let _ = out.delete(0, from);
    out
}

/// A paragraph as the other has it, what went and what came marked, and what is set otherwise.
fn changed(a: &Paragraph, b: &Paragraph, by: &By) -> Paragraph {
    let (wa, wb) = (words(&a.text), words(&b.text));
    let steps = steps(&wa, &wb);
    let mut out = piece(b, 0, 0);
    // What only the proofing reads is no change of how it looks.
    let bare = |c: &CharProps| CharProps { link: None, ins: None, del: None, fmt_change: None, no_proof: None, ..c.clone() };
    let (mut i, mut j, mut x, mut y, mut k) = (0, 0, 0, 0, 0);
    while k < steps.len() {
        let run = steps[k..].iter().take_while(|s| **s == steps[k]).count();
        let (na, nb) = match steps[k] { Step::Same => (run, run), Step::Gone => (run, 0), Step::New => (0, run) };
        let (la, lb): (usize, usize) = (wa[i..i + na].iter().map(|w| w.len()).sum(), wb[j..j + nb].iter().map(|w| w.len()).sum());
        let mut own = if steps[k] == Step::Gone { piece(a, x, x + la) } else { piece(b, y, y + lb) };
        let len = own.len();
        match steps[k] {
            Step::Gone => drop(own.format(0, len, &|c| c.del = Some(by.del))),
            Step::New => drop(own.format(0, len, &|c| c.ins = Some(by.ins))),
            Step::Same => {
                // Set otherwise than it was, by the runs of both.
                let was = piece(a, x, x + la);
                let edges = |p: &Paragraph| p.runs.iter().scan(0, |at, r| { *at += r.len; Some(*at) }).collect::<std::collections::BTreeSet<_>>();
                let cuts: Vec<usize> = edges(&own).union(&edges(&was)).copied().collect();
                let mut from = 0;
                for to in cuts {
                    let (old, new) = (bare(was.props_of_char(from)), bare(own.props_of_char(from)));
                    if old != new && was.text.is_char_boundary(from) && own.text.is_char_boundary(to.min(len)) && from < len {
                        let _ = own.format(from, to.min(len), &|c| c.fmt_change = PropChange::boxed(by.fmt, old.clone()));
                    }
                    from = to;
                }
            }
        }
        append(&mut out, own);
        (i, j, x, y, k) = (i + na, j + nb, x + la, y + lb, k + run);
    }
    let bare = |p: &wordcraft_doc::ParaProps| wordcraft_doc::ParaProps { num_change: None, fmt_change: None, ..p.clone() };
    if bare(&a.props) != bare(&b.props) {
        out.props.fmt_change = PropChange::boxed(by.fmt, bare(&a.props));
    }
    out
}

fn append(out: &mut Paragraph, more: Paragraph) {
    if !more.text.is_empty() {
        out.append(more);
    }
}

/// A paragraph with the changes of both in it, where before any change it was one.
fn both(a: &Paragraph, b: &Paragraph) -> Paragraph {
    let mut out = a.clone();
    if before(a) != before(b) {
        return out;
    }
    // Where each place of what was before is in this one: past what is put in there.
    let mut places: Vec<usize> = Vec::new();
    let mut at = 0;
    for r in &a.runs {
        if r.props.ins.is_none() {
            places.extend(at..at + r.len);
        }
        at += r.len;
    }
    places.push(a.len());
    let mut work: Vec<(usize, usize, usize, bool)> = Vec::new();
    let (mut at, mut was) = (0, 0);
    for r in &b.runs {
        if r.props.ins.is_some() {
            work.push((was, at, r.len, true));
        } else {
            if r.props.del.is_some() {
                work.push((was, at, r.len, false));
            }
            was += r.len;
        }
        at += r.len;
    }
    // From the end, so a place found stays.
    for (was, at, len, new) in work.into_iter().rev() {
        let own = piece(b, at, at + len);
        if new {
            let to = places.get(was).copied().unwrap_or(a.len());
            // The same put in by both is there once.
            let had = a.text.get(to.saturating_sub(own.text.len())..to).is_some_and(|t| t == own.text && !own.text.is_empty() && a.props_of_char(to - own.text.len()).ins.is_some());
            if !had {
                let mut end = piece(&out, to, out.len());
                let _ = out.delete(to, out.len());
                append(&mut out, own);
                end.props = out.props.clone();
                append(&mut out, end);
            }
        } else {
            let mark = b.props_of_char(at).del;
            for place in places.get(was..was + len).unwrap_or_default().iter().rev() {
                let end = a.text[*place..].chars().next().map_or(1, char::len_utf8);
                if a.text.is_char_boundary(*place) {
                    let _ = out.format(*place, *place + end, &|c| c.del = c.del.or(mark));
                }
            }
        }
    }
    out
}

impl WordPane {
    pub(super) fn ask_both(&mut self, combine: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_file(
            move |this, file, _, cx| {
                if !this.run(if combine { "review.combine" } else { "review.compare" }, json!({ "path": file }), cx) {
                    cx.emit(WordEvent::Said(t("The two could not be compared.").into()));
                }
            },
            window,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::own;
    use serde_json::json;
    use wordcraft_doc::{Document, InlineObject, StoryRef};

    fn dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("file-view-both-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn saved(s: &wordcraft_engine::Session, name: &str) -> std::path::PathBuf {
        let path = dir().join(name);
        std::fs::write(&path, wordcraft_docx::write(&s.doc).unwrap()).unwrap();
        path
    }

    fn png(color: [u8; 4]) -> String {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(8, 8, image::Rgba(color)).write_to(&mut out, image::ImageFormat::Png).unwrap();
        gridcraft_engine::io::base64_encode(&out.into_inner())
    }

    fn begun() -> wordcraft_engine::Session {
        let mut s = own::session(Document::from_text("Kilns are hot.\nThey are fired with wood.\nThe end."));
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("insert.picture", &json!({"data": png([255, 0, 0, 255]), "alt": "red"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s
    }

    /// The other's words, picture and note are in it with this one's, what went and what came marked, and each way out is one of the two.
    #[test]
    fn two_are_compared() {
        let mut other = begun();
        for (id, with) in [("edit.replaceAll", json!({"text": "wood", "with": "gas and oil"})), ("caret.docEnd", json!({})), ("insert.picture", json!({"data": png([0, 0, 255, 255]), "alt": "blue"})), ("caret.docEnd", json!({})), ("references.footnote", json!({"text": "A note of the other."}))] {
            other.run(id, &with).unwrap();
        }
        let file = saved(&other, "other.docx");
        let mut s = begun();
        s.run("references.footnote", &json!({"text": "A note of this one."})).unwrap();
        let was = s.doc.plain_text(StoryRef::Body);
        s.run("review.compare", &json!({"path": file, "author": "Bo"})).unwrap();
        let bytes = wordcraft_docx::write(&s.doc).unwrap();
        crate::office_faces::leave("compared", "docx", &bytes);
        let doc = wordcraft_docx::read(&bytes).unwrap();
        let text = doc.plain_text(StoryRef::Body);
        assert!(text.contains("wood") && text.contains("gas and oil") && doc.revisions.iter().any(|r| r.author == "Bo"), "{text}");
        assert_eq!(doc.media.len(), 2);
        let mut yes = own::session(doc.clone());
        yes.run("review.acceptAll", &json!({})).unwrap();
        assert_eq!(yes.doc.plain_text(StoryRef::Body), other.doc.plain_text(StoryRef::Body));
        let notes: Vec<String> = yes.doc.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter().filter_map(|o| match o { InlineObject::NoteRef { id, .. } => Some(*id), _ => None }).collect::<Vec<_>>()).map(|id| yes.doc.plain_text(StoryRef::Part(id)).trim().to_string()).collect();
        assert_eq!(notes, ["A note of the other."]);
        let mut no = own::session(doc);
        no.run("review.rejectAll", &json!({})).unwrap();
        assert_eq!(no.doc.plain_text(StoryRef::Body), was);
        s.undo();
        assert_eq!(s.doc.plain_text(StoryRef::Body), was);
    }

    /// Two people's tracked changes to one text are all in one, each under its own name.
    #[test]
    fn the_changes_of_two_are_combined() {
        let edited = |who: &str, find: &str, put: &str| {
            let mut s = begun();
            s.author = who.into();
            s.run("review.trackChanges", &json!({"value": true})).unwrap();
            s.run("edit.replaceAll", &json!({"text": find, "with": put})).unwrap();
            s
        };
        let file = saved(&edited("Bo", "fired", "heated"), "bo.docx");
        let mut s = edited("Ann", "wood", "coal");
        s.run("review.combine", &json!({"path": file})).unwrap();
        let bytes = wordcraft_docx::write(&s.doc).unwrap();
        crate::office_faces::leave("combined", "docx", &bytes);
        let doc = wordcraft_docx::read(&bytes).unwrap();
        let by: std::collections::BTreeSet<&str> = doc.revisions.iter().map(|r| r.author.as_str()).collect();
        assert!(by.contains("Ann") && by.contains("Bo"), "{by:?}");
        let mut yes = own::session(doc.clone());
        yes.run("review.acceptAll", &json!({})).unwrap();
        assert!(yes.doc.plain_text(StoryRef::Body).contains("They are heated with coal."), "{}", yes.doc.plain_text(StoryRef::Body));
        let mut no = own::session(doc);
        no.run("review.rejectAll", &json!({})).unwrap();
        assert_eq!(no.doc.plain_text(StoryRef::Body), begun().doc.plain_text(StoryRef::Body));
    }

    /// A file's text is put in with its picture and its note, though this document has a picture by that name.
    #[test]
    fn a_file_put_in_brings_what_it_needs() {
        let mut other = own::session(Document::from_text("Of the other. "));
        other.run("caret.docEnd", &json!({})).unwrap();
        other.run("insert.picture", &json!({"data": png([0, 0, 255, 255]), "alt": "blue"})).unwrap();
        other.run("caret.docEnd", &json!({})).unwrap();
        other.run("references.footnote", &json!({"text": "Its note."})).unwrap();
        let file = saved(&other, "in.docx");
        let mut s = begun();
        s.run("insert.textFromFile", &json!({"path": file})).unwrap();
        let doc = wordcraft_docx::read(&wordcraft_docx::write(&s.doc).unwrap()).unwrap();
        assert_eq!(doc.media.len(), 2);
        assert!(doc.plain_text(StoryRef::Body).contains("Of the other.") && doc.parts.values().any(|p| p.blocks.iter().filter_map(|b| b.as_para()).any(|p| p.text.contains("Its note."))));
    }
}
