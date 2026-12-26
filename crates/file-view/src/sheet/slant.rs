//! A cell whose words stand at a slant, with borders: Excel slants its sides with them. It stands on its own foot, and its head is as far along as the slant takes it; its fill, its lines and its words go with it. One with no line about it is upright, and only its words are turned. The window and the paper draw it by the same figures.

use gridcraft_model::BorderLine;

use super::borders::{beat, wide, Edges};

type At = (f32, f32);

/// Whether words turned so many degrees slant their cell: upright ones and those one under another do not.
pub fn slants(turn: i16) -> bool {
    turn != 0 && turn.abs() < 90
}

/// How far to the right its head stands of its foot, for a cell so tall.
pub fn along(turn: i16, tall: f32) -> f32 {
    tall / f32::from(turn).to_radians().tan()
}

/// The corners of a cell: at its head, the left and the right, and at its foot, the right and the left.
pub fn corners([x, y, w, h]: [f32; 4], turn: i16) -> [At; 4] {
    let by = along(turn, h);
    [(x + by, y), (x + w + by, y), (x + w, y + h), (x, y + h)]
}

/// What its fill covers: no gap is left between it and the cell before it or after it, where that has a fill too and stands another way. Each is given by its turn, 0 for one that is upright.
pub fn filled(place: [f32; 4], turn: i16, before: Option<i16>, after: Option<i16>) -> [At; 4] {
    let mut out = corners(place, turn);
    let head = |foot: f32, turn: i16| foot + if turn == 0 { 0. } else { along(turn, place[3]) };
    if before == Some(0) {
        out[0].0 = out[0].0.min(head(place[0], 0));
    }
    if let Some(after) = after {
        out[1].0 = out[1].0.max(head(out[2].0, after));
    }
    out
}

/// Where the middle of its words is. `room` is what they take as they stand, `tall` a line of them, `y` where the middle is up and down, and `pad` what they keep off the side.
pub fn middle([x, y0, w, h]: [f32; 4], turn: i16, side: u8, tall: f32, y: f32, pad: f32) -> At {
    let sin = f32::from(turn).to_radians().sin().abs();
    let across = w * sin;
    // Straight across from the left side to the middle of the line.
    let off = match side {
        0 => pad + tall / 2.,
        1 => across / 2.,
        _ => across - pad - tall / 2.,
    };
    (x + along(turn, y0 + h - y) + off / sin, y)
}

/// Its lines, `end` being the last of cells made one, taken out of those of the grid: what is at its head and at its sides. The side it shares with a cell after it that slants too is that one's. Each as parts to be drawn: from where to where, and how thick.
pub fn lines(edges: &mut Edges, (r, c): (u32, u32), end: (u32, u32), place: [f32; 4], turn: i16, next: bool, zoom: f32) -> Vec<(BorderLine, Vec<(At, At, f32)>)> {
    let [a, b, d, e] = corners(place, turn);
    let (r1, c1) = end;
    let mut out = Vec::new();
    // The grid's own line is the last before a cell.
    let back = |p: At| (p.0 - 0.5 * zoom.max(0.75), p.1 - 0.5 * zoom.max(0.75));
    let mut put = |l: Option<BorderLine>, from: At, to: At| {
        if let Some(l) = l {
            out.push((l, parts(&l, back(from), back(to), zoom)));
        }
    };
    // Cells made one have one line at each side, whatever number of them it is of.
    put((c..=c1).filter_map(|c| edges.take_across(r, c)).last(), a, b);
    put((r..=r1).filter_map(|r| edges.take_down(c, r)).last(), e, a);
    if !next {
        put((r..=r1).filter_map(|r| edges.take_down(c1 + 1, r)).last(), d, b);
    }
    out
}

/// A line of a style between two points, in the pieces that are drawn.
fn parts(l: &BorderLine, from: At, to: At, zoom: f32) -> Vec<(At, At, f32)> {
    let (w, one) = wide(l.style, zoom);
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let long = dx.hypot(dy);
    if long < 0.01 {
        return Vec::new();
    }
    let (ux, uy) = (dx / long, dy / long);
    let on = |t: f32, off: f32| (from.0 + ux * t - uy * off, from.1 + uy * t + ux * off);
    if l.style == gridcraft_model::BorderStyle::Double {
        let off = (w - one) / 2.;
        return vec![(on(0., -off), on(long, -off), one), (on(0., off), on(long, off), one)];
    }
    let Some(beat) = beat(l.style) else { return vec![(on(0., 0.), on(long, 0.), w)] };
    let mut out = Vec::new();
    let mut at = 0.;
    while at < long {
        for pair in beat.chunks(2) {
            if at < long {
                out.push((on(at, 0.), on((at + pair[0] * one).min(long), 0.), w));
            }
            at += (pair[0] + pair[1]) * one;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use gridcraft_model::{BorderStyle, Color};

    fn near(a: At, b: At) -> bool {
        (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
    }

    #[test]
    fn a_cell_stands_on_its_foot_and_leans_with_its_words() {
        let place = [100., 50., 80., 60.];
        // Up to the right, as far along as it is tall, and down to the right, as far back.
        assert!(near(corners(place, 45)[0], (160., 50.)) && near(corners(place, 45)[3], (100., 110.)));
        assert!(near(corners(place, -45)[0], (40., 50.)) && near(corners(place, -45)[2], (180., 110.)));
        assert!(slants(1) && slants(-89) && !slants(90) && !slants(-90) && !slants(0) && !slants(255));
        // In the middle of it the words are in the middle of the leaning cell.
        assert!(near(middle(place, 45, 1, 10., 80., 1.), (100. + 30. + 40., 80.)));
        // At the left they are beside that side, whichever way it leans.
        let (l, r) = (middle(place, 45, 0, 10., 110., 1.), middle(place, 45, 2, 10., 110., 1.));
        assert!((l.0 - 100. - 6. * 2f32.sqrt()).abs() < 0.01 && (180. - r.0 - 6. * 2f32.sqrt()).abs() < 0.01);
    }

    #[test]
    fn no_gap_is_left_between_two_fills() {
        let place = [100., 50., 80., 60.];
        let heads = |b, a| { let f = filled(place, 45, b, a); (f[0].0.round(), f[1].0.round()) };
        assert_eq!(heads(None, None), (160., 240.));
        assert_eq!(heads(None, Some(30)), (160., 284.));
        assert_eq!(heads(Some(0), Some(0)), (100., 240.));
        assert_eq!(heads(None, Some(-45)), (160., 240.));
    }

    #[test]
    fn a_side_two_cells_share_is_drawn_once() {
        let line = |style| BorderLine { style, color: Color::Auto };
        let (thin, dash) = (line(BorderStyle::Thin), line(BorderStyle::Dashed));
        let mut e = Edges::default();
        e.cell((1, 1), (1, 1), &[thin, thin, thin, thin]);
        e.cell((1, 2), (1, 2), &[thin, thin, thin, dash]);
        let first = lines(&mut e, (1, 1), (1, 1), [0., 0., 50., 20.], 45, true, 1.);
        let second = lines(&mut e, (1, 2), (1, 2), [50., 0., 50., 20.], 45, false, 1.);
        assert_eq!((first.len(), second.len()), (2, 3));
        // Their feet are the grid's still.
        assert!(!e.is_empty() && e.take_across(2, 1).is_some() && e.take_across(2, 2).is_some() && e.is_empty());
    }
}
