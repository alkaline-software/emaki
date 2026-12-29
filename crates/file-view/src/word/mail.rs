//! Word's Mailings page: envelopes and labels, whom a letter goes to, the fields it has their words
//! in, how it reads for each of them, and the letters made. What a field comes to is `merge.rs`'s.
//!
//! The list and how it is asked for are the document's (`Settings::mail_merge`), so a letter opened
//! again has its people; those let out by hand are in a property of the document's own.

use wordcraft_doc::{para_block, Block, InlineObject, Paragraph, StoryRef};
use wordcraft_engine::cmd::mailings::{LabelProduct, ENVELOPE_SIZES, LABEL_PRODUCTS};
use wordcraft_engine::{p, CmdError, CmdResult, CommandSpec, Selection, Session};

use super::merge::{self, Is, People, Rule};
use super::tray::{Held, Line, Lists};
use super::*;
use crate::menu::Entry;
use crate::ribbon::{call, does, menu, named, row, Face, Hue, Set};

/// The kinds of a merge, by the engine's name and by Word's in the file.
const KINDS: [(&str, &str); 4] = [("letters", "formLetters"), ("envelopes", "envelopes"), ("labels", "mailingLabels"), ("directory", "catalog")];

/// The columns of a new list, Word's own.
const COLUMNS: [&str; 13] = [phrase("Title|person"), phrase("First Name"), phrase("Last Name"), phrase("Company Name"), phrase("Address Line 1"), phrase("Address Line 2"), phrase("City"), phrase("State"), phrase("ZIP Code"), phrase("Country or Region"), phrase("Home Phone"), phrase("Work Phone"), phrase("E-mail Address")];

/// Where those let out by hand are kept.
const OUT: &str = "Mail Merge Excluded";

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) enum Range {
    #[default]
    All,
    Now,
    Some(usize, usize),
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("mailings.insertField", "Insert Merge Field", "Mailings › Write & Insert Fields", |s, v| put(s, &merge::code(p::req_str(v, "field")?)))
        .params(r#"{"field": string}"#),
        CommandSpec::new("mailings.addressBlock", "Address Block", "Mailings › Write & Insert Fields", |s, _| {
            let lines = merge::address_lines(&s.merge.headers);
            if lines.is_empty() {
                return Err(CmdError::Disabled("the list has no address".into()));
            }
            let props = s.typing_props();
            for (i, line) in lines.iter().enumerate() {
                if i > 0 {
                    s.sel = Selection::caret(s.doc.insert_text(&s.sel.focus.clone(), "\n", &props)?);
                }
                for code in line {
                    put(s, code)?;
                }
            }
            Ok(json!({}))
        }),
        CommandSpec::new("mailings.greetingLine", "Greeting Line", "Mailings › Write & Insert Fields", |s, v| {
            let (before, after, other) = (p::str(v, "before").unwrap_or("Dear "), p::str(v, "after").unwrap_or(","), p::str(v, "other").unwrap_or("Dear Sir or Madam,"));
            let code = merge::greeting_code(&s.merge.headers, before, after, other).ok_or_else(|| CmdError::Disabled("the list has no name".into()))?;
            put(s, &code)
        })
        .params(r#"{"before"?: string, "after"?: string, "other"?: string}"#),
        CommandSpec::new("mailings.rules", "Rules", "Mailings › Write & Insert Fields", rule).params(r#"{"rule": "IF|SKIPIF|NEXTIF|NEXT|MERGEREC|MERGESEQ", "field"?, "is"?, "value"?, "then"?, "else"?}"#),
        CommandSpec::new("mailings.updateLabels", "Update Labels", "Mailings › Write & Insert Fields", update_labels),
        CommandSpec::new("mailings.sheet", "Envelopes and Labels", "Mailings › Create", sheet).params(r#"{"envelope"?: string, "labels"?: string, "address"?: string, "from"?: string, "fields"?: bool, "add"?: bool}"#),
        CommandSpec::new("mailings.keep", "Mail Merge", "Mailings › Start Mail Merge", keep).params(r#"{"kind"?: string | null, "source"?: string, "query"?: string, "excluded"?: string}"#),
    ]
}

/// One field of a merge at the caret, shown as the rest are.
fn put(s: &mut Session, code: &str) -> CmdResult {
    let props = s.typing_props();
    let at = wordcraft_engine::cmd::delete_selection(s)?;
    let shown = merge::holder(code).unwrap_or_default();
    let end = s.doc.insert_object(&at, InlineObject::Field { instr: code.into(), result: shown, locked: false, code: false }, &props)?;
    s.sel = Selection::caret(end);
    merge::show(s, None);
    Ok(json!({}))
}

fn rule(s: &mut Session, v: &Value) -> CmdResult {
    let kind = p::str(v, "rule").unwrap_or("NEXT").to_uppercase();
    let text = |key: &str| p::str(v, key).unwrap_or("").replace(['"', '{', '}'], "");
    let field = format!("{{ {} }}", merge::code(&text("field")));
    // Blank and not are Word's compared with nothing.
    let (sign, to) = match Is::of(p::str(v, "is").unwrap_or("=")) {
        Some(Is::Blank) => ("=", String::new()),
        Some(Is::Filled) => ("<>", String::new()),
        Some(Is::Holds) => ("=", format!("*{}*", text("value"))),
        Some(Is::Lacks) => ("<>", format!("*{}*", text("value"))),
        Some(is) => (is.sign(), text("value")),
        None => return Err(CmdError::Params("unknown `is`".into())),
    };
    let code = match kind.as_str() {
        "IF" => format!("IF {field} {sign} \"{to}\" \"{}\" \"{}\"", text("then"), text("else")),
        "SKIPIF" | "NEXTIF" => format!("{kind} {field} {sign} \"{to}\""),
        "NEXT" | "MERGEREC" | "MERGESEQ" => kind,
        _ => return Err(CmdError::Params(format!("unknown `rule` `{kind}`"))),
    };
    put(s, &code)
}

/// What is in the first label in every other, each beginning with the next recipient.
fn update_labels(s: &mut Session, _: &Value) -> CmdResult {
    let at = s.doc.body.iter().position(|b| b.as_table().is_some()).ok_or_else(|| CmdError::Disabled("there are no labels here".into()))?;
    let Block::Table(t) = Arc::make_mut(&mut s.doc.body[at]) else { return Err(CmdError::Failed("there are no labels here".into())) };
    let first = t.rows.first().and_then(|r| r.cells.first()).map(|c| c.blocks.clone()).ok_or_else(|| CmdError::Failed("there are no labels here".into()))?;
    // The columns and the rows between two labels are narrower than one.
    let wide = t.grid.first().copied().unwrap_or(0.);
    let tall = t.rows.first().and_then(|r| r.props.height);
    let grid = t.grid.clone();
    for (r, row) in t.rows.iter_mut().enumerate() {
        if row.props.height.zip(tall).is_some_and(|(h, all)| h < all * 0.6) {
            continue;
        }
        for (c, cell) in row.cells.iter_mut().enumerate() {
            if (r, c) == (0, 0) || grid.get(c).is_some_and(|w| *w < wide * 0.6) {
                continue;
            }
            let mut blocks = first.clone();
            if let Some(Block::Para(p)) = blocks.first_mut().map(Arc::make_mut) {
                let _ = p.insert_object(0, InlineObject::Field { instr: "NEXT".into(), result: merge::holder("NEXT").unwrap_or_default(), locked: false, code: false }, &Default::default());
                p.touch();
            }
            cell.blocks = blocks;
        }
    }
    s.touch();
    merge::show(s, None);
    Ok(json!({}))
}

/// The document made an envelope or a sheet of labels, or one put before it.
fn sheet(s: &mut Session, v: &Value) -> CmdResult {
    const PLACE: &str = "\u{1}address\u{1}";
    let fields = p::bool(v, "fields") == Some(true);
    let address = if fields { PLACE.to_string() } else { p::str(v, "address").unwrap_or("").trim().to_string() };
    let mut made = Session::new(wordcraft_doc::Document::new());
    let envelope = p::str(v, "envelope");
    if let Some(size) = envelope {
        made.run("mailings.envelopes", &json!({"delivery": address, "return": p::str(v, "from").unwrap_or(""), "size": size}))?;
    } else {
        made.run("mailings.labels", &json!({"product": p::str(v, "labels"), "text": address}))?;
    }
    let mut place = None;
    if fields {
        // The address of whom the list has, where there is one yet, and else its place left for it.
        made.merge.headers = s.merge.headers.clone();
        for path in made.doc.para_paths(StoryRef::Body) {
            if made.doc.para(StoryRef::Body, &path).is_none_or(|p| !p.text.contains(PLACE)) {
                continue;
            }
            let para = made.doc.para_mut(StoryRef::Body, &path)?;
            para.delete(0, para.len())?;
            made.sel = Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, path.clone(), 0));
            if place.is_none() {
                place = Some(made.sel.clone());
                if !made.merge.headers.is_empty() {
                    made.registry = s.registry.clone();
                    let _ = made.run("mailings.addressBlock", &json!({}));
                }
            }
        }
    }
    let mut doc = made.doc;
    if p::bool(v, "add") == Some(true) {
        // Before what there is, in a section of its own.
        let mut end = Paragraph::new().styled("NoSpacing");
        end.section = Some(Box::new(doc.last_section.clone()));
        doc.body.push(para_block(end));
        s.doc.body.splice(0..0, doc.body);
    } else {
        (s.doc.body, s.doc.last_section) = (doc.body, doc.last_section);
        if fields && envelope.is_none() {
            update_labels(s, &json!({}))?;
        }
    }
    s.touch();
    s.sel = place.unwrap_or_else(|| Selection::caret(s.doc.start_of(StoryRef::Body)));
    Ok(json!({}))
}

/// The merge as the document has it.
fn keep(s: &mut Session, v: &Value) -> CmdResult {
    if v.get("kind").is_some_and(Value::is_null) {
        s.doc.settings.mail_merge = None;
        s.doc.remove_custom_prop(OUT);
        return Ok(json!({}));
    }
    let m = s.doc.settings.mail_merge.get_or_insert_default();
    if let Some(kind) = p::str(v, "kind") {
        m.kind = KINDS.iter().find(|k| k.0 == kind).map_or("formLetters", |k| k.1).into();
    }
    if m.kind.is_empty() {
        m.kind = "formLetters".into();
    }
    if let Some(source) = p::str(v, "source") {
        let ext = source.rsplit('.').next().unwrap_or("").to_lowercase();
        m.data_type = if matches!(ext.as_str(), "xlsx" | "xlsm" | "xls" | "ods") { "spreadsheet" } else { "textFile" }.into();
        m.source = address_of(source);
        m.connect.clear();
        m.extra.retain(|x| !x.starts_with("<w:odso") && !x.starts_with("<w:linkToQuery"));
    }
    if let Some(query) = p::str(v, "query") {
        m.query = query.into();
    }
    match p::str(v, "excluded") {
        Some("") => { s.doc.remove_custom_prop(OUT); }
        Some(out) => s.doc.set_custom_prop(OUT, out),
        None => {}
    }
    Ok(json!({}))
}

/// A path as a file's address, and back.
fn address_of(path: &str) -> String {
    if !path.starts_with('/') {
        return path.into();
    }
    let mut out = String::from("file://");
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~()!*'".contains(&b) { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
    }
    out
}

fn path_of(address: &str) -> String {
    let Some(rest) = address.strip_prefix("file://") else { return address.into() };
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let (mut out, all) = (Vec::new(), rest.as_bytes());
    let mut i = 0;
    while i < all.len() {
        match (all[i], all.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into()
}

/// What a comparison is called in a menu, Word's own words.
fn is_said(is: Is) -> &'static str {
    match is {
        Is::Same => phrase("Equal to"),
        Is::Other => phrase("Not equal to"),
        Is::Less => phrase("Less than"),
        Is::More => phrase("Greater than"),
        Is::AtMost => phrase("Less than or equal"),
        Is::AtLeast => phrase("Greater than or equal"),
        Is::Blank => phrase("Is blank"),
        Is::Filled => phrase("Is not blank"),
        Is::Holds => phrase("Contains|comparison"),
        Is::Lacks => phrase("Does not contain"),
    }
}

/// What a chain of menus is choosing for: a filter, or a rule put at the caret.
#[derive(Clone, PartialEq, Debug)]
pub enum For {
    Filter,
    Rule(&'static str),
}

impl WordPane {
    fn mail_kind(&self) -> &'static str {
        let of = self.session.doc.settings.mail_merge.as_ref().map(|m| m.kind.as_str());
        KINDS.iter().find(|k| Some(k.1) == of).map_or(if of.is_some() { "letters" } else { "" }, |k| k.0)
    }

    /// The people of the document's own list read, once, as its page is first looked at.
    pub(super) fn meet_people(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.met, true) {
            return;
        }
        let Some(m) = self.session.doc.settings.mail_merge.clone().filter(|m| !m.source.is_empty()) else { return };
        let mut asked = People::default();
        asked.asked(&m.query);
        let path = path_of(&m.source);
        let path = if path.starts_with('/') { PathBuf::from(path) } else { self.path.parent().map_or(PathBuf::from(&path), |d| d.join(&path)) };
        let out: std::collections::BTreeSet<usize> = self.session.doc.custom_prop(OUT).unwrap_or("").split(',').filter_map(|n| n.trim().parse::<usize>().ok()?.checked_sub(1)).collect();
        let read = cx.background_executor().spawn(async move { merge::read(&path, Some(asked.sheet.as_str()).filter(|s| !s.is_empty())).map(|p| p.map(|p| People { rules: asked.rules, order: asked.order, out, ..p })) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(people)) = read.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.session.merge.record = (m.active.max(1) - 1) as usize;
                this.session.merge.preview = m.merged;
                people.hand(&mut this.session);
                this.people = Some(people);
                cx.notify();
            });
        })
        .detach();
    }

    /// The list another, or asked for another way: the fields and the file go with it.
    fn people_are(&mut self, people: People, cx: &mut Context<Self>) {
        let excluded = people.out.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(",");
        people.hand(&mut self.session);
        self.run_to("mailings.keep", json!({"source": people.path, "query": people.query(), "excluded": excluded}), Some(View::Stays), cx);
        self.people = Some(people);
        self.show_people(cx);
    }

    /// The fields shown as they are to be, which is no step of undo.
    pub(super) fn show_people(&mut self, cx: &mut Context<Self>) {
        let chosen = self.people.as_ref().map(People::chosen);
        merge::show(&mut self.session, chosen.as_deref());
        if let Some(people) = &mut self.people {
            people.shown |= self.session.merge.preview;
        }
        // The file opens again on the one shown, as Word has it.
        let (merged, active) = (self.session.merge.preview, self.session.merge.record as u32 + 1);
        if let Some(m) = &mut self.session.doc.settings.mail_merge {
            (m.merged, m.active) = (merged, active);
        }
        self.after_with(View::Stays, cx);
    }

    // -- the page

    pub(super) fn mail_page(&self) -> Vec<Set<Self>> {
        let kind = self.mail_kind();
        let start = |of: &'static str, icon: &'static str, words: &'static str| Entry::Choice { id: format!("mail-kind:{of}").into(), icon, label: t(words).into(), picture: false, chosen: kind == of };
        let people = self.people.as_ref();
        let (has, some) = (people.is_some(), !self.session.merge.rows.is_empty());
        let fields: Vec<Entry> = people.iter().flat_map(|p| &p.fields).map(|f| row("mailings.insertField", json!({ "field": f }), "icons/braces.svg", f.clone())).collect();
        let rule = |of: &'static str, icon: &'static str, words: &'static str| Entry::choice(format!("mail-rule:{of}"), icon, t(words));
        let lone = |of: &str, icon: &'static str, words: &'static str| row("mailings.rules", json!({ "rule": of }), icon, t(words));
        let (at, all) = (self.session.merge.record + 1, self.session.merge.rows.len());
        let range = |of: Range, icon: &'static str, words: String| Entry::Choice { id: match of { Range::All => "mail-range:all", Range::Now => "mail-range:now", Range::Some(..) => "ask:mail-range" }.into(), icon, label: words.into(), picture: false, chosen: std::mem::discriminant(&self.mail_range) == std::mem::discriminant(&of) };
        let spans = if let Range::Some(a, b) = self.mail_range { tf("From {from} to {to}", &[("from", &a), ("to", &b)]) } else { t("From … to …").to_string() };
        vec![
            named(Hue::Put, vec![
                menu("word-envelope", "icons/mail.svg", phrase("Envelopes"), ENVELOPE_SIZES.iter().map(|(name, w, h)| Entry::choice(format!("mail-envelope:{name}"), "icons/mail.svg", envelope_said(name, *w, *h))).collect()),
                menu("word-labels", "icons/tags.svg", phrase("Labels"), LABEL_PRODUCTS.iter().map(|p| Entry::choice(format!("mail-labels:{}", p.id), "icons/tags.svg", label_said(p))).collect()),
            ]),
            named(Hue::Data, vec![
                menu("word-mail-start", "icons/users.svg", phrase("Start Mail Merge"), vec![
                    start("letters", "icons/file-text.svg", phrase("Letters")),
                    start("envelopes", "icons/mail.svg", phrase("Envelopes…")),
                    start("labels", "icons/tags.svg", phrase("Labels…")),
                    start("directory", "icons/list-details.svg", phrase("Directory")),
                    Entry::Rule,
                    start("", "icons/file.svg", phrase("Normal Word Document")),
                ]),
                menu("word-mail-people", "icons/user.svg", phrase("Select Recipients"), vec![Entry::choice("mail-new", "icons/plus.svg", t("Create a New List…")), Entry::choice("mail-open", "icons/folder-open.svg", t("Use an Existing List…"))]).short(phrase("Recipients")),
                call("word-mail-edit", "icons/list-details.svg", phrase("Edit Recipient List"), |this: &mut Self, _, cx| this.turn_tray(Lists::People, cx)).short(phrase("Edit List")).live(has).lit(self.tray.shows(&Lists::People)),
                menu("word-mail-filter", "icons/filter.svg", phrase("Filter Recipients"), self.filter_rows()).short(phrase("Filter")).live(has),
            ]),
            named(Hue::Text, vec![
                menu("word-mail-field", "icons/braces.svg", phrase("Insert Merge Field"), fields).live(has),
                does("word-mail-address", "icons/address-block.svg", phrase("Address Block"), "mailings.addressBlock", json!({})).live(has),
                does("word-mail-greeting", "icons/hand-wave.svg", phrase("Greeting Line"), "mailings.greetingLine", json!({"before": t("Dear "), "after": t(",|greeting"), "other": t("Dear Sir or Madam,")})).live(has),
                menu("word-mail-rules", "icons/git-branch.svg", phrase("Rules"), vec![
                    rule("IF", "icons/git-branch.svg", phrase("If…Then…Else…")),
                    lone("MERGEREC", "icons/hash.svg", phrase("Merge Record #")),
                    lone("MERGESEQ", "icons/number-123.svg", phrase("Merge Sequence #")),
                    lone("NEXT", "icons/arrow-right.svg", phrase("Next Record")),
                    rule("NEXTIF", "icons/player-skip-forward.svg", phrase("Next Record If…")),
                    rule("SKIPIF", "icons/ban.svg", phrase("Skip Record If…")),
                ]).live(has),
                does("word-mail-labels", "icons/refresh.svg", phrase("Update Labels"), "mailings.updateLabels", json!({})).live(kind == "labels"),
            ]),
            {
                let mut show = named(Hue::Look, vec![call("word-mail-show", "icons/eye.svg", phrase("Preview Results"), |this: &mut Self, _, cx| this.turn_preview(cx)).lit(self.session.merge.preview).live(some)]);
                show.tools.extend([
                    call("word-mail-first", "icons/rewind.svg", phrase("First Record"), |this: &mut Self, _, cx| this.go_record(0, cx)).live(some),
                    call("word-mail-back", "icons/arrow-left.svg", phrase("Previous Record"), |this: &mut Self, _, cx| this.go_record(this.session.merge.record.saturating_sub(1), cx)).live(some && at > 1),
                    call("word-mail-at", "icons/hash.svg", phrase("Find Recipient"), Self::seek_recipient).face(Face::Words(if some { format!("{at} / {all}") } else { "–".into() }, 76.)).live(some),
                    call("word-mail-on", "icons/arrow-right.svg", phrase("Next Record"), |this: &mut Self, _, cx| this.go_record(this.session.merge.record + 1, cx)).live(some && at < all),
                    call("word-mail-last", "icons/player-skip-forward.svg", phrase("Last Record"), |this: &mut Self, _, cx| this.go_record(usize::MAX, cx)).live(some),
                ]);
                show
            },
            named(Hue::Plain, vec![menu("word-mail-finish", "icons/files.svg", phrase("Finish & Merge"), vec![
                Entry::choice("mail-make:docx", "icons/files.svg", t("Edit Individual Documents…")),
                Entry::choice("mail-make:print", "icons/printer.svg", t("Print Documents…")),
                Entry::choice("mail-make:pdf", "icons/file-export.svg", t("PDF…")),
                Entry::Rule,
                Entry::Note(t("Merge Range").into()),
                range(Range::All, "icons/users.svg", t("All|records").into()),
                range(Range::Now, "icons/user.svg", t("Current Record").into()),
                range(Range::Some(1, 1), "icons/list-numbers.svg", spans),
            ]).live(some)]),
        ]
    }

    fn filter_rows(&self) -> Vec<Entry> {
        let Some(people) = &self.people else { return Vec::new() };
        let mut rows: Vec<Entry> = people.rules.iter().enumerate().map(|(i, r)| Entry::Choice { id: format!("mail-unfilter:{i}").into(), icon: "icons/filter.svg", label: format!("{} {} {}", r.field, t(is_said(r.is)), r.to).trim().to_string().into(), picture: false, chosen: true }).collect();
        rows.push(Entry::choice("mail-filter", "icons/plus.svg", t("Add Filter…")));
        if !people.rules.is_empty() {
            rows.push(Entry::choice("mail-unfilter:all", "icons/filter-off.svg", t("Clear Filters")));
        }
        rows.extend([Entry::Rule, Entry::Note(t("Sort by").into())]);
        for f in &people.fields {
            let now = people.order.first().filter(|(of, _)| of == f).map(|(_, back)| *back);
            rows.push(Entry::Choice { id: format!("mail-sort:{f}").into(), icon: if now == Some(true) { "icons/sort-descending.svg" } else { "icons/sort-ascending.svg" }, label: f.clone().into(), picture: false, chosen: now.is_some() });
        }
        rows
    }

    fn drop_rows(&mut self, under: &'static str, rows: Vec<Entry>, cx: &mut Context<Self>) {
        if let Some(at) = self.anchors.borrow().get(under).copied() {
            self.menus.show_under(under, at, rows);
        }
        cx.notify();
    }

    /// A row of one of the page's menus. Whether it was one.
    pub(super) fn mail_act(&mut self, what: &'static str, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((of, with)) = id.split_once(':').or(Some((id, ""))).filter(|(of, _)| of.starts_with("mail-")) else { return false };
        match of {
            "mail-kind" => self.start_merge(with, cx),
            "mail-new" => self.new_list(window, cx),
            "mail-open" => self.open_list(window, cx),
            "mail-sheet" => {
                if let Some(path) = self.listed_in.clone() {
                    self.read_list(path, Some(with.into()), cx);
                }
            }
            "mail-envelope" => {
                if self.mail_starts.take() == Some("envelopes") {
                    self.make_sheet(json!({"envelope": with, "fields": true}), "envelopes", cx);
                } else {
                    self.ask(ask::Asked::Envelope(with.into()), Some(what), window, cx);
                }
            }
            "mail-labels" => {
                if self.mail_starts.take() == Some("labels") {
                    self.make_sheet(json!({"labels": with, "fields": true}), "labels", cx);
                } else {
                    self.ask(ask::Asked::Labels(with.into()), Some(what), window, cx);
                }
            }
            "mail-filter" => self.pick_field(For::Filter, what, cx),
            "mail-rule" => {
                let rule = ["IF", "NEXTIF", "SKIPIF"].into_iter().find(|r| *r == with).unwrap_or("IF");
                self.pick_field(For::Rule(rule), what, cx);
            }
            "mail-of" => {
                let rows = Is::ALL.iter().map(|(is, sign)| Entry::choice(format!("mail-is:{sign}"), "icons/filter.svg", t(is_said(*is)))).collect();
                self.mail_field = with.into();
                self.drop_rows(what, rows, cx);
            }
            "mail-is" => {
                let is = Is::of(with).unwrap_or(Is::Same);
                let blank = matches!(is, Is::Blank | Is::Filled);
                match self.mail_for.clone() {
                    For::Filter if blank => self.add_rule(is, "", cx),
                    For::Rule(rule) if blank && rule != "IF" => {
                        self.run("mailings.rules", json!({"rule": rule, "field": self.mail_field, "is": is.sign()}), cx);
                    }
                    of => self.ask(ask::Asked::Compared(of, is), Some(what), window, cx),
                }
            }
            "mail-unfilter" => {
                if let Some(mut people) = self.people.clone() {
                    match with.parse::<usize>() {
                        Ok(i) if i < people.rules.len() => drop(people.rules.remove(i)),
                        _ => people.rules.clear(),
                    }
                    self.people_are(people, cx);
                }
            }
            "mail-sort" => {
                if let Some(mut people) = self.people.clone() {
                    // Once from the first, again from the last, and a third time as the list has them.
                    people.order = match people.order.first().filter(|(f, _)| f == with) { None => vec![(with.into(), false)], Some((_, false)) => vec![(with.into(), true)], Some(_) => Vec::new() };
                    self.people_are(people, cx);
                }
            }
            "mail-range" => {
                self.mail_range = if with == "now" { Range::Now } else { Range::All };
                cx.notify();
            }
            "mail-make" => self.make_letters(with, window, cx),
            _ => return false,
        }
        true
    }

    fn pick_field(&mut self, of: For, under: &'static str, cx: &mut Context<Self>) {
        self.mail_for = of;
        let rows = self.people.iter().flat_map(|p| &p.fields).map(|f| Entry::choice(format!("mail-of:{f}"), "icons/braces.svg", f.clone())).collect();
        self.drop_rows(under, rows, cx);
    }

    pub(super) fn add_rule(&mut self, is: Is, to: &str, cx: &mut Context<Self>) {
        if let Some(mut people) = self.people.clone() {
            people.rules.push(Rule { field: self.mail_field.clone(), is, to: to.into() });
            self.people_are(people, cx);
        }
    }

    fn start_merge(&mut self, kind: &str, cx: &mut Context<Self>) {
        match kind {
            "" => {
                self.session.merge.preview = false;
                merge::show(&mut self.session, None);
                self.session.merge = Default::default();
                self.people = None;
                if self.tray.shows(&Lists::People) {
                    self.set_tray(None, cx);
                }
                self.run_to("mailings.keep", json!({"kind": null}), Some(View::Stays), cx);
            }
            "envelopes" | "labels" => {
                self.mail_starts = Some(if kind == "labels" { "labels" } else { "envelopes" });
                let rows = if kind == "labels" { LABEL_PRODUCTS.iter().map(|p| Entry::choice(format!("mail-labels:{}", p.id), "icons/tags.svg", label_said(p))).collect() } else { ENVELOPE_SIZES.iter().map(|(name, w, h)| Entry::choice(format!("mail-envelope:{name}"), "icons/mail.svg", envelope_said(name, *w, *h))).collect() };
                self.drop_rows("word-mail-start", rows, cx);
            }
            kind => {
                self.run_to("mailings.keep", json!({ "kind": kind }), Some(View::Stays), cx);
            }
        }
    }

    /// The document made a sheet to merge into, with its kind, in one step of undo.
    fn make_sheet(&mut self, with: Value, kind: &str, cx: &mut Context<Self>) {
        if self.run("mailings.sheet", with, cx) {
            self.session.join_next_undo();
            self.run("mailings.keep", json!({ "kind": kind }), cx);
        }
    }

    // -- the list

    fn new_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use file_browser::{Ask, Want};
        let takes = |name: &str| name.rsplit_once('.').is_none_or(|(_, e)| matches!(e.to_lowercase().as_str(), "docx" | "csv"));
        let asked = file_browser::ask(Ask::new("word-list", Want::Save { name: format!("{}.docx", t("Recipients")) }, t("Create a New List…"), "icons/device-floppy.svg", t("Save")).takes(takes).start(self.path.parent().map(Path::to_path_buf)), cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = asked.await.ok().flatten().and_then(|a| a.files().into_iter().next()) else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                let people = People { path: path.to_string_lossy().into(), fields: COLUMNS.map(|c| t(c).to_string()).to_vec(), ..Default::default() };
                if let Err(why) = merge::write(&people) {
                    return cx.emit(WordEvent::Said(why));
                }
                this.people_are(people, cx);
                if !this.tray.shows(&Lists::People) {
                    this.turn_tray(Lists::People, cx);
                }
                this.tell_kind(cx);
                // Its first person, to be filled in.
                this.ask(ask::Asked::Person(0), None, window, cx);
            });
        })
        .detach();
    }

    fn tell_kind(&mut self, cx: &mut Context<Self>) {
        if self.mail_kind().is_empty() {
            self.run_to("mailings.keep", json!({"kind": "letters"}), Some(View::Stays), cx);
        }
    }

    fn open_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let takes = |name: &str| matches!(name.rsplit('.').next().unwrap_or("").to_lowercase().as_str(), "csv" | "tsv" | "txt" | "tab" | "xlsx" | "xlsm" | "ods" | "docx" | "docm" | "doc" | "rtf" | "odt" | "html" | "htm");
        let ask = crate::ask::one("word-list", takes, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = ask.await else { return };
            let _ = this.update(cx, |this, cx| this.read_list(path, None, cx));
        })
        .detach();
    }

    pub(super) fn read_list(&mut self, path: PathBuf, sheet: Option<String>, cx: &mut Context<Self>) {
        self.listed_in = Some(path.clone());
        let read = cx.background_executor().spawn(async move { std::panic::catch_unwind(move || merge::read(&path, sheet.as_deref())).unwrap_or_else(|_| Err(String::new())) });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| match read {
                Ok(Ok(people)) => {
                    this.session.merge.record = 0;
                    this.people_are(people, cx);
                    this.tell_kind(cx);
                }
                // A workbook of several sheets: which one.
                Ok(Err(sheets)) => {
                    let rows = sheets.into_iter().map(|s| Entry::choice(format!("mail-sheet:{s}"), "icons/file-table.svg", s)).collect();
                    this.drop_rows("word-mail-people", rows, cx);
                }
                Err(_) => cx.emit(WordEvent::Said(t("No list of recipients was found in that file.").into())),
            });
        })
        .detach();
    }

    /// Each of the list by name, those it does not go to pale.
    pub(super) fn people_listed(&self) -> Vec<Held> {
        const SHOWN: usize = 400;
        let Some(people) = &self.people else { return Vec::new() };
        let chosen = people.chosen();
        let now = chosen.get(self.session.merge.record).copied();
        let writes = merge::writes(&people.path);
        let said = |row: &Vec<String>, from: usize, n: usize| row.iter().filter(|c| !c.trim().is_empty()).skip(from).take(n).map(|c| c.replace('\n', " ")).collect::<Vec<_>>();
        let mut rest: Vec<usize> = (0..people.all.len()).filter(|i| !chosen.contains(i)).collect();
        // Those near the one shown, of a very long list.
        let from = self.session.merge.record.saturating_sub(SHOWN / 2).min(chosen.len().saturating_sub(SHOWN));
        rest.truncate(SHOWN);
        let mut out = vec![Held::Head(tf("{n} of {all} recipients", &[("n", &crate::i18n::thousands(chosen.len())), ("all", &crate::i18n::thousands(people.all.len()))]).into())];
        for i in chosen.iter().skip(from).take(SHOWN).chain(&rest).copied() {
            let goes = chosen.contains(&i);
            let row = &people.all[i];
            let name = said(row, 0, 2).join(" ");
            let mut line = Line::new(i.to_string(), if goes { "icons/user.svg" } else { "icons/user-x.svg" }, if name.is_empty() { crate::i18n::thousands(i + 1) } else { name });
            line.under = said(row, 2, 2).join(" · ").into();
            (line.on, line.pale) = (now == Some(i) && self.session.merge.preview, !goes);
            line.acts.push(if people.out.contains(&i) { ("in", "icons/circle.svg", phrase("Include")) } else { ("out", "icons/circle-check.svg", phrase("Exclude")) });
            if writes {
                line.acts.extend([("edit", "icons/pencil.svg", phrase("Edit")), ("gone", "icons/trash.svg", phrase("Delete"))]);
            }
            out.push(Held::Line(line));
        }
        if writes {
            out.push(Held::Line(Line::new("new", "icons/plus.svg", t("New Entry"))));
            out.push(Held::Line(Line::new("columns", "icons/columns-3.svg", t("Customize Columns…"))));
        }
        out
    }

    pub(super) fn person_act(&mut self, key: &str, act: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut people) = self.people.clone() else { return };
        match key {
            // One more than there are, who is in the list once the card is done with.
            "new" => return self.ask(ask::Asked::Person(people.all.len()), None, window, cx),
            "columns" => return self.ask(ask::Asked::Columns, None, window, cx),
            _ => {}
        }
        let Some(i) = key.parse::<usize>().ok().filter(|i| *i < people.all.len()) else { return };
        match act {
            "edit" | "twice" if merge::writes(&people.path) => self.ask(ask::Asked::Person(i), None, window, cx),
            "in" | "out" => {
                if act == "in" { people.out.remove(&i); } else { people.out.insert(i); }
                self.people_are(people, cx);
            }
            "gone" => {
                people.all.remove(i);
                people.out = people.out.iter().filter(|o| **o != i).map(|o| if *o > i { o - 1 } else { *o }).collect();
                self.write_list(people, cx);
            }
            _ => {
                if let Some(at) = people.chosen().iter().position(|c| *c == i) {
                    self.go_record(at, cx);
                }
            }
        }
    }

    /// The list changed, in its file too.
    fn write_list(&mut self, people: People, cx: &mut Context<Self>) {
        let to = people.clone();
        self.people_are(people, cx);
        let written = cx.background_executor().spawn(async move { merge::write(&to) });
        cx.spawn(async move |this, cx| {
            if let Err(why) = written.await {
                let _ = this.update(cx, |_, cx| cx.emit(WordEvent::Said(why)));
            }
        })
        .detach();
    }

    /// The fields of one of them, for the card that asks: blank for one who is not in the list yet.
    pub(super) fn person(&self, i: usize) -> Vec<(SharedString, String)> {
        self.people.as_ref().map(|p| p.fields.iter().zip(p.all.get(i).cloned().unwrap_or_else(|| vec![String::new(); p.fields.len()])).map(|(f, v)| (SharedString::from(f.clone()), v)).collect()).unwrap_or_default()
    }

    pub(super) fn person_is(&mut self, i: usize, typed: Vec<String>, cx: &mut Context<Self>) {
        let Some(mut people) = self.people.clone() else { return };
        match people.all.get_mut(i) {
            Some(one) => *one = typed,
            None if typed.iter().all(|v| v.trim().is_empty()) => return,
            None => people.all.push(typed),
        }
        self.write_list(people, cx);
    }

    /// The columns by other names, more of them or fewer: a name left as it was keeps what is in it.
    pub(super) fn columns_are(&mut self, names: &str, cx: &mut Context<Self>) {
        let names = crate::asking::named(names).into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>();
        let Some(mut people) = self.people.clone().filter(|_| !names.is_empty()) else { return };
        let from: Vec<Option<usize>> = names.iter().enumerate().map(|(i, n)| people.fields.iter().position(|f| f == n).or_else(|| (names.len() == people.fields.len()).then_some(i))).collect();
        people.all = people.all.iter().map(|r| from.iter().map(|f| f.and_then(|f| r.get(f)).cloned().unwrap_or_default()).collect()).collect();
        people.fields = names;
        self.write_list(people, cx);
    }

    pub(super) fn columns_said(&self) -> String {
        self.people.as_ref().map(|p| p.fields.iter().map(|f| crate::asking::quoted(f)).collect::<Vec<_>>().join(", ")).unwrap_or_default()
    }

    // -- how it reads

    fn turn_preview(&mut self, cx: &mut Context<Self>) {
        self.session.merge.preview = !self.session.merge.preview;
        self.show_people(cx);
    }

    pub(super) fn go_record(&mut self, to: usize, cx: &mut Context<Self>) {
        let all = self.session.merge.rows.len();
        self.session.merge.record = to.min(all.saturating_sub(1));
        self.session.merge.preview = true;
        self.show_people(cx);
    }

    /// The next of them, after the one shown, with these words, or the one of this number.
    /// Which recipient shows, written over where it is said: a number, or some words of the one to find.
    fn seek_recipient(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !crate::office_ui::says("word-mail-at") {
            return self.ask(ask::Asked::Recipient, Some("word-mail-at"), window, cx);
        }
        let now = format!("{} / {}", self.session.merge.record + 1, self.session.merge.rows.len());
        self.mail_at = Some(crate::naming::Naming::begin("word-mail-at", &now, Self::mail_sought, window, cx));
        cx.notify();
    }

    pub(super) fn mail_sought(&mut self, over: crate::naming::Over, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = self.mail_at.take() else { return };
        if over != crate::naming::Over::Left {
            window.focus(&self.focus, cx);
        }
        let typed = naming.typed(cx);
        // As it is said, with how many there are after it.
        let words = match typed.split_once('/') {
            Some((n, all)) if [n, all].iter().all(|w| w.trim().parse::<usize>().is_ok()) => n.trim(),
            _ => typed.trim(),
        };
        if over != crate::naming::Over::Undone && !words.is_empty() && words.parse::<usize>().ok() != Some(self.session.merge.record + 1) {
            self.find_recipient(words, cx);
        }
        cx.notify();
    }

    pub(super) fn find_recipient(&mut self, words: &str, cx: &mut Context<Self>) {
        let (all, at) = (self.session.merge.rows.len(), self.session.merge.record);
        if let Some(n) = words.parse::<usize>().ok().filter(|n| (1..=all).contains(n)) {
            return self.go_record(n - 1, cx);
        }
        let want = words.to_lowercase();
        let found = (1..=all).map(|i| (at + i) % all.max(1)).find(|i| self.session.merge.rows[*i].iter().any(|c| c.to_lowercase().contains(&want)));
        match found {
            Some(i) => self.go_record(i, cx),
            None => cx.emit(WordEvent::Said(t("No recipient was found.").into())),
        }
    }

    pub(super) fn mail_span(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let all = self.session.merge.rows.len().max(1);
        let from = from.clamp(1, all);
        self.mail_range = Range::Some(from, to.clamp(from, all));
        cx.notify();
    }

    pub(super) fn span_now(&self) -> (usize, usize) {
        match self.mail_range { Range::Some(a, b) => (a, b), Range::Now => (self.session.merge.record + 1, self.session.merge.record + 1), Range::All => (1, self.session.merge.rows.len()) }
    }

    // -- the letters

    fn make_letters(&mut self, how: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(people) = &self.people else { return };
        let missing = merge::unknown(&self.session.doc, people);
        if !missing.is_empty() {
            return cx.emit(WordEvent::Said(tf("The list has no field “{name}”.", &[("name", &missing[0])])));
        }
        let (from, to) = self.span_now();
        let (doc, fields, rows, records, kind) = (self.session.doc.clone(), self.session.merge.headers.clone(), self.session.merge.rows.clone(), people.chosen(), self.mail_kind().to_string());
        let name = format!("{} – {}", self.path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), t(if kind == "labels" { phrase("Labels") } else { phrase("Letters") }));
        let make = move || merge::merged(&doc, &fields, &rows, &records, (from - 1, to), &kind);
        let to_pdf = |doc: &wordcraft_doc::Document| wordcraft_pdf::export(doc, &Default::default()).map_err(|e| e.to_string());
        if how == "print" {
            let made = cx.background_executor().spawn(async move { to_pdf(&make().0) });
            cx.spawn_in(window, async move |this, cx| {
                let made = made.await;
                let _ = this.update_in(cx, |_, window, cx| match made {
                    Ok(bytes) => drop(crate::sys::print_pdf(window, &bytes, &name, None)),
                    Err(why) => cx.emit(WordEvent::Said(why)),
                });
            })
            .detach();
            return;
        }
        use file_browser::{Ask, Want};
        let pdf = how == "pdf";
        let takes = if pdf { |name: &str| name.rsplit_once('.').is_none_or(|(_, e)| e.eq_ignore_ascii_case("pdf")) } else { |name: &str| name.rsplit_once('.').is_none_or(|(_, e)| e.eq_ignore_ascii_case("docx")) };
        let asked = file_browser::ask(Ask::new("word-letters", Want::Save { name: format!("{name}.{}", if pdf { "pdf" } else { "docx" }) }, t("Finish & Merge"), "icons/device-floppy.svg", t("Save")).takes(takes).start(self.path.parent().map(Path::to_path_buf)), cx);
        cx.spawn(async move |this, cx| {
            let Some(to) = asked.await.ok().flatten().and_then(|a| a.files().into_iter().next()) else { return };
            let file = to.clone();
            let done = cx.background_executor().spawn(async move {
                let (doc, _) = make();
                let bytes = if pdf { to_pdf(&doc)? } else { wordcraft_docx::write(&doc).map_err(|e| e.to_string())? };
                file_core::paths::write_atomic(&file, &bytes).map_err(|e| e.to_string())
            }).await;
            let _ = this.update(cx, |_, cx| match done {
                Ok(()) => cx.emit(WordEvent::Open(to)),
                Err(why) => cx.emit(WordEvent::Said(why)),
            });
        })
        .detach();
    }

    /// An envelope put before the document, or labels made of it, with what was typed.
    pub(super) fn post(&mut self, with: Value, cx: &mut Context<Self>) {
        self.run("mailings.sheet", with, cx);
    }

    /// Whether there is nothing in the document yet.
    pub(super) fn is_bare(&self) -> bool {
        self.session.doc.body.len() <= 1 && self.session.doc.plain_text(StoryRef::Body).trim().is_empty()
    }

    /// The person's own address and the one a letter is to, for an envelope's card.
    pub(super) fn letter_address(&self) -> String {
        let chosen = self.session.selected_text();
        let chosen = chosen.trim();
        if !chosen.is_empty() && chosen.lines().count() <= 6 { chosen.lines().map(str::trim).collect::<Vec<_>>().join("; ") } else { String::new() }
    }
}

fn envelope_said(name: &str, w: f32, h: f32) -> String {
    let mm = |v: f32| (v / 72. * 25.4).round();
    format!("{} ({} × {} mm)", name.replace("Envelope ", ""), mm(w), mm(h))
}

fn label_said(p: &LabelProduct) -> String {
    format!("{} · {} × {} ({})", p.paper, p.cols, p.rows, p.size_text())
}

#[cfg(test)]
mod tests {
    use super::super::{merge, own};
    use super::{address_of, path_of};
    use serde_json::json;
    use wordcraft_doc::StoryRef;

    fn people(s: &mut wordcraft_engine::Session) -> merge::People {
        let row = |r: [&str; 3]| r.map(String::from).to_vec();
        let p = merge::People { path: "/tmp/my list.csv".into(), fields: row(["First Name", "Last Name", "City"]), all: vec![row(["Ada", "Lovelace", "London"]), row(["Alan", "Turing", "Wilmslow"]), row(["Grace", "Hopper", "New York"])], ..Default::default() };
        p.hand(s);
        p
    }

    fn again(doc: &wordcraft_doc::Document, name: &str) -> wordcraft_doc::Document {
        let bytes = wordcraft_docx::write(doc).unwrap();
        crate::office_faces::leave(name, "docx", &bytes);
        wordcraft_docx::read(&bytes).unwrap()
    }

    #[test]
    fn a_path_is_an_address_and_back() {
        for path in ["/Users/a/My List.csv", "/tmp/名单 100%.xlsx"] {
            assert!(address_of(path).is_ascii());
            assert_eq!(path_of(&address_of(path)), path);
        }
    }

    /// A letter with every kind of field, its list and its rule, is in the file as Word has it, and each of its people has a letter.
    #[test]
    fn a_letter_goes_to_each_of_them() {
        let mut s = own::session(wordcraft_doc::Document::new());
        let mut p = people(&mut s);
        for (id, with) in [
            ("mailings.keep", json!({"kind": "letters", "source": p.path, "query": p.query()})),
            ("mailings.addressBlock", json!({})),
            ("text.newParagraph", json!({})),
            ("mailings.greetingLine", json!({})),
            ("text.newParagraph", json!({})),
            ("text.insert", json!({"text": "We come to "})),
            ("mailings.insertField", json!({"field": "City"})),
            ("text.insert", json!({"text": ". "})),
            ("mailings.rules", json!({"rule": "IF", "field": "City", "is": "=", "value": "London", "then": "Tea is at five.", "else": "Coffee is at ten."})),
        ] {
            s.run(id, &with).unwrap();
        }
        assert!(s.doc.plain_text(StoryRef::Body).contains("We come to «City»."));
        let doc = again(&s.doc, "letter");
        let kept = doc.settings.mail_merge.as_deref().expect("the merge is in the file");
        assert_eq!((kept.kind.as_str(), path_of(&kept.source).as_str()), ("formLetters", "/tmp/my list.csv"));
        let mut read = own::session(doc);
        people(&mut read);
        read.merge.preview = true;
        read.merge.record = 1;
        merge::show(&mut read, None);
        let text = read.doc.plain_text(StoryRef::Body);
        assert!(text.contains("Alan Turing\nWilmslow") && text.contains("Dear Turing,") && text.contains("We come to Wilmslow. Coffee is at ten."), "{text}");
        // One field in another is one in the file.
        let xml = { use std::io::Read as _; let mut t = String::new(); zip::ZipArchive::new(std::io::Cursor::new(wordcraft_docx::write(&read.doc).unwrap())).unwrap().by_name("word/document.xml").unwrap().read_to_string(&mut t).unwrap(); t };
        assert!(!xml.contains("{ MERGEFIELD") && xml.matches("w:fldCharType=\"begin\"").count() == 9);
        p.rules.push(merge::Rule { field: "City".into(), is: merge::Is::Other, to: "New York".into() });
        p.order = vec![("First Name".into(), true)];
        p.hand(&mut read);
        let (all, n) = merge::merged(&read.doc, &read.merge.headers, &read.merge.rows, &p.chosen(), (0, 9), "letters");
        assert_eq!(n, 2);
        let all = again(&all, "letters");
        let text = all.plain_text(StoryRef::Body);
        assert!(text.find("Turing").unwrap() < text.find("Lovelace").unwrap() && text.contains("Tea is at five.") && !text.contains("Hopper"), "{text}");
        assert_eq!((own::session(all.clone()).layout().pages.len(), all.sections().len(), all.settings.mail_merge.is_none()), (2, 2, true));
    }

    /// Labels: a recipient a label, each after the last.
    #[test]
    fn labels_go_on_through_the_list() {
        let mut s = own::session(wordcraft_doc::Document::from_text("gone"));
        let was = s.doc.clone();
        let p = people(&mut s);
        s.run("mailings.sheet", &json!({"labels": "letter-3x10", "fields": true})).unwrap();
        let (all, n) = merge::merged(&again(&s.doc, "labels"), &s.merge.headers, &s.merge.rows, &p.chosen(), (0, 9), "labels");
        let text = again(&all, "labels made").plain_text(StoryRef::Body);
        assert!(n == 1 && ["Lovelace", "Turing", "Hopper"].iter().all(|w| text.matches(w).count() == 1), "{n} {text}");
        s.undo();
        assert_eq!(s.doc, was);
        // An envelope before a letter is a page of its own.
        s.run("mailings.sheet", &json!({"envelope": "Envelope DL", "address": "Ada Lovelace\nLondon", "from": "Me", "add": true})).unwrap();
        let doc = again(&s.doc, "envelope");
        assert_eq!(doc.sections().len(), 2);
        assert!(doc.sections()[0].1.landscape && doc.plain_text(StoryRef::Body).trim_end().ends_with("gone"));
    }
}
