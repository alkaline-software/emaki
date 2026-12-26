//! Word's table of authorities: a citation marked by a `TA` field where it stands, and for each category that has any a table of them, a `TOA` field whose result is its heading and its entries. The engine's own put one list of all of them under a heading of its own, with a field Word fills with nothing.

use wordcraft_doc::props::{TabAlign, TabLeader, TabStop};
use wordcraft_doc::{para_block, Block, CharProps, InlineObject, ParaProps, Paragraph, StoryRef, Style, StyleKind};
use wordcraft_engine::{p, CmdError, CmdResult, CommandSpec, Selection, Session};

use super::*;
use crate::menu::Entry;
use crate::ribbon::{does, menu, named, row, Hue, Set};

/// Word's categories, by their numbers from 1.
pub(super) const KINDS: [&str; 7] = [phrase("Cases"), phrase("Statutes"), phrase("Other Authorities"), phrase("Rules|authorities"), phrase("Treatises"), phrase("Regulations"), phrase("Constitutional Provisions")];

const HEADING: &str = "TOAHeading";
const ENTRY: &str = "TableofAuthorities";
/// On so many pages a citation is said to be here and there.
const PASSIM: usize = 5;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("references.markCitation", "Mark Citation", "References › Table of Authorities", mark).params(r#"{"entry"?: string, "short"?: string, "category"?: 1-7, "all"?: bool}"#),
        CommandSpec::new("references.tableOfAuthorities", "Insert Table of Authorities", "References › Table of Authorities", insert).params(r#"{"category"?: 0 (all of them) | 1-7, "names"?: [string]}"#),
        CommandSpec::new("references.updateAuthorities", "Update Table of Authorities", "References › Table of Authorities", |s, v| {
            let names = names(v);
            let mut at = 0;
            while let Some((from, to, instr)) = tables(s).into_iter().find(|t| t.0 >= at) {
                let kind = switch(&instr, 'c').and_then(|c| c.parse().ok()).unwrap_or(1);
                let made = table(s, kind, &instr, names.get(kind - 1).map_or("", String::as_str));
                at = from + made.len().max(1);
                s.doc.body.splice(from..=to, made.into_iter().map(para_block));
            }
            s.touch();
            s.clamp_selection();
            Ok(json!({}))
        })
        .params(r#"{"names"?: [string]}"#),
    ]
}

fn names(v: &Value) -> Vec<String> {
    let said: Vec<String> = v.get("names").and_then(Value::as_array).into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect();
    if said.len() == KINDS.len() { said } else { KINDS.iter().map(|k| k.split('|').next().unwrap_or(k).to_string()).collect() }
}

/// What follows a switch of a field, out of its quotes.
fn switch(instr: &str, of: char) -> Option<String> {
    let at = instr.find(&format!("\\{of}"))?;
    let rest = instr[at + 2..].trim_start();
    Some(match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().unwrap_or("").into(),
        None => rest.split_whitespace().next().unwrap_or("").into(),
    })
}

fn mark(s: &mut Session, v: &Value) -> CmdResult {
    let clean = |t: &str| t.replace(['"', '{', '}'], "").split_whitespace().collect::<Vec<_>>().join(" ");
    let chosen = clean(&s.selected_text());
    let long = p::str(v, "entry").map(clean).filter(|e| !e.is_empty()).unwrap_or_else(|| chosen.clone());
    if long.is_empty() {
        return Err(CmdError::Params("select a citation or give `entry`".into()));
    }
    let short = p::str(v, "short").map(clean).filter(|e| !e.is_empty()).unwrap_or_else(|| long.clone());
    let kind = p::u64(v, "category").unwrap_or(1).clamp(1, KINDS.len() as u64);
    let hidden = CharProps { hidden: Some(true), ..Default::default() };
    let put = |s: &mut Session, at: &Pos, code: String| s.doc.insert_object(at, InlineObject::Field { instr: code, result: String::new(), locked: false, code: false }, &hidden);
    let (_, end) = s.sel.ordered();
    // The rest of them first, from the end, so no place found is moved.
    if p::bool(v, "all") == Some(true) {
        let mut found: Vec<Pos> = Vec::new();
        for path in s.doc.para_paths(StoryRef::Body) {
            let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
            found.extend([&short, &long].into_iter().flat_map(|w| p.text.match_indices(w.as_str()).map(|(i, w)| i + w.len()).collect::<Vec<_>>()).collect::<std::collections::BTreeSet<_>>().into_iter().map(|off| Pos { story: StoryRef::Body, path: path.clone(), off }));
        }
        for at in found.iter().rev().filter(|at| **at != end) {
            put(s, at, format!("TA \\s \"{short}\""))?;
        }
    }
    let before = |s: &Session| s.doc.para_at(&end).map_or(0, |p| p.len());
    // Those put before the one chosen, in its own paragraph, moved its end along.
    let grown = if p::bool(v, "all") == Some(true) { s.doc.para_at(&end).map_or(0, |p| p.object_offsets().into_iter().filter(|o| *o < end.off && matches!(p.object_at(*o), Some(InlineObject::Field { instr, .. }) if *instr == format!("TA \\s \"{short}\""))).count()) } else { 0 };
    let at = Pos { off: (end.off + grown * wordcraft_doc::para::OBJ.len_utf8()).min(before(s)), ..end.clone() };
    let done = put(s, &at, format!("TA \\l \"{long}\" \\s \"{short}\" \\c {kind}"))?;
    s.sel = Selection::caret(done);
    Ok(json!({ "entry": long }))
}

/// Every citation marked: its category, its words, and the page it is on.
fn marked(s: &mut Session) -> Vec<(usize, String, u32)> {
    let mut all: Vec<(String, Pos)> = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        for off in p.object_offsets() {
            if let Some(InlineObject::Field { instr, .. }) = p.object_at(off) {
                if instr.trim_start().get(..3).is_some_and(|k| k.eq_ignore_ascii_case("TA ")) {
                    all.push((instr.clone(), Pos { story: StoryRef::Body, path: path.clone(), off }));
                }
            }
        }
    }
    // The short words of each stand for its long ones and its category.
    let long: Vec<(String, String, usize)> = all.iter().filter_map(|(i, _)| {
        let long = switch(i, 'l')?;
        Some((switch(i, 's').unwrap_or_else(|| long.clone()), long, switch(i, 'c').and_then(|c| c.parse().ok()).unwrap_or(1)))
    }).collect();
    let layout = s.layout();
    all.iter().filter_map(|(instr, at)| {
        let short = switch(instr, 's').or_else(|| switch(instr, 'l'))?;
        let (_, long, kind) = long.iter().find(|l| l.0 == short)?;
        let page = layout.caret_on(at, 0).and_then(|c| layout.pages.get(c.page)).map_or(1, |p| p.number);
        Some((*kind, long.clone(), page))
    }).collect()
}

/// The tables there are: their first and last blocks, and their fields.
fn tables(s: &Session) -> Vec<(usize, usize, String)> {
    s.doc.field_ranges(StoryRef::Body).into_iter().filter(|r| r.depth == 0 && r.start.path.0.len() == 1 && r.end.path.0.len() == 1 && r.instr.trim_start().get(..3).is_some_and(|k| k.eq_ignore_ascii_case("TOA"))).map(|r| (r.start.path.0[0] as usize, r.end.path.0[0] as usize, r.instr)).collect()
}

/// A category's table: its heading, and its citations with their pages, all in one field.
fn table(s: &mut Session, kind: usize, instr: &str, name: &str) -> Vec<Paragraph> {
    let mut entries: std::collections::BTreeMap<String, std::collections::BTreeSet<u32>> = Default::default();
    for (_, long, page) in marked(s).into_iter().filter(|m| m.0 == kind) {
        entries.entry(long).or_default().insert(page);
    }
    let wide = s.doc.last_section.text_width();
    let mut order: Vec<_> = entries.into_iter().collect();
    order.sort_by_key(|(long, _)| long.to_lowercase());
    let mut out = Vec::new();
    if instr.contains("\\h") {
        out.push(Paragraph::with_text(name, Default::default()).styled(HEADING));
    }
    for (long, pages) in order {
        let said = if pages.len() >= PASSIM && instr.contains("\\p") { "passim".to_string() } else { pages.iter().map(u32::to_string).collect::<Vec<_>>().join(", ") };
        let mut p = Paragraph::with_text(&format!("{long}\t{said}"), Default::default()).styled(ENTRY);
        p.props.tabs = Some(vec![TabStop { pos: wide, align: TabAlign::Right, leader: TabLeader::Dot }]);
        out.push(p);
    }
    if out.is_empty() {
        out.push(Paragraph::new().styled(ENTRY));
    }
    if let Some(first) = out.first_mut() {
        let _ = first.insert_object(0, InlineObject::FieldStart { instr: instr.into(), locked: false }, &Default::default());
    }
    if let Some(last) = out.last_mut() {
        let _ = last.insert_object(last.len(), InlineObject::FieldEnd, &Default::default());
    }
    out
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let names = names(v);
    let own = p::u64(v, "category").unwrap_or(0) as usize;
    let had: std::collections::BTreeSet<usize> = marked(s).into_iter().map(|m| m.0).collect();
    let kinds: Vec<usize> = if own > 0 { vec![own.min(KINDS.len())] } else if had.is_empty() { vec![1] } else { had.into_iter().filter(|k| (1..=KINDS.len()).contains(k)).collect() };
    if s.sel.focus.story != StoryRef::Body || s.sel.focus.path.depth() > 0 {
        return Err(CmdError::Failed("lists go in the main text".into()));
    }
    // As Word has them: a bold heading, and each citation hung under itself.
    for (id, name, para, bold) in [
        (HEADING, "toa heading", ParaProps { space_before: Some(6.), ..Default::default() }, Some(true)),
        (ENTRY, "table of authorities", ParaProps { indent_left: Some(12.), indent_first: Some(-12.), space_after: Some(0.), ..Default::default() }, None),
    ] {
        if s.doc.styles.get(id).is_none() {
            s.doc.styles.upsert(Style { id: id.into(), name: name.into(), kind: StyleKind::Paragraph, based_on: Some("Normal".into()), next: Some("Normal".into()), para, chr: CharProps { bold, ..Default::default() }, ..Default::default() });
        }
    }
    let at = s.sel.focus.clone();
    let i = if s.doc.para_at(&at).is_some_and(|p| p.is_empty()) { at.path.last() } else { s.doc.split_paragraph(&at)?.path.last() } as usize;
    let mut made = Vec::new();
    for kind in kinds {
        made.extend(table(s, kind, &format!("TOA \\h \\c \"{kind}\" \\p"), &names[kind - 1]));
    }
    let n = made.len();
    s.doc.body.splice(i..i, made.into_iter().map(para_block));
    s.touch();
    let to = (i + n).min(s.doc.body.len().saturating_sub(1));
    s.sel = Selection::caret(s.doc.start_of_block(to));
    Ok(json!({}))
}

trait At {
    fn start_of_block(&self, i: usize) -> Pos;
}

impl At for wordcraft_doc::Document {
    fn start_of_block(&self, i: usize) -> Pos {
        self.para_paths(StoryRef::Body).into_iter().find(|p| p.0.first().is_some_and(|b| *b as usize >= i)).map_or_else(|| self.start_of(StoryRef::Body), |path| Pos { story: StoryRef::Body, path, off: 0 })
    }
}

impl WordPane {
    pub(super) fn authorities(&self) -> Set<Self> {
        let names: Vec<String> = KINDS.iter().map(|k| t(k).to_string()).collect();
        let there = self.session.doc.body.iter().any(|b| matches!(&**b, Block::Para(p) if p.objects.iter().any(|o| matches!(o, InlineObject::FieldStart { instr, .. } if instr.trim_start().starts_with("TOA")))));
        let mut rows = vec![row("references.tableOfAuthorities", json!({ "category": 0, "names": names }), "icons/list-details.svg", t("All|categories")), Entry::Rule];
        rows.extend(KINDS.iter().enumerate().map(|(i, k)| row("references.tableOfAuthorities", json!({ "category": i + 1, "names": names }), "icons/scale.svg", t(k))));
        let mut out = named(Hue::Look, vec![
            menu("word-ta-mark", "icons/scale.svg", phrase("Mark Citation"), KINDS.iter().enumerate().map(|(i, k)| Entry::choice(format!("ask:citation:{}", i + 1), "icons/scale.svg", t(k))).collect()),
            menu("word-toa", "icons/list-details.svg", phrase("Table of Authorities"), rows).short(phrase("Table of Authorities|short")).live(self.in_text()),
        ]);
        out.tools.push(does("word-toa-new", "icons/refresh.svg", phrase("Update Table of Authorities"), "references.updateAuthorities", json!({ "names": names })).live(there));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::own;
    use serde_json::json;
    use wordcraft_doc::StoryRef;

    /// Two cases and a statute, marked here and there: a table for each category in the file, with the pages, and made anew when one more is marked.
    #[test]
    fn citations_are_gathered_by_category() {
        let mut s = own::session(wordcraft_doc::Document::from_text("Roe v. Wade was first.\nThen Roe v. Wade again.\n17 U.S.C. 107\nend"));
        let choose = |s: &mut wordcraft_engine::Session, block: usize, from: usize, to: usize| s.sel = wordcraft_engine::Selection { anchor: wordcraft_doc::Pos::body(block, from), focus: wordcraft_doc::Pos::body(block, to) };
        choose(&mut s, 0, 0, 11);
        s.run("references.markCitation", &json!({"entry": "Roe v. Wade, 410 U.S. 113 (1973)", "short": "Roe v. Wade", "category": 1, "all": true})).unwrap();
        choose(&mut s, 2, 0, 13);
        s.run("references.markCitation", &json!({"category": 2})).unwrap();
        s.sel = wordcraft_engine::Selection::caret(wordcraft_doc::Pos::body(3, 3));
        s.run("insert.pageBreak", &json!({})).unwrap();
        s.run("references.tableOfAuthorities", &json!({"category": 0})).unwrap();
        let bytes = wordcraft_docx::write(&s.doc).unwrap();
        crate::office_faces::leave("authorities", "docx", &bytes);
        let mut s = own::session(wordcraft_docx::read(&bytes).unwrap());
        let text = s.doc.plain_text(StoryRef::Body);
        assert!(text.contains("Cases\nRoe v. Wade, 410 U.S. 113 (1973)\t1\nStatutes\n17 U.S.C. 107\t1"), "{text}");
        assert_eq!(s.doc.field_ranges(StoryRef::Body).len(), 2);
        // One more on the last page.
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "Roe v. Wade"})).unwrap();
        s.run("references.markCitation", &json!({"entry": "Roe v. Wade, 410 U.S. 113 (1973)", "short": "Roe v. Wade", "category": 1})).unwrap();
        s.run("references.updateAuthorities", &json!({})).unwrap();
        let text = s.doc.plain_text(StoryRef::Body);
        assert!(text.contains("(1973)\t1, 2\nStatutes"), "{text}");
        s.undo();
        assert!(s.doc.plain_text(StoryRef::Body).contains("(1973)\t1\nStatutes"));
    }
}
