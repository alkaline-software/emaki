//! A Word document's words put into another language (`parts::translate`): those chosen, or every paragraph the pages show, in their place or in a document of their own.
//!
//! A stretch is written anew in the look most of it had; what stands among the words (a picture, a note's number, a tab) stays as it is. One of a document whose changes are tracked goes in by the engine's own command, so it is a change like any other.

use super::*;
use crate::parts::translate::{stretches, Stretch, Translates, Translator};
use wordcraft_doc::para::Paragraph;
use wordcraft_doc::{Document, Path as At, StoryRef};

/// Where a stretch is.
pub(crate) type Place = (StoryRef, At, std::ops::Range<usize>);

/// The look most of the letters of a stretch have. A link stays one where all of it is the same.
fn look(p: &Paragraph, r: &std::ops::Range<usize>) -> wordcraft_doc::props::CharProps {
    let mut all: Vec<(usize, &wordcraft_doc::props::CharProps)> = Vec::new();
    for (own, props) in p.run_ranges() {
        let n = own.end.min(r.end).saturating_sub(own.start.max(r.start));
        if n == 0 {
            continue;
        }
        match all.iter_mut().find(|(_, had)| *had == props) {
            Some((m, _)) => *m += n,
            None => all.push((n, props)),
        }
    }
    let Some((_, most)) = all.iter().max_by_key(|(n, _)| *n) else { return Default::default() };
    let mut props = (*most).clone();
    if all.iter().any(|(_, other)| other.link != props.link) {
        props.link = None;
    }
    props
}

/// The new words in a document, the last first, so what is before stands where it did.
fn put(doc: &mut Document, new: &[(Stretch<Place>, String)], into: &str) -> usize {
    let mut done = 0;
    for (s, words) in new.iter().rev() {
        let (story, path, r) = &s.at;
        let Ok(p) = doc.para_mut(*story, path) else { continue };
        if p.text.get(r.clone()) != Some(s.words.as_str()) {
            continue;
        }
        let mut props = look(p, r);
        // Chinese, Japanese and Korean have a mark of their own in a run, which its letters say too.
        if !["zh", "ja", "ko"].iter().any(|t| into.starts_with(t)) {
            props.lang = Some(into.into());
        }
        if p.delete(r.start, r.end).is_ok() && p.insert_text(r.start, words, &props).is_ok() {
            done += 1;
        }
    }
    done
}

/// The words of a paragraph within a range, less those that are struck out of it by a tracked change.
fn told(p: &Paragraph, within: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
    let mut parts = vec![within];
    for gone in p.deleted_ranges() {
        parts = parts.into_iter().flat_map(|r| [r.start..r.end.min(gone.start.max(r.start)), r.start.max(gone.end.min(r.end))..r.end]).filter(|r| r.start < r.end).collect();
    }
    parts.into_iter().flat_map(|r| stretches(&p.text, r)).collect()
}

impl Translates for WordPane {
    type Place = Place;
    const APART: bool = true;

    fn translator(&mut self) -> &mut Translator<Place> {
        &mut self.things.turn
    }

    fn to_turn(&mut self, _: &Window, _: &mut Context<Self>) -> (Vec<Stretch<Place>>, bool) {
        let (a, b) = self.session.sel.ordered();
        let whole = a == b && self.cells().is_none();
        let of: Vec<(StoryRef, At, std::ops::Range<usize>)> = if let Some(cells) = self.cells() {
            cells.paras(&self.session.doc).into_iter().map(|(story, path)| (story, path, 0..usize::MAX)).collect()
        } else if a == b {
            self.paras_shown().into_iter().map(|(story, path)| (story, path, 0..usize::MAX)).collect()
        } else {
            let from = |path: &At| if *path == a.path { a.off } else { 0 };
            let to = |path: &At| if *path == b.path { b.off } else { usize::MAX };
            self.session.doc.para_paths_in(&a, &b).into_iter().map(|path| (a.story, path.clone(), from(&path)..to(&path))).collect()
        };
        let doc = &self.session.doc;
        let all = of
            .into_iter()
            .filter_map(|(story, path, r)| Some((story, doc.para(story, &path)?, path, r)))
            .flat_map(|(story, p, path, r)| told(p, r.start.min(p.text.len())..r.end.min(p.text.len())).into_iter().map(move |r| Stretch { words: p.text[r.clone()].to_string(), at: (story, path.clone(), r) }))
            .collect();
        (all, whole)
    }

    fn turned_put(&mut self, new: Vec<(Stretch<Place>, String)>, into: &str, _: &mut Window, cx: &mut Context<Self>) {
        let open = self.session.doc.settings.protection.as_deref().is_none_or(|p| p == "none") && !self.session.doc.settings.track_changes;
        self.settle_composing();
        self.session.close_typing();
        let was = self.session.sel.clone();
        if open {
            self.session.checkpoint("Translate");
            if put(&mut self.session.doc, &new, into) == 0 {
                return;
            }
            self.session.touch();
            self.session.dirty = true;
        } else {
            let mut done = false;
            for (s, words) in new.iter().rev() {
                let (story, path, r) = &s.at;
                let at = |off: usize| Pos { story: *story, path: path.clone(), off };
                self.session.sel = wordcraft_engine::Selection { anchor: at(r.start), focus: at(r.end) };
                if done {
                    self.session.join_next_undo();
                }
                if !self.run_to("text.insert", json!({ "text": words }), Some(View::Stays), cx) {
                    self.session.sel = was;
                    self.turn_say(t("This document cannot be changed here.").into(), cx);
                    return;
                }
                self.session.close_typing();
                done = true;
            }
        }
        // What was chosen is chosen still, as it reads now.
        let doc = &self.session.doc;
        self.session.sel = match (new.first(), new.last()) {
            (Some((first, _)), Some((last, words))) if !was.is_collapsed() => {
                let same: isize = new.iter().filter(|(s, _)| s.at.1 == last.at.1 && s.at.2.start < last.at.2.start).map(|(s, w)| w.len() as isize - s.words.len() as isize).sum();
                let end = (last.at.2.start as isize + same).max(0) as usize + words.len();
                wordcraft_engine::Selection { anchor: doc.clamp(&Pos { story: first.at.0, path: first.at.1.clone(), off: first.at.2.start }), focus: doc.clamp(&Pos { story: last.at.0, path: last.at.1.clone(), off: end }) }
            }
            _ => wordcraft_engine::Selection::caret(doc.clamp(&was.ordered().0)),
        };
        self.after_with(View::Stays, cx);
    }

    /// The document as it is with the new words in it, given its place first and then opened beside this one.
    fn turned_apart(&mut self, new: Vec<(Stretch<Place>, String)>, into: &str, _: &mut Window, cx: &mut Context<Self>) {
        use file_browser::{Ask, Want};
        let mut doc = self.session.doc.clone();
        put(&mut doc, &new, into);
        let name = format!("{} – {}.docx", self.path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), crate::hear::said(into));
        let takes = |name: &str| name.rsplit_once('.').is_none_or(|(_, e)| e.eq_ignore_ascii_case("docx"));
        let asked = file_browser::ask(Ask::new("word-translated", Want::Save { name }, t("Translate"), "icons/device-floppy.svg", t("Save")).takes(takes).start(self.path.parent().map(Path::to_path_buf)), cx);
        cx.spawn(async move |this, cx| {
            let Some(to) = asked.await.ok().flatten().and_then(|a| a.files().into_iter().next()) else { return };
            let file = to.clone();
            let done = cx.background_executor().spawn(async move {
                let bytes = wordcraft_docx::write(&doc).map_err(|e| e.to_string())?;
                file_core::paths::write_atomic(&file, &bytes).map_err(|e| e.to_string())
            }).await;
            let _ = this.update(cx, |_, cx| match done {
                Ok(()) => cx.emit(WordEvent::Open(to)),
                Err(why) => cx.emit(WordEvent::Said(why)),
            });
        })
        .detach();
    }

    fn turn_say(&mut self, words: String, cx: &mut Context<Self>) {
        cx.emit(WordEvent::Said(words));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Not the toolkit's own of the name.
    use core::prelude::v1::test;

    #[test]
    fn new_words_have_the_look_most_of_the_old_had() {
        let mut s = Session::new(Document::from_text("Note: the buoy is out\tand back"));
        s.sel = wordcraft_engine::Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, 5) };
        s.run("format.bold", &json!({})).unwrap();
        let path = Pos::body(0, 0).path;
        let text = s.doc.para(StoryRef::Body, &path).unwrap().text.clone();
        let of: Vec<(Stretch<Place>, String)> = told(s.doc.para(StoryRef::Body, &path).unwrap(), 0..text.len()).into_iter().zip(["注意：浮标出海了", "又回来了"]).map(|(r, w)| (Stretch { words: text[r.clone()].into(), at: (StoryRef::Body, path.clone(), r) }, w.to_string())).collect();
        assert_eq!(of.len(), 2);
        assert_eq!(put(&mut s.doc, &of, "zh-Hans"), 2);
        let p = s.doc.para(StoryRef::Body, &path).unwrap();
        assert_eq!(p.text, "注意：浮标出海了\t又回来了");
        assert!(p.run_ranges().all(|(_, c)| c.bold != Some(true)));
        // Others stand there by now.
        assert_eq!(put(&mut s.doc, &of, "zh-Hans"), 0);
    }
}
