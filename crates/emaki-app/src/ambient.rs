//! The clock that everything moving while something is at work runs on:
//! the agent's mark turning, the dots of commands and subagents breathing, an
//! outline row waiting for its label, a spinner. Each is drawn where the
//! clock stands (`phase`), and while one was drawn it is drawn again a step
//! later (`Ambient`, `after_frame`): about 30 steps a second, 20 while
//! another app is in use.
//!
//! What moves is made in a `live`, and a step of the clock makes it again by
//! itself: the rest of the frame stays as it was, nothing is laid out and no
//! view is told. `phase` asked anywhere else has the window drawn whole at
//! every step, which for one mark of 14 points took a seventh of a core for
//! as long as an agent worked, and all of one over a long list.
//!
//! An animation that repeats (`Animation::repeat`) asks for every frame the
//! display has, and the window is drawn whole at each: a mark of 14 points
//! turning held the window at 60 frames a second for as long as an agent
//! worked, a fifth of a core and as much again of the window server's.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use emaki_core::model::AgentId;
use gpui::{AnyElement, App, Bounds, ContentMask, Context, Entity, Hsla, IntoElement, ParentElement as _, Pixels, Render, Styled as _, Window, canvas, div};
use crate::found::Finds;
use gpui_component::{Icon, IconName, Sizable as _, text::KeptViews};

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
pub fn live<E: IntoElement>(build: impl Fn(&mut Window, &mut App) -> E + 'static) -> gpui::Live {
    gpui::live(move |window, cx| {
        let _in = InLive::enter();
        build(window, cx)
    })
}

/// The mark of something being waited for: a broken ring, turning.
pub fn spinner(size: Pixels, color: Hsla) -> gpui::Live {
    turning(|| Icon::new(IconName::LoaderCircle), size, color)
}

/// An icon turning while what it stands for is under way.
pub fn turning(icon: impl Fn() -> Icon + 'static, size: Pixels, color: Hsla) -> gpui::Live {
    live(move |_, _| div().flex_shrink_0().size(size).child(icon().with_size(size).text_color(color).rotate(gpui::Radians(phase(Duration::from_millis(900)) * std::f32::consts::TAU))))
}

/// A square of `size` that goes by the clock, painted by `paint` in its
/// bounds and again by itself at every step.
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
pub fn phase(period: Duration) -> f32 {
    let step = if IN_LIVE.with(Cell::get) { Step::Live } else { Step::Whole };
    WANTED.with(|w| w.set(w.get().max(step)));
    let p = period.as_secs_f64();
    (EPOCH.with(|e| e.elapsed().as_secs_f64()) % p / p) as f32
}

/// gpui's `pulsating_between`, a breath from `min` to `max` and back, at
/// the clock's phase `t`.
pub fn pulse(min: f32, max: f32, t: f32) -> f32 {
    let s = (t * std::f32::consts::TAU).sin();
    let breath = (s * s * s + s) / 2.;
    min + (breath + 1.) / 2. * (max - min)
}

/// The window's step on the clock. A view of no size, so its notify draws
/// the window again without telling the workbench: the views the window
/// keeps between frames are drawn afresh when the workbench changes, and a
/// step changes nothing in them.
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

/// A frame, for what the workbench draws afresh at every frame anyway
/// (the terminal panel's screen): asked of the clock's view, so what the
/// window keeps between frames is not drawn again with it.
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

/// The marks at work in a view the window keeps between frames, where its
/// last drawing put them, each with the clip it was drawn under: painted
/// after the view at every frame, on the clock (`paint`), so a step of the
/// clock does not draw the view again. A view drawn afresh at every step
/// for one mark that turns in it saved nothing by being kept.
#[derive(Clone, Default)]
pub struct Marks(Rc<RefCell<Vec<(AgentId, Hsla, Bounds<Pixels>, Bounds<Pixels>)>>>);

impl Marks {
    /// Before the view is drawn again: its marks are where that drawing
    /// puts them.
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    pub fn paint(&self, window: &mut Window, cx: &mut App) {
        for (agent, color, bounds, clip) in self.0.borrow().iter().copied() {
            window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                window.paint_live(cx, move |window, cx| {
                    let _in = InLive::enter();
                    crate::workbench::paint_agent_glyph(agent, color, bounds, window, cx)
                })
            });
        }
    }
}

thread_local! {
    static WITHIN: RefCell<Option<Here>> = const { RefCell::new(None) };
}

/// Where a kept view's text views are kept and its marks at work go, and
/// the words being found in it.
type Here = (Option<KeptViews>, Marks, Option<Finds>);

/// While a kept view's content is made.
pub struct Within(Option<Here>);

impl Within {
    pub fn enter(kept: Option<KeptViews>, marks: Marks, finds: Option<Finds>) -> Self {
        Self(WITHIN.with(|w| w.borrow_mut().replace((kept, marks, finds))))
    }

    /// The kept view whose content is made now, entered again for a part of
    /// it that is made later in the frame (`stretch`).
    pub fn later() -> impl Fn() -> Self {
        let here = WITHIN.with(|w| w.borrow().clone());
        move || Self(WITHIN.with(|w| std::mem::replace(&mut *w.borrow_mut(), here.clone())))
    }
}

impl Drop for Within {
    fn drop(&mut self) {
        WITHIN.with(|w| *w.borrow_mut() = self.0.take());
    }
}

/// Where a text view made now is kept, in a kept view.
pub fn kept_here() -> Option<KeptViews> {
    WITHIN.with(|w| w.borrow().as_ref().and_then(|(k, ..)| k.clone()))
}

/// What the find bar lights in the text of this id, in a kept view it finds in.
pub fn find_here(id: &str) -> Option<gpui_component::text::TextFind> {
    WITHIN.with(|w| w.borrow().as_ref().and_then(|(.., f)| f.clone()))?.of(id)
}

/// In a kept view, a place for a mark at work of `size`, which the view's
/// marks paint; elsewhere None.
pub fn mark_place(agent: AgentId, size: Pixels, color: Hsla) -> Option<AnyElement> {
    let marks = WITHIN.with(|w| w.borrow().as_ref().map(|(_, m, _)| m.clone()))?;
    Some(
        div()
            .size(size)
            .flex_shrink_0()
            .child(canvas(move |bounds, window, _| marks.0.borrow_mut().push((agent, color, bounds, window.content_mask().bounds)), |_, _, _, _| {}).size_full())
            .into_any_element(),
    )
}
