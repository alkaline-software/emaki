//! Where a view goes, and when it stays: one rule for every kind of file.
//!
//! A view moves for three things: the person scrolls, the caret goes where it is not seen, or they jump to a place (a match of the find, a heading, a comment, a page). Choosing everything, and changing how what is chosen looks, move it by nothing.

/// How far under the top of its room a place jumped to stands, as a part of the room: under what leads up to it, with most of what follows in sight.
const UNDER: f64 = 0.25;
/// Under this part of the room a place in sight is brought up all the same: at the foot nothing of what follows it shows.
const LOW: f64 = 0.8;
/// The room over a place in sight, for the find's card, which hangs over the top.
const OVER: f64 = 56.;

/// Where a view that is `room` tall and scrolled to `at` goes for a place jumped to, from `top` to `bottom` of the whole: none while it is well in sight. The caller holds it to the ends of what it scrolls.
pub fn jump(top: f64, bottom: f64, at: f64, room: f64) -> Option<f64> {
    if room <= 0. {
        return None;
    }
    let seen = top >= at + OVER.min(room / 6.) && bottom <= at + (room * LOW).max(room - 160.);
    (!seen).then(|| (top - room * UNDER).max(0.))
}

/// Whether any of what is chosen, from `top` to `bottom`, is in sight: then the view has no reason to go to its end.
pub fn seen(top: f64, bottom: f64, at: f64, room: f64) -> bool {
    bottom > at && top < at + room
}

/// What the find has found, over its letters, and the one it stands on, which is the one looked for: in every kind of file the same two.
pub const FOUND: u32 = 0xffc7_004e;
pub const HERE: u32 = 0xff7b_0291;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_jumped_to_stands_in_the_upper_part() {
        // Out of sight under and over it, and at the very foot.
        assert_eq!(jump(3000., 3020., 0., 1000.), Some(2750.));
        assert_eq!(jump(3000., 3020., 5000., 1000.), Some(2750.));
        assert_eq!(jump(970., 990., 0., 1000.), Some(720.));
        // Under the find's card.
        assert_eq!(jump(1010., 1030., 1000., 1000.), Some(760.));
        // Well in sight, nothing moves.
        assert_eq!(jump(500., 520., 0., 1000.), None);
        // By the file's start there is no more to go.
        assert_eq!(jump(100., 120., 900., 1000.), Some(0.));
        assert_eq!(jump(100., 120., 0., 0.), None);
    }

    #[test]
    fn a_choice_in_sight_holds_the_view() {
        assert!(seen(0., 90000., 4000., 800.));
        assert!(!seen(0., 100., 4000., 800.));
        assert!(!seen(5000., 5100., 4000., 800.));
    }
}
