//! A picture cropped by hand, as PowerPoint has it: dark marks at its
//! corners and sides that are pulled over it, what is left out shown pale
//! round it, and the picture itself carried about behind its frame. It ends
//! with a press beside it, Return or Escape.

use deckcraft_engine::geom::{Point as At2, Rect, Vec2, Xfrm};

use super::*;

/// The least a picture is cropped to, in the slide's points.
const LEAST: f64 = 8.;
/// A pale picture's pixels to a side, at most.
const PALE: u32 = 1600;

/// The picture being cropped, and it whole as it is drawn pale.
pub(super) struct Cropping {
    pub(super) id: ShapeId,
    pub(super) whole: Option<Arc<RenderImage>>,
}

/// The whole picture's box in the points of its frame, for how it is cropped (left, top, right, bottom, in parts of it).
pub(super) fn whole(x: &Xfrm, crop: [f64; 4]) -> Rect {
    let (w, h) = (x.w / (1. - crop[0] - crop[2]).max(0.01), x.h / (1. - crop[1] - crop[3]).max(0.01));
    Rect::new(-crop[0] * w, -crop[1] * h, (1. - crop[0]) * w, (1. - crop[1]) * h)
}

/// A frame that shows another part of the same picture, given in the points of the frame there was: its box, with the picture where it was, and its crop.
pub(super) fn framed(x: &Xfrm, crop: [f64; 4], to: Rect) -> (Xfrm, [f64; 4]) {
    let all = whole(x, crop);
    let middle = x.affine() * to.center();
    let now = Xfrm { x: middle.x - to.width() / 2., y: middle.y - to.height() / 2., w: to.width(), h: to.height(), ..*x };
    let part = |v: f64, of: f64| (v / of.max(1e-6) * 1e6).round() / 1e6;
    (now, [part(to.x0 - all.x0, all.width()), part(to.y0 - all.y0, all.height()), part(all.x1 - to.x1, all.width()), part(all.y1 - to.y1, all.height())])
}

/// The frame with one of its marks pulled, no farther than the picture goes and never to nothing. The marks are counted as handles are, from the top left round.
pub(super) fn pulled(x: &Xfrm, crop: [f64; 4], mark: u8, by: Vec2) -> Rect {
    let (all, mut to) = (whole(x, crop), Rect::new(0., 0., x.w, x.h));
    // A frame that is larger than its picture may stay so.
    let (x0, y0, x1, y1) = (all.x0.min(0.), all.y0.min(0.), all.x1.max(x.w), all.y1.max(x.h));
    if matches!(mark, 0 | 6 | 7) {
        to.x0 = by.x.clamp(x0, (x.w - LEAST).max(x0));
    }
    if matches!(mark, 2..=4) {
        to.x1 = (x.w + by.x).clamp(LEAST.min(x1), x1);
    }
    if matches!(mark, 0..=2) {
        to.y0 = by.y.clamp(y0, (x.h - LEAST).max(y0));
    }
    if matches!(mark, 4..=6) {
        to.y1 = (x.h + by.y).clamp(LEAST.min(y1), y1);
    }
    to
}

/// The picture carried behind its frame, as far as it covers it.
pub(super) fn carried(x: &Xfrm, crop: [f64; 4], by: Vec2) -> [f64; 4] {
    let all = whole(x, crop);
    let along = |lo: f64, hi: f64, by: f64, long: f64| {
        let by = if lo + hi > 0. { by / long.max(1e-6) } else { 0. };
        // To the right shows more of the left.
        let by = by.clamp(-hi.max(0.), lo.max(0.));
        (lo - by, hi + by)
    };
    let (l, r) = along(crop[0], crop[2], by.x, all.width());
    let (t, b) = along(crop[1], crop[3], by.y, all.height());
    [l, t, r, b]
}

/// Where the marks are on a frame.
pub(super) fn marks(x: &Xfrm) -> [At2; 8] {
    [(0., 0.), (x.w / 2., 0.), (x.w, 0.), (x.w, x.h / 2.), (x.w, x.h), (x.w / 2., x.h), (0., x.h), (0., x.h / 2.)].map(|(a, b)| At2::new(a, b))
}

/// A mark's lines on a frame: a corner's two, a side's one, each this long.
pub(super) fn lines(x: &Xfrm, mark: usize, long: f64) -> Vec<At2> {
    let at = marks(x)[mark];
    let (w, h) = (long.min(x.w / 3.), long.min(x.h / 3.));
    match mark {
        0 => vec![At2::new(at.x + w, at.y), at, At2::new(at.x, at.y + h)],
        2 => vec![At2::new(at.x - w, at.y), at, At2::new(at.x, at.y + h)],
        4 => vec![At2::new(at.x - w, at.y), at, At2::new(at.x, at.y - h)],
        6 => vec![At2::new(at.x + w, at.y), at, At2::new(at.x, at.y - h)],
        1 | 5 => vec![At2::new(at.x - w / 2., at.y), At2::new(at.x + w / 2., at.y)],
        _ => vec![At2::new(at.x, at.y - h / 2.), At2::new(at.x, at.y + h / 2.)],
    }
}

/// A picture's frame and its crop written in a deck.
pub(super) fn put(s: &mut Session, id: ShapeId, now: (Xfrm, [f64; 4])) -> bool {
    s.edit(|deck, sel| {
        let shape = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id));
        if let Some(Shape { xfrm, kind: ShapeKind::Picture { fill }, .. }) = shape {
            (*xfrm, fill.crop) = (Some(now.0), now.1);
        }
        Ok(())
    })
    .is_ok()
}

impl DeckPane {
    /// The picture being cropped as it stands: its frame and its crop.
    pub(super) fn cropped(&self) -> Option<(ShapeId, Xfrm, [f64; 4])> {
        let id = self.cropping.as_ref()?.id;
        let st = self.state()?;
        let shape = st.shape(id)?;
        let ShapeKind::Picture { fill } = &shape.kind else { return None };
        Some((id, deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape), fill.crop))
    }

    /// The Crop tool: the marks out on the picture chosen, or, out already, away.
    pub(super) fn crop_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cropping.take().is_some() {
            return cx.notify();
        }
        self.take_side(Side::Stage, window, cx);
        let Some((id, media, flips)) = self.state().and_then(|st| {
            // A shape of a group has no marks: its frame is in the group's points.
            let shape = st.selected_shapes().into_iter().next().filter(|s| st.shapes().iter().any(|x| x.id == s.id))?;
            let ShapeKind::Picture { fill } = &shape.kind else { return None };
            let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape);
            Some((shape.id, st.doc.media(fill.media)?.data.clone(), (x.flip_h, x.flip_v)))
        }) else {
            return;
        };
        self.cropping = Some(Cropping { id, whole: None });
        let task = cx.background_executor().spawn(async move {
            let picture = image::load_from_memory(&media).ok()?;
            let picture = if picture.width().max(picture.height()) > PALE { picture.thumbnail(PALE, PALE) } else { picture };
            let picture = if flips.0 { picture.fliph() } else { picture };
            let mut pixels = if flips.1 { picture.flipv() } else { picture }.to_rgba8();
            crate::widgets::blue_first(&mut pixels);
            Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
        });
        cx.spawn(async move |this, cx| {
            let whole = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(c) = this.cropping.as_mut().filter(|c| c.id == id) {
                    c.whole = whole;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// The mark under a point of the slide, or none in particular within the picture. Outside of both is nothing.
    pub(super) fn crop_under(&self, p: At2, tol: f64) -> Option<Option<u8>> {
        let (_, x, _) = self.cropped()?;
        let q = x.affine().inverse() * p;
        // A corner before the side it is an end of.
        let all = marks(&x);
        let near = |n: &usize| (all[*n] - q).hypot() <= tol * 2.5;
        if let Some(n) = [0, 2, 4, 6].iter().copied().find(near).or_else(|| [1, 3, 5, 7].iter().copied().find(near)) {
            return Some(Some(n as u8));
        }
        (q.x >= 0. && q.y >= 0. && q.x <= x.w && q.y <= x.h).then_some(None)
    }

    /// What is left out of the picture, pale round its frame. A turned picture has its outline alone: the window turns none.
    pub(super) fn crop_pale(&self, scale: f32) -> Vec<AnyElement> {
        let (Some((_, x, crop)), Some(image)) = (self.cropped(), self.cropping.as_ref().and_then(|c| c.whole.clone())) else { return Vec::new() };
        if x.rot != 0. {
            return Vec::new();
        }
        let mut all = whole(&x, crop);
        // The picture was turned over as it was made, and so are its parts.
        if x.flip_h {
            (all.x0, all.x1) = (x.w - all.x1, x.w - all.x0);
        }
        if x.flip_v {
            (all.y0, all.y1) = (x.h - all.y1, x.h - all.y0);
        }
        // On whole points, so no line shows where two of its parts meet.
        let on = |v: f64| px((v as f32 * scale).round());
        [
            Rect::new(all.x0, all.y0, all.x1, 0.),
            Rect::new(all.x0, x.h, all.x1, all.y1),
            Rect::new(all.x0, 0., 0., x.h),
            Rect::new(x.w, 0., all.x1, x.h),
        ]
        .into_iter()
        .filter(|r| r.x1 - r.x0 > 0.1 && r.y1 - r.y0 > 0.1)
        .map(|r| {
            let picture = img(ImageSource::Render(image.clone())).absolute().left(on(x.x + all.x0) - on(x.x + r.x0)).top(on(x.y + all.y0) - on(x.y + r.y0)).w(on(all.width())).h(on(all.height()));
            div().absolute().left(on(x.x + r.x0)).top(on(x.y + r.y0)).w(on(x.x + r.x1) - on(x.x + r.x0)).h(on(x.y + r.y1) - on(x.y + r.y0)).overflow_hidden().bg(white()).child(div().absolute().inset_0().opacity(0.35).child(picture)).into_any_element()
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{carried, framed, pulled, At2, Vec2, Xfrm, LEAST};

    fn near(a: Xfrm, b: [f64; 4]) {
        assert!([a.x - b[0], a.y - b[1], a.w - b[2], a.h - b[3]].iter().all(|v| v.abs() < 1e-6), "{a:?} {b:?}");
    }

    #[test]
    fn a_mark_pulled_leaves_the_picture_where_it_is() {
        let x = Xfrm::new(100., 100., 200., 100.);
        let (now, crop) = framed(&x, [0.; 4], pulled(&x, [0.; 4], 0, Vec2::new(50., 25.)));
        near(now, [150., 125., 150., 75.]);
        assert_eq!(crop, [0.25, 0.25, 0., 0.]);
        // Pulled out again it goes as far as the picture and no farther.
        let (back, crop) = framed(&now, crop, pulled(&now, crop, 0, Vec2::new(-500., -500.)));
        near(back, [100., 100., 200., 100.]);
        assert_eq!(crop, [0.; 4]);
        // And it is never cropped to nothing.
        assert!(pulled(&x, [0.; 4], 3, Vec2::new(-900., 0.)).width() >= LEAST);
    }

    #[test]
    fn a_turned_picture_stays_under_its_frame() {
        let x = Xfrm { rot: 90., ..Xfrm::new(100., 100., 200., 100.) };
        let (now, crop) = framed(&x, [0.; 4], pulled(&x, [0.; 4], 3, Vec2::new(-100., 0.)));
        assert_eq!(crop, [0., 0., 0.5, 0.]);
        let (was, is) = (x.affine() * At2::new(0., 0.), now.affine() * At2::new(0., 0.));
        assert!((was - is).hypot() < 1e-6);
    }

    #[test]
    fn a_picture_is_carried_behind_its_frame_as_far_as_it_covers_it() {
        let x = Xfrm::new(0., 0., 100., 100.);
        let crop = carried(&x, [0.25, 0., 0.25, 0.], Vec2::new(20., 30.));
        assert!((crop[0] - 0.15).abs() < 1e-9 && (crop[2] - 0.35).abs() < 1e-9 && crop[1] == 0. && crop[3] == 0.);
        assert_eq!(carried(&x, [0.25, 0., 0.25, 0.], Vec2::new(900., 0.))[0], 0.);
    }
}
