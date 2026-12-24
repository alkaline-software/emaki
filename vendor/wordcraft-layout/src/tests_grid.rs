//! Document grid (`w:docGrid`): line pitch and character pitch (#391). Assertions are relations
//! to the pitch, never font metrics (fonts differ between machines; CJK glyphs may be missing).

use super::*;
use wordcraft_doc::props::LineSpacing;
use wordcraft_doc::section::{DocGrid, DocGridType};

fn lay(doc: &Document) -> DocLayout {
    layout(doc, &mut LayoutCache::new(), &LayoutOptions::default())
}

fn with_grid(text: &str, kind: DocGridType, char_space: i32) -> Document {
    let mut d = Document::from_text(text);
    for b in d.body.iter_mut() {
        if let Block::Para(p) = std::sync::Arc::make_mut(b) {
            p.props.space_before = Some(0.0);
            p.props.space_after = Some(0.0);
            p.props.line_spacing = Some(LineSpacing::Multiple(1.0));
        }
    }
    d.last_section.doc_grid = Some(DocGrid { kind, line_pitch: 18.0, char_space });
    d
}

/// (first-page lines, every line height) of a layout.
fn lines(l: &DocLayout) -> (usize, Vec<f32>) {
    let mut first = 0;
    let mut hs = Vec::new();
    for (pi, p) in l.pages.iter().enumerate() {
        for it in &p.items {
            if let Placed::Lines { para, l0, l1, .. } = it {
                if pi == 0 {
                    first += l1 - l0;
                }
                hs.extend(para.lines[*l0..*l1].iter().map(|line| line.height));
            }
        }
    }
    (first, hs)
}

#[test]
fn line_grid_snaps_line_heights_and_fixes_lines_per_page() {
    let text = vec!["Grid line"; 80].join("\n");
    let d = with_grid(&text, DocGridType::Lines, 0);
    let (first, hs) = lines(&lay(&d));
    for h in &hs {
        let cells = h / 18.0;
        assert!((cells - cells.round()).abs() < 1e-3 && cells >= 1.0, "line height {h} is not a multiple of the pitch");
    }
    // Text at the default size fits one pitch: 648 pt of text height holds 36 lines.
    let h = hs[0];
    assert_eq!(first, (648.0 / h + 1e-3).floor() as usize, "heights {h}");
    // Turning the paragraphs' snapToGrid off leaves their natural line heights.
    let mut off = d.clone();
    for b in off.body.iter_mut() {
        if let Block::Para(p) = std::sync::Arc::make_mut(b) {
            p.props.snap_to_grid = Some(false);
        }
    }
    let plain = with_grid(&text, DocGridType::Default, 0);
    assert_eq!(lines(&lay(&off)).1[0], lines(&lay(&plain)).1[0]);
}

#[test]
fn character_grid_places_east_asian_text_on_the_pitch() {
    let text = "日本語の文書abc";
    // The default font size plus 2.5 pt: a pitch unlike any font's advance.
    let lines = wordcraft_doc::SectionProps { doc_grid: Some(DocGrid { kind: DocGridType::Lines, ..Default::default() }), ..Default::default() };
    let size = para::Grid::of(&Document::from_text(""), &lines).font_size;
    let cs = DocGrid::char_space_for(size + 2.5, size);
    let d = with_grid(text, DocGridType::LinesAndChars, cs);
    let pitch = d.last_section.grid_char_pitch(size).unwrap();
    assert!((pitch - (size + 2.5)).abs() < 0.01);
    let l = lay(&d);
    let plain = lay(&with_grid(text, DocGridType::Lines, cs));
    // What the grid adds to a character, on Letter exactly. (Studio addition: upstream put the East Asian ones in cells, where Word adds the same to every character.)
    let more = pitch - size;
    let first =
        |l: &DocLayout| l.pages[0].items.iter().find_map(|it| if let Placed::Lines { para, .. } = it { Some(para.clone()) } else { None }).unwrap();
    let (g, p) = (first(&l), first(&plain));
    let line = &g.lines[0];
    for (k, c) in g.clusters.iter().enumerate() {
        assert!((c.adv - p.clusters[k].adv - more).abs() < 0.01, "cluster {k}: {} and {}", c.adv, p.clusters[k].adv);
    }
    assert!(line.xs.windows(2).all(|w| w[1] > w[0]));
}

/// A mark that closes a clause stands past the end of its line where its word fits: an East Asian
/// one where the lines are set to both margins, and none where the paragraph says no. (Studio addition.)
#[test]
fn closing_marks_hang_past_the_end() {
    let ends = |text: &str, kind: DocGridType, hang: Option<bool>| {
        let mut d = with_grid(text, kind, 0);
        // As wide as the words without the mark.
        let l = lay(&d);
        let Some(Placed::Lines { para, .. }) = l.pages[0].items.first() else { panic!() };
        let line = &para.lines[0];
        let last = para.clusters.len() - 1;
        let room = line.xs[last] + 0.5;
        d.last_section.margin_right = d.last_section.page_w - d.last_section.margin_left - room;
        if let Some(Block::Para(p)) = d.body.get_mut(0).map(std::sync::Arc::make_mut) {
            p.props.overflow_punct = hang;
            p.props.align = Some(wordcraft_doc::props::Align::Justify);
        }
        lines(&lay(&d)).1.len()
    };
    assert_eq!(ends("a fileofroads.", DocGridType::Lines, None), 1);
    assert_eq!(ends("a fileofroads.", DocGridType::Lines, Some(false)), 2);
    assert_eq!(ends("a fileofroads.", DocGridType::Default, None), 1);
    assert_eq!(ends("\u{4E00}\u{4E8C}\u{4E09}\u{56DB}\u{3002}", DocGridType::Default, None), 1);
}
