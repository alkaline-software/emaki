//! The slides as pictures, drawn off the main thread. A picture is known
//! by the slide it is of (`Arc<Slide>`: the engine makes a new one of the
//! slide an edit touches and leaves every other as it is), so after a word
//! is typed one slide is drawn again and no other. What is asked for while
//! one is being drawn waits for it, the newest alone, and the picture
//! there was stays until the new one is in.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use deckcraft_model::{Master, Presentation, ShapeId, Slide, SlideId};
use gpui::{App, Context, RenderImage};

/// How long a frame waits for the slide showing: a plain one drawn in this
/// time is never a frame behind what was typed on it.
const WAIT: Duration = Duration::from_millis(7);
/// The widest a whole slide is drawn. Nearer than that, the part in view
/// is drawn by itself over it.
pub const WHOLE: u32 = 2400;
/// How many slides are kept at the size of the stage: the one showing, those beside it and the last one left. Each is thirteen megabytes, and as much again on the graphics card.
const KEPT: usize = 4;
/// How many small ones are kept beyond those asked for.
const KEPT_SMALL: usize = 48;

/// What a picture is of.
#[derive(Clone)]
pub struct Of {
    slide: Arc<Slide>,
    masters: Vec<Arc<Master>>,
    /// Its place in the deck, which its own number is drawn from.
    at: usize,
    /// How wide the whole slide is, in pixels.
    pub wide: u32,
    /// With the words that ask for words in an empty place.
    edit: bool,
    /// The empty place the caret is in, which no longer asks for words.
    quiet: Option<ShapeId>,
    /// The part of it drawn, in pixels of the whole; none is all of it.
    pub part: Option<[i32; 4]>,
}

impl Of {
    pub fn new(deck: &Presentation, at: usize, wide: u32, edit: bool) -> Option<Of> {
        Some(Of { slide: deck.slides.get(at)?.clone(), masters: deck.masters.clone(), at, wide: wide.max(8), edit, quiet: None, part: None })
    }

    /// A shape of the slide as it is drawn.
    pub fn shape(&self, id: ShapeId) -> Option<&deckcraft_model::Shape> {
        self.slide.shape(id)
    }

    pub fn hushed(self, quiet: Option<ShapeId>) -> Of {
        Of { quiet, ..self }
    }

    fn same_slide(&self, other: &Of) -> bool {
        Arc::ptr_eq(&self.slide, &other.slide) && self.at == other.at && self.edit == other.edit && self.quiet == other.quiet && self.masters.len() == other.masters.len() && self.masters.iter().zip(&other.masters).all(|(a, b)| Arc::ptr_eq(a, b))
    }

    pub fn is(&self, other: &Of) -> bool {
        self.same_slide(other) && self.wide == other.wide && self.part == other.part
    }
}

#[derive(Clone)]
pub struct Shot {
    pub of: Of,
    pub image: Arc<RenderImage>,
}

/// A picture of the engine's as the toolkit takes one: blue first.
pub fn image(shot: deckcraft_render::Image) -> Option<Arc<RenderImage>> {
    let mut pixels = shot.pixels;
    crate::widgets::blue_first(&mut pixels);
    let buffer = image::RgbaImage::from_raw(shot.width, shot.height, pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// How many threads a large picture is drawn on.
pub fn threads() -> u16 {
    std::thread::available_parallelism().map_or(0, |n| (n.get() / 2).min(6) as u16)
}

fn draw(deck: &Presentation, of: &Of) -> Option<Arc<RenderImage>> {
    let scale = of.wide as f64 / deck.slide_size.width.max(1.);
    let tall = (deck.slide_size.height * scale).round().max(1.) as u32;
    let (offset, size) = match of.part {
        Some([x, y, w, h]) => ((-x as f64, -y as f64), (w.max(1) as u32, h.max(1) as u32)),
        None => ((0., 0.), (of.wide, tall)),
    };
    let threads = if size.0 > 900 { threads() } else { 0 };
    let shot = deckcraft_render::render_slide(deck, of.at, &deckcraft_render::RenderOpts { scale, edit: of.edit, skip_text: of.quiet, offset, size: Some(size), threads, ..Default::default() });
    image(shot)
}

/// Where the pictures of a view are kept, and what is being drawn.
#[derive(Default)]
pub struct Shots {
    /// The slides at the size of the stage, the one used last at the end.
    stage: Vec<Shot>,
    /// The part in view of a slide larger than is drawn whole.
    near: Option<Shot>,
    small: HashMap<SlideId, Shot>,
    stage_busy: bool,
    small_busy: bool,
}

/// What a view has of its own to keep pictures in.
pub trait Draws: Sized + 'static {
    fn shots(&mut self) -> &mut Shots;
}

fn drop_shot(shot: Shot, cx: &mut App) {
    // The frame being painted may still have it.
    cx.defer(move |cx| cx.drop_image(shot.image, None));
}

impl Shots {
    pub fn let_go(&mut self, cx: &mut App) {
        for shot in self.stage.drain(..).chain(self.near.take()).chain(self.small.drain().map(|(_, s)| s)) {
            drop_shot(shot, cx);
        }
    }

    /// Slides no longer in the deck.
    pub fn sweep(&mut self, deck: &Presentation, cx: &mut App) {
        let gone: Vec<SlideId> = self.small.keys().filter(|id| deck.slide_index(**id).is_none()).copied().collect();
        for id in gone {
            if let Some(shot) = self.small.remove(&id) {
                drop_shot(shot, cx);
            }
        }
    }

    /// The slide showing: its picture, the last there was of it, or the
    /// small one until it has one.
    pub fn on_stage(&self, id: SlideId) -> Option<&Shot> {
        self.stage.iter().rev().find(|s| s.of.slide.id == id).or_else(|| self.small.get(&id))
    }

    /// The part in view, while it is of the slide as it is.
    pub fn near(&self, whole: &Of) -> Option<&Shot> {
        self.near.as_ref().filter(|s| s.of.same_slide(whole) && s.of.wide == whole.wide)
    }

    pub fn small(&self, id: SlideId) -> Option<&Shot> {
        self.small.get(&id)
    }

    fn take(&mut self, shot: Shot, cx: &mut App) {
        if shot.of.part.is_some() {
            if let Some(old) = self.near.replace(shot) {
                drop_shot(old, cx);
            }
            return;
        }
        if let Some(ix) = self.stage.iter().position(|s| s.of.slide.id == shot.of.slide.id) {
            drop_shot(self.stage.remove(ix), cx);
        }
        self.stage.push(shot);
        if self.stage.len() > KEPT {
            drop_shot(self.stage.remove(0), cx);
        }
    }
}

/// Has the first of `wants` with no picture drawn, then the next: the
/// slide showing first, and the ones beside it after, so paging finds
/// them there.
pub fn want_stage<V: Draws>(view: &mut V, deck: &Arc<Presentation>, wants: Vec<Of>, cx: &mut Context<V>) {
    let shots = view.shots();
    if shots.stage_busy {
        return;
    }
    let first = wants.first().cloned();
    let Some(of) = wants.into_iter().find(|w| !shots.stage.iter().chain(&shots.near).any(|s| s.of.is(w))) else { return };
    let now = first.is_some_and(|f| f.is(&of));
    let (deck, what) = (deck.clone(), of.clone());
    let task = cx.background_executor().spawn(async move { draw(&deck, &what) });
    let waited = cx.foreground_executor().block_with_timeout(if now { WAIT } else { Duration::ZERO }, task);
    match waited {
        Ok(Some(image)) => view.shots().take(Shot { of, image }, cx),
        Ok(None) => {}
        Err(rest) => {
            view.shots().stage_busy = true;
            cx.spawn(async move |this, cx| {
                let image = rest.await;
                let _ = this.update(cx, |this, cx| {
                    this.shots().stage_busy = false;
                    if let Some(image) = image {
                        this.shots().take(Shot { of, image }, cx);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }
}

/// Has the small pictures of `wants` drawn, a few at a time, in the order
/// asked.
pub fn want_small<V: Draws>(view: &mut V, deck: &Arc<Presentation>, wants: Vec<Of>, cx: &mut Context<V>) {
    let shots = view.shots();
    if shots.small_busy {
        return;
    }
    if shots.small.len() > KEPT_SMALL + wants.len() {
        // Those scrolled away from: a deck of hundreds would keep them all.
        let asked: std::collections::HashSet<SlideId> = wants.iter().map(|w| w.slide.id).collect();
        let far: Vec<SlideId> = shots.small.keys().filter(|id| !asked.contains(id)).copied().collect();
        for shot in far.iter().filter_map(|id| shots.small.remove(id)).collect::<Vec<_>>() {
            drop_shot(shot, cx);
        }
    }
    let shots = view.shots();
    let due: Vec<Of> = wants.into_iter().filter(|w| !shots.small.get(&w.slide.id).is_some_and(|s| s.of.is(w))).take(4).collect();
    if due.is_empty() {
        return;
    }
    shots.small_busy = true;
    let deck = deck.clone();
    let task = cx.background_executor().spawn(async move { due.into_iter().filter_map(|of| draw(&deck, &of).map(|image| Shot { of, image })).collect::<Vec<_>>() });
    cx.spawn(async move |this, cx| {
        let drawn = task.await;
        let _ = this.update(cx, |this, cx| {
            this.shots().small_busy = false;
            for shot in drawn {
                if let Some(old) = this.shots().small.insert(shot.of.slide.id, shot) {
                    drop_shot(old, cx);
                }
            }
            cx.notify();
        });
    })
    .detach();
}
