//! One shape of a group, chosen by a second press on it, and what is done
//! to it alone. A group has points of its own for its shapes, and the
//! engine's tools and commands know the slide's: before one of them has a
//! shape of a group, the group is given the slide's points (`bake`), which
//! draws the same, and after it the group's box is put round its shapes
//! again (`fit`), as PowerPoint does. A group that is turned or turned over
//! has none that say so, and its shapes are not carried about.

use deckcraft_engine::geom::{Point as At2, Xfrm};
use deckcraft_engine::Selection;

use super::*;

/// The way to a shape through the groups it is in, outermost first.
fn way(shapes: &[Shape], id: ShapeId) -> Option<Vec<ShapeId>> {
    shapes.iter().find_map(|s| {
        if s.id == id {
            return Some(Vec::new());
        }
        let mut under = way(s.children(), id)?;
        under.insert(0, s.id);
        Some(under)
    })
}

/// The shape of a group under a point of the slide, a line's within `tol` of it.
pub(super) fn under(st: &DocState, group: ShapeId, p: At2, tol: f64) -> Option<ShapeId> {
    fn find(st: &DocState, s: &Shape, p: At2, tol: f64) -> Option<ShapeId> {
        if s.hidden {
            return None;
        }
        if s.is_group() {
            return s.children().iter().rev().find_map(|c| find(st, c, p, tol));
        }
        let x = s.xfrm?;
        let by = place::affine(st, s);
        if s.is_line() {
            let near = deckcraft_engine::geom::dist_to_segment(p, by * At2::new(0., 0.), by * At2::new(x.w, x.h)) <= tol * 1.6;
            return near.then_some(s.id);
        }
        let q = by.inverse() * p;
        (q.x >= 0. && q.y >= 0. && q.x <= x.w && q.y <= x.h).then_some(s.id)
    }
    find(st, st.shapes().iter().find(|s| s.id == group)?, p, tol)
}

/// A shape's box in its group's points as the slide's, where the group is straight.
fn out_of(group: &Xfrm, child: &Xfrm, x: &Xfrm) -> Xfrm {
    let by = |now: f64, was: f64| if was.abs() > 1e-9 { now / was } else { 1. };
    let (kx, ky) = (by(group.w, child.w), by(group.h, child.h));
    Xfrm { x: group.x + (x.x - child.x) * kx, y: group.y + (x.y - child.y) * ky, w: x.w * kx, h: x.h * ky, ..*x }
}

fn straight(x: &Xfrm) -> bool {
    x.rot == 0. && !x.flip_h && !x.flip_v
}

/// Where a shape of a group stands on the slide. None where a group it is in is turned.
pub(super) fn on_slide(st: &DocState, id: ShapeId) -> Option<Xfrm> {
    let mut x = st.shape(id)?.xfrm?;
    for group in way(st.shapes(), id)?.into_iter().rev() {
        let g = st.shape(group)?;
        let (ShapeKind::Group { child, .. }, Some(gx)) = (&g.kind, g.xfrm.filter(straight)) else { return None };
        x = out_of(&gx, child, &x);
    }
    Some(x)
}

fn bake_one(g: &mut Shape) {
    let Some(gx) = g.xfrm else { return };
    let ShapeKind::Group { children, child } = &mut g.kind else { return };
    if *child == gx {
        return;
    }
    for c in children.iter_mut() {
        c.xfrm = c.xfrm.map(|x| out_of(&gx, child, &x));
    }
    *child = gx;
}

/// The groups a shape is in given the slide's points. Whether it is in one, and they could be.
pub(super) fn bake(deck: &mut Presentation, sel: &Selection, id: ShapeId) -> bool {
    let Some(list) = deckcraft_engine::shapes_mut(deck, sel) else { return false };
    let Some(way) = way(list, id).filter(|w| !w.is_empty()) else { return false };
    if !way.iter().all(|g| deckcraft_model::find_shape(list, *g).and_then(|g| g.xfrm).is_some_and(|x| straight(&x))) {
        return false;
    }
    for g in way {
        if let Some(g) = deckcraft_model::find_shape_mut(list, g) {
            bake_one(g);
        }
    }
    true
}

/// The boxes of groups baked put round what is in them.
pub(super) fn fit(deck: &mut Presentation, sel: &Selection, groups: &[ShapeId]) {
    let Some(list) = deckcraft_engine::shapes_mut(deck, sel) else { return };
    for g in groups.iter().rev() {
        let Some(Shape { xfrm: Some(gx), kind: ShapeKind::Group { children, child }, .. }) = deckcraft_model::find_shape_mut(list, *g) else { continue };
        if *child != *gx {
            continue;
        }
        if let Some(b) = children.iter().filter_map(|c| c.xfrm).map(|x| x.bounds()).reduce(|a, b| a.union(b)) {
            *gx = Xfrm::new(b.x0, b.y0, b.width(), b.height());
            *child = *gx;
        }
    }
}

/// The boxes of the groups a shape is in put round what is in them.
pub(super) fn fit_round(deck: &mut Presentation, sel: &Selection, id: ShapeId) {
    if let Some(groups) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| way(l, id)) {
        fit(deck, sel, &groups);
    }
}

/// Something done to a shape of a group by where it stands on the slide.
pub(super) fn done_in(s: &mut Session, id: ShapeId, f: impl FnOnce(&mut Session) -> bool) -> bool {
    let Some(groups) = s.active().and_then(|st| way(st.shapes(), id)) else { return false };
    if !s.edit(|deck, sel| Ok(bake(deck, sel, id))).unwrap_or(false) {
        return false;
    }
    let done = f(s);
    let _ = s.edit(|deck, sel| {
        fit(deck, sel, &groups);
        Ok(())
    });
    done
}

/// The one shape of a group that is chosen, with the slide's own group it is in.
pub(super) fn chosen(st: &DocState) -> Option<(ShapeId, ShapeId)> {
    let [id] = st.selection.shapes[..] else { return None };
    Some((*way(st.shapes(), id)?.first()?, id))
}

/// Shapes taken out of the slide, those of a group with them: a group left with one shape is that shape, and one with none is gone.
pub(super) fn take_out(s: &mut Session, id: ShapeId) -> bool {
    let Some(way) = s.active().and_then(|st| way(st.shapes(), id)) else { return false };
    fn lone(list: &mut Vec<Shape>) {
        for s in list.iter_mut() {
            if let ShapeKind::Group { children, .. } = &mut s.kind {
                lone(children);
            }
        }
        for s in list.iter_mut() {
            let (Some(gx), ShapeKind::Group { children, child }) = (s.xfrm, &mut s.kind) else { continue };
            if children.len() == 1 && straight(&gx) {
                let mut only = children.remove(0);
                only.xfrm = only.xfrm.map(|x| out_of(&gx, child, &x));
                *s = only;
            }
        }
    }
    s.edit(|deck, sel| {
        let baked = bake(deck, sel, id);
        if let Some(list) = deckcraft_engine::shapes_mut(deck, sel) {
            if let Some(ShapeKind::Group { children, .. }) = way.last().and_then(|g| deckcraft_model::find_shape_mut(list, *g)).map(|g| &mut g.kind) {
                children.retain(|c| c.id != id);
            }
        }
        if baked {
            fit(deck, sel, &way);
        }
        if let Some(list) = deckcraft_engine::shapes_mut(deck, sel) {
            lone(list);
        }
        if let Some(slide) = deck.slides.get_mut(sel.slide) {
            Arc::make_mut(slide).animations.retain(|a| a.shape != id);
        }
        // What is left is chosen, as the group it is a part of.
        sel.shapes = way.first().copied().filter(|g| deck.slides.get(sel.slide).is_some_and(|s| s.shapes.iter().any(|x| x.id == *g))).into_iter().collect();
        sel.text = None;
        Ok(())
    })
    .is_ok()
}

/// A shape of a group copied beside itself, on the slide.
pub(super) fn copy_out(s: &mut Session, id: ShapeId) -> bool {
    let Some((mut shape, x)) = s.active().and_then(|st| Some((st.shape(id)?.clone(), on_slide(st, id)?))) else { return false };
    let off = s.prefs.duplicate_offset;
    s.edit(|deck, sel| {
        shape.id = ShapeId(deck.alloc_id());
        shape.xfrm = Some(Xfrm { x: x.x + off, y: x.y + off, ..x });
        sel.shapes = vec![shape.id];
        if let Some(list) = deckcraft_engine::shapes_mut(deck, sel) {
            list.push(shape);
        }
        Ok(())
    })
    .is_ok()
}

/// A shape's place among those of its group changed.
pub(super) fn order(s: &mut Session, id: ShapeId, cmd: &str) -> bool {
    let Some(group) = s.active().and_then(|st| way(st.shapes(), id)).and_then(|w| w.last().copied()) else { return false };
    s.edit(|deck, sel| {
        let list = deckcraft_engine::shapes_mut(deck, sel);
        if let Some(ShapeKind::Group { children, .. }) = list.and_then(|l| deckcraft_model::find_shape_mut(l, group)).map(|g| &mut g.kind) {
            if let Some(at) = children.iter().position(|c| c.id == id) {
                let last = children.len() - 1;
                let to = match cmd {
                    "arrange.bringToFront" => last,
                    "arrange.bringForward" => (at + 1).min(last),
                    "arrange.sendBackward" => at.saturating_sub(1),
                    _ => 0,
                };
                let shape = children.remove(at);
                children.insert(to, shape);
            }
        }
        Ok(())
    })
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::{copy_out, done_in, json, on_slide, order, take_out, under, At2, Session, ShapeId};
    use deckcraft_engine::geom::Rect;

    /// Two boxes grouped, and the group drawn twice as large somewhere else.
    fn grouped() -> (Session, ShapeId, ShapeId, ShapeId) {
        let mut s = Session::with_new();
        let mut put = |x: f64| ShapeId(s.execute("shape.insert", &json!({"preset": "rect", "rect": [x, 100, 50, 40]})).unwrap()["id"].as_u64().unwrap() as u32);
        let (a, b) = (put(100.), put(200.));
        s.execute("edit.select", &json!({"ids": [a.0, b.0]})).unwrap();
        let g = ShapeId(s.execute("arrange.group", &json!({})).unwrap()["id"].as_u64().unwrap() as u32);
        s.execute("shape.setBounds", &json!({"id": g.0, "x": 300, "y": 200, "w": 300, "h": 80})).unwrap();
        (s, g, a, b)
    }

    #[test]
    fn a_shape_of_a_group_is_found_where_it_is_drawn() {
        let (s, g, a, b) = grouped();
        let st = s.doc().unwrap();
        assert_eq!((under(st, g, At2::new(350., 240.), 4.), under(st, g, At2::new(550., 240.), 4.), under(st, g, At2::new(450., 240.), 4.)), (Some(a), Some(b), None));
        let x = on_slide(st, b).unwrap();
        assert_eq!((x.x, x.y, x.w, x.h), (500., 200., 100., 80.));
    }

    #[test]
    fn a_shape_moved_in_its_group_takes_the_groups_box_with_it() {
        let (mut s, g, a, b) = grouped();
        assert!(done_in(&mut s, b, |s| s.execute("shape.move", &json!({"ids": [b.0], "dx": 40, "dy": 20})).is_ok()));
        let st = s.doc().unwrap();
        let x = on_slide(st, b).unwrap();
        assert_eq!((x.x, x.y, x.w), (540., 220., 100.));
        assert_eq!(on_slide(st, a).unwrap().x, 300.);
        assert_eq!(st.shape(g).unwrap().xfrm.unwrap().rect(), Rect::new(300., 200., 640., 300.));
    }

    #[test]
    fn a_group_left_with_one_shape_is_that_shape() {
        let (mut s, g, a, b) = grouped();
        assert!(take_out(&mut s, b));
        let st = s.doc().unwrap();
        assert!(st.shape(g).is_none() && st.shape(b).is_none());
        let x = st.shapes().iter().find(|x| x.id == a).unwrap().xfrm.unwrap();
        assert_eq!((x.x, x.y, x.w, x.h), (300., 200., 100., 80.));
    }

    #[test]
    fn a_turned_group_keeps_its_shapes_where_they_are() {
        let (mut s, g, a, _) = grouped();
        s.execute("shape.rotate", &json!({"ids": [g.0], "deg": 30})).unwrap();
        let was = s.doc().unwrap().shape(a).unwrap().xfrm;
        assert!(!done_in(&mut s, a, |_| true) && on_slide(s.doc().unwrap(), a).is_none());
        assert_eq!(s.doc().unwrap().shape(a).unwrap().xfrm, was);
    }

    #[test]
    fn a_shape_of_a_group_is_copied_out_and_put_over_the_others() {
        let (mut s, g, a, b) = grouped();
        assert!(order(&mut s, a, "arrange.bringToFront"));
        assert_eq!(s.doc().unwrap().shape(g).unwrap().children().iter().map(|c| c.id).collect::<Vec<_>>(), [b, a]);
        assert!(copy_out(&mut s, a));
        let st = s.doc().unwrap();
        let new = st.selected_shapes()[0];
        assert!(st.shapes().iter().any(|x| x.id == new.id));
        assert_eq!((new.xfrm.unwrap().x, new.xfrm.unwrap().w), (312., 100.));
    }
}
