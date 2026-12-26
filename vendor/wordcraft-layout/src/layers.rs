//! What stands over what on a page. (Studio addition.)
//!
//! A drawing let out of the words lies over them or under them, and over or under the others by its
//! own height (`Float::z`, DrawingML's `relativeHeight`). Upstream drew each where its paragraph
//! came, so a shape before the words was under those of the paragraphs after it, and two shapes lay
//! as they are written. They are held together as the page is made ([`Placed::Layer`]) and put in
//! their order once it is.

use crate::Placed;

/// The items with every layer among them opened: those behind the words first, then what was there,
/// then those before them, each from the lowest up.
pub(crate) fn settle(items: &mut Vec<Placed>) {
    if !items.iter().any(|i| matches!(i, Placed::Layer { .. })) {
        return;
    }
    let (mut back, mut front) = (Vec::new(), Vec::new());
    let mut own = Vec::with_capacity(items.len());
    for it in items.drain(..) {
        match it {
            Placed::Layer { z, behind, path, off, items } => (if behind { &mut back } else { &mut front }).push((z, path, off, items)),
            other => own.push(other),
        }
    }
    for layers in [&mut back, &mut front] {
        // One with no height of its own is over those that have one, as it is written.
        layers.sort_by(|a, b| (if a.0 > 0 { a.0 } else { i64::MAX }, &a.1, a.2).cmp(&(if b.0 > 0 { b.0 } else { i64::MAX }, &b.1, b.2)));
    }
    let open = |layers: Vec<(i64, wordcraft_doc::Path, usize, Vec<Placed>)>| {
        layers.into_iter().flat_map(|mut l| {
            settle(&mut l.3);
            l.3
        })
    };
    items.extend(open(back));
    items.extend(own);
    items.extend(open(front));
}

#[cfg(test)]
mod tests {
    use wordcraft_doc::para::{Float, InlineObject, ShapeKind, Wrap};
    use wordcraft_doc::{CharProps, Document, Pos, Rgb};

    use crate::{LayoutCache, Placed, layout};

    #[test]
    fn shapes_lie_by_their_own_height_and_over_the_words() {
        let mut d = Document::from_text("one\ntwo\nthree");
        let shape = |red: u8, z: i64, wrap: Wrap| InlineObject::Shape {
            kind: ShapeKind::Rectangle,
            w: 50.0,
            h: 50.0,
            fill: Some(Rgb(red, 0, 0)),
            stroke: None,
            stroke_width: 0.0,
            float: Float { wrap, z, ..Default::default() },
            story: None,
            freeform: None,
            effects: Default::default(),
            extra: Default::default(),
        };
        for (para, red, z, wrap) in [(0, 1, 30, Wrap::InFrontOfText), (0, 2, 10, Wrap::InFrontOfText), (1, 3, 0, Wrap::InFrontOfText), (1, 4, 20, Wrap::Square), (0, 5, 9, Wrap::BehindText), (2, 6, 8, Wrap::BehindText)] {
            d.insert_object(&Pos::body(para, 0), shape(red, z, wrap), &CharProps::default()).unwrap();
        }
        let l = layout(&d, &mut LayoutCache::new(), &Default::default());
        let order: Vec<u8> = l.pages[0].items.iter().filter_map(|i| match i {
            Placed::Shape { fill: Some(c), .. } => Some(c.0),
            Placed::Lines { .. } => Some(0),
            _ => None,
        }).collect();
        assert_eq!(order, [6, 5, 0, 0, 0, 2, 4, 1, 3]);
    }
}
