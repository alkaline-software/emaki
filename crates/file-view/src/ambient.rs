//! The clock that everything moving while something is at work runs on:
//! a spinner, a mark turning, dots breathing. Each is drawn where the
//! clock stands (`phase`), and while one was drawn it is drawn again a step
//! later (`after_frame`): about 30 steps a second, 20 while another app is in
//! use.
//!
//! What moves is made in a `live`, and a step of the clock makes it again by
//! itself: the rest of the frame stays as it was, nothing is laid out and no
//! view is told. `phase` asked anywhere else has the window drawn whole at
//! every step, which for one mark of 14 points took a seventh of a core for
//! as long as it turned, and all of one over a long list; a debug build says so (gpui's `waste.rs`).
//!
//! Never `Animation::repeat` for this. A repeating animation asks for
//! every frame the display has, and the window is drawn whole at each. A
//! transition (a fold, a card coming up) still runs on gpui's own clock, and
//! is over in a moment.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, App, Bounds, Context, Entity, Hsla, IntoElement, ParentElement as _, Pixels, Render, Styled as _, Window, canvas, div};

thread_local! {
    static EPOCH: Instant = Instant::now();
    static WANTED: Cell<Step> = const { Cell::new(Step::None) };
    static IN_LIVE: Cell<bool> = const { Cell::new(false) };
}

/// The wait for the next step, while the window is in use and while it is
/// not. Longer than what the Mac's window takes for frames one after another
/// (`FRAMES_QUICK`, 30 ms), so the display is not listened to for a mark.
const STEP: Duration = Duration::from_millis(33);
const STEP_AWAY: Duration = Duration::from_millis(50);

/// What a step of the clock takes: nothing (nothing on it was drawn), what
/// is in a `live` made again, or the window drawn whole.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Step {
    #[default]
    None,
    Live,
    Whole,
}

/// An element that goes by the clock, made again by itself at every step.
/// What `build` makes has one size and one shape whatever the phase
/// (`gpui::live`), and takes no press. The phase is asked for as it is built:
/// what asks as it is painted is a `live_paint`.
#[allow(dead_code)] // the studio's, for a motion that repeats
pub fn live<E: IntoElement>(build: impl Fn(&mut Window, &mut App) -> E + 'static) -> gpui::Live {
    gpui::live(move |window, cx| {
        let _in = InLive::enter();
        build(window, cx)
    })
}

/// A square of `size` that goes by the clock, painted by `paint` in its
/// bounds and again by itself at every step.
#[allow(dead_code)] // the studio's, for a mark that is painted
pub fn live_paint(size: Pixels, paint: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static) -> AnyElement {
    let paint = Rc::new(paint);
    let mark = canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            window.paint_live(cx, move |window, cx| {
                let _in = InLive::enter();
                paint(bounds, window, cx)
            })
        },
    );
    div().size(size).flex_shrink_0().child(mark.size_full()).into_any_element()
}

/// Something painted that goes by the clock, from inside a paint: `paint` again by itself at every step.
pub fn paint_live(window: &mut Window, cx: &mut App, paint: impl Fn(&mut Window, &mut App) + 'static) {
    window.paint_live(cx, move |window, cx| {
        let _in = InLive::enter();
        paint(window, cx)
    })
}

struct InLive(bool);

impl InLive {
    fn enter() -> Self {
        Self(IN_LIVE.with(|l| l.replace(true)))
    }
}

impl Drop for InLive {
    fn drop(&mut self) {
        IN_LIVE.with(|l| l.set(self.0));
    }
}

/// Where a motion `period` long stands now, from 0 to 1, and a note that
/// something on the clock was drawn in this frame.
#[allow(dead_code)] // the studio's, for a motion that repeats
pub fn phase(period: Duration) -> f32 {
    let step = if IN_LIVE.with(Cell::get) { Step::Live } else { Step::Whole };
    WANTED.with(|w| w.set(w.get().max(step)));
    let p = period.as_secs_f64();
    (EPOCH.with(|e| e.elapsed().as_secs_f64()) % p / p) as f32
}

/// The window's step on the clock: a view of no size, so its notify draws
/// the window again without telling the main view, and what the window
/// keeps between frames (`AnyView::cached`) is not drawn afresh with it.
#[derive(Default)]
pub struct Ambient {
    due: bool,
    /// What the last whole frame drawn wants of the next step, and whether
    /// one was drawn since the step now due was asked for.
    wanted: Step,
    drawn: bool,
}

impl Render for Ambient {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// A frame that is not a change (a terminal's new lines): asked of the clock's
/// view, which draws the window and tells the main view nothing.
#[allow(dead_code)] // for a product with a cursor or a terminal; the sample has none
pub fn redraw(ambient: &Entity<Ambient>, cx: &mut App) {
    ambient.update(cx, |_, cx| cx.notify());
}

/// At the end of a frame, from the last thing it paints: when something
/// on the clock was drawn in it, the next step is asked for.
pub fn after_frame(ambient: &Entity<Ambient>, window: &Window, cx: &mut App) {
    let wanted = WANTED.with(|w| w.take());
    ambient.update(cx, |a, _| (a.wanted, a.drawn) = (wanted, true));
    step(ambient, wanted, window, cx);
}

/// The next step, a moment from now, when one is wanted and none is due.
fn step(ambient: &Entity<Ambient>, wanted: Step, window: &Window, cx: &mut App) {
    if wanted == Step::None {
        return;
    }
    let wait = if window.is_window_active() { STEP } else { STEP_AWAY };
    let window = window.window_handle();
    ambient.update(cx, |a, cx| {
        if std::mem::replace(&mut a.due, true) {
            return;
        }
        a.drawn = false;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = window.update(cx, |_, window, cx| {
                let Some(ambient) = this.upgrade() else { return };
                if ambient.read(cx).wanted == Step::Whole {
                    return whole(&ambient, cx);
                }
                window.request_live_step(move |moved, window, cx| {
                    let stepped = WANTED.with(|w| w.take());
                    if !moved {
                        return whole(&ambient, cx);
                    }
                    let wanted = ambient.update(cx, |a, _| {
                        a.due = false;
                        if a.drawn { a.wanted } else { stepped }
                    });
                    step(&ambient, wanted, window, cx);
                });
            });
        })
        .detach();
    });
}

/// The step that draws the window: `after_frame` asks for the next.
fn whole(ambient: &Entity<Ambient>, cx: &mut App) {
    ambient.update(cx, |a, cx| {
        a.due = false;
        cx.notify();
    });
}

/// How long a caret is lit, and how long it is not.
pub const BLINK: Duration = Duration::from_millis(530);

/// A caret's blink. A turn paints the caret again by itself
/// (`Window::paint_live`) and draws nothing else. The next turn is asked for by
/// the caret as it is painted and by nothing else, so no clock runs for one in
/// a tab behind, in a pane without the keyboard or in a window behind another's.
#[derive(Clone)]
pub struct Blink(Rc<Clock>);

struct Clock {
    /// When it was last moved: it is lit from then on.
    at: Cell<Instant>,
    /// A turn is waited for.
    due: Cell<bool>,
    /// It was painted since the last turn was asked for.
    seen: Cell<bool>,
}

/// So many turns running with no caret painted, and its clock stops. One is
/// not enough: a window drawn whole for something else may put back a view it
/// keeps, caret and all, and paint nothing of it.
const UNSEEN: usize = 3;

impl Default for Blink {
    fn default() -> Self {
        Blink(Rc::new(Clock { at: Cell::new(Instant::now()), due: Cell::new(false), seen: Cell::new(false) }))
    }
}

impl Blink {
    /// The caret moved, or something was typed at it.
    pub fn moved(&self) {
        self.0.at.set(Instant::now());
    }

    /// The caret to be painted, where `here` is one: none in a window behind
    /// another's.
    pub fn caret(&self, here: bool, window: &Window) -> Option<Blink> {
        (here && (crate::viewer::lit() || window.is_window_active())).then(|| self.clone())
    }

    /// The caret painted by `paint` in `ink`, or in nearly nothing while it is
    /// out, so what is painted is alike at every turn.
    pub fn paint(&self, ink: Hsla, window: &mut Window, cx: &mut App, paint: impl Fn(Hsla, &mut Window) + 'static) {
        let clock = self.0.clone();
        window.paint_live(cx, move |window, _| {
            clock.seen.set(true);
            let lit = crate::viewer::lit() || turn(clock.at.get().elapsed()).0;
            paint(if lit { ink } else { ink.opacity(1. / 1024.) }, window);
        });
        if !self.0.due.replace(true) {
            wait(self.0.clone(), 0, window, cx);
        }
    }
}

/// The caret's next turn, when it comes. `unseen` is how many went by with no
/// caret painted.
fn wait(clock: Rc<Clock>, unseen: usize, window: &Window, cx: &mut App) {
    let window = window.window_handle();
    let left = turn(clock.at.get().elapsed()).1;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(left).await;
        let _ = window.update(cx, |_, window, _| {
            clock.seen.set(false);
            window.request_live_step(move |fits, window, cx| {
                let unseen = if clock.seen.get() { 0 } else { unseen + 1 };
                if !fits {
                    // The draw paints it, and waits for its next turn.
                    clock.due.set(false);
                    window.refresh();
                } else if unseen < UNSEEN {
                    wait(clock, unseen, window, cx);
                } else {
                    clock.due.set(false);
                }
            });
        });
    })
    .detach();
}

/// Whether a caret is lit this long after it moved, and how long until it
/// turns.
fn turn(since: Duration) -> (bool, Duration) {
    let (whole, now) = (BLINK.as_millis(), since.as_millis());
    ((now / whole).is_multiple_of(2), Duration::from_millis((whole - now % whole) as u64 + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caret_turns_each_half_and_says_when_next() {
        let ms = Duration::from_millis;
        assert_eq!(turn(ms(0)), (true, ms(531)));
        assert_eq!(turn(ms(529)), (true, ms(2)));
        assert_eq!(turn(ms(530)), (false, ms(531)));
        assert_eq!(turn(ms(1060)), (true, ms(531)));
    }
}
