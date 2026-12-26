//! Equations drawn small, for the cards a structure or a ready-made
//! equation is chosen from: the engine sets each on a page of its own, and
//! only its ink is kept, in the window's ink.

use wordcraft_doc::math::{to_linear, Arg, Math};
use wordcraft_doc::props::{Align, CharProps, LineSpacing};
use wordcraft_doc::{Block, InlineObject, Paragraph};
use wordcraft_engine::math_gallery::{BUILT_INS, STRUCTURES, SYMBOL_SETS};

use super::*;
use crate::office_ui::{Card, Cell as PickCell, Cells, Face as CellFace};

/// An equation in a box of `size` points, `scale` pixels a point.
fn drawn(nodes: &Arg, size: (f32, f32), pt: f32, scale: f32, ink: Hsla) -> Option<Arc<RenderImage>> {
    let (w, h) = size;
    let props = CharProps { size: Some(pt), ..Default::default() };
    let mut p = Paragraph::with_text("", props.clone());
    (p.props.align, p.props.space_before, p.props.space_after, p.props.line_spacing) = (Some(Align::Center), Some(0.), Some(0.), Some(LineSpacing::Multiple(1.)));
    p.insert_object(0, InlineObject::Equation { linear: to_linear(nodes), display: true, math: Math { nodes: nodes.clone(), ..Default::default() } }, &props).ok()?;
    let mut doc = wordcraft_doc::Document::new();
    doc.body = vec![Arc::new(Block::Para(p))];
    let s = &mut doc.last_section;
    (s.page_w, s.page_h) = (w, 2000.);
    (s.margin_left, s.margin_right, s.margin_top, s.margin_bottom) = (0., 0., 0., 0.);
    let laid = wordcraft_layout::layout(&doc, &mut wordcraft_layout::LayoutCache::new(), &Default::default());
    let page = laid.pages.first()?;
    let middle = page.items.iter().find_map(|it| match it {
        wordcraft_layout::Placed::Lines { para, y, .. } => Some(y + para.height / 2.),
        _ => None,
    })?;
    let mut how = wordcraft_render::RenderOptions::default();
    how.display.placeholders = true;
    let shot = wordcraft_render::render_area(&doc, page, 0., middle - h / 2., w, h, scale, &how);
    let c = Rgba::from(ink);
    let byte = |v: f32| (v * 255.).round() as u8;
    let mut pixels = shot.to_straight();
    for p in pixels.chunks_exact_mut(4) {
        // Black on white: as dark as it is, so much of it is ink.
        let light = (u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000;
        // The empty boxes are pale on a page, and small they would be lost.
        let ink = ((255 - light.min(255)) * 8 / 5).min(255);
        p.copy_from_slice(&[byte(c.b), byte(c.g), byte(c.r), ink as u8]);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(shot.width, shot.height, pixels)?)])))
}

/// The engine's symbols, a set a letter-row of the card.
const EXTRA: &str = "—–…•·©®™§¶†‡°′″‰€£¥¢¼½¾¹²³←→↑↓↔⇒⇔✓✗★☆■□●○◆◇♪♠♥♦♣";

impl WordPane {
    /// An equation's picture, kept once made: the cards are few and small.
    fn math_face(&mut self, key: String, nodes: impl FnOnce() -> Arg, size: (f32, f32), pt: f32, window: &Window, cx: &App) -> CellFace {
        let ink = cx.theme().foreground;
        let key = format!("{key}:{}", cx.theme().mode.is_dark());
        let made = self.maths.entry(key).or_insert_with(|| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drawn(&nodes(), size, pt, window.scale_factor(), ink))).ok().flatten()).clone();
        CellFace::Plain(made)
    }

    pub(super) fn drop_structures(&mut self, tool: &'static str, of: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(gallery) = STRUCTURES.iter().find(|g| g.id == of) else { return };
        let mut cells = Vec::new();
        for template in gallery.sections.iter().flat_map(|(_, all)| all.iter()) {
            let face = self.math_face(template.id.into(), || template.nodes(), (52., 40.), 11., window, cx);
            cells.push(PickCell { key: template.id.into(), words: template.linear.into(), face });
        }
        self.drop(tool, Card::Cells(Cells { cells, across: side_by_side(5, 60., window), size: (60., 48.), named: false, chosen: None, more: Vec::new() }), window, cx);
    }

    pub(super) fn drop_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut cells = Vec::new();
        for (id, _, linear) in BUILT_INS {
            let face = self.math_face(format!("ready-{id}"), || wordcraft_doc::math::parse_linear(linear), (312., 44.), 12., window, cx);
            cells.push(PickCell { key: (*linear).into(), words: (*linear).into(), face });
        }
        self.drop("word-eq-ready", Card::Cells(Cells { cells, across: 1, size: (320., 52.), named: false, chosen: None, more: Vec::new() }), window, cx);
    }

    pub(super) fn drop_symbols(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut seen = std::collections::HashSet::new();
        let sets: Vec<&str> = if self.session.math.is_some() { SYMBOL_SETS.iter().map(|(_, s)| *s).collect() } else { vec![EXTRA, SYMBOL_SETS[0].1, SYMBOL_SETS[1].1] };
        let cells = sets.iter().flat_map(|s| s.chars()).filter(|c| !c.is_whitespace() && seen.insert(*c)).map(|c| PickCell { key: c.to_string().into(), words: c.to_string().into(), face: CellFace::Letter(c.to_string().into()) }).collect();
        let tool = if self.session.math.is_some() { "word-eq-symbol" } else { "word-symbol" };
        self.drop(tool, Card::Cells(Cells { cells, across: side_by_side(12, 28., window), size: (28., 28.), named: false, chosen: None, more: Vec::new() }), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::drawn;
    use wordcraft_doc::math::Arg;
    use wordcraft_engine::math_gallery::BUILT_INS;

    /// Every structure and ready-made equation comes out with ink in it.
    #[test]
    fn every_equation_offered_is_drawn() {
        let inked = |nodes: &Arg, what: &str| {
            let image = drawn(nodes, (160., 60.), 11., 1., gpui::black()).unwrap_or_else(|| panic!("{what} is not drawn"));
            assert!(image.as_bytes(0).unwrap().chunks_exact(4).any(|p| p[3] > 30), "{what} is blank");
        };
        for t in wordcraft_engine::math_gallery::templates() {
            inked(&t.nodes(), t.id);
        }
        for (id, _, linear) in BUILT_INS {
            inked(&wordcraft_doc::math::parse_linear(linear), id);
        }
    }
}
