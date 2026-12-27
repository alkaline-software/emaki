//! Video and sound in a deck: put in from a file, trimmed, faded, begun as PowerPoint begins them, and played, on the slide being made and in the show (`show.rs`). What a clip is told to do is what the file says of it (`MediaClip`, and its own animations: one in the slide's order plays it, one a press on it begins stops and goes on). The player is `media.rs`.

use deckcraft_model::anim::{AnimClass, AnimStart, Animation};
use deckcraft_model::{MediaClip, MediaId};
use gpui_component::{Icon, Sizable as _};

use super::tools::Asked;
use super::*;
use crate::media;
use crate::menu::Entry;
use crate::ribbon::{call, does, menu, named, row, row_on, Hue, Set};
use crate::widgets::{swallow_click, Lights as _};

/// How loud a clip can be said to be, as PowerPoint has it.
const LOUD: [(&str, f64, &str, &str); 3] = [("low", 0.2, "icons/volume-low.svg", phrase("Low")), ("medium", 0.5, "icons/volume-mid.svg", phrase("Medium")), ("high", 0.8, "icons/volume.svg", phrase("High"))];
/// What sound is seen as on its slide, a speaker, and how large, in points.
const SPEAKER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 24 24"><path d="M4 9.2v5.6c0 .5.4.9.9.9H8l4.6 3.9c.6.5 1.5.1 1.5-.7V5.1c0-.8-.9-1.2-1.5-.7L8 8.3H4.9c-.5 0-.9.4-.9.9z" fill="#595959"/><path d="M16.6 9.2a4 4 0 0 1 0 5.6M18.9 6.9a7.2 7.2 0 0 1 0 10.2" fill="none" stroke="#595959" stroke-width="1.6" stroke-linecap="round"/></svg>"##;
const ICON: f64 = 64.;
/// How tall what plays a clip is, and how far under the clip.
const BAR: f32 = 32.;
const UNDER: f32 = 8.;

/// How a clip begins in a show.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Begins {
    InTurn,
    ByItself,
    Pressed,
}

impl Begins {
    const ALL: [(&'static str, Begins, &'static str, &'static str); 3] = [
        ("turn", Begins::InTurn, "icons/hand-finger.svg", phrase("In Click Sequence")),
        ("self", Begins::ByItself, "icons/arrow-bar-to-right.svg", phrase("Automatically")),
        ("press", Begins::Pressed, "icons/pointer.svg", phrase("When Clicked On")),
    ];

    pub(super) fn of(slide: &deckcraft_model::Slide, id: ShapeId) -> Begins {
        match slide.animations.iter().find(|a| plays(a, id)).map(|a| a.start) {
            Some(AnimStart::OnClick) => Begins::InTurn,
            Some(_) => Begins::ByItself,
            None => Begins::Pressed,
        }
    }
}

/// Whether an animation is the one that plays a clip in the slide's order.
fn plays(a: &Animation, id: ShapeId) -> bool {
    a.shape == id && a.class == AnimClass::Media && a.effect == "play" && a.trigger.is_none()
}

fn told(id: ShapeId, effect: &str, start: AnimStart, ms: u32) -> Animation {
    let preset = if effect == "play" { 1 } else { 2 };
    Animation { shape: id, class: AnimClass::Media, effect: effect.into(), option: String::new(), start, duration_ms: ms, preset_id: Some(preset), ..Default::default() }
}

/// How long a clip plays, trimmed.
pub(super) fn played_ms(m: &MediaClip) -> u32 {
    m.duration_ms.saturating_sub(m.trim_start_ms).saturating_sub(m.trim_end_ms)
}

/// What a file does not say of its clips, looked up in them: how long each is, and how large. Off the main thread, as the file is read.
pub(super) fn known(deck: &mut Presentation) {
    let mut seen: HashMap<MediaId, Option<media::Probe>> = HashMap::new();
    for n in 0..deck.slides.len() {
        if !deck.slides[n].shapes.iter().any(|s| matches!(&s.kind, ShapeKind::Media(m) if m.duration_ms == 0)) {
            continue;
        }
        let items = deck.media.clone();
        for shape in &mut Arc::make_mut(&mut deck.slides[n]).shapes {
            let ShapeKind::Media(m) = &mut shape.kind else { continue };
            let found = *seen.entry(m.media).or_insert_with(|| {
                let item = items.iter().find(|i| i.id == m.media).filter(|i| !i.data.is_empty())?;
                media::probe(&media::lend(&item.data, &item.name)?.path)
            });
            if let Some(p) = found {
                (m.duration_ms, m.width, m.height) = (p.ms, p.size.0, p.size.1);
            }
        }
    }
}

/// A clip told how to begin: a video is always stopped and gone on with by a press on it, and a sound where that is how it begins.
pub(super) fn begin_as(slide: &mut deckcraft_model::Slide, id: ShapeId, how: Begins) {
    let Some(ShapeKind::Media(m)) = slide.shape(id).map(|s| &s.kind) else { return };
    let (video, ms) = (m.video, played_ms(m).max(1));
    let all = &mut slide.animations;
    let start = match how {
        Begins::InTurn => Some(AnimStart::OnClick),
        Begins::ByItself => Some(AnimStart::AfterPrevious),
        Begins::Pressed => None,
    };
    match (all.iter().position(|a| plays(a, id)), start) {
        (Some(at), Some(start)) => (all[at].start, all[at].duration_ms) = (start, ms),
        (Some(at), None) => drop(all.remove(at)),
        (None, Some(start)) => all.push(told(id, "play", start, ms)),
        (None, None) => {}
    }
    let pressed = |a: &Animation| a.shape == id && a.trigger == Some(id) && a.class == AnimClass::Media;
    if !(video || how == Begins::Pressed) {
        all.retain(|a| !pressed(a));
    } else if !all.iter().any(pressed) {
        all.push(Animation { trigger: Some(id), ..told(id, "pause", AnimStart::OnClick, 1) });
    }
}

/// A clip made of a file: its bytes, what it is, and what it is seen as while it is still.
pub(super) struct Brought {
    pub name: String,
    pub bytes: Vec<u8>,
    pub probe: media::Probe,
    pub poster: Option<Vec<u8>>,
}

impl Brought {
    /// A file read, off the main thread. None where nothing of it can be played.
    pub(super) fn of(path: &Path, svg: &SvgRenderer) -> Option<Brought> {
        let bytes = std::fs::read(path).ok()?;
        let name = path.file_name()?.to_string_lossy().to_string();
        // What the system does not open the engine may.
        let probe = media::probe(path).or_else(|| {
            let i = deckcraft_engine::media::probe(&Arc::new(bytes.clone())).ok()?;
            let size = i.video.as_ref().map_or((0, 0), |v| (v.width, v.height));
            Some(media::Probe { ms: i.duration_ms as u32, video: i.video.is_some(), size })
        })?;
        let poster = if probe.video { media::still(path, 0).map(|(png, _)| png) } else { crate::bring::ready(SPEAKER.as_bytes().to_vec(), None, svg) };
        Some(Brought { name, bytes, probe, poster })
    }
}

/// A clip put on the slide showing: in its first empty place for one, or in the middle, no larger than it fits.
pub(super) fn put(s: &mut Session, from: Brought, narration: bool) -> Option<ShapeId> {
    use deckcraft_model::PhType;
    let place = s.active().filter(|_| from.probe.video).and_then(|st| {
        let shape = free_place(st, &[PhType::Obj, PhType::Media])?;
        Some((shape.id, deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape)))
    });
    let kind = deckcraft_engine::cmd::insert::content_type(&from.name, &from.bytes);
    let title = from.name.rsplit_once('.').map_or(from.name.clone(), |(n, _)| n.to_string());
    s.edit(|deck, sel| {
        let all = deck.slide_size;
        let (w, h) = if from.probe.video { (from.probe.size.0.max(16) as f64 * 0.75, from.probe.size.1.max(9) as f64 * 0.75) } else { (ICON, ICON) };
        let room = place.map_or(deckcraft_engine::geom::Xfrm::new(0., 0., all.width, all.height), |(_, x)| x);
        let by = (room.w / w).min(room.h / h).min(if place.is_some() { f64::MAX } else { 1. });
        let (w, h) = (w * by, h * by);
        // A narration stands at the slide's corner, out of the way.
        let at = if narration { (all.width - w - 12., all.height - h - 12.) } else { (room.x + (room.w - w) / 2., room.y + (room.h - h) / 2.) };
        let media = deck.add_media(&from.name, kind, from.bytes);
        let poster = from.poster.map(|png| deck.add_media("poster.png", "image/png", png));
        let id = ShapeId(deck.alloc_id());
        let clip = MediaClip { media, video: from.probe.video, poster, volume: 0.8, duration_ms: from.probe.ms, width: from.probe.size.0, height: from.probe.size.1, narration, hide_while_not_playing: narration, ..Default::default() };
        let Some(slide) = deck.slides.get_mut(sel.slide).map(Arc::make_mut) else { return Err(deckcraft_engine::EngineError::NoDocument) };
        if let Some((gone, _)) = place {
            slide.shapes.retain(|x| x.id != gone);
        }
        slide.shapes.push(Shape { id, name: title, xfrm: Some(deckcraft_engine::geom::Xfrm::new(at.0, at.1, w, h)), kind: ShapeKind::Media(clip), ..Default::default() });
        begin_as(slide, id, if narration { Begins::ByItself } else { Begins::InTurn });
        if narration {
            // It begins with the slide, before anything a press does.
            let last = slide.animations.pop();
            slide.animations.splice(0..0, last);
        }
        (sel.shapes, sel.text, sel.cells) = (vec![id], None, None);
        Ok(id)
    })
    .ok()
}

/// One clip of a deck being played.
pub(super) struct Played {
    pub shape: ShapeId,
    pub of: MediaClip,
    clip: media::Clip,
    /// It has been begun and has not come to its end.
    pub on: bool,
    /// How long it is, once that is known.
    long: u64,
    pub hushed: bool,
}

impl Played {
    pub(super) fn open(deck: &Presentation, shape: ShapeId, of: &MediaClip) -> Option<Played> {
        let item = deck.media(of.media).filter(|m| !m.data.is_empty())?;
        let file = media::lend(&item.data, &item.name)?;
        let clip = media::Clip::open(&file.path.clone(), of.video, Some(file))?;
        clip.seek(of.trim_start_ms as u64);
        let mut me = Played { shape, of: of.clone(), clip, on: false, long: of.duration_ms as u64, hushed: false };
        me.loudness();
        Some(me)
    }

    fn ends(&self) -> (u64, u64) {
        let from = self.of.trim_start_ms as u64;
        (from, self.long.saturating_sub(self.of.trim_end_ms as u64).max(from + 1))
    }

    pub(super) fn playing(&self) -> bool {
        self.clip.playing()
    }

    /// How far it is and how long it is, trimmed.
    pub(super) fn place(&self) -> (u64, u64) {
        let (from, to) = self.ends();
        (self.clip.at().clamp(from, to) - from, to - from)
    }

    pub(super) fn play(&mut self) {
        let (from, to) = self.ends();
        if (self.long > 0 && self.clip.at() + 40 >= to) || self.clip.at() < from {
            self.clip.seek(from);
        }
        self.on = true;
        self.clip.play();
    }

    pub(super) fn again(&mut self) {
        self.clip.seek(self.ends().0);
        self.play();
    }

    pub(super) fn pause(&mut self) {
        self.clip.pause();
    }

    pub(super) fn toggle(&mut self) {
        if self.playing() { self.pause() } else { self.play() }
    }

    /// To a share of the way through it.
    pub(super) fn seek(&mut self, share: f32) {
        let (from, to) = self.ends();
        self.clip.seek(from + ((to - from) as f64 * share.clamp(0., 1.) as f64) as u64);
        self.on = true;
    }

    fn loudness(&mut self) {
        let (from, to) = self.ends();
        let at = self.clip.at().clamp(from, to);
        let part = |of: u64, long: u32| if long == 0 { 1. } else { (of as f64 / long as f64).min(1.) };
        let fade = part(at - from, self.of.fade_in_ms).min(part(to - at, self.of.fade_out_ms));
        self.clip.loud(if self.of.mute || self.hushed { 0. } else { (self.of.volume * fade) as f32 });
    }

    /// Kept up with: its fades, its trimmed end, over and over again. Whether it goes on.
    pub(super) fn tick(&mut self, again: bool) -> bool {
        if let Some(long) = self.clip.long() {
            self.long = long;
        }
        // Until it is known how long it is, it is not known to be over.
        if self.long == 0 {
            return self.playing() || self.on;
        }
        self.loudness();
        let (from, to) = self.ends();
        if self.on && (self.clip.at() + 20 >= to || self.clip.failed()) {
            if again && self.of.loop_play && !self.clip.failed() {
                self.clip.seek(from);
                self.clip.play();
                return true;
            }
            self.pause();
            self.on = false;
            if self.of.rewind {
                self.clip.seek(from);
            }
        }
        self.playing()
    }

    /// Its picture, where it has one and is past its first moment.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(super) fn frame(&self) -> Option<SurfaceSource> {
        self.of.video.then(|| self.clip.frame()).flatten()
    }
}

/// What the controls of a clip are pressed for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Press {
    Turn,
    To(f32),
    Hush,
}

/// The controls of a clip: play, how far it is, its time, whether it is heard. `wide` is as wide as the clip, or as they need.
pub(super) fn controls<V: 'static>(id: ShapeId, said: (bool, u64, u64, bool), wide: f32, theme: &gpui_component::Theme, on: Rc<dyn Fn(&mut V, Press, &mut Window, &mut Context<V>)>, cx: &mut Context<V>) -> AnyElement {
    let (playing, at, long, hushed) = said;
    let wide = wide.clamp(220., 520.);
    let track = wide - 2. * 28. - 98.;
    let part = at as f32 / long.max(1) as f32;
    let spot: Rc<Cell<Bounds<Pixels>>> = Default::default();
    let (kept, pressed) = (spot.clone(), on.clone());
    let button = |key: &'static str, icon: &'static str, what: Press, cx: &mut Context<V>| {
        let on = on.clone();
        div()
            .id(ElementId::Name(format!("clip-{key}-{}", id.0).into()))
            .size(px(26.))
            .flex_shrink_0()
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .lights(format!("clip-{key}-{}", id.0), theme.foreground.opacity(0.08))
            .child(Icon::default().path(icon).with_size(px(15.)).text_color(theme.foreground))
            .on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                on(this, what, window, cx)
            }))
    };
    let seek = move |this: &mut V, x: Pixels, window: &mut Window, cx: &mut Context<V>| {
        let b = spot.get();
        pressed(this, Press::To(f32::from(x - b.left()) / f32::from(b.size.width).max(1.)), window, cx)
    };
    let drag = seek.clone();
    h_flex()
        .id(ElementId::Name(format!("clip-bar-{}", id.0).into()))
        .w(px(wide))
        .h(px(BAR))
        .px(px(3.))
        .gap(px(4.))
        .rounded(px(9.))
        .bg(theme.popover)
        .border_1()
        .border_color(theme.border)
        .shadow_sm()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation()
        })
        .child(button("turn", if playing { "icons/pause.svg" } else { "icons/play.svg" }, Press::Turn, cx))
        .child(
            div()
                .id(ElementId::Name(format!("clip-track-{}", id.0).into()))
                .w(px(track))
                .h_full()
                .flex()
                .items_center()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    seek(this, e.position.x, window, cx)
                }))
                .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, window, cx| {
                    if e.pressed_button == Some(MouseButton::Left) {
                        cx.stop_propagation();
                        drag(this, e.position.x, window, cx)
                    }
                }))
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(4.))
                        .rounded(px(2.))
                        .bg(theme.foreground.opacity(0.14))
                        .child(canvas(move |b, _, _| kept.set(b), |_, _, _, _| ()).absolute().inset_0())
                        .child(div().h_full().w(relative(part.clamp(0., 1.))).rounded(px(2.)).bg(theme.primary)),
                ),
        )
        .child(div().w(px(84.)).flex_shrink_0().text_right().text_size(px(11.5)).text_color(theme.muted_foreground).whitespace_nowrap().child(format!("{} / {}", media::said(at, false), media::said(long, false))))
        .child(button("hush", if hushed { "icons/volume-x.svg" } else { "icons/volume.svg" }, Press::Hush, cx))
        .into_any_element()
}

impl DeckPane {
    /// The clip chosen, or the one written of in a card.
    pub(super) fn clip_here(&self) -> Option<(ShapeId, &MediaClip)> {
        let shape = self.thing_shape()?;
        match &shape.kind {
            ShapeKind::Media(m) => Some((shape.id, m)),
            _ => None,
        }
    }

    /// What stops playing with what is chosen, and with the slide.
    pub(super) fn clips_settle(&mut self) {
        let here = self.clip_here().map(|(id, m)| (id, m.clone()));
        match (&mut self.played, here) {
            (Some(p), Some((id, m))) if p.shape == id && p.of.media == m.media => p.of = m,
            (p, _) => *p = None,
        }
    }

    pub(super) fn clip_press(&mut self, what: Press, cx: &mut Context<Self>) {
        let Some((id, m)) = self.clip_here().map(|(id, m)| (id, m.clone())) else { return };
        if self.played.is_none() {
            self.played = self.deck().cloned().and_then(|deck| Played::open(&deck, id, &m));
        }
        let Some(p) = self.played.as_mut() else {
            return cx.emit(DeckEvent::Said(t("This clip could not be played.").into()));
        };
        match what {
            Press::Turn => p.toggle(),
            Press::To(share) => p.seek(share),
            Press::Hush => p.hushed = !p.hushed,
        }
        p.tick(false);
        self.clip_run(cx);
        cx.notify();
    }

    /// Drawn again for as long as the clip plays, and a moment past a jump, whose frame comes late.
    fn clip_run(&mut self, cx: &mut Context<Self>) {
        if self.clip_runs {
            return;
        }
        self.clip_runs = true;
        cx.spawn(async move |this, cx| {
            let mut still = 0;
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let on = this.update(cx, |this, cx| {
                    let on = this.played.as_mut().is_some_and(|p| p.tick(false));
                    cx.notify();
                    on
                });
                still = if on.unwrap_or(false) { 0 } else { still + 1 };
                if still > 20 {
                    break;
                }
            }
            let _ = this.update(cx, |this, _| this.clip_runs = false);
        })
        .detach();
    }

    /// Over the slide: the clip's picture as it plays, and its controls under it.
    pub(super) fn clip_over(&self, scale: f32, (sw, sh): (f32, f32), theme: &gpui_component::Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (Some((id, m)), Some(b)) = (self.clip_here(), self.chosen_box()) else { return Vec::new() };
        if self.session.tool.dragging() || self.own.is_some() || self.state().is_some_and(|st| st.selection.target != deckcraft_engine::Target::Slides) {
            return Vec::new();
        }
        let at = |v: f64| v as f32 * scale;
        let played = self.played.as_ref().filter(|p| p.shape == id);
        let mut out = Vec::new();
        #[cfg(target_os = "macos")]
        if let Some(frame) = played.filter(|p| p.on).and_then(|p| p.frame()) {
            let SurfaceSource::Surface(frame) = frame;
            out.push(div().absolute().left(px(at(b.x0))).top(px(at(b.y0))).w(px(at(b.width()))).h(px(at(b.height()))).child(surface(frame).size_full().object_fit(ObjectFit::Fill)).into_any_element());
        }
        let long = played_ms(m) as u64;
        let (now, long) = played.map_or((0, long), |p| p.place());
        let wide = at(b.width()).clamp(220., 520.);
        let bar = controls(id, (played.is_some_and(|p| p.playing()), now, long, m.mute || played.is_some_and(|p| p.hushed)), wide, theme, Rc::new(|this: &mut Self, what, _: &mut Window, cx: &mut Context<Self>| this.clip_press(what, cx)), cx);
        // Under the clip, over it where the slide ends, or within one as tall as the slide.
        let (under, over) = (at(b.y1) + UNDER, at(b.y0) - UNDER - BAR);
        let top = if under + BAR <= sh { under } else if over >= 0. { over } else { (at(b.y1).min(sh) - BAR - UNDER).max(0.) };
        let left = (at(b.x0) + at(b.width()) / 2. - wide / 2.).clamp(0., (sw - wide).max(0.));
        out.push(div().absolute().left(px(left)).top(px(top)).child(bar).into_any_element());
        out
    }

    // -- its page of tools

    pub(super) fn clip_page(&self) -> Vec<Set<Self>> {
        let Some((id, m)) = self.clip_here() else { return Vec::new() };
        let Some(slide) = self.slide_now() else { return Vec::new() };
        let begins = Begins::of(slide, id);
        let playing = self.played.as_ref().is_some_and(|p| p.playing());
        let near = |v: f64| !m.mute && (m.volume - v).abs() < 0.05;
        let mut loud: Vec<Entry> = LOUD.iter().map(|(_, v, icon, words)| row_on("clip.set", json!({"volume": v, "mute": false}), icon, t(words), near(*v))).collect();
        loud.push(row_on("clip.set", json!({ "mute": !m.mute }), "icons/volume-x.svg", t("Mute"), m.mute));
        let option = |key: &str, on: bool, icon: &'static str, words: &'static str| row_on("clip.set", json!({ key: !on }), icon, t(words), on);
        let mut options = Vec::new();
        if m.video {
            options.push(option("fullScreen", m.full_screen, "icons/maximize.svg", phrase("Play Full Screen")));
        } else {
            options.push(option("across", m.play_across_slides, "icons/gallery-horizontal-end.svg", phrase("Play Across Slides")));
        }
        options.extend([
            option("loop", m.loop_play, "icons/repeat.svg", phrase("Loop until Stopped")),
            option("hide", m.hide_while_not_playing, "icons/eye-off.svg", phrase("Hide While Not Playing")),
            option("rewind", m.rewind, "icons/rotate.svg", phrase("Rewind after Playing")),
        ]);
        let mut first = vec![
            call("deck-clip-play", if playing { "icons/pause.svg" } else { "icons/play.svg" }, if playing { phrase("Pause") } else { phrase("Play") }, |this: &mut Self, _, cx| this.clip_press(Press::Turn, cx)),
            menu("deck-clip-begins", "icons/hand-finger.svg", phrase("Start"), Begins::ALL.iter().map(|(key, how, icon, words)| row_on("clip.begins", json!({ "how": key }), icon, t(words), begins == *how)).collect()),
            menu("deck-clip-loud", if m.mute { "icons/volume-x.svg" } else { "icons/volume.svg" }, phrase("Volume"), loud),
            menu("deck-clip-options", "icons/settings.svg", phrase("Playback Options"), options).short(phrase("Options")),
        ];
        if !m.video {
            let behind = m.play_across_slides && m.loop_play && m.hide_while_not_playing && begins == Begins::ByItself;
            first.push(does("deck-clip-behind", "icons/music.svg", phrase("Play in Background"), "clip.behind", json!({ "on": !behind })).lit(behind));
        }
        let mut cut = vec![
            call("deck-clip-trim", "icons/scissors.svg", phrase("Trim"), |this: &mut Self, w, cx| this.ask(Asked::Trim, "deck-clip-trim", w, cx)).lit(m.trim_start_ms + m.trim_end_ms > 0),
            call("deck-clip-fade", "icons/blend-mode.svg", phrase("Fade Duration"), |this: &mut Self, w, cx| this.ask(Asked::Fade, "deck-clip-fade", w, cx)).lit(m.fade_in_ms + m.fade_out_ms > 0),
        ];
        if m.video {
            cut.push(menu("deck-clip-poster", "icons/photo.svg", phrase("Poster Frame"), vec![row("clip.poster", json!({"now": true}), "icons/image-play.svg", t("Current Frame")), Entry::choice("ask:poster", "icons/folder-open.svg", t("Image from File…")), Entry::Rule, row("clip.poster", json!({}), "icons/refresh.svg", t("Reset|clip"))]));
        }
        vec![named(Hue::Put, first), named(Hue::Look, cut), self.arrange(), named(Hue::Plain, self.measures())]
    }

    /// One of the clip's own commands. Whether it was one.
    pub(super) fn clip_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        let Some(cmd) = cmd.strip_prefix("clip.") else { return false };
        let Some((id, m)) = self.clip_here().map(|(id, m)| (id, m.clone())) else { return true };
        match cmd {
            "set" => {
                let with = with.clone();
                self.clip_edit("Playback", id, move |m| {
                    for (key, v) in with.as_object().into_iter().flatten() {
                        let on = v.as_bool().unwrap_or_default();
                        match key.as_str() {
                            "volume" => m.volume = v.as_f64().unwrap_or(0.8),
                            "mute" => m.mute = on,
                            "fullScreen" => m.full_screen = on,
                            "across" => m.play_across_slides = on,
                            "loop" => m.loop_play = on,
                            "hide" => m.hide_while_not_playing = on,
                            "rewind" => m.rewind = on,
                            _ => {}
                        }
                    }
                }, None, cx);
            }
            "begins" => {
                let how = Begins::ALL.iter().find(|a| with["how"] == a.0).map_or(Begins::InTurn, |a| a.1);
                self.clip_edit("Start", id, |_| (), Some(how), cx);
            }
            "behind" => {
                let on = with["on"] == json!(true);
                self.clip_edit("Playback", id, move |m| (m.play_across_slides, m.loop_play, m.hide_while_not_playing) = (on, on, on), Some(if on { Begins::ByItself } else { Begins::InTurn }), cx);
            }
            "poster" => {
                let at = if with["now"] == json!(true) { self.played.as_ref().map_or(0, |p| p.place().0) + m.trim_start_ms as u64 } else { 0 };
                let Some(item) = self.deck().and_then(|d| d.media(m.media)).cloned() else { return true };
                let made = cx.background_spawn(async move {
                    let file = media::lend(&item.data, &item.name)?;
                    media::still(&file.path, at).map(|(png, _)| png)
                });
                cx.spawn(async move |this, cx| {
                    let made = made.await;
                    let _ = this.update(cx, |this, cx| match made {
                        Some(png) => this.clip_poster(id, png, cx),
                        None => cx.emit(DeckEvent::Said(t("This clip could not be played.").into())),
                    });
                })
                .detach();
            }
            _ => {}
        }
        true
    }

    fn clip_edit(&mut self, label: &str, id: ShapeId, f: impl FnOnce(&mut MediaClip), begins: Option<Begins>, cx: &mut Context<Self>) {
        self.as_one(label, |s| {
            s.edit(|deck, sel| {
                let Some(slide) = deck.slides.get_mut(sel.slide).map(Arc::make_mut) else { return Ok(()) };
                let was = Begins::of(slide, id);
                if let Some(ShapeKind::Media(m)) = slide.shape_mut(id).map(|s| &mut s.kind) {
                    f(m);
                }
                begin_as(slide, id, begins.unwrap_or(was));
                Ok(())
            })
            .is_ok()
        }, cx);
    }

    pub(super) fn clip_poster(&mut self, id: ShapeId, picture: Vec<u8>, cx: &mut Context<Self>) {
        self.played = None;
        self.as_one("Poster Frame", |s| {
            s.edit(|deck, sel| {
                let kind = if picture.starts_with(&[0xFF, 0xD8]) { "image/jpeg" } else { "image/png" };
                let new: MediaId = deck.add_media(if kind == "image/png" { "poster.png" } else { "poster.jpeg" }, kind, picture);
                if let Some(ShapeKind::Media(m)) = deck.slides.get_mut(sel.slide).and_then(|s| Arc::make_mut(s).shape_mut(id)).map(|s| &mut s.kind) {
                    m.poster = Some(new);
                }
                Ok(())
            })
            .is_ok()
        }, cx);
    }

    /// What was typed in the cards of trimming and fading.
    pub(super) fn clip_answered(&mut self, what: &Asked, typed: &[String], cx: &mut Context<Self>) {
        let Some((id, m)) = self.clip_here().map(|(id, m)| (id, m.clone())) else { return };
        let at = |i: usize| typed.get(i).and_then(|t| media::read(t));
        let (Some(a), Some(b)) = (at(0), at(1)) else { return };
        match what {
            Asked::Trim => {
                let (from, to) = (a.min(m.duration_ms.saturating_sub(100)), b.min(m.duration_ms));
                if to > from {
                    self.clip_edit("Trim", id, move |m| (m.trim_start_ms, m.trim_end_ms) = (from, m.duration_ms - to), None, cx);
                }
            }
            _ => {
                let most = played_ms(&m);
                self.clip_edit("Fade", id, move |m| (m.fade_in_ms, m.fade_out_ms) = (a.min(most), b.min(most)), None, cx);
            }
        }
        self.played = None;
    }

    // -- put in

    /// A clip asked for, read off the main thread and put on the slide.
    pub(super) fn ask_clip(&mut self, video: bool, cx: &mut Context<Self>) {
        let ask = crate::ask::one(if video { "deck-video" } else { "deck-audio" }, if video { media::is_video } else { media::is_sound }, cx);
        cx.spawn(async move |this, cx| {
            let Some(file) = ask.await else { return };
            let _ = this.update(cx, |this, cx| this.bring_clip(file, false, cx));
        })
        .detach();
    }

    pub(super) fn bring_clip(&mut self, file: PathBuf, narration: bool, cx: &mut Context<Self>) {
        let svg = cx.svg_renderer();
        let made = cx.background_spawn(async move { Brought::of(&file, &svg) });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                let Some(made) = made else { return cx.emit(DeckEvent::Said(t("This clip could not be played.").into())) };
                if this.writing().is_some() {
                    this.leave_words(cx);
                }
                this.as_one("Clip", |s| put(s, made, narration).is_some(), cx);
                this.caret_in_view();
            });
        })
        .detach();
    }

    /// A picture of the person's for what a clip is seen as.
    pub(super) fn ask_poster(&mut self, cx: &mut Context<Self>) {
        let Some((id, _)) = self.clip_here() else { return };
        let (ask, svg) = (crate::ask::pictures(false, cx), cx.svg_renderer());
        cx.spawn(async move |this, cx| {
            let Some(file) = ask.await.and_then(|files| files.into_iter().next()) else { return };
            let bytes = cx.background_spawn(async move { crate::bring::ready(std::fs::read(&file).ok()?, Some(&file), &svg) }).await;
            let _ = this.update(cx, |this, cx| match bytes {
                Some(bytes) => this.clip_poster(id, bytes, cx),
                None => cx.emit(DeckEvent::Said(t("This picture could not be read.").into())),
            });
        })
        .detach();
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    /// A clip that needs no file of its own: its words for bytes, as nothing here reads them.
    pub(crate) fn made(video: bool) -> Brought {
        Brought { name: if video { "a.mp4".into() } else { "a.mp3".into() }, bytes: if video { b"\0\0\0\x18ftypmp42 not one".to_vec() } else { b"ID3 not one".to_vec() }, probe: media::Probe { ms: 9000, video, size: if video { (640, 360) } else { (0, 0) } }, poster: Some(vec![0x89, b'P', b'N', b'G', 1]) }
    }

    #[test]
    fn a_clip_begins_as_it_is_told() {
        let mut s = Session::with_new();
        s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
        for video in [true, false] {
            let id = put(&mut s, made(video), false).unwrap();
            let slide = s.doc().unwrap().current_slide().unwrap().clone();
            assert_eq!(Begins::of(&slide, id), Begins::InTurn);
            for how in [Begins::ByItself, Begins::Pressed, Begins::InTurn] {
                let mut slide = slide.clone();
                begin_as(&mut slide, id, how);
                assert_eq!(Begins::of(&slide, id), how);
                let pressed = slide.animations.iter().filter(|a| a.shape == id && a.trigger == Some(id)).count();
                assert_eq!(pressed, usize::from(video || how == Begins::Pressed));
            }
        }
    }

    #[test]
    fn a_video_goes_into_the_slides_empty_place() {
        let mut s = Session::with_new();
        s.execute("slide.new", &json!({"layout": "titleAndContent"})).unwrap();
        let before = s.doc().unwrap().shapes().len();
        let id = put(&mut s, made(true), false).unwrap();
        let st = s.doc().unwrap();
        assert_eq!(st.shapes().len(), before);
        let x = st.shape(id).unwrap().xfrm.unwrap();
        assert!((x.w / x.h - 16. / 9.).abs() < 0.01 && x.x >= 0. && x.x + x.w <= st.doc.slide_size.width);
    }
}
