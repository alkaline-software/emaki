//! A document seen as one long sheet (Web Layout, Draft, Outline) cut into strips, each a page of
//! its own that begins where the one before ends. (Studio addition.)
//!
//! Upstream has the whole of it as one page, however long: what draws a page as a picture would
//! make one of a hundred thousand points. A cut goes where nothing stands across it, between two
//! paragraphs or two rows, and a very long paragraph is parted between its lines as a page's end
//! parts one.

use wordcraft_geom::Rect;

use crate::{Page, Placed, item_bottom};

/// How long a strip is at least, points.
const LONG: f32 = 1200.0;
/// The lines of a paragraph that stand together at most.
const LINES: usize = 40;

/// How far down an item goes on its page.
fn span(it: &Placed) -> Option<(f32, f32)> {
    let of = |r: Rect| (r.y, r.bottom());
    Some(match it {
        Placed::Lines { y, para, l0, l1, turn, .. } => match it.turned_bounds() {
            Some(r) if turn.is_turned() => of(r),
            _ => (*y, item_bottom(*y, para, *l0, *l1)?),
        },
        Placed::Image { rect, spin, .. } | Placed::Shape { rect, spin, .. } | Placed::Graphic { rect, spin, .. } | Placed::Clip { rect, spin, .. } | Placed::Object { rect, spin, .. } => of(spin.bounds(*rect)),
        Placed::Fill { rect, .. } | Placed::Cell { rect, .. } | Placed::Frame { rect, .. } => of(*rect),
        Placed::Layer { items, .. } => items.iter().filter_map(span).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?,
        Placed::Rule { y0, y1, .. } => (y0.min(*y1), y0.max(*y1)),
    })
    .filter(|(a, b)| a.is_finite() && b.is_finite())
}

/// The lines of a long paragraph in pieces.
fn parted(items: Vec<Placed>) -> Vec<Placed> {
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        match &it {
            Placed::Lines { story, path, para, l0, l1, x, y, turn, cut } if !turn.is_turned() && path.depth() == 0 && l1 - l0 > LINES => {
                let Some(first) = para.lines.get(*l0) else { continue };
                let mut from = *l0;
                while from < *l1 {
                    let to = (from + LINES).min(*l1);
                    let down = para.lines.get(from).map_or(0.0, |l| l.top - first.top);
                    out.push(Placed::Lines { story: *story, path: path.clone(), para: para.clone(), l0: from, l1: to, x: *x, y: y + down, turn: *turn, cut: *cut });
                    from = to;
                }
            }
            _ => out.push(it),
        }
    }
    out
}

/// The one long page in strips.
pub(crate) fn cut(mut page: Page) -> Vec<Page> {
    let items = parted(std::mem::take(&mut page.items));
    let mut spans: Vec<(f32, f32)> = items.iter().filter_map(span).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let end = spans.iter().map(|s| s.1).fold(0.0f32, f32::max) + 36.0;
    let (mut cuts, mut foot) = (vec![0.0f32], 0.0f32);
    for (top, bottom) in spans {
        if top >= foot - 0.01 && top - cuts.last().copied().unwrap_or(0.0) >= LONG {
            cuts.push(top);
        }
        foot = foot.max(bottom);
    }
    let mut pages: Vec<Page> = cuts
        .iter()
        .enumerate()
        .map(|(i, top)| {
            let h = cuts.get(i + 1).copied().unwrap_or(end) - top;
            Page { h, body: Rect::new(page.body.x, if i == 0 { page.body.y } else { 0.0 }, page.body.w, h), items: Vec::new(), number: 1, ..page.clone() }
        })
        .collect();
    for mut it in items {
        let at = span(&it).map_or(0, |(top, _)| cuts.partition_point(|c| *c <= top + 0.01).saturating_sub(1));
        it.translate(0.0, -cuts.get(at).copied().unwrap_or(0.0));
        if let Some(p) = pages.get_mut(at) {
            if p.items.is_empty()
                && let Placed::Lines { path, .. } = &it
            {
                p.first_block = path.0.first().map_or(0, |b| *b as usize);
            }
            p.items.push(it);
        }
    }
    pages
}

#[cfg(test)]
mod tests {
    use crate::{LayoutCache, LayoutOptions, Placed, ViewMode, layout};

    /// Every line of the long sheet is on a strip, whole and once, and the strips are its height together.
    #[test]
    fn a_long_sheet_is_cut_between_its_lines() {
        let long = "word ".repeat(9000);
        let text = format!("{}{long}\n{}", "A line of it.\n".repeat(300), "Another.\n".repeat(300));
        let doc = wordcraft_doc::Document::from_text(&text);
        let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions { view: ViewMode::Web, web_width: 600.0, ..Default::default() });
        assert!(laid.pages.len() > 5);
        let mut lines = 0;
        for p in &laid.pages {
            assert!(p.h < 3000.0, "{}", p.h);
            for it in &p.items {
                if let Placed::Lines { para, l0, l1, y, .. } = it {
                    lines += l1 - l0;
                    let foot = super::item_bottom(*y, para, *l0, *l1).unwrap_or(0.0);
                    assert!(*y > -0.1 && foot <= p.h + 0.1);
                }
            }
        }
        assert!(lines > 601 + 9000 * 5 / 130);
    }
}
