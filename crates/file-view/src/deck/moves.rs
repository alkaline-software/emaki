//! What moves: the pane that lists a slide's animations in their order and says all of the one chosen, a look at a transition or at the animations on the slide being made, the sounds a slide comes with, and a path drawn by hand for a thing to go along.

use deckcraft_model::anim::{AnimClass, AnimStart, Animation, TextBuild};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{Icon, Sizable as _};

use super::show::{self, Show};
use super::tools::{self, secs};
use super::*;
use crate::menu::Entry;
use crate::ribbon::row_on;
use crate::widgets::{anchor, choice_pill, swallow_click, tip, Lights as _, Press};

/// How wide the pane of animations is, and how tall a line of it.
pub(super) const WIDE: f32 = 264.;
const LINE: f32 = 30.;

/// Office's sounds by their files' names, where Office is.
const SOUNDS: [(&str, &str); 19] = [
    ("applause", phrase("Applause")),
    ("arrow", phrase("Arrow|sound")),
    ("bomb", phrase("Bomb")),
    ("breeze", phrase("Breeze")),
    ("camera", phrase("Camera|sound")),
    ("cashreg", phrase("Cash Register")),
    ("chimes", phrase("Chime")),
    ("click", phrase("Click|sound")),
    ("coin", phrase("Coin")),
    ("drumroll", phrase("Drum Roll")),
    ("explode", phrase("Explosion")),
    ("hammer", phrase("Hammer")),
    ("laser", phrase("Laser")),
    ("push", phrase("Push|sound")),
    ("suction", phrase("Suction")),
    ("type", phrase("Typewriter")),
    ("voltage", phrase("Voltage")),
    ("whoosh", phrase("Whoosh")),
    ("wind", phrase("Wind|sound")),
];

fn sound_file(key: &str) -> Option<PathBuf> {
    let dir = Path::new("/Applications/Microsoft PowerPoint.app/Contents/Resources/Sounds");
    Some(dir.join(format!("{key}.wav"))).filter(|p| cfg!(target_os = "macos") && p.exists())
}

/// A look at what moves on the slide being made: a show of that slide alone, drawn in its place.
pub(super) struct Preview {
    show: Entity<Show>,
    /// The slide is still to be turned to from the one before it.
    turns: bool,
    since: Instant,
    _sub: Subscription,
}

/// A slide with its animations one after another by themselves.
fn by_itself(slide: &mut deckcraft_model::Slide) {
    slide.hidden = false;
    slide.animations.retain(|a| a.class != AnimClass::Media);
    for a in &mut slide.animations {
        a.trigger = None;
        if a.start == AnimStart::OnClick {
            a.start = AnimStart::AfterPrevious;
        }
    }
}

/// The ways one more of the galleries has of saying what an animation is: its name there.
fn name_of(a: &Animation) -> &'static str {
    match a.class {
        AnimClass::Media => match a.effect.as_str() {
            "play" => t("Play"),
            "stop" => t("Stop|clip"),
            _ => t("Pause"),
        },
        class => tools::effects_of(class).iter().find(|(id, _)| *id == a.effect).map_or(t("Custom"), |(_, words)| t(words)),
    }
}

fn ink_of(class: AnimClass) -> u32 {
    match class {
        AnimClass::Entrance => 0x3F9142,
        AnimClass::Emphasis => 0xC98A00,
        AnimClass::Exit => 0xC8372D,
        AnimClass::Path => 0x2F62B5,
        AnimClass::Media => 0x7A6A9E,
    }
}

fn icon_of(class: AnimClass) -> &'static str {
    match class {
        AnimClass::Entrance => "icons/sparkles.svg",
        AnimClass::Emphasis => "icons/star.svg",
        AnimClass::Exit => "icons/eye-off.svg",
        AnimClass::Path => "icons/route.svg",
        AnimClass::Media => "icons/play-circle.svg",
    }
}

impl DeckPane {
    // -- a look at it ------------------------------------------------------------------

    /// What moves on this slide shown in its place: the way it comes (`turns`), or its animations.
    pub(super) fn preview(&mut self, turns: bool, cx: &mut Context<Self>) {
        if self.preview.take().is_some() || self.mastering() || self.way != super::view::Way::Slide {
            return cx.notify();
        }
        let Some(deck) = self.deck() else { return };
        let at = self.slide();
        let Some(slide) = deck.slides.get(at) else { return };
        let mut now = (**slide).clone();
        let mut own = (**deck).clone();
        if turns {
            now.animations.clear();
        } else {
            by_itself(&mut now);
            if now.animations.is_empty() {
                return;
            }
            now.transition = None;
        }
        now.hidden = false;
        // The one before it, or an empty black one to come from.
        let mut before = at.checked_sub(1).and_then(|n| deck.slides.get(n)).map(|s| (**s).clone()).unwrap_or_else(|| deckcraft_model::Slide { id: SlideId(u32::MAX - 3), layout: now.layout, show_master_shapes: false, background: Some(Background::Fill { fill: Fill::solid(deckcraft_model::ColorRef::rgb(deckcraft_color::Rgba::BLACK)) }), ..Default::default() });
        (before.hidden, before.transition) = (false, None);
        before.animations.clear();
        own.slides = if turns { vec![Arc::new(before), Arc::new(now)] } else { vec![Arc::new(now)] };
        own.sections.clear();
        own.show = deckcraft_model::ShowSettings { use_timings: false, show_media_controls: false, ..Default::default() };
        let owner = cx.entity().downgrade();
        let show = cx.new(|cx| Show::new(Arc::new(own), Some(0), show::For::Seeing, owner, cx));
        let _sub = cx.observe(&show, |_, _, cx| cx.notify());
        self.preview = Some(Preview { show, turns, since: Instant::now(), _sub });
        cx.notify();
    }

    /// The preview as it is now, as large as the slide is drawn. Nothing once it is over.
    pub(super) fn preview_over(&mut self, (w, h): (f32, f32), dense: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (show, turns, since) = self.preview.as_ref().map(|p| (p.show.clone(), p.turns, p.since))?;
        let wide = ((w * dense).round() as u32).min(1920);
        let (ready, over) = show.update(cx, |s, cx| {
            s.widen(wide, cx);
            (s.is_drawn(), s.at_rest())
        });
        if turns && ready {
            if let Some(p) = self.preview.as_mut() {
                (p.turns, p.since) = (false, Instant::now());
            }
            show.update(cx, |s, cx| s.turn_to(1, cx));
        } else if !turns && ready && over && since.elapsed() > Duration::from_millis(400) {
            self.preview = None;
            cx.notify();
            return None;
        }
        Some(div().absolute().inset_0().child(show::slide(show.read(cx), w, h)).into_any_element())
    }

    // -- the sound a slide comes with ---------------------------------------------------

    pub(super) fn sound_rows(&self) -> Vec<Entry> {
        let Some(deck) = self.deck() else { return Vec::new() };
        let now = self.slide_now().and_then(|s| s.transition.as_ref());
        let name = now.and_then(|t| deck.media(t.sound?)).map(|m| m.name.trim_end_matches(".wav").to_string());
        let mut rows = vec![row_on("sound.none", json!({}), "icons/ban.svg", t("No Sound"), now.is_none_or(|t| t.sound.is_none() && !t.sound_stop)), row_on("sound.stop", json!({}), "icons/stop.svg", t("Stop Previous Sound"), now.is_some_and(|t| t.sound_stop)), Entry::Rule];
        let known: Vec<Entry> = SOUNDS.iter().filter(|(key, _)| sound_file(key).is_some()).map(|(key, words)| row_on("sound.of", json!({ "key": key }), "icons/volume.svg", t(words), name.as_deref() == Some(*key))).collect();
        if !known.is_empty() {
            rows.extend(known);
            rows.push(Entry::Rule);
        }
        if let Some(other) = name.filter(|n| !SOUNDS.iter().any(|(key, _)| key == n) || sound_file(n).is_none()) {
            rows.push(Entry::Choice { id: "sound".into(), icon: "icons/music.svg", label: other.into(), picture: false, chosen: true });
        }
        rows.push(Entry::choice("ask:sound", "icons/folder-open.svg", t("Other Sound…")));
        if now.is_some_and(|t| t.sound.is_some()) {
            rows.push(row_on("sound.loop", json!({}), "icons/repeat.svg", t("Loop Until Next Sound"), now.is_some_and(|t| t.sound_loop)));
        }
        rows
    }

    pub(super) fn ask_sound(&mut self, cx: &mut Context<Self>) {
        // PowerPoint has a sound of this kind alone come with a slide.
        let ask = crate::ask::one("deck-sound", |name| name.to_ascii_lowercase().ends_with(".wav"), cx);
        cx.spawn(async move |this, cx| {
            let Some(file) = ask.await else { return };
            let _ = this.update(cx, |this, cx| this.sound_from(file, cx));
        })
        .detach();
    }

    fn sound_from(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let read = cx.background_spawn(async move { std::fs::read(file).ok().filter(|b| b.starts_with(b"RIFF")) });
        cx.spawn(async move |this, cx| {
            let bytes = read.await;
            let _ = this.update(cx, |this, cx| match bytes {
                Some(bytes) => {
                    if let Some(clip) = crate::media::lend(&bytes, &name).and_then(|f| crate::media::Clip::open(&f.path.clone(), false, Some(f))) {
                        clip.play();
                        this.heard = Some(clip);
                    }
                    this.sound_edit(move |deck, t| {
                        (t.sound, t.sound_stop) = (Some(deck.add_media(&name, "audio/x-wav", bytes.clone())), false);
                    }, cx);
                }
                None => cx.emit(DeckEvent::Said(t("This clip could not be played.").into())),
            });
        })
        .detach();
    }

    /// The transition of every slide chosen changed, made where there is none.
    fn sound_edit(&mut self, f: impl Fn(&mut Presentation, &mut deckcraft_model::Transition), cx: &mut Context<Self>) {
        self.as_one("Sound", |s| s.edit(|deck, sel| {
            let all: Vec<usize> = deck.slides.iter().enumerate().filter(|(n, s)| sel.slides.contains(&s.id) || *n == sel.slide).map(|(n, _)| n).collect();
            for n in all {
                let mut now = deck.slides[n].transition.clone().unwrap_or_default();
                f(deck, &mut now);
                let plain = now.kind == "none" && now.sound.is_none() && !now.sound_stop && now.advance_on_click && now.advance_after_ms.is_none();
                Arc::make_mut(&mut deck.slides[n]).transition = (!plain).then_some(now);
            }
            Ok(())
        }).is_ok(), cx);
    }

    pub(super) fn sound_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        match cmd {
            "sound.none" => self.sound_edit(|_, t| (t.sound, t.sound_stop, t.sound_loop) = (None, false, false), cx),
            "sound.stop" => self.sound_edit(|_, t| (t.sound, t.sound_stop, t.sound_loop) = (None, true, false), cx),
            "sound.loop" => self.sound_edit(|_, t| t.sound_loop = !t.sound_loop, cx),
            "sound.of" => {
                if let Some(file) = with["key"].as_str().and_then(sound_file) {
                    self.sound_from(file, cx);
                }
            }
            _ => return false,
        }
        true
    }

    // -- a path drawn by hand -------------------------------------------------------------

    /// The pointer draws the way what is chosen goes.
    pub(super) fn path_begin(&mut self, cx: &mut Context<Self>) {
        self.drawing_path = Some(Vec::new());
        cx.notify();
    }

    pub(super) fn path_draw(&mut self, p: deckcraft_engine::geom::Point) {
        if let Some(way) = self.drawing_path.as_mut() {
            if way.last().is_none_or(|q| (*q - p).hypot() > 3.) {
                way.push(p);
            }
        }
    }

    pub(super) fn path_end(&mut self, cx: &mut Context<Self>) {
        let Some(way) = self.drawing_path.take().filter(|w| w.len() > 1) else { return cx.notify() };
        let Some(size) = self.deck().map(|d| d.slide_size) else { return };
        let path = path_of(&way, (size.width, size.height));
        self.as_one("Custom Path", |s| {
            if s.execute("animation.add", &json!({"effect": "customPath", "class": "path"})).is_err() {
                return false;
            }
            s.edit(|deck, sel| {
                if let Some(a) = deck.slides.get_mut(sel.slide).and_then(|s| Arc::make_mut(s).animations.last_mut()) {
                    (a.path, a.preset_id) = (Some(path.clone()), Some(0));
                }
                Ok(())
            })
            .is_ok()
        }, cx);
        self.preview(false, cx);
    }

    /// The ways things go along on this slide, drawn on it while its animations are being made: from where each stands.
    pub(super) fn path_marks(&self) -> Vec<(Vec<deckcraft_engine::geom::Point>, bool)> {
        if self.pages.on != tools::Tab::Animations || self.mastering() {
            return Vec::new();
        }
        let (Some(st), Some(slide)) = (self.state(), self.slide_now()) else { return Vec::new() };
        let size = st.doc.slide_size;
        let now = self.moving().map(|(n, _)| n);
        slide
            .animations
            .iter()
            .enumerate()
            .filter(|(_, a)| a.class == AnimClass::Path)
            .filter_map(|(n, a)| {
                let c = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, slide.shape(a.shape)?).center();
                let way = deckcraft_anim::MotionPath::parse(a.path.as_deref()?);
                Some((way.points.iter().map(|(x, y)| deckcraft_engine::geom::Point::new(c.x + x * size.width, c.y + y * size.height)).collect(), now == Some(n)))
            })
            .collect()
    }

    // -- the pane -------------------------------------------------------------------------

    /// How much of the window's width the pane takes from the slide: none while there is room beside it.
    pub(super) fn moves_take(&self) -> f32 {
        if !self.moves_out {
            return 0.;
        }
        let room = self.room.0 - self.beside.takes();
        let slide = self.deck().map_or(960., |d| d.slide_size.width as f32) * self.percent_of(room) * 4. / 3.;
        let right = size::left(room, self.beside.takes(), slide) + slide + size::SIDE;
        if right + WIDE <= room { 0. } else { WIDE }
    }

    pub(super) fn render_moves(&mut self, h: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.moves_out {
            return None;
        }
        let theme = cx.theme().clone();
        let slide = self.state().and_then(|st| st.doc.slides.get(st.selection.slide)).cloned();
        let now = self.moving().map(|(n, _)| n);
        let all: &[Animation] = slide.as_ref().map_or(&[], |s| &s.animations);
        let mut clicks = 0;
        let mut of: Option<ShapeId> = None;
        let rows: Vec<AnyElement> = all
            .iter()
            .enumerate()
            .map(|(n, a)| {
                let mut head = None;
                if a.trigger != of {
                    of = a.trigger;
                    clicks = 0;
                    let name = a.trigger.and_then(|id| slide.as_ref()?.shape(id).map(|s| s.name.clone())).unwrap_or_default();
                    head = a.trigger.map(|_| div().px(px(10.)).pt(px(8.)).pb(px(2.)).text_size(px(11.)).text_color(theme.muted_foreground).truncate().child(tf("On Click of {name}", &[("name", &name)])));
                }
                if a.start == AnimStart::OnClick {
                    clicks += 1;
                }
                let on = now == Some(n);
                let name = slide.as_ref().and_then(|s| s.shape(a.shape)).map(|s| s.name.clone()).unwrap_or_default();
                let start = match a.start {
                    AnimStart::OnClick => clicks.to_string(),
                    _ => String::new(),
                };
                let sign = match a.start {
                    AnimStart::OnClick => "icons/hand-finger.svg",
                    AnimStart::WithPrevious => "icons/arrows-join.svg",
                    AnimStart::AfterPrevious => "icons/arrow-bar-to-right.svg",
                };
                let small = |icon: &'static str, ink: Hsla| Icon::default().path(icon).with_size(px(13.)).text_color(ink);
                let line = h_flex()
                    .id(("deck-move", n))
                    .h(px(LINE))
                    .mx(px(5.))
                    .px(px(6.))
                    .gap(px(6.))
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .map(|d| if on { d.bg(theme.primary.opacity(0.14)) } else { d.lights(format!("deck-move-{n}"), theme.foreground.opacity(0.06)) })
                    .child(div().w(px(16.)).flex_shrink_0().text_right().text_size(px(11.)).text_color(theme.muted_foreground).child(start))
                    .child(small(sign, theme.muted_foreground))
                    .child(small(icon_of(a.class), rgb(ink_of(a.class)).into()))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).child(name))
                    .child(div().flex_shrink_0().text_size(px(11.)).text_color(theme.muted_foreground).child(name_of(a)))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        this.move_choose(n, cx);
                    }));
                v_flex().children(head).child(line).into_any_element()
            })
            .collect();
        let last = all.len().saturating_sub(1);
        let button = |id: &'static str, icon: &'static str, words: &'static str, live: bool, act: fn(&mut Self, &mut Context<Self>), cx: &mut Context<Self>| {
            let words = t(words);
            div()
                .id(id)
                .size(px(26.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::default().path(icon).with_size(px(15.)).text_color(if live { theme.foreground } else { theme.muted_foreground.opacity(0.4) }))
                .managed_tooltip(move |window, cx| tip(words, window, cx))
                .when(live, |d| {
                    d.cursor_pointer().lights(id, theme.foreground.opacity(0.08)).on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        act(this, cx)
                    }))
                })
        };
        let head = h_flex()
            .h(px(42.))
            .flex_shrink_0()
            .px(px(8.))
            .gap(px(2.))
            .items_center()
            .child(choice_pill("deck-moves-play", if self.preview.is_some() { "icons/stop.svg" } else { "icons/play.svg" }, t("Play All"), Press::Quiet, all.is_empty(), &theme).when(!all.is_empty(), |d| {
                d.on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.preview(false, cx)
                }))
            }))
            .child(div().flex_1())
            .child(button("deck-moves-up", "icons/arrow-up.svg", phrase("Move Earlier"), now.is_some_and(|n| n > 0), |this, cx| this.move_by(-1, cx), cx))
            .child(button("deck-moves-down", "icons/arrow-down.svg", phrase("Move Later"), now.is_some_and(|n| n < last), |this, cx| this.move_by(1, cx), cx))
            .child(button("deck-moves-gone", "icons/trash.svg", phrase("Remove"), now.is_some(), |this, cx| {
                if let Some((n, _)) = this.moving() {
                    this.run("animation.remove", json!({ "index": n }), cx);
                }
            }, cx))
            .child(button("deck-moves-close", "icons/close.svg", phrase("Close"), true, |this, cx| {
                this.moves_out = false;
                cx.notify()
            }, cx));
        let said = now.and_then(|n| all.get(n)).map(|a| self.move_lines(a, &theme, cx));
        Some(
            v_flex()
                .id("deck-moves")
                .absolute()
                .right_0()
                .top_0()
                .w(px(WIDE))
                .h(px(h))
                .bg(theme.background)
                .border_l_1()
                .border_color(theme.border)
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(head)
                .child(div().relative().flex_1().min_h_0().child(div().id("deck-moves-list").size_full().overflow_y_scroll().track_scroll(&self.moves_scroll).child(v_flex().pb(px(8.)).children(rows))).vertical_scrollbar(&self.moves_scroll))
                .children(said)
                .into_any_element(),
        )
    }

    /// Everything there is to say of one animation, a line each: what it is, and a press that drops what else it could be.
    fn move_lines(&self, a: &Animation, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> AnyElement {
        let start = match a.start {
            AnimStart::OnClick => t("On Click"),
            AnimStart::WithPrevious => t("With Previous"),
            AnimStart::AfterPrevious => t("After Previous"),
        };
        let ways = tools::ways(&a.effect, Some(a.class));
        let way = ways.iter().enumerate().find(|(n, (o, _))| a.option == *o || (*n == 0 && a.option.is_empty())).map(|(_, (_, w))| *w);
        let trigger = a.trigger.and_then(|id| self.slide_now()?.shape(id).map(|s| s.name.clone())).unwrap_or_else(|| t("None").into());
        let words = self.slide_now().and_then(|s| s.shape(a.shape)).is_some_and(|s| matches!(s.kind, ShapeKind::Shape) && s.text.as_ref().is_some_and(|t| !t.is_empty()));
        let mut all: Vec<(&'static str, &'static str, String)> = vec![("move-start", phrase("Start"), start.into())];
        if let Some(way) = way {
            all.push(("move-way", phrase("Effect Options"), way.into()));
        }
        if a.class != AnimClass::Media {
            all.push(("move-long", phrase("Duration"), secs(a.duration_ms)));
        }
        all.push(("move-wait", phrase("Delay"), secs(a.delay_ms)));
        if a.class != AnimClass::Media {
            all.push(("move-again", phrase("Repeat"), again_said(a.repeat)));
            all.push(("move-ease", phrase("Smooth Start and End"), ease_said(a)));
        }
        if words && a.class != AnimClass::Media {
            all.push(("move-words", phrase("Animate Text"), if a.text_build == TextBuild::ByParagraph { t("By Paragraph") } else { t("As One Object") }.into()));
        }
        all.push(("move-trigger", phrase("Trigger"), trigger));
        v_flex()
            .flex_shrink_0()
            .border_t_1()
            .border_color(theme.border)
            .py(px(6.))
            .children(all.into_iter().map(|(id, words, value)| {
                h_flex()
                    .id(id)
                    .relative()
                    .h(px(28.))
                    .mx(px(5.))
                    .px(px(9.))
                    .gap(px(8.))
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .lights(id, theme.foreground.opacity(0.06))
                    .child(anchor(&self.anchors, id))
                    .child(div().flex_shrink_0().text_size(px(12.)).text_color(theme.muted_foreground).child(t(words)))
                    .child(div().flex_1().min_w_0().truncate().text_right().text_size(px(12.5)).child(value))
                    .child(Icon::default().path("icons/chevron-down.svg").with_size(px(11.)).text_color(theme.muted_foreground))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        let rows = this.move_rows(id);
                        let under = this.anchors.borrow().get(id).copied();
                        if let Some(under) = under {
                            this.menus.show_under(id, under, rows);
                            cx.notify();
                        }
                    }))
            }))
            .into_any_element()
    }

    /// What drops from one of those lines, and from the page's own tools for the same.
    pub(super) fn move_rows(&self, id: &str) -> Vec<Entry> {
        let Some((n, a)) = self.moving() else { return Vec::new() };
        let timing = |with: Value, icon: &'static str, words: String, on: bool| {
            let mut with = with;
            with["index"] = json!(n);
            row_on("animation.timing", with, icon, words, on)
        };
        match id {
            "move-start" => [("onClick", "icons/hand-finger.svg", t("On Click"), AnimStart::OnClick), ("withPrevious", "icons/arrows-join.svg", t("With Previous"), AnimStart::WithPrevious), ("afterPrevious", "icons/arrow-bar-to-right.svg", t("After Previous"), AnimStart::AfterPrevious)].into_iter().map(|(key, icon, words, is)| timing(json!({ "start": key }), icon, words.into(), a.start == is)).collect(),
            "move-way" => tools::ways(&a.effect, Some(a.class)).into_iter().enumerate().map(|(k, (o, words))| row_on("animation.options", json!({"option": o, "index": n}), "icons/arrow-right.svg", words, a.option == o || (k == 0 && a.option.is_empty()))).collect(),
            "move-long" => [250, 500, 750, 1000, 1500, 2000, 3000, 5000, 20000].into_iter().map(|ms| timing(json!({ "duration": ms }), "icons/stopwatch.svg", secs(ms), a.duration_ms == ms)).collect(),
            "move-wait" => [0, 250, 500, 1000, 2000, 3000, 5000].into_iter().map(|ms| timing(json!({ "delay": ms }), "icons/hourglass.svg", secs(ms), a.delay_ms == ms)).collect(),
            "move-again" => [1, 2, 3, 4, 5, 10, u32::MAX].into_iter().map(|k| timing(json!({ "repeat": k }), "icons/repeat.svg", again_said(k), a.repeat.max(1) == k)).collect(),
            "move-ease" => [(0., 0.), (0.5, 0.), (0., 0.5), (0.5, 0.5)].into_iter().map(|(s, e)| row_on("move.ease", json!({"index": n, "start": s, "end": e}), "icons/spline.svg", ease_words(s, e), (a.smooth_start > 0.) == (s > 0.) && (a.smooth_end > 0.) == (e > 0.))).collect(),
            "move-words" => [("asOne", t("As One Object"), TextBuild::AsOne), ("byParagraph", t("By Paragraph"), TextBuild::ByParagraph)].into_iter().map(|(key, words, is)| row_on("animation.options", json!({"textBuild": key, "index": n}), "icons/list-details.svg", words, a.text_build == is)).collect(),
            "move-trigger" => {
                let mut rows = vec![timing(json!({ "trigger": null }), "icons/ban.svg", t("None").into(), a.trigger.is_none()), Entry::Rule, Entry::Note(t("On Click of").into())];
                rows.extend(self.slide_now().into_iter().flat_map(|s| &s.shapes).filter(|s| !s.hidden).map(|s| timing(json!({ "trigger": s.id.0 }), "icons/hand-finger.svg", s.name.clone(), a.trigger == Some(s.id))));
                rows
            }
            _ => Vec::new(),
        }
    }

    /// An animation of the list chosen, with the shape that has it.
    fn move_choose(&mut self, n: usize, cx: &mut Context<Self>) {
        let Some(id) = self.slide_now().and_then(|s| s.animations.get(n)).map(|a| a.shape) else { return };
        self.run("edit.select", json!({"ids": [id.0]}), cx);
        self.move_at = Some(n);
        cx.notify();
    }

    fn move_by(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some((n, _)) = self.moving() else { return };
        let Some(to) = n.checked_add_signed(by) else { return };
        self.run("animation.move", json!({"index": n, "to": to}), cx);
        self.move_at = Some(to);
        cx.notify();
    }

    /// The commands of motions the engine has not. Whether it was one.
    pub(super) fn move_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        match cmd {
            "move.ease" => {
                let (n, start, end) = (with["index"].as_u64().unwrap_or(0) as usize, with["start"].as_f64().unwrap_or(0.), with["end"].as_f64().unwrap_or(0.));
                self.as_one("Timing", |s| s.edit(|deck, sel| {
                    if let Some(a) = deck.slides.get_mut(sel.slide).and_then(|s| Arc::make_mut(s).animations.get_mut(n)) {
                        (a.smooth_start, a.smooth_end) = (start, end);
                    }
                    Ok(())
                }).is_ok(), cx);
            }
            // The engine has one way for every shape a path can be.
            "animation.options" if with["option"].is_string() => {
                self.run(cmd, with.clone(), cx);
                let option = with["option"].as_str().unwrap_or_default().to_string();
                if let Some((n, a)) = self.moving().filter(|(_, a)| a.class == AnimClass::Path) {
                    let path = deckcraft_anim::default_path(&a.effect, &option);
                    if !path.is_empty() {
                        if let Some(st) = self.session.active_mut() {
                            let at = st.selection.slide;
                            if let Some(a) = Arc::make_mut(&mut st.doc).slides.get_mut(at).and_then(|s| Arc::make_mut(s).animations.get_mut(n)) {
                                (a.path, a.preset_id) = (Some(path), None);
                            }
                        }
                    }
                }
                self.after(cx);
                self.preview(false, cx);
            }
            _ => return false,
        }
        true
    }

    /// The colors an emphasis that has one can take.
    pub(super) fn move_ink(&mut self, key: &str, cx: &mut Context<Self>) {
        let ink = if key.starts_with(['{', '"']) { serde_json::from_str(key).unwrap_or(Value::Null) } else { json!(key) };
        let (Some(color), Some((n, _))) = (strip::color_of(&ink), self.moving()) else { return };
        self.as_one("Effect Options", |s| s.edit(|deck, sel| {
            if let Some(a) = deck.slides.get_mut(sel.slide).and_then(|s| Arc::make_mut(s).animations.get_mut(n)) {
                a.color = Some(color.clone());
            }
            Ok(())
        }).is_ok(), cx);
    }
}

/// Points drawn on a slide as a path of the file's: from the first, in shares of the slide, a curve smoothed through every few.
fn path_of(way: &[deckcraft_engine::geom::Point], (w, h): (f64, f64)) -> String {
    use std::fmt::Write as _;
    let at = |p: &deckcraft_engine::geom::Point| ((p.x - way[0].x) / w, (p.y - way[0].y) / h);
    let mut out = String::from("M 0 0 L");
    let every = (way.len() / 60).max(1);
    for (n, p) in way.iter().enumerate().skip(1).filter(|(n, _)| n % every == 0 || *n == way.len() - 1) {
        let _ = n;
        let (x, y) = at(p);
        let _ = write!(out, " {x:.4} {y:.4}");
    }
    out + " E"
}

fn again_said(n: u32) -> String {
    match n {
        0 | 1 => t("None").into(),
        u32::MAX => t("Until Next Click").into(),
        n => n.to_string(),
    }
}

fn ease_words(start: f64, end: f64) -> &'static str {
    match (start > 0., end > 0.) {
        (false, false) => t("None"),
        (true, false) => t("Smooth Start"),
        (false, true) => t("Smooth End"),
        _ => t("Smooth Start and End"),
    }
}

fn ease_said(a: &Animation) -> String {
    ease_words(a.smooth_start, a.smooth_end).into()
}

#[cfg(test)]
mod tests {
    use super::path_of;
    use deckcraft_engine::geom::Point;

    #[test]
    fn a_path_drawn_is_in_shares_of_the_slide() {
        let path = path_of(&[Point::new(100., 100.), Point::new(200., 100.), Point::new(200., 154.)], (1000., 540.));
        assert_eq!(path, "M 0 0 L 0.1000 0.0000 0.1000 0.1000 E");
        let way = deckcraft_anim::MotionPath::parse(&path);
        assert_eq!(way.points.last(), Some(&(0.1, 0.1)));
    }
}
