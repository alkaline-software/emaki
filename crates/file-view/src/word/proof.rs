//! A Word document's spelling and grammar: the paragraphs of the pages in
//! view, read by the check every file has (`crate::proof`), and a wavy line
//! drawn over the page under what it marks. The engine's own check is off.
//!
//! A run in a face whose letters are all one width is code and is not read,
//! nor is a link, a hidden or a deleted run, a formula, or one marked in
//! Word not to be checked. A run is read in the language it says it is in.

use super::*;
use crate::proof::{self, Block, Chosen, Marked, Marks};
use file_core::check::Kind;
use wordcraft_doc::{Path as At, StoryRef};
use wordcraft_doc::props::TextDirection;
use wordcraft_layout::{para::ClKind, turn_point, Page, ParaLayout, Placed};

/// A paragraph's words in one language, by the paragraph's place.
pub(super) type Key = (StoryRef, At, &'static str);

#[derive(Default)]
pub(super) struct Proofed {
    marks: Marks<Key>,
    /// The document, the pages and the answers the marks were made for.
    of: Option<(u64, (usize, usize), bool, u64)>,
    /// What was right clicked, and the paragraph it is in.
    pub(super) menu: Option<(Key, Marked)>,
}

/// A line to draw under a mark: the page, from where to where, and what it
/// marks. In the page's points.
pub(super) type Under = (usize, (f32, f32), (f32, f32), Kind);

/// Where lines of text stand on their page, and which way they run.
type Stand = (f32, f32, TextDirection);

/// The lines of text a page has, those in a canvas too.
fn each<'a>(items: &'a [Placed], see: &mut dyn FnMut(StoryRef, &'a At, &'a ParaLayout, (usize, usize), Stand)) {
    for it in items {
        match it {
            Placed::Lines { story, path, para, l0, l1, x, y, turn } => see(*story, path, para, (*l0, *l1), (*x, *y, *turn)),
            Placed::Clip { items, .. } => each(items, see),
            _ => {}
        }
    }
}

/// A paragraph as blocks, one for each language its runs are in.
fn blocks(text: &str, pl: &ParaLayout, own: &'static str) -> Vec<Block> {
    // What no cluster stands for is not on the page.
    let mut read: Vec<(std::ops::Range<usize>, &'static str)> = Vec::new();
    for c in &pl.clusters {
        let Some(st) = pl.styles.get(c.style as usize) else { continue };
        let rc = &st.rc;
        if !matches!(c.kind, ClKind::Text | ClKind::Space) || rc.no_proof || rc.hidden || rc.link.is_some() || rc.del.is_some() || crate::office_faces::monospaced(&rc.font) {
            continue;
        }
        let Some(language) = proof::spoken(rc.lang.as_deref(), own) else { continue };
        match read.last_mut() {
            Some((r, l)) if r.end == c.start && *l == language => r.end = c.end,
            _ => read.push((c.start..c.end, language)),
        }
    }
    let mut languages: Vec<&'static str> = read.iter().map(|(_, l)| *l).collect();
    languages.sort_unstable();
    languages.dedup();
    languages
        .into_iter()
        .map(|language| {
            let mut b = Block::of(text, language);
            let mut at = 0;
            for (r, _) in read.iter().filter(|(_, l)| *l == language) {
                b.blank(at..r.start.max(at));
                at = r.end.max(at);
            }
            b.blank(at..text.len());
            b
        })
        .collect()
}

impl WordPane {
    /// Whether a page's stories of this kind are the ones being written in.
    fn parts(page: &Page, edges: bool) -> Vec<&[Placed]> {
        if edges { vec![&page.header, &page.footer] } else { vec![&page.items] }
    }

    /// The marks of the pages in view, `first` to `last`, as lines to draw.
    pub(super) fn proof_lines(&mut self, layout: &DocLayout, (first, last): (usize, usize), cx: &mut Context<Self>) -> Vec<Under> {
        let Some(own) = proof::language(cx) else {
            self.proofed.marks = Marks::default();
            self.proofed.of = None;
            return Vec::new();
        };
        let edges = self.in_header();
        let pages = layout.pages.get(first..=last.min(layout.pages.len().saturating_sub(1))).unwrap_or(&[]);
        let of = (self.session.rev(), (first, last), edges, proof::rev(cx));
        if self.proofed.of != Some(of) {
            let mut all: HashMap<Key, Block> = HashMap::new();
            let doc = &self.session.doc;
            for items in pages.iter().flat_map(|p| Self::parts(p, edges)) {
                each(items, &mut |story, path, pl, _, _| {
                    let Some(p) = doc.para(story, path) else { return };
                    for b in blocks(&p.text, pl, own) {
                        all.entry((story, path.clone(), b.language)).or_insert(b);
                    }
                });
            }
            self.proofed.of = Some(of);
            self.proofed.marks.look(all.into_iter().collect(), |this: &mut Self| &mut this.proofed.marks, cx);
        }
        let mut out = Vec::new();
        if self.proofed.marks.is_empty() {
            return out;
        }
        let caret = Some(&self.session.sel).filter(|s| s.is_collapsed()).map(|s| &s.focus);
        for (n, page) in pages.iter().enumerate() {
            for items in Self::parts(page, edges) {
                each(items, &mut |story, path, pl, (l0, l1), (x, y, turn)| {
                    let Some(top) = pl.lines.get(l0).map(|l| l.top) else { return };
                    let caret = caret.filter(|c| c.story == story && c.path == *path).map(|c| c.off);
                    let mut languages: Vec<&'static str> = pl.styles.iter().filter_map(|s| proof::spoken(s.rc.lang.as_deref(), own)).collect();
                    languages.sort_unstable();
                    languages.dedup();
                    for language in languages {
                        for i in self.proofed.marks.drawn(&(story, path.clone(), language), caret) {
                            for li in l0..l1 {
                                let Some(line) = pl.lines.get(li) else { continue };
                                let (from, to) = (i.range.start.max(line.start), i.range.end.min(line.stop));
                                if from >= to {
                                    continue;
                                }
                                // Where the editors' own line is: past the
                                // middle of what hangs under the letters.
                                let down = pl.caret_metrics(li, to).1 * 0.618;
                                let base = line.baseline - top + down;
                                let on = |u: f32| turn_point(turn, x, y, u, base);
                                out.extend(pl.x_spans(li, from, to).into_iter().filter(|(a, b)| b > a).map(|(a, b)| (first + n, on(a), on(b), i.kind)));
                            }
                        }
                    }
                });
            }
        }
        out
    }

    /// The mark at the caret's place, kept for its menu.
    pub(super) fn mark_here(&mut self, at: &Pos) -> Vec<crate::menu::Entry> {
        let found = self.proofed.marks.at_any(at.off, |(story, path, _)| *story == at.story && *path == at.path);
        self.proofed.menu = found;
        self.proofed.menu.as_ref().map(|(_, m)| m.entries()).unwrap_or_default()
    }

    /// A row of a mark's menu chosen. Whether it was one.
    pub(super) fn proof_act(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let Some((key, marked)) = self.proofed.menu.clone() else { return false };
        match marked.chosen(id, cx) {
            None => return false,
            Some(Chosen::Done(Err(e))) => cx.emit(WordEvent::Said(proof::unkept(e))),
            Some(Chosen::Done(Ok(()))) => {}
            Some(Chosen::Fix(with)) => self.put_fix(&key, &marked, &with, cx),
        }
        self.proofed.menu = None;
        cx.notify();
        true
    }

    /// A correction where the marked words are, with their look, as one step
    /// of undo.
    fn put_fix(&mut self, (story, path, _): &Key, marked: &Marked, with: &str, cx: &mut Context<Self>) {
        let r = marked.issue.range.clone();
        let there = self.session.doc.para(*story, path).and_then(|p| p.text.get(r.clone())) == Some(marked.words.as_str());
        if !there {
            return;
        }
        self.session.close_typing();
        let at = |off: usize| Pos { story: *story, path: path.clone(), off };
        self.session.sel = wordcraft_engine::Selection { anchor: at(r.start), focus: at(r.end) };
        if with.is_empty() {
            self.run("text.delete", json!({}), cx);
        } else {
            self.run("text.insert", json!({"text": with}), cx);
        }
        self.session.close_typing();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Not the toolkit's own of the name.
    use core::prelude::v1::test;

    /// What is read of a paragraph is its prose: not a run of code by its
    /// face, nor a link, and each language by itself.
    #[test]
    fn a_run_of_code_is_not_read() {
        let mut s = Session::new(wordcraft_doc::Document::from_text("The nmupy call laods it: bonjuor 标题 wrld"));
        s.view.proofing = false;
        let text = s.doc.para(StoryRef::Body, &Pos::body(0, 0).path).unwrap().text.clone();
        let mut over = |words: &str, id: &str, with: serde_json::Value| {
            let at = text.find(words).unwrap();
            s.sel = wordcraft_engine::Selection { anchor: Pos::body(0, at), focus: Pos::body(0, at + words.len()) };
            s.run(id, &with).unwrap_or_else(|e| panic!("{id}: {e}"));
        };
        over("nmupy", "format.font", json!({"name": "Consolas"}));
        over("bonjuor", "review.language", json!({"lang": "fr-FR"}));
        let layout = s.layout();
        let mut read = Vec::new();
        for page in &layout.pages {
            each(&page.items, &mut |_, _, pl, _, _| read.extend(blocks(&text, pl, "en-US")));
        }
        assert_eq!(read.iter().map(|b| b.language).collect::<Vec<_>>(), ["en-US", "fr"]);
        let marked: Vec<_> = read[0].read_now().iter().filter(|i| i.kind == Kind::Spelling).map(|i| text[i.range.clone()].to_string()).collect();
        assert_eq!(marked, ["laods", "wrld"]);
    }

    /// Turned words are read as level ones are, and their lines run the way
    /// they do.
    #[test]
    fn turned_words_are_read_where_they_stand() {
        let mut s = Session::new(wordcraft_doc::Document::default());
        s.view.proofing = false;
        s.run("insert.table", &json!({"rows": 1, "cols": 1})).unwrap();
        s.run("text.insert", &json!({"text": "Turned wrods"})).unwrap();
        let mut ways = Vec::new();
        for _ in 0..3 {
            let layout = s.layout();
            each(&layout.pages[0].items, &mut |_, path, pl, (l0, _), (x, y, turn)| {
                if path.0.len() < 2 {
                    return;
                }
                let read = blocks("Turned wrods", pl, "en-US");
                assert_eq!(read[0].read_now().len(), 1);
                let (a, b) = pl.x_spans(l0, 7, 12)[0];
                let (from, to) = (turn_point(turn, x, y, a, 0.), turn_point(turn, x, y, b, 0.));
                ways.push(((to.0 - from.0).round().signum() as i32 * ((to.0 - from.0).abs() > 1.) as i32, (to.1 - from.1).round().signum() as i32 * ((to.1 - from.1).abs() > 1.) as i32));
            });
            s.run("table.textDirection", &json!({})).unwrap();
        }
        assert_eq!(ways, [(1, 0), (0, 1), (0, -1)]);
    }
}
