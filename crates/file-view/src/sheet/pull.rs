//! A grid pulled past its edges, as a Mac's lists stretch at their ends.
//! While fingers are on the pad the cells follow them out, for as long as
//! they push; lifted, the cells come back. What has no fingers behind it (a
//! mouse's wheel, the momentum after they lift) bounces by itself.

use std::time::Duration;

use super::*;

/// The most the cells stand off; how long a pull holds after its last step,
/// and at the most after its first; how long it takes to come back; and the
/// pause that ends a stroke, after which a step pulls again.
const BAND: f32 = 24.;
const HOLD: Duration = Duration::from_millis(40);
const HOLD_MOST: Duration = Duration::from_millis(120);
const BACK: Duration = Duration::from_millis(160);
const QUIET: Duration = Duration::from_millis(90);
/// How long fingers on the pad may hold a pull with no step before it is
/// let go all the same, should their lifting never be heard.
const HOLD_TOUCH: Duration = Duration::from_millis(1500);

/// How far each way, the first and last steps of the stroke, once let go
/// when and from where it comes back, and whether fingers are on the pad.
#[derive(Clone, Copy, Default)]
pub(super) struct Pull {
    x: f32,
    y: f32,
    first: Option<Instant>,
    last: Option<Instant>,
    back: Option<(Instant, (f32, f32))>,
    touch: bool,
    /// When the timer set for a hold's end fires.
    wake: Option<Instant>,
}

/// What a pull moves the cells by: all of a little, less and less of more,
/// never `BAND`.
fn band(pull: f32) -> f32 {
    pull * BAND / (pull.abs() + BAND)
}

/// The pull that moves the cells by `b`.
fn unband(b: f32) -> f32 {
    let b = b.clamp(-BAND * 0.99, BAND * 0.99);
    b * BAND / (BAND - b.abs())
}

impl SheetPane {
    /// A scroll step: what of it goes past an edge the cells stand at pulls
    /// them that way.
    pub(super) fn pull_on(&self, at: (f64, f64), most: (f64, f64), (dx, dy): (f32, f32), phase: TouchPhase) {
        let past = |at: f64, d: f32, most: f64| {
            let to = at - d as f64;
            if to < 0. && d > 0. {
                (-to).min(d as f64) as f32
            } else if to > most && d < 0. {
                (most - to).max(d as f64) as f32
            } else {
                0.
            }
        };
        let (px_, py_) = (if most.0 > 0. { past(at.0, dx, most.0) } else { 0. }, past(at.1, dy, most.1));
        let now = Instant::now();
        let mut g = self.pull.get();
        let pushing = px_ != 0. || py_ != 0.;
        match phase {
            TouchPhase::Started => {
                g.touch = true;
                g.last = None;
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                g.touch = false;
                if g.back.is_none() && (g.x != 0. || g.y != 0.) {
                    g.back = Some((now, (band(g.x), band(g.y))));
                }
                g.last = Some(now);
                self.pull.set(g);
                return;
            }
            TouchPhase::Moved => {}
        }
        let still = g.last.is_some_and(|l| now.duration_since(l) < QUIET);
        if g.back.is_some() {
            // Let go: what goes on pushing with no pause and no fingers (a
            // flick's momentum) pulls nothing. A step that pushes nowhere
            // ends that, and so does a pause or a touch.
            if pushing && still && !g.touch {
                g.last = Some(now);
                self.pull.set(g);
                return;
            }
            if !pushing {
                g.last = None;
                self.pull.set(g);
                return;
            }
            let (bx, by) = self.pull_band();
            g = Pull { x: unband(bx), y: unband(by), touch: g.touch, ..Default::default() };
        }
        let turned = |pull: f32, d: f32| pull != 0. && d != 0. && d.signum() == -pull.signum();
        if turned(g.x, dx) || turned(g.y, dy) {
            g.back = Some((now, (band(g.x), band(g.y))));
            g.last = Some(now);
            self.pull.set(g);
            return;
        }
        if !pushing {
            self.pull.set(g);
            return;
        }
        g.x += px_;
        g.y += py_;
        g.first.get_or_insert(now);
        g.last = Some(now);
        self.pull.set(g);
    }

    /// Whether the cells, standing off their place, are moving and want the
    /// next frame: only on their way back. Held, nothing moves until the
    /// hold ends, so a timer draws the window once then.
    pub(super) fn pull_wake(&self, cx: &mut Context<Self>) -> bool {
        let mut g = self.pull.get();
        if g.back.is_some() {
            return true;
        }
        let Some(last) = g.last else { return false };
        let now = Instant::now();
        let due = if g.touch { last + HOLD_TOUCH } else { (last + HOLD).min(g.first.map_or(last + HOLD, |f| f + HOLD_MOST)) };
        if g.wake.is_some_and(|w| w > now) {
            return false;
        }
        g.wake = Some(due);
        self.pull.set(g);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(due.saturating_duration_since(Instant::now())).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        false
    }

    /// How far the cells and heads stand off their place now.
    pub(super) fn pull_band(&self) -> (f32, f32) {
        let mut g = self.pull.get();
        let now = Instant::now();
        if g.back.is_none() && (g.x != 0. || g.y != 0.) {
            let since = g.last.map(|l| now.duration_since(l)).unwrap_or_default();
            let let_go = if g.touch { since >= HOLD_TOUCH } else { since >= HOLD || g.first.is_some_and(|f| now.duration_since(f) >= HOLD_MOST) };
            if let_go {
                g.back = Some((now, (band(g.x), band(g.y))));
                self.pull.set(g);
            }
        }
        match g.back {
            Some((at, (bx, by))) => {
                let t = (now.duration_since(at).as_secs_f32() / BACK.as_secs_f32()).min(1.);
                let k = (1. - t).powi(3);
                (bx * k, by * k)
            }
            None => (band(g.x), band(g.y)),
        }
    }
}
