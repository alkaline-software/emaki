//! What is asked for in a card of fields: a link's address, a comment, a
//! source, a caption, a paragraph's measures. The card is `asking.rs`'s.

use super::*;
use crate::asking::{self, number, Asks, Card, Dress};

#[derive(Clone, PartialEq, Debug)]
pub enum Asked {
    Link,
    Comment,
    Reply(u32),
    EditComment(u32),
    /// A source to cite, or the one of the document's there is at a place
    /// to change.
    Source(Option<usize>),
    Caption(&'static str),
    Paragraph,
    Margins,
    Size,
    Alt,
    /// How a word is said, written over it.
    Ruby,
    Bookmark,
    /// The name of a style made of what the caret is in.
    Style,
    /// The number a list goes on from.
    From,
    Tab,
    /// A word for the index.
    Entry,
    Cell,
    CellAir,
    /// What a table is, for who cannot see it.
    TableAlt,
    /// How far the header and the footer stand from the paper's edges.
    Edges,
    Crop,
    Angle,
    ChartTitle,
    /// The chart's names and numbers, with this many rows of them.
    ChartData(usize),
    /// The words behind the page, their face and their size.
    Watermark,
    /// A text frame's size, its place, and how far the text keeps from it.
    FrameSize,
    FramePlace,
    FrameAir,
    /// Into how many columns and rows a cell goes.
    Split,
    /// What the drawing chosen is called.
    Name,
    /// The document's own title, in its properties.
    DocTitle,
    /// A citation for the table of authorities, of a category.
    Citation(usize),
    /// A number to be written this way, and a name for the words chosen to be put in again by.
    Number(String),
    KeepWords,
    /// Whom an envelope of a size goes to, and labels of a kind.
    Envelope(String),
    Labels(String),
    /// Some words or the number of a recipient, one of the list, its columns, which of them, and what a
    /// field is compared with.
    Recipient,
    Person(usize),
    Columns,
    Records,
    Compared(mail::For, merge::Is),
}

/// How a source is said in a menu: who, and when, and what.
pub(super) fn source_name(s: &wordcraft_doc::Source) -> String {
    let who = s.author.split([',', ';']).next().unwrap_or("").trim();
    let mut out = [who, &s.year].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(", ");
    let title: String = s.title.chars().take(36).collect();
    if !title.is_empty() {
        out = if out.is_empty() { title.clone() } else { format!("{out}  {title}") };
        if title.len() < s.title.len() {
            out.push('…');
        }
    }
    if out.is_empty() { s.tag.clone() } else { out }
}

fn points(v: f32) -> String {
    strip::neat((v as f64 * 100.).round() / 100.)
}

const CM: f32 = 28.346_457;

impl WordPane {
    /// The fields of a card, with what they hold to begin with.
    fn fields(&self, what: &Asked) -> Vec<(&'static str, String)> {
        let blank = |words: &[&'static str]| words.iter().map(|w| (*w, String::new())).collect::<Vec<_>>();
        match what {
            Asked::Link => vec![("https://", self.link_here().unwrap_or_default())],
            Asked::Comment => blank(&[phrase("Comment")]),
            Asked::Reply(_) => blank(&[phrase("Reply")]),
            Asked::EditComment(id) => vec![(phrase("Comment"), self.comment_text(*id))],
            Asked::Caption(_) => blank(&[phrase("Caption")]),
            Asked::Alt => vec![(phrase("Alt Text"), self.alt_here())],
            Asked::Source(at) => {
                let s = at.and_then(|i| self.session.doc.sources.get(i)).cloned().unwrap_or_default();
                vec![
                    (phrase("Authors"), s.author),
                    (phrase("Title"), s.title),
                    (phrase("Year"), s.year),
                    (phrase("Journal"), s.journal),
                    (phrase("Volume"), s.volume),
                    (phrase("Issue"), s.issue),
                    (phrase("Pages"), s.pages),
                    (phrase("Publisher"), s.publisher),
                    (phrase("URL"), s.url),
                    ("DOI", s.doi),
                ]
            }
            Asked::Paragraph => {
                let p = self.session.doc.para_at(&self.session.sel.focus).map(|p| self.session.doc.styles.resolve_para(&p.props));
                let of = p.map_or([0.; 5], |p| [p.indent_left, p.indent_right, p.indent_first, p.space_before, p.space_after]);
                [phrase("Left Indent"), phrase("Right Indent"), phrase("First Line"), phrase("Space Before"), phrase("Space After")].into_iter().zip(of).map(|(w, v)| (w, points(v))).collect()
            }
            Asked::Margins => {
                let m = self.section().map_or([72.; 4], |s| [s.margin_top, s.margin_bottom, s.margin_left, s.margin_right]);
                [phrase("Top"), phrase("Bottom"), phrase("Left"), phrase("Right")].into_iter().zip(m).map(|(w, v)| (w, points(v / CM))).collect()
            }
            Asked::Ruby => vec![(phrase("Phonetic Guide"), String::new())],
            Asked::Bookmark => blank(&[phrase("Bookmark")]),
            Asked::Style => blank(&[phrase("Style Name")]),
            Asked::From => vec![(phrase("Start At"), "1".into())],
            Asked::Tab => blank(&[phrase("Tab Stop")]),
            Asked::Number(_) => blank(&[phrase("Number|value")]),
            Asked::KeepWords => vec![(phrase("Name|AutoText"), self.session.selected_text().split_whitespace().take(3).collect::<Vec<_>>().join(" "))],
            Asked::Citation(_) => {
                let said = self.session.selected_text().trim().to_string();
                vec![(phrase("Long Citation"), said.clone()), (phrase("Short Citation"), said)]
            }
            Asked::Entry => vec![(phrase("Index Entry"), self.session.selected_text().trim().to_string())],
            Asked::Angle => blank(&[phrase("Rotation")]),
            Asked::Cell => {
                let (w, h) = self.cell_here();
                vec![(phrase("Column Width"), points(w / CM)), (phrase("Row Height"), h.map(|h| points(h / CM)).unwrap_or_default())]
            }
            Asked::CellAir => {
                let m = self.table_here().and_then(|t| t.props.cell_margins).unwrap_or([0., 5.4, 0., 5.4]);
                [phrase("Top"), phrase("Left"), phrase("Bottom"), phrase("Right")].into_iter().zip(m).map(|(w, v)| (w, points(v / CM))).collect()
            }
            Asked::TableAlt => vec![(phrase("Alt Text"), self.table_here().and_then(|t| t.props.description.clone()).unwrap_or_default())],
            Asked::Edges => {
                let of = self.section().map_or([36.; 2], |s| [s.header, s.footer]);
                [phrase("Header"), phrase("Footer")].into_iter().zip(of).map(|(w, v)| (w, points(v / CM))).collect()
            }
            Asked::Crop => [phrase("Left"), phrase("Top"), phrase("Right"), phrase("Bottom")].into_iter().zip(self.crop_here()).map(|(w, v)| (w, points(v * 100.))).collect(),
            Asked::ChartTitle => vec![(phrase("Chart Title"), wordcraft_engine::cmd::chart::selected_chart(&self.session).and_then(|c| c.title.clone()).unwrap_or_default())],
            Asked::ChartData(_) => Vec::new(),
            Asked::Envelope(_) => vec![(phrase("Delivery Address"), self.letter_address()), (phrase("Return Address"), String::new())],
            Asked::Labels(_) => vec![(phrase("Address"), self.letter_address())],
            Asked::Recipient => blank(&[phrase("Find Recipient")]),
            Asked::Columns => vec![(phrase("Columns"), self.columns_said())],
            Asked::Records => {
                let (a, b) = self.span_now();
                vec![(phrase("From|records"), a.to_string()), (phrase("To|records"), b.to_string())]
            }
            Asked::Compared(mail::For::Rule("IF"), is) if matches!(is, merge::Is::Blank | merge::Is::Filled) => blank(&[phrase("Insert this text"), phrase("Otherwise insert this text")]),
            Asked::Compared(mail::For::Rule("IF"), _) => blank(&[phrase("Compare to"), phrase("Insert this text"), phrase("Otherwise insert this text")]),
            Asked::Compared(..) => blank(&[phrase("Compare to")]),
            Asked::Person(_) => Vec::new(),
            Asked::Name => vec![(phrase("Name"), self.name_here())],
            Asked::DocTitle => vec![(phrase("Title"), self.session.doc.core.title.clone())],
            Asked::Split => vec![(phrase("Number of Columns"), "2".into()), (phrase("Number of Rows"), "1".into())],
            Asked::Watermark => {
                let (text, font, size) = self.watermark_now();
                vec![(phrase("Text"), text), (phrase("Font"), font), (phrase("Size (Blank for Auto)"), size.map(points).unwrap_or_default())]
            }
            Asked::FrameSize | Asked::FramePlace | Asked::FrameAir => {
                let words = if matches!(what, Asked::FrameSize) { [phrase("Width"), phrase("Height")] } else { [phrase("Horizontal"), phrase("Vertical")] };
                words.into_iter().zip(self.frame_lengths(what)).map(|(w, v)| (w, v.map(|v| points(v / CM)).unwrap_or_default())).collect()
            }
            Asked::Size => {
                let (w, h) = self.size_here().unwrap_or_default();
                vec![(phrase("Width"), points(w / CM)), (phrase("Height"), points(h / CM))]
            }
        }
    }

    /// The card asked for, under a tool of the row or by the caret.
    pub(super) fn ask(&mut self, what: Asked, under: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) {
        let under = under.and_then(|u| self.anchors.borrow().get(u).copied());
        let Some(spot) = under.or_else(|| self.caret_spot()) else { return };
        let fields: Vec<(SharedString, String)> = self.fields(&what).into_iter().map(|(words, value)| (if words == "DOI" || words.contains("://") { words.into() } else { t(words).into() }, value)).collect();
        let fields = self.numbered_fields(&what).unwrap_or(fields);
        let mut dress = Dress::plain(fields.len() > 1);
        match what {
            Asked::Margins | Asked::Size | Asked::FrameSize | Asked::FramePlace | Asked::FrameAir | Asked::Cell | Asked::CellAir | Asked::Edges => dress.unit = "cm",
            Asked::Crop => dress.unit = "%",
            Asked::ChartData(_) => dress.wide = 420.,
            Asked::Envelope(_) | Asked::Labels(_) | Asked::Columns | Asked::Citation(_) => dress.wide = 460.,
            Asked::Person(_) | Asked::Compared(mail::For::Rule("IF"), _) => dress.wide = 380.,
            Asked::Paragraph => dress.unit = "pt",
            Asked::Source(was) => {
                (dress.wide, dress.gone) = (380., was.is_some());
                if was.is_none() {
                    dress.done = t("Insert");
                }
            }
            _ => {}
        }
        let comment = matches!(what, Asked::Comment | Asked::Reply(_) | Asked::EditComment(_));
        asking::open(self, what, fields, dress, spot, window, cx);
        if let Some(card) = self.asked.as_ref().filter(|_| comment) {
            card.suggests(crate::suggest::Field::new(cx.weak_entity(), Self::near_comment), cx);
        }
    }
}

impl Asks for WordPane {
    type What = Asked;
    fn card(&self) -> &Option<Card<Asked>> {
        &self.asked
    }
    fn card_mut(&mut self) -> &mut Option<Card<Asked>> {
        &mut self.asked
    }
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }
    fn gone(&mut self, what: Asked, cx: &mut Context<Self>) {
        if let Asked::Source(Some(i)) = what {
            if let Some(tag) = self.session.doc.sources.get(i).map(|s| s.tag.clone()) {
                self.run("references.sources", json!({ "remove": tag }), cx);
            }
        }
    }

    /// What was typed, done.
    fn answered(&mut self, what: Asked, typed: Vec<String>, cx: &mut Context<Self>) {
        let one = typed.first().cloned().unwrap_or_default();
        let at = |i: usize| typed.get(i).and_then(|t| number(t));
        match what {
            Asked::Link if one.is_empty() => {
                if self.link_here().is_some() {
                    self.run("insert.removeLink", json!({}), cx);
                }
            }
            Asked::Link => {
                // An address with no scheme is a page's.
                let url = if one.contains(':') || one.starts_with('#') { one.clone() } else if one.contains('@') { format!("mailto:{one}") } else { format!("https://{one}") };
                let with = if self.session.sel.is_collapsed() { json!({"url": url, "text": one}) } else { json!({ "url": url }) };
                self.run("insert.link", with, cx);
            }
            Asked::Comment if !one.is_empty() => {
                self.comment(&one, None, cx);
            }
            Asked::Reply(id) if !one.is_empty() => {
                self.comment(&one, Some(id), cx);
            }
            Asked::EditComment(id) if !one.is_empty() => {
                self.run("review.editComment", json!({"id": id, "text": one}), cx);
            }
            Asked::Caption(label) => {
                // A table's stands over it, a figure's under.
                self.run("references.caption", json!({"label": label, "text": one, "position": if label == "Table" { "above" } else { "below" }}), cx);
            }
            Asked::Alt => {
                self.run("object.altText", json!({ "text": one }), cx);
            }
            Asked::Source(was) => {
                let get = |i: usize| typed.get(i).cloned().unwrap_or_default();
                if get(0).is_empty() && get(1).is_empty() {
                    return cx.notify();
                }
                let mut s = was.and_then(|i| self.session.doc.sources.get(i)).cloned().unwrap_or_default();
                (s.author, s.title, s.year, s.journal, s.volume) = (get(0), get(1), get(2), get(3), get(4));
                (s.issue, s.pages, s.publisher, s.url, s.doi) = (get(5), get(6), get(7), get(8), get(9));
                if s.tag.is_empty() {
                    s.tag = self.new_tag(&s);
                }
                if was.is_none() || s.kind.is_empty() {
                    s.kind = if !s.journal.is_empty() { "article" } else if s.publisher.is_empty() && !s.url.is_empty() { "website" } else { "book" }.into();
                }
                let source = serde_json::to_value(&s).unwrap_or_default();
                if was.is_some() {
                    self.run("references.sources", json!({ "add": source }), cx);
                } else {
                    self.run("references.citation", json!({ "source": source }), cx);
                }
            }
            Asked::Paragraph => {
                if let (Some(left), Some(right), Some(first), Some(before), Some(after)) = (at(0), at(1), at(2), at(3), at(4)) {
                    self.run("para.indents", json!({"left": left, "right": right, "firstLine": first}), cx);
                    self.run("para.spacing", json!({"before": before.max(0.), "after": after.max(0.)}), cx);
                }
            }
            Asked::Margins => {
                if let (Some(top), Some(bottom), Some(left), Some(right)) = (at(0), at(1), at(2), at(3)) {
                    let pt = |v: f64| v.max(0.) * CM as f64;
                    self.run("layout.margins", json!({"top": pt(top), "bottom": pt(bottom), "left": pt(left), "right": pt(right)}), cx);
                }
            }
            Asked::Size => {
                let was = self.size_here().unwrap_or_default();
                if let (Some(w), Some(h)) = (at(0), at(1)) {
                    let (w, h) = ((w as f32 * CM).max(4.), (h as f32 * CM).max(4.));
                    // One of the two changed takes the other with it.
                    let near = |a: f32, b: f32| (a - b).abs() < 0.2;
                    let with = match (near(w, was.0), near(h, was.1)) {
                        (true, true) => return cx.notify(),
                        (false, true) => json!({"width": w, "height": w * was.1 / was.0.max(1.)}),
                        (true, false) => json!({"width": h * was.0 / was.1.max(1.), "height": h}),
                        _ => json!({"width": w, "height": h}),
                    };
                    self.run("picture.size", with, cx);
                }
            }
            Asked::Ruby => {
                self.run("format.phonetic", json!({ "ruby": if one.is_empty() { Value::Null } else { json!(one) } }), cx);
            }
            Asked::Bookmark if !one.is_empty() => {
                // A bookmark's name has no spaces and begins with a letter.
                let mut name: String = one.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
                if !name.starts_with(char::is_alphabetic) {
                    name.insert(0, 'b');
                }
                self.run("insert.bookmark", json!({ "name": name }), cx);
            }
            Asked::Style if !one.is_empty() => {
                if self.run("styles.create", json!({"name": one, "fromSelection": true}), cx) {
                    self.run("styles.apply", json!({ "style": one }), cx);
                }
            }
            Asked::From => {
                if let Some(n) = at(0) {
                    self.run("para.setNumberingValue", json!({ "value": n.max(0.) as u64 }), cx);
                }
            }
            Asked::Tab => {
                if let Some(cm) = at(0).filter(|v| *v > 0.) {
                    self.run("para.tabs", json!({"set": [{"pos": cm * CM as f64}]}), cx);
                }
            }
            Asked::Number(way) => {
                if let Some(n) = at(0) {
                    self.run("insert.number", json!({"number": n.max(0.) as u64, "way": way}), cx);
                }
            }
            Asked::KeepWords if !one.is_empty() => self.keep_words(&one, cx),
            // Everywhere its short words stand, as Word's Mark All has it.
            Asked::Citation(kind) if !one.is_empty() => {
                self.run("references.markCitation", json!({"entry": one, "short": typed.get(1), "category": kind, "all": true}), cx);
            }
            Asked::Entry if !one.is_empty() => {
                self.run("references.markEntry", json!({ "entry": one }), cx);
            }
            what @ (Asked::FrameSize | Asked::FramePlace | Asked::FrameAir) => {
                let of = |i: usize| at(i).map(|v| v * f64::from(CM));
                self.frame_said(&what, of(0), of(1), cx);
            }
            Asked::Angle => {
                if let Some(degrees) = at(0) {
                    self.run("arrange.rotation", json!({ "degrees": degrees }), cx);
                }
            }
            Asked::Cell => {
                let (was_w, was_h) = self.cell_here();
                let moved = |v: f64, was: f32| (v as f32 * CM - was).abs() > 0.2;
                if let Some(w) = at(0).filter(|v| *v > 0. && moved(*v, was_w)) {
                    self.run("table.columnWidth", json!({ "width": w * CM as f64 }), cx);
                }
                if let Some(h) = at(1).filter(|v| *v > 0. && moved(*v, was_h.unwrap_or(0.))) {
                    self.run("table.rowHeight", json!({ "height": h * CM as f64 }), cx);
                }
            }
            Asked::CellAir => {
                if let (Some(top), Some(left), Some(bottom), Some(right)) = (at(0), at(1), at(2), at(3)) {
                    let pt = |v: f64| v.max(0.) * CM as f64;
                    self.run("table.cellMargins", json!({"top": pt(top), "left": pt(left), "bottom": pt(bottom), "right": pt(right)}), cx);
                }
            }
            Asked::TableAlt => {
                self.run("table.altText", json!({ "text": one }), cx);
            }
            Asked::Edges => {
                let (Some(header), Some(footer), Some(was)) = (at(0), at(1), self.section()) else { return cx.notify() };
                let pt = |v: f64| (v.max(0.) as f32 * CM).min(300.);
                let to = wordcraft_doc::SectionProps { header: pt(header), footer: pt(footer), ..was.clone() };
                if (to.header - was.header).abs() > 0.2 || (to.footer - was.footer).abs() > 0.2 {
                    // `act` runs it from the page's body: in a header the engine has no section.
                    self.act("layout.pageSetup", json!({ "section": to }), cx);
                }
            }
            Asked::Crop => {
                if let (Some(l), Some(top), Some(r), Some(b)) = (at(0), at(1), at(2), at(3)) {
                    let part = |v: f64| (v / 100.).clamp(0., 0.45);
                    self.run("picture.crop", json!({"left": part(l), "top": part(top), "right": part(r), "bottom": part(b)}), cx);
                }
            }
            Asked::ChartTitle => {
                self.run("chart.title", json!({ "text": if one.is_empty() { Value::Null } else { json!(one) } }), cx);
            }
            Asked::ChartData(_) => {
                let names = asking::named(&typed[0]);
                let rows: Vec<Value> = typed[1..].iter().filter_map(|t| asking::series(t)).collect();
                // Left as it was, it is not a change.
                let same = wordcraft_engine::cmd::chart::selected_chart(&self.session).is_some_and(|c| c.categories == names && c.series.len() == rows.len() && c.series.iter().zip(&rows).all(|(s, r)| r["name"] == json!(s.name) && r["values"] == json!(s.values)));
                if !rows.is_empty() && !same {
                    self.run("chart.editData", json!({"data": {"categories": names, "series": rows}}), cx);
                }
            }
            // The lines of an address are typed one after another.
            Asked::Envelope(size) => {
                let lines = |i: usize| typed.get(i).map(|t| t.split([';', '；']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
                self.post(json!({"envelope": size, "address": lines(0), "from": lines(1), "add": !self.is_bare()}), cx);
            }
            Asked::Labels(kind) => {
                let lines = one.split([';', '；']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
                self.post(json!({"labels": kind, "address": lines, "add": !self.is_bare()}), cx);
            }
            Asked::Recipient if !one.is_empty() => self.find_recipient(&one, cx),
            Asked::Person(i) => self.person_is(i, typed.clone(), cx),
            Asked::Columns => self.columns_are(&one, cx),
            Asked::Records => {
                if let (Some(a), Some(b)) = (at(0), at(1)) {
                    self.mail_span(a.max(1.) as usize, b.max(1.) as usize, cx);
                }
            }
            Asked::Compared(mail::For::Filter, is) => self.add_rule(is, &one, cx),
            Asked::Compared(mail::For::Rule(rule), is) => {
                let from = usize::from(!matches!(is, merge::Is::Blank | merge::Is::Filled));
                let get = |i: usize| typed.get(i).cloned().unwrap_or_default();
                self.run("mailings.rules", json!({"rule": rule, "field": self.mail_field, "is": is.sign(), "value": if from == 1 { get(0) } else { String::new() }, "then": get(from), "else": get(from + 1)}), cx);
            }
            Asked::Name if !one.is_empty() => {
                if let Some((pos, _)) = wordcraft_engine::cmd::objects::object_selection(&self.session) {
                    self.run_to("object.name", json!({"pos": pos, "name": one}), Some(View::Stays), cx);
                }
            }
            Asked::DocTitle => {
                self.run_to("file.properties", json!({ "title": one }), Some(View::Stays), cx);
            }
            Asked::Split => {
                let whole = |i: usize| at(i).unwrap_or(1.).clamp(1., 63.) as u64;
                // Several cells chosen are one first, as Word has it.
                let several = self.cells().is_some() && self.run("table.merge", json!({}), cx);
                if several {
                    self.session.join_next_undo();
                }
                if !self.run("table.split", json!({"columns": whole(0), "rows": whole(1)}), cx) {
                    cx.emit(WordEvent::Said(t("These cells could not be split so.").into()));
                }
            }
            Asked::Watermark if !one.is_empty() => {
                self.run("design.watermark", json!({"text": one, "font": typed.get(1), "size": at(2).filter(|v| *v > 0.)}), cx);
            }
            _ => {}
        }
        cx.notify();
    }
}

impl WordPane {
    /// The fields of a card that has as many as the thing has parts, and one
    /// more for another.
    fn numbered_fields(&self, what: &Asked) -> Option<Vec<(SharedString, String)>> {
        let named = |words: &'static str, i: usize| tf(words, &[("n", &(i + 1).to_string())]).into();
        match what {
            Asked::ChartData(rows) => {
                let c = wordcraft_engine::cmd::chart::selected_chart(&self.session)?;
                let mut all = vec![(SharedString::from(t("Categories")), c.categories.iter().map(|c| asking::quoted(c)).collect::<Vec<_>>().join(", "))];
                all.extend((0..=*rows).map(|i| (named(phrase("Series {n}"), i), c.series.get(i).map(|s| format!("{}: {}", s.name, s.values.iter().map(|v| v.map(strip::neat).unwrap_or_default()).collect::<Vec<_>>().join(", "))).unwrap_or_default())));
                Some(all)
            }
            Asked::Person(i) => Some(self.person(*i)),
            _ => None,
        }
    }

    /// How wide the caret's column is, and how tall its row where that is set.
    fn cell_here(&self) -> (f32, Option<f32>) {
        let (Some((_, row, column)), Some(t)) = (self.session.sel.focus.path.cell(), self.table_here()) else { return (0., None) };
        (t.grid.get(column).copied().unwrap_or(0.), t.rows.get(row).and_then(|r| r.props.height))
    }

    fn crop_here(&self) -> [f32; 4] {
        match wordcraft_engine::cmd::objects::object_selection(&self.session) {
            Some((_, wordcraft_doc::InlineObject::Image { crop, .. })) => *crop,
            _ => [0.; 4],
        }
    }

    /// A tag no source of the document's has: who and when.
    fn new_tag(&self, s: &wordcraft_doc::Source) -> String {
        let who: String = s.author.split([',', ';']).next().unwrap_or("").chars().filter(|c| c.is_alphanumeric()).collect();
        let base = format!("{}{}", if who.is_empty() { "Source" } else { &who }, s.year);
        let taken = |tag: &str| self.session.doc.sources.iter().any(|x| x.tag == tag);
        if !taken(&base) {
            return base;
        }
        (b'a'..=b'z').map(|c| format!("{base}{}", c as char)).find(|t| !taken(t)).unwrap_or_else(|| format!("{base}-{}", self.session.doc.sources.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::source_name;

    #[test]
    fn a_source_is_named_by_who_and_when() {
        let mut s = wordcraft_doc::Source { author: "Rivera, Alex; Chen, Mei".into(), year: "2021".into(), title: "Shared Spaces".into(), ..Default::default() };
        assert_eq!(source_name(&s), "Rivera, 2021  Shared Spaces");
        (s.author, s.year) = Default::default();
        assert_eq!(source_name(&s), "Shared Spaces");
    }
}
