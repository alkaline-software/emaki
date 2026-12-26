//! Smaller things of Word's pages: a number written as a list writes one, words kept to be put in again (AutoText), and the panel of all that was changed.

use wordcraft_doc::section::NumFormat;
use wordcraft_doc::{CharProps, Document, InlineObject};
use wordcraft_engine::{p, CmdError, CommandSpec, Selection};

use super::tray::{Held, Line};
use super::*;
use crate::menu::Entry;

/// The ways of Word's Number, by the switch its field has.
const WAYS: [(&str, NumFormat); 15] = [
    ("Arabic", NumFormat::Decimal),
    ("ALPHABETIC", NumFormat::UpperLetter),
    ("alphabetic", NumFormat::LowerLetter),
    ("ROMAN", NumFormat::UpperRoman),
    ("roman", NumFormat::LowerRoman),
    ("Ordinal", NumFormat::Ordinal),
    ("CardText", NumFormat::CardinalText),
    ("CHINESENUM3", NumFormat::ChineseCountingThousand),
    ("CHINESENUM2", NumFormat::ChineseLegalSimplified),
    ("CHINESENUM1", NumFormat::ChineseCounting),
    ("ZODIAC1", NumFormat::IdeographTraditional),
    ("ZODIAC2", NumFormat::IdeographZodiac),
    ("GB1", NumFormat::DecimalEnclosedFullstop),
    ("GB2", NumFormat::DecimalEnclosedParen),
    ("GB3", NumFormat::DecimalEnclosedCircle),
];

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new("insert.number", "Number", "Insert › Symbols", |s, v| {
        let n = p::u64(v, "number").and_then(|n| u32::try_from(n).ok()).ok_or_else(|| CmdError::Params("`number` is wanted".into()))?;
        let (way, format) = WAYS.iter().find(|(w, _)| Some(*w) == p::str(v, "way")).copied().unwrap_or(WAYS[0]);
        let props = s.typing_props();
        let at = wordcraft_engine::cmd::delete_selection(s)?;
        let end = s.doc.insert_object(&at, InlineObject::Field { instr: format!("= {n} \\* {way} \\* MERGEFORMAT"), result: format.format(n), locked: false, code: false }, &CharProps { ..props })?;
        s.sel = Selection::caret(end);
        Ok(json!({}))
    })
    .params(r#"{"number": n, "way"?: string}"#)]
}

/// Where the words kept are, each a document by its name.
fn shelf() -> PathBuf {
    file_core::paths::root().join("autotext")
}

fn kept_words() -> Vec<(String, PathBuf)> {
    let mut all: Vec<(String, PathBuf)> = std::fs::read_dir(shelf()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "docx")).filter_map(|p| Some((p.file_stem()?.to_string_lossy().to_string(), p.clone()))).collect();
    all.sort_by_key(|a| a.0.to_lowercase());
    all
}

/// What stands between two places as a document of its own, with every part it needs: a diagram's, an ink's.
fn apart(own: &Document, a: &Pos, b: &Pos) -> Document {
    let fragment = own.copy_range(a, b);
    let mut from = own.clone();
    from.parts.extend(fragment.parts.iter().map(|(id, part)| (*id, part.clone())));
    from.body = fragment.blocks.into_iter().map(Arc::new).collect();
    let mut doc = Document { styles: own.styles.clone(), numbering: own.numbering.clone(), settings: own.settings.clone(), ..Document::new() };
    doc.body = both::taken(&mut doc, &from);
    doc.settings.mail_merge = None;
    doc.ensure_nonempty();
    doc
}

impl WordPane {
    pub(super) fn number_ways(&self) -> Vec<Entry> {
        WAYS.iter().map(|(way, f)| Entry::choice(format!("ask:number:{way}"), "icons/number-123.svg", (1..=3).map(|n| f.format(n)).collect::<Vec<_>>().join(", ") + ", …")).collect()
    }

    /// The words kept, looked for as the menu comes.
    pub(super) fn drop_kept_words(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let all = kept_words();
        let mut rows: Vec<Entry> = all.iter().map(|(name, _)| Entry::choice(format!("kept-words:{name}"), "icons/text-plus.svg", name.clone())).collect();
        if !rows.is_empty() {
            rows.push(Entry::Rule);
        }
        if !self.session.sel.is_collapsed() {
            rows.push(Entry::choice("ask:keep-words", "icons/plus.svg", t("Create AutoText…")));
        }
        if !all.is_empty() {
            rows.push(Entry::Note(t("Delete").into()));
            rows.extend(all.iter().map(|(name, _)| Entry::choice(format!("drop-words:{name}"), "icons/trash.svg", name.clone())));
        }
        if rows.is_empty() {
            rows.push(Entry::Note(t("Select the words to keep first.").into()));
        }
        if let Some(at) = self.anchors.borrow().get("word-kept-words").copied() {
            self.menus.show_under("word-kept-words", at, rows);
        }
        cx.notify();
    }

    /// A row of that menu. Whether it was one.
    pub(super) fn kept_words_act(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let Some((what, name)) = id.split_once(':') else { return false };
        let Some((_, path)) = kept_words().into_iter().find(|k| k.0 == name).filter(|_| matches!(what, "kept-words" | "drop-words")) else { return false };
        match what {
            "kept-words" => drop(self.run("insert.textFromFile", json!({ "path": path }), cx)),
            _ => {
                if let Err(why) = std::fs::remove_file(path) {
                    cx.emit(WordEvent::Said(why.to_string()));
                }
            }
        }
        true
    }

    pub(super) fn keep_words(&mut self, name: &str, cx: &mut Context<Self>) {
        let (a, b) = self.session.sel.ordered();
        let doc = apart(&self.session.doc, &a, &b);
        // A name that is one of a file.
        let name: String = name.chars().map(|c| if "/\\:".contains(c) || c.is_control() { '-' } else { c }).collect::<String>().trim_matches(['.', ' ']).chars().take(80).collect();
        let done = wordcraft_docx::write(&doc).map_err(|e| e.to_string()).and_then(|bytes| {
            std::fs::create_dir_all(shelf()).map_err(|e| e.to_string())?;
            file_core::paths::write_atomic(&shelf().join(format!("{name}.docx")), &bytes).map_err(|e| e.to_string())
        });
        if let Err(why) = done {
            cx.emit(WordEvent::Said(why));
        }
    }

    // -- what was changed

    fn changes(&mut self) -> Vec<(Pos, Pos, String, String, String)> {
        let all = self.session.run("review.changes", &json!({})).unwrap_or_default();
        let place = |v: &Value| serde_json::from_value::<Pos>(v.clone()).ok();
        let say = |v: &Value, key: &str| v[key].as_str().unwrap_or("").to_string();
        all.as_array().into_iter().flatten().filter_map(|c| Some((place(&c["start"])?, place(&c["end"])?, say(c, "kind"), say(c, "text"), say(c, "author")))).collect()
    }

    pub(super) fn changes_listed(&mut self) -> Vec<Held> {
        const SHOWN: usize = 500;
        let here = self.session.sel.ordered();
        let all = self.changes();
        let mut out = vec![Held::Head(format!("{} {}", crate::i18n::thousands(all.len()), t("Revisions")).into())];
        let name = |kind: &str| match kind {
            "insert" => (phrase("Inserted"), "icons/plus.svg"),
            "delete" => (phrase("Deleted"), "icons/minus.svg"),
            "moveFrom" => (phrase("Moved from"), "icons/arrow-right.svg"),
            "moveTo" => (phrase("Moved to"), "icons/arrow-left.svg"),
            _ => (phrase("Formatted"), "icons/typography.svg"),
        };
        for (i, (a, b, kind, text, author)) in all.into_iter().enumerate().take(SHOWN) {
            let (words, icon) = name(&kind);
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut line = Line::new(i.to_string(), icon, if text.is_empty() { t(words).to_string() } else { text.chars().take(80).collect() });
            line.under = [t(words).to_string(), author].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" · ").into();
            line.on = here == (a, b);
            line.acts.extend([("yes", "icons/check.svg", phrase("Accept")), ("no", "icons/close.svg", phrase("Reject"))]);
            out.push(Held::Line(line));
        }
        out
    }

    pub(super) fn change_act(&mut self, key: &str, act: &str, cx: &mut Context<Self>) {
        let Some((a, b, ..)) = key.parse::<usize>().ok().and_then(|i| self.changes().into_iter().nth(i)) else { return };
        self.session.sel = Selection { anchor: a, focus: b };
        match act {
            "yes" => drop(self.run("review.accept", json!({}), cx)),
            "no" => drop(self.run("review.reject", json!({}), cx)),
            _ => self.after(cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::apart;
    use super::super::own;
    use serde_json::json;
    use wordcraft_doc::{Document, StoryRef};

    #[test]
    fn a_number_is_written_each_way() {
        let mut s = own::session(Document::new());
        for (way, _) in super::WAYS {
            s.run("insert.number", &json!({"number": 12, "way": way})).unwrap();
            s.run("text.insert", &json!({"text": " "})).unwrap();
        }
        let bytes = wordcraft_docx::write(&s.doc).unwrap();
        crate::office_faces::leave("numbers", "docx", &bytes);
        let text = wordcraft_docx::read(&bytes).unwrap().plain_text(StoryRef::Body);
        assert_eq!(text.trim(), "12 L l XII xii 12th Twelve 十二 壹拾贰 十二 12 亥 ⒓ ⑿ ⑫");
    }

    /// Words kept are a file of their own, their looks and their things with them, and come out of it as they were.
    #[test]
    fn words_kept_come_back() {
        let mut s = own::session(Document::from_text("Before. "));
        s.run("caret.docEnd", &json!({})).unwrap();
        let from = s.sel.focus.clone();
        s.run("format.bold", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "Kind regards"})).unwrap();
        s.run("insert.shape", &json!({"kind": "star"})).unwrap();
        s.sel = wordcraft_engine::Selection::caret(s.doc.end_of(StoryRef::Body));
        s.run("text.insert", &json!({"text": " Ada"})).unwrap();
        let kept = apart(&s.doc, &from, &s.sel.focus.clone());
        let path = std::env::temp_dir().join(format!("file-view-kept-{}.docx", std::process::id()));
        std::fs::write(&path, wordcraft_docx::write(&kept).unwrap()).unwrap();
        let mut to = own::session(Document::from_text("Another letter. "));
        to.run("caret.docEnd", &json!({})).unwrap();
        to.run("insert.textFromFile", &json!({ "path": path })).unwrap();
        std::fs::remove_file(&path).unwrap();
        let text = to.doc.plain_text(StoryRef::Body);
        assert!(text.contains("Another letter.") && text.contains("Kind regards") && text.contains("Ada") && !text.contains("Before"), "{text}");
        let paras: Vec<_> = to.doc.body.iter().filter_map(|b| b.as_para()).collect();
        assert!(paras.iter().any(|p| p.objects.iter().any(|o| matches!(o, wordcraft_doc::InlineObject::Shape { .. }))));
        assert!(paras.iter().any(|p| p.runs.iter().any(|r| r.props.bold == Some(true))));
    }
}
