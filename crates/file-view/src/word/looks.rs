//! Word's own table styles, all of them: the plain five, and the seven kinds of grid and of list,
//! each in the text's color and in the theme's six. A document has in it only those it uses, so
//! they are made here, by how each kind is built, in the document's own theme, and one is put in
//! the document as it is chosen. Each is offered as a small table it has been put on.

use wordcraft_doc::props::{Border, BorderStyle, Borders, CharProps, LineSpacing, ParaProps, Rgb, TextColor};
use wordcraft_doc::styles::{Style, StyleKind, TableStyleParts};
use wordcraft_doc::{Block, Document, Paragraph, Table};
use wordcraft_engine::{p, CmdError, CmdResult, Session};

use super::*;
use crate::office_ui::{Card, Cell as PickCell, Cells, Face as Look};

fn line(width: f32, color: Rgb) -> Option<Border> {
    Some(Border { style: BorderStyle::Single, width, color: Some(color), space: 0. })
}

fn twofold(color: Rgb) -> Option<Border> {
    Some(Border { style: BorderStyle::Double, width: 0.5, color: Some(color), space: 0. })
}

/// So much of a color on white, and so much of it with black.
fn tint(c: Rgb, by: u16) -> Rgb {
    let of = |v: u8| ((u16::from(v) * by + 255 * (255 - by) + 127) / 255) as u8;
    Rgb(of(c.0), of(c.1), of(c.2))
}

fn shade(c: Rgb, by: u16) -> Rgb {
    let of = |v: u8| ((u16::from(v) * by + 127) / 255) as u8;
    Rgb(of(c.0), of(c.1), of(c.2))
}

fn bold() -> CharProps {
    CharProps { bold: Some(true), ..Default::default() }
}

fn bold_in(c: Rgb) -> CharProps {
    CharProps { bold: Some(true), color: Some(TextColor::Rgb(c)), ..Default::default() }
}

/// A style by its id's name, its parts, and the color of its words.
fn style(id: String, name: String, priority: u32, ink: Option<Rgb>, mut parts: TableStyleParts) -> Style {
    parts.band_size = (parts.band_fill.is_some() || parts.band_borders.is_some()).then_some(1);
    // The line over the last row is kept by itself, as one is read.
    if let Some(top) = parts.total_borders.as_mut().and_then(|b| b.top.take()) {
        parts.total_border_top = Some(top);
        parts.total_borders = parts.total_borders.filter(|b| *b != Borders::default());
    }
    Style {
        id,
        name,
        kind: StyleKind::Table,
        based_on: Some("TableNormal".into()),
        para: ParaProps { space_after: Some(0.), line_spacing: Some(LineSpacing::Multiple(1.)), ..Default::default() },
        chr: CharProps { color: ink.map(TextColor::Rgb), ..Default::default() },
        priority: Some(priority),
        builtin: true,
        table: Some(parts),
        ..Default::default()
    }
}

/// Every one of them, in the colors of a theme: its text's color, its ground's and its six accents.
pub(super) fn all(theme: &[Rgb]) -> Vec<Style> {
    let of = |at: usize, or: Rgb| theme.get(at).copied().unwrap_or(or);
    let (text, white) = (of(0, Rgb::BLACK), of(1, Rgb::WHITE));
    let gray = |by: u16| shade(white, by);
    let mut out = Vec::new();
    let cap = |chr: CharProps| CharProps { caps: Some(true), ..chr };
    // The plain five.
    let pale = line(0.5, gray(0xBF));
    let mid = line(0.5, tint(text, 0x80));
    let plain: [TableStyleParts; 5] = [
        TableStyleParts { borders: pale.map(Borders::all), header_chr: bold(), total_chr: bold(), total_borders: Some(Borders { top: twofold(gray(0xBF)), ..Default::default() }), first_col_chr: bold(), last_col_chr: bold(), band_fill: Some(gray(0xF2)), col_band_fill: Some(gray(0xF2)), ..Default::default() },
        TableStyleParts {
            borders: Some(Borders { top: mid, bottom: mid, ..Default::default() }),
            header_chr: bold(),
            header_borders: Some(Borders { bottom: mid, ..Default::default() }),
            total_chr: bold(),
            total_borders: Some(Borders { top: mid, ..Default::default() }),
            first_col_chr: bold(),
            last_col_chr: bold(),
            band_borders: Some(Borders { top: mid, bottom: mid, ..Default::default() }),
            col_band_borders: Some(Borders { left: mid, right: mid, ..Default::default() }),
            ..Default::default()
        },
        TableStyleParts { header_chr: cap(bold()), header_borders: Some(Borders { bottom: mid, ..Default::default() }), total_chr: cap(bold()), first_col_chr: cap(bold()), first_col_borders: Some(Borders { right: mid, ..Default::default() }), last_col_chr: cap(bold()), band_fill: Some(gray(0xF2)), col_band_fill: Some(gray(0xF2)), ..Default::default() },
        TableStyleParts { header_chr: bold(), total_chr: bold(), first_col_chr: bold(), last_col_chr: bold(), band_fill: Some(gray(0xF2)), col_band_fill: Some(gray(0xF2)), ..Default::default() },
        TableStyleParts {
            header_chr: CharProps { italic: Some(true), ..Default::default() },
            header_borders: Some(Borders { bottom: mid, ..Default::default() }),
            total_chr: CharProps { italic: Some(true), ..Default::default() },
            total_borders: Some(Borders { top: mid, ..Default::default() }),
            first_col_chr: CharProps { italic: Some(true), ..Default::default() },
            first_col_borders: Some(Borders { right: mid, ..Default::default() }),
            last_col_chr: CharProps { italic: Some(true), ..Default::default() },
            last_col_borders: Some(Borders { left: mid, ..Default::default() }),
            band_fill: Some(gray(0xF2)),
            col_band_fill: Some(gray(0xF2)),
            ..Default::default()
        },
    ];
    out.extend(plain.into_iter().enumerate().map(|(i, parts)| style(format!("PlainTable{}", i + 1), format!("Plain Table {}", i + 1), 41 + i as u32, None, parts)));
    for kind in ["Grid", "List"] {
        for n in 1..=7u32 {
            for accent in 0..=6usize {
                let c = if accent == 0 { text } else { of(3 + accent, Rgb(0x44, 0x72, 0xC4)) };
                // The text's own color is drawn paler where an accent has its light tints.
                let (light, soft, wash) = (tint(c, 0x99), tint(c, 0x66), tint(c, 0x33));
                let (l, s, full) = (line(0.5, light), line(0.5, soft), line(0.5, c));
                let edge = |top, bottom| Some(Borders { top, bottom, ..Default::default() });
                let strong = TableStyleParts { header_chr: bold(), total_chr: bold(), first_col_chr: bold(), last_col_chr: bold(), band_fill: Some(wash), col_band_fill: Some(wash), ..Default::default() };
                let mut ink = None;
                let parts = match (kind, n) {
                    ("Grid", 1) => TableStyleParts { borders: s.map(Borders::all), header_borders: edge(None, line(1.5, light)), total_borders: edge(twofold(light), None), band_fill: None, col_band_fill: None, ..strong },
                    ("Grid", 2) => TableStyleParts { borders: Some(Borders { left: None, right: None, ..l.map(Borders::all).unwrap_or_default() }), header_borders: edge(None, line(1.5, light)), header_fill: Some(white), total_borders: edge(twofold(light), None), total_fill: Some(white), ..strong },
                    ("Grid", 3 | 7) => {
                        if n == 7 {
                            ink = Some(if accent == 0 { text } else { shade(c, 0xBF) });
                        }
                        let slant = CharProps { italic: Some(true), bold: Some(false), ..Default::default() };
                        TableStyleParts { borders: l.map(Borders::all), header_fill: Some(white), header_borders: edge(None, l), total_fill: Some(white), total_borders: edge(l, None), first_col_chr: slant.clone(), first_col_fill: Some(white), last_col_chr: slant, last_col_fill: Some(white), ..strong }
                    }
                    ("Grid", 4) => TableStyleParts { borders: l.map(Borders::all), header_fill: Some(c), header_chr: bold_in(white), header_borders: full.map(Borders::all), total_borders: edge(twofold(c), None), ..strong },
                    ("Grid", 5) => {
                        let w = line(0.5, white);
                        TableStyleParts { borders: w.map(Borders::all), fill: Some(wash), header_fill: Some(c), header_chr: bold_in(white), total_fill: Some(c), total_chr: bold_in(white), first_col_fill: Some(c), first_col_chr: bold_in(white), last_col_fill: Some(c), last_col_chr: bold_in(white), band_fill: Some(soft), col_band_fill: Some(soft), ..Default::default() }
                    }
                    ("Grid", _) => {
                        ink = Some(if accent == 0 { text } else { shade(c, 0xBF) });
                        TableStyleParts { borders: l.map(Borders::all), header_borders: edge(None, line(1.5, light)), total_borders: edge(twofold(light), None), ..strong }
                    }
                    (_, 1) => TableStyleParts { header_borders: edge(None, l), total_borders: edge(l, None), ..strong },
                    (_, 2) => TableStyleParts { borders: Some(Borders { left: None, right: None, inside_v: None, ..l.map(Borders::all).unwrap_or_default() }), ..strong },
                    (_, 3) => TableStyleParts {
                        borders: full.map(Borders::box_),
                        header_fill: Some(c),
                        header_chr: bold_in(white),
                        total_borders: edge(twofold(c), None),
                        band_fill: None,
                        col_band_fill: None,
                        band_borders: edge(full, full),
                        col_band_borders: Some(Borders { left: full, right: full, ..Default::default() }),
                        ..strong
                    },
                    (_, 4) => TableStyleParts { borders: Some(Borders { inside_v: None, ..l.map(Borders::all).unwrap_or_default() }), header_fill: Some(c), header_chr: bold_in(white), total_borders: edge(twofold(light), None), ..strong },
                    (_, 5) => {
                        ink = Some(white);
                        let w = line(0.5, white);
                        let v = Borders { left: w, right: w, ..Default::default() };
                        TableStyleParts { borders: line(3., c).map(Borders::box_), fill: Some(c), header_borders: edge(None, line(2.25, white)), total_borders: edge(w, None), first_col_borders: Some(Borders { right: w, ..Default::default() }), last_col_borders: Some(Borders { left: w, ..Default::default() }), band_fill: None, col_band_fill: None, band_borders: edge(w, w), col_band_borders: Some(v), ..strong }
                    }
                    (_, 6) => {
                        ink = Some(if accent == 0 { text } else { shade(c, 0xBF) });
                        TableStyleParts { borders: Some(Borders { top: full, bottom: full, ..Default::default() }), header_borders: edge(None, full), total_borders: edge(twofold(c), None), ..strong }
                    }
                    _ => {
                        ink = Some(if accent == 0 { text } else { shade(c, 0xBF) });
                        let slant = CharProps { italic: Some(true), ..Default::default() };
                        TableStyleParts { header_chr: slant.clone(), header_borders: edge(None, full), total_chr: slant.clone(), total_borders: edge(full, None), first_col_chr: slant.clone(), first_col_borders: Some(Borders { right: full, ..Default::default() }), last_col_chr: slant, last_col_borders: Some(Borders { left: full, ..Default::default() }), ..strong }
                    }
                };
                let more = match n { 1 => " Light", 5 => " Dark", 6 | 7 => " Colorful", _ => "" };
                let (of_id, of_name) = if accent == 0 { (String::new(), String::new()) } else { (format!("-Accent{accent}"), format!(" Accent {accent}")) };
                out.push(style(format!("{kind}Table{n}{}{of_id}", more.trim()), format!("{kind} Table {n}{more}{of_name}"), 45 + n, ink, parts));
            }
        }
    }
    out
}

/// A table's style, put in the document first where it is one of Word's that is not there.
pub(super) fn set_style(s: &mut Session, v: &Value) -> CmdResult {
    let id = p::req_str(v, "style")?;
    // The engine begins a document with some of its own by Word's names: they give way to Word's.
    let its = s.doc.styles.get(id).filter(|st| wordcraft_doc::styles::StyleSheet::builtin().get(id) != Some(*st)).is_some();
    if !its {
        match all(&s.doc.settings.theme_colors).into_iter().find(|st| st.id == id) {
            Some(ready) => s.doc.styles.upsert(ready),
            None if wordcraft_engine::cmd::table_style::table_style_id(s, id).is_none() => return Err(CmdError::Params(format!("no table style `{id}`"))),
            None => {}
        }
    }
    let spec = wordcraft_engine::cmd::registry();
    let run = spec.get("table.style").map(|spec| spec.run).ok_or_else(|| CmdError::Unknown("table.style".into()))?;
    run(s, v)
}

/// The engine's own few by the name of a color are not among Word's: they are offered in a
/// document that has a table in one of them.
fn of_the_engine(id: &str) -> bool {
    ["GridTable4Accent", "ListTable3Accent"].iter().any(|of| id.starts_with(of))
}

/// Five by five cells in a style, as wide as `wide`.
fn sample(doc: &Document, style: &Style, look: &wordcraft_doc::props::TableLook) -> Document {
    let mut out = Document::new();
    (out.styles, out.settings) = (doc.styles.clone(), doc.settings.clone());
    out.settings.page_color = None;
    out.styles.upsert(style.clone());
    let s = &mut out.last_section;
    (s.page_w, s.page_h) = (190., 400.);
    (s.margin_left, s.margin_right, s.margin_top, s.margin_bottom, s.header, s.footer) = (9., 9., 8., 0., 0., 0.);
    let mut t = Table::new(5, 5, 172.);
    (t.props.style, t.props.look, t.props.borders) = (Some(style.id.clone()), look.clone(), None);
    for row in &mut t.rows {
        row.props.height = Some(18.);
        row.props.height_rule = wordcraft_doc::props::HeightRule::Exact;
        for cell in &mut row.cells {
            let mut p = Paragraph::with_text("———", CharProps { size: Some(8.), ..Default::default() });
            p.props.align = Some(wordcraft_doc::props::Align::Center);
            cell.blocks = vec![wordcraft_doc::para_block(p)];
        }
    }
    out.body = vec![Arc::new(Block::Table(t)), wordcraft_doc::para_block(Paragraph::new())];
    out
}

impl WordPane {
    /// The styles as small tables: those the document has, then Word's own, with the options of
    /// the table the caret is in on every one.
    pub(super) fn drop_table_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.table_here().and_then(|t| t.props.style.clone());
        let look = self.table_here().map(|t| t.props.look.clone()).unwrap_or_default();
        let ready = all(&self.session.doc.settings.theme_colors);
        let its: Vec<Style> = self.session.doc.styles.styles.iter().filter(|s| s.kind == StyleKind::Table && !s.hidden && (!of_the_engine(&s.id) || now.as_ref() == Some(&s.id)) && !ready.iter().any(|r| r.id == s.id)).cloned().collect();
        // Word's that the document has already are as it has them.
        let begun = wordcraft_doc::styles::StyleSheet::builtin();
        let ready = ready.into_iter().map(|r| self.session.doc.styles.get(&r.id).filter(|s| begun.get(&r.id) != Some(*s)).cloned().unwrap_or(r)).collect::<Vec<_>>();
        let looks = serde_json::to_string(&look).unwrap_or_default();
        let all: Vec<(String, Style)> = its.into_iter().chain(ready).map(|st| (format!("table-{}-{looks}-{:x}", st.id, of_style(&st)), st)).collect();
        let ground = Document { styles: self.session.doc.styles.clone(), settings: self.session.doc.settings.clone(), ..Document::new() };
        self.littles(all.iter().map(|(key, _)| key.clone()).collect(), (76., 40.), window, |ix| Some(sample(&ground, &all[ix].1, &look)));
        let cells = all.iter().map(|(key, st)| PickCell { key: st.id.clone().into(), words: st.name.clone().into(), face: Look::Picture(self.little_there(key)) }).collect();
        self.drop("word-table-style", Card::Cells(Cells { cells, across: side_by_side(7, 84., window), size: (84., 48.), named: false, chosen: now.map(Into::into), more: Vec::new() }), window, cx);
    }
}

/// What a style is, for its picture to be another when it is.
fn of_style(style: &Style) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(style).unwrap_or_default().hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::super::own;
    use serde_json::json;

    /// How long the card's pictures take, all of them: `--nocapture`.
    #[test]
    fn the_small_tables_are_drawn() {
        let doc = wordcraft_doc::Document::new();
        let since = std::time::Instant::now();
        let all = super::all(&doc.settings.theme_colors);
        let look = wordcraft_doc::props::TableLook { header_row: true, first_column: true, banded_rows: true, ..Default::default() };
        for (i, st) in all.iter().enumerate() {
            let shot = super::little::pixels(&super::sample(&doc, st, &look), (76., 40.), 2.).expect("drawn");
            if i % 12 == 0 {
                crate::office_faces::leave(&format!("style {}", st.id), "png", &shot.to_png());
            }
        }
        println!("{} tables in {:?}", all.len(), since.elapsed());
    }

    /// Every one of Word's is put on a table, is in the file by Word's own name for it, and is read as it was put.
    #[test]
    fn every_table_style_is_in_the_file() {
        let doc = wordcraft_doc::Document::new();
        let all = super::all(&doc.settings.theme_colors);
        assert_eq!(all.len(), 5 + 2 * 7 * 7);
        assert!(all.iter().any(|s| (s.id.as_str(), s.name.as_str()) == ("GridTable5Dark-Accent2", "Grid Table 5 Dark Accent 2")));
        let mut s = own::session(doc);
        for st in &all {
            s.run("caret.docEnd", &json!({})).unwrap();
            s.run("insert.table", &json!({"rows": 3, "cols": 3})).unwrap();
            s.run("table.style", &json!({"style": st.id})).unwrap();
        }
        let bytes = wordcraft_docx::write(&s.doc).unwrap();
        crate::office_faces::leave("table styles", "docx", &bytes);
        let read = wordcraft_docx::read(&bytes).unwrap();
        for st in &all {
            let now = read.styles.get(&st.id).unwrap_or_else(|| panic!("{}", st.id));
            assert!(now.table == st.table && now.name == st.name && now.chr == st.chr, "{}", st.id);
        }
        assert_eq!(read.body.iter().filter(|b| b.as_table().is_some_and(|t| t.props.style.is_some())).count(), all.len());
    }
}
