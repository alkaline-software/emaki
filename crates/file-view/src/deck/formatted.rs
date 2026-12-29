//! Another app's words put on a slide with their looks: what a slide's words can
//! have of a page's (`file_core::pasted`), in the size, the face and the color of
//! where they come in, and its tables as the slide's own. A slide has no headings
//! and no quotes among its words: the first are bold and the second set in.

use deckcraft_engine::Selection;
use deckcraft_model::edit::props_at;
use deckcraft_model::text::{Action, Bullet, Hyperlink, ParaProps, Paragraph, Run, RunKind, RunProps, Strike};
use deckcraft_model::table::Cell as TableCell;
use deckcraft_model::{PhType, TextBody};
use file_core::pasted::{self, Block, Look, Mark, Side as Across, Word};

use super::*;

/// How far a level's words stand from the one before, and a bullet and a number
/// before their words, as the engine sets its own (`format.bullets`).
const LEVEL: f64 = 36.;
const BULLET: f64 = 18.;
const NUMBER: f64 = 27.;
/// How tall a table's row stands, and what is left clear between two things.
const ROW: f64 = 30.;
const GAP: f64 = 12.;

fn run_of(text: &str, look: &Look, heavy: bool) -> Run {
    let on = |on: bool| on.then_some(true);
    let props = RunProps {
        bold: on(look.bold || heavy),
        italic: on(look.italic),
        underline: look.underline.then(|| "sng".into()),
        strike: look.strike.then_some(Strike::Single),
        baseline: if look.sup { Some(0.3) } else if look.sub { Some(-0.25) } else { None },
        font: look.code.then(|| "Courier New".into()),
        link: look.link.clone().map(|url| Hyperlink { action: Action::Url { url }, tooltip: String::new(), highlight_click: false }),
        ..Default::default()
    };
    Run::with(text, props)
}

fn runs(words: &[Word], heavy: bool) -> Vec<Run> {
    words
        .iter()
        .filter_map(|w| match w {
            Word::Text(t, look) => Some(run_of(t, look, heavy)),
            Word::Break => Some(Run { kind: RunKind::Break, ..Run::new("") }),
            Word::Formula(tex, _) => Some(run_of(tex, &Look::default(), heavy)),
            // One at an address is nowhere on a slide, which shows with no network.
            Word::Picture { words, link, .. } => (!words.is_empty()).then(|| run_of(words, &Look { link: link.clone(), ..Default::default() }, heavy)),
        })
        .collect()
}

/// The paragraphs of blocks. `listed` is where they come into a place whose
/// paragraphs have bullets of the layout's, which a list then takes.
fn paragraphs(all: &[Block], listed: bool, by: u8, out: &mut Vec<Paragraph>) {
    let set = |level: u8, bullet: Option<Bullet>, wide: f64| -> ParaProps {
        match bullet {
            Some(Bullet::Char { .. }) if listed => ParaProps::default(),
            Some(Bullet::AutoNum { .. }) if listed => ParaProps { bullet, ..Default::default() },
            Some(_) => ParaProps { bullet, margin_left: Some(wide + LEVEL * level as f64), indent: Some(-wide), ..Default::default() },
            None if level > 0 => ParaProps { margin_left: Some(LEVEL * level as f64), indent: Some(0.), bullet: Some(Bullet::None), ..Default::default() },
            None => ParaProps::default(),
        }
    };
    // Where each level's numbers have come to: a list that goes on in the slide's
    // own count says nothing of where it is.
    let mut last: Vec<(usize, u64)> = Vec::new();
    for block in all {
        let plain = |level: u8, runs: Vec<Run>| Paragraph { level, props: set(level, None, 0.), runs, ..Default::default() };
        match block {
            Block::Heading(_, words) => out.push(plain(by, runs(words, true))),
            Block::Para(words) => out.push(plain(by, runs(words, false))),
            Block::Item(depth, mark, words) => {
                let level = (by as usize + depth).min(8) as u8;
                last.retain(|(d, _)| d <= depth);
                let (bullet, wide) = match mark {
                    Mark::Number(n) => {
                        let begun = last.iter().find(|(d, _)| d == depth).map(|(_, first)| *first);
                        let first = begun.unwrap_or(*n);
                        if begun.is_none() {
                            last.push((*depth, *n));
                        }
                        (Bullet::AutoNum { scheme: "arabicPeriod".into(), start_at: first.clamp(1, 32767) as u32 }, NUMBER)
                    }
                    Mark::Bullet => (Bullet::Char { char: "•".into() }, BULLET),
                    Mark::Task(done) => (Bullet::Char { char: if *done { "■" } else { "□" }.into() }, BULLET),
                };
                let props = match mark {
                    // The layout's own bullet says nothing of a task. A box, filled or
                    // not, is among those a slide's bullets are offered in.
                    Mark::Task(_) => ParaProps { bullet: Some(bullet), bullet_font: Some("Arial".into()), ..if listed { ParaProps::default() } else { set(level, Some(Bullet::None), wide) } },
                    _ => set(level, Some(bullet), wide),
                };
                out.push(Paragraph { level, props, runs: runs(words, false), ..Default::default() });
            }
            Block::Under(depth, inner) => paragraphs(std::slice::from_ref(inner), false, (by as usize + depth + 1).min(8) as u8, out),
            Block::Quote(inner) => paragraphs(inner, false, (by + 1).min(8), out),
            Block::Code { text, .. } => out.extend(text.split('\n').map(|l| plain(by, vec![run_of(l, &Look { code: true, ..Default::default() }, false)]))),
            // Among words its cells are tabs apart.
            Block::Table(rows, _) => out.extend(rows.iter().map(|row| {
                let mut all = Vec::new();
                for (n, cell) in row.iter().enumerate() {
                    if n > 0 {
                        all.push(Run::new("\t"));
                    }
                    all.extend(runs(cell, false));
                }
                plain(by, all)
            })),
            Block::Rule => {}
        }
    }
}

/// Words put in where the caret is: they have its size, its face and its color,
/// and what is in the first paragraph decides how that one stands where there
/// was nothing yet.
fn put_words(s: &mut Session, all: &[Block]) -> bool {
    let Some((shape, cell, at, base, empty, listed)) = s.active().and_then(|st| {
        let t = st.selection.text.as_ref()?;
        let shape = st.shape(t.shape)?;
        let body = match (t.cell, &shape.kind) {
            (Some((r, c)), ShapeKind::Table(table)) => &table.cell(r, c)?.text,
            _ => shape.text.as_ref()?,
        };
        let from = t.caret.min(t.anchor);
        let empty = body.paragraphs.get(from.0).is_none_or(Paragraph::is_empty) || from.1 == 0 && t.caret != t.anchor;
        Some((t.shape, t.cell, from, props_at(body, from), empty, matches!(shape.ph_type(), Some(PhType::Body | PhType::Obj))))
    }) else {
        return false;
    };
    let mut paras = Vec::new();
    paragraphs(all, listed && cell.is_none(), 0, &mut paras);
    if paras.is_empty() {
        return false;
    }
    let own = RunProps { bold: None, italic: None, underline: None, strike: None, baseline: None, link: None, ..base };
    for run in paras.iter_mut().flat_map(|p| &mut p.runs) {
        run.props.inherit(&own);
    }
    let first = (paras[0].level, paras[0].props.clone());
    let was = std::mem::take(&mut s.clipboard);
    s.clipboard.text = Some(TextBody { paragraphs: paras, ..Default::default() });
    let done = s.execute("edit.paste", &json!({})).is_ok();
    s.clipboard = was;
    if done && empty && first != (0, ParaProps::default()) {
        let _ = s.edit(|deck, sel| {
            let shape = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, shape));
            if let Some(p) = shape.filter(|_| cell.is_none()).and_then(|s| s.text.as_mut()).and_then(|b| b.paragraphs.get_mut(at.0)) {
                (p.level, p.props) = first;
            }
            Ok(())
        });
    }
    done
}

/// A table of the slide's own, with these in its cells, in the slide's middle or
/// where it is said to be.
fn put_table(s: &mut Session, rows: &[Vec<Vec<Word>>], sides: &[Across], at: Option<[f64; 4]>) -> bool {
    let (n, wide) = (rows.len(), rows.iter().map(Vec::len).max().unwrap_or(0));
    let Some(id) = s.execute("insert.table", &at.map_or_else(|| json!({"rows": n, "cols": wide}), |at| json!({"rows": n, "cols": wide, "rect": at}))).ok().and_then(|v| v["id"].as_u64()) else { return false };
    s.edit(|deck, sel: &mut Selection| {
        let shape = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, ShapeId(id as u32)));
        if let Some(ShapeKind::Table(t)) = shape.map(|s| &mut s.kind) {
            for (row, words) in t.rows.iter_mut().zip(rows) {
                for (c, (cell, words)) in row.cells.iter_mut().zip(words).enumerate() {
                    let align = match sides.get(c) {
                        Some(Across::Center) => Some(deckcraft_model::text::Align::Center),
                        Some(Across::End) => Some(deckcraft_model::text::Align::Right),
                        _ => None,
                    };
                    let one = Paragraph { props: ParaProps { align, ..Default::default() }, runs: runs(words, false), ..Default::default() };
                    *cell = TableCell { text: TextBody { paragraphs: vec![one], ..cell.text.clone() }, ..cell.clone() };
                }
            }
        }
        Ok(())
    })
    .is_ok()
}

/// All of it on the slide showing: into the words being written, or as what a
/// slide has it as, a table one and the words round it a box, in the layout's
/// empty place where there is one.
fn put(s: &mut Session, all: &[Block]) -> bool {
    if s.active().is_some_and(|st| st.selection.text.is_some()) {
        return put_words(s, all);
    }
    let (tables, words): (Vec<Block>, Vec<Block>) = all.iter().cloned().partition(|b| matches!(b, Block::Table(..)));
    let mut done = false;
    if !words.is_empty() {
        let Some(st) = s.active() else { return false };
        let size = st.doc.slide_size;
        let place = free_place(st, &[PhType::Obj, PhType::Body]).filter(|_| words.len() > 1).map(|s| s.id);
        let into = match place {
            Some(id) => s.execute("text.edit", &json!({"id": id.0})).is_ok(),
            None => s.execute("insert.textBox", &json!({"rect": [size.width * 0.2, size.height * if words.len() > 5 || !tables.is_empty() { 0.1 } else { 0.3 }, size.width * 0.6, 40.], "text": ""})).is_ok(),
        };
        done |= into && put_words(s, &words);
    }
    // Each table under what came before it, while the slide has room there.
    let mut under = s.active().and_then(|st| {
        let shape = st.shape(st.selection.text.as_ref()?.shape)?;
        let at = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape);
        Some(([at.x, at.y + at.h + GAP, at.w], st.doc.slide_size.height))
    });
    for t in &tables {
        if let Block::Table(rows, sides) = t {
            let tall = rows.len() as f64 * ROW;
            let at = under.filter(|([_, y, _], foot)| y + tall <= *foot).map(|([x, y, w], _)| [x, y, w, tall]);
            done |= put_table(s, rows, sides, at);
            under = at.and_then(|[x, y, w, h]| Some(([x, y + h + GAP, w], under?.1)));
        }
    }
    done
}

impl DeckPane {
    /// Another app's words put in with their looks. False where they have none
    /// that are better than the words alone.
    pub(super) fn paste_looks(&mut self, words: &str, cx: &mut Context<Self>) -> bool {
        let Some(html) = crate::looks::taken(Some(words)).or_else(|| crate::looks::taken(Some(&words.replace('\n', "\r\n")))).and_then(|r| r.into_html()) else { return false };
        let Some(all) = pasted::formatted(&html, words) else { return false };
        let done = self.as_one("Paste", |s| put(s, &all), cx);
        if done {
            self.caret_in_view();
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn slide(layout: &str) -> Session {
        let mut s = Session::with_new();
        s.execute("slide.new", &json!({ "layout": layout })).unwrap();
        s
    }

    const PAGE: &str = "<h2>Head</h2><p>One <b>two</b> <a href=\"https://a.b/\">three</a></p><ul><li>a<ol><li>b</li><li>c</li></ol></li></ul>";

    #[test]
    fn a_pages_words_are_a_box_on_a_slide() {
        let mut s = slide("blank");
        assert!(put(&mut s, &pasted::read(PAGE)));
        let st = s.active().unwrap();
        let body = st.shapes()[0].text.clone().unwrap();
        assert_eq!(body.paragraphs.iter().map(|p| (p.level, p.text())).collect::<Vec<_>>(), [(0, "Head".into()), (0, "One two three".into()), (0, "a".into()), (1, "b".into()), (1, "c".into())]);
        assert_eq!(body.paragraphs[0].runs[0].props.bold, Some(true));
        let one = &body.paragraphs[1].runs;
        assert!(one[0].props.bold.is_none() && one[1].props.bold == Some(true));
        assert!(matches!(one.last().unwrap().props.link.as_ref().unwrap().action, Action::Url { .. }));
        assert!(matches!(body.paragraphs[2].props.bullet, Some(Bullet::Char { .. })) && matches!(body.paragraphs[4].props.bullet, Some(Bullet::AutoNum { .. })));
    }

    #[test]
    fn a_list_takes_the_layouts_own_bullets() {
        let mut s = slide("titleAndContent");
        assert!(put(&mut s, &pasted::read("<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>")));
        let st = s.active().unwrap();
        let body = st.shapes().iter().find(|x| matches!(x.ph_type(), Some(PhType::Obj | PhType::Body))).and_then(|x| x.text.clone()).unwrap();
        assert_eq!(body.paragraphs.iter().map(|p| (p.level, p.text(), p.props.bullet.is_none())).collect::<Vec<_>>(), [(0, "a".into(), true), (1, "b".into(), true), (0, "c".into(), true)]);
    }

    #[test]
    fn a_table_stands_under_the_words_it_came_with() {
        let mut s = slide("blank");
        assert!(put(&mut s, &pasted::read("<p>Two <b>rows</b></p><table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>")));
        let st = s.active().unwrap();
        let at = |n: usize| deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, &st.shapes()[n]);
        assert!(at(1).y >= at(0).y + at(0).h && at(1).y + at(1).h <= st.doc.slide_size.height);
    }

    #[test]
    fn a_table_is_the_slides_own() {
        let mut s = slide("blank");
        assert!(put(&mut s, &pasted::read("<table><tr><th>A</th><th>B</th></tr><tr><td><b>1</b></td><td align=right>2</td></tr></table>")));
        let st = s.active().unwrap();
        let ShapeKind::Table(t) = &st.shapes()[0].kind else { panic!() };
        assert_eq!((t.n_rows(), t.n_cols(), t.cell(1, 1).unwrap().text.text()), (2, 2, "2".into()));
        assert_eq!(t.cell(1, 0).unwrap().text.paragraphs[0].runs[0].props.bold, Some(true));
    }
}
