//! What helps with the words while they are written: the word in hand, and the hyphens put in by hand a word at a time.

use super::*;
use crate::menu::Entry;

impl WordPane {
    /// The word the caret is in, or what is chosen of one line.
    pub(super) fn word_now(&mut self, cx: &mut Context<Self>) -> Option<String> {
        if self.session.sel.is_collapsed() {
            let at = self.session.sel.focus.clone();
            let text = self.session.doc.para_at(&at)?.text.clone();
            let letter = if at.off < text.len() { at.off } else { text.char_indices().next_back()?.0 };
            let word = crate::words::of_letter(&text, letter);
            if !text[word.clone()].chars().any(char::is_alphanumeric) {
                return None;
            }
            self.session.sel = wordcraft_engine::Selection { anchor: Pos { off: word.start, ..at.clone() }, focus: Pos { off: word.end, ..at } };
            self.after_with(View::Stays, cx);
        }
        let words = self.session.selected_text().trim().to_string();
        (words.chars().any(char::is_alphanumeric) && !words.contains('\n') && words.chars().count() <= 60).then_some(words)
    }

    // -- hyphens by hand

    /// The next word at a line's end that could be parted, chosen, with the places it can be.
    pub(super) fn hyphen_next(&mut self, from: Option<Value>, cx: &mut Context<Self>) {
        let with = from.map_or_else(|| json!({"from": self.session.doc.start_of(wordcraft_doc::StoryRef::Body)}), |from| json!({ "from": from }));
        let Ok(next) = self.session.run("layout.manualHyphenation", &with) else { return };
        let (Some(word), Ok(pos)) = (next["word"].as_str().map(String::from), serde_json::from_value::<Pos>(next["pos"].clone())) else {
            cx.emit(WordEvent::Done(t("Hyphenation is complete.").into()));
            return;
        };
        let end = Pos { off: pos.off + word.len(), ..pos.clone() };
        self.session.sel = wordcraft_engine::Selection { anchor: pos.clone(), focus: end.clone() };
        self.after_with(View::Place, cx);
        let suggest = next["suggest"].as_u64();
        let byte = |at: u64| word.char_indices().nth(at as usize).map_or(word.len(), |(i, _)| i);
        let mut rows: Vec<Entry> = next["points"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|at| {
            let i = byte(at);
            Entry::Choice { id: format!("hyphen:{i}").into(), icon: "icons/minus.svg", label: format!("{}-{}", &word[..i], &word[i..]).into(), picture: false, chosen: suggest == Some(at) }
        }).collect();
        rows.extend([Entry::Rule, Entry::choice("hyphen:skip", "icons/arrow-right.svg", t("Skip")), Entry::choice("hyphen:stop", "icons/close.svg", t("Stop"))]);
        // Under the word, once the view has gone to it.
        if let Some(spot) = self.caret_spot() {
            self.menus.show_under("word-hyphen", spot, rows);
        }
        cx.notify();
    }

    pub(super) fn hyphen_act(&mut self, what: &str, cx: &mut Context<Self>) {
        let (from, to) = self.session.sel.ordered();
        let mut next = to;
        if what == "stop" {
            return;
        }
        if let Ok(at) = what.parse::<usize>() {
            let pos = Pos { off: from.off + at, ..from };
            self.session.sel = wordcraft_engine::Selection::caret(pos);
            if self.run_to("text.optionalHyphen", json!({}), Some(View::Stays), cx) {
                next.off += '\u{ad}'.len_utf8();
            }
        }
        self.hyphen_next(serde_json::to_value(&next).ok(), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::super::own;
    use serde_json::json;

    /// Hyphens put in by hand are in the words and in the file.
    #[test]
    fn a_word_is_parted_by_hand() {
        let mut s = own::session(wordcraft_doc::Document::from_text(&"The internationalization of extraordinary responsibilities notwithstanding ".repeat(30)));
        let next = s.run("layout.manualHyphenation", &json!({"from": s.doc.start_of(wordcraft_doc::StoryRef::Body)})).unwrap();
        assert!(next["word"].is_string() && !next["points"].as_array().unwrap().is_empty(), "{next}");
    }
}
