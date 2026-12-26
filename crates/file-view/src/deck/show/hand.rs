//! The hand in a show: pens, a marker and an eraser over the slides, and a light to point with. What is drawn stands on its slide for as long as the show goes, and at the end is kept in the deck or let go, as the person says.

use super::*;
use crate::ink::pens::{self, Pen};
use crate::ink::{Change, Did, Drawing, Ink, InkHost, Kind, Place, Sheet, Tool};
use crate::widgets::choice_pill;

/// What is drawn over the slides, and the light, for both windows.
#[derive(Default)]
pub(super) struct Marks {
    pub drawn: Vec<Drawing>,
    /// What an undo brings back, a step at a time.
    was: Vec<Vec<Drawing>>,
    next: u64,
    /// Where the light is on the slide, while it is the pointer.
    pub light: Option<At2>,
    pub lit: bool,
    /// The show is over, and whether to keep what was drawn is asked.
    pub asked: bool,
}

/// What a key with ⌘ takes in the hand, by PowerPoint's own keys.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Take {
    Arrow,
    Pen,
    Marker,
    Eraser,
    Light,
    Undo,
    Clear,
}

pub(super) fn taken(key: &Keystroke, cx: &App) -> Option<Take> {
    let m = &key.modifiers;
    if m.secondary(cx) && !m.alt && !m.shift {
        return Some(match key.key.as_str() {
            "a" => Take::Arrow,
            "p" => Take::Pen,
            "i" => Take::Marker,
            "e" => Take::Eraser,
            "l" => Take::Light,
            "z" => Take::Undo,
            _ => return None,
        });
    }
    (!m.modified() && key.key == "e").then_some(Take::Clear)
}

impl Show {
    fn place(&self) -> Place {
        self.deck.slides.get(self.state.slide).map_or(0, |s| u64::from(s.id.0))
    }

    /// Whether the slide can be drawn on now.
    pub(super) fn drawable(&self) -> bool {
        self.what == For::Seeing && !self.state.ended && self.turn.is_none() && self.blank.is_none() && !self.marks.asked
    }

    /// What was drawn kept in the deck, or not, and the show over.
    pub(super) fn answer(&mut self, keep: bool, cx: &mut Context<Self>) {
        let drawn = std::mem::take(&mut self.marks.drawn);
        self.marks.asked = false;
        if keep {
            let owner = self.owner.clone();
            cx.defer(move |cx| {
                let _ = owner.update(cx, |pane, cx| pane.keep_marks(drawn, cx));
            });
        }
        self.end(cx);
    }
}

impl DeckPane {
    /// What was drawn in a show, on the slides it was drawn on, as one step.
    fn keep_marks(&mut self, drawn: Vec<Drawing>, cx: &mut Context<Self>) {
        self.as_one("Ink Annotations", |s| {
            for mut d in drawn {
                let place = d.place;
                    d.id = 0;
                inks::step(s, place, vec![Change::Put(d)], &|_| None);
            }
            true
        }, cx);
    }
}

impl InkHost for Screen {
    fn ink(&self) -> &Ink {
        &self.ink
    }

    fn ink_mut(&mut self) -> &mut Ink {
        &mut self.ink
    }

    fn ink_sheets(&self) -> Vec<Sheet> {
        self.sheet.get().into_iter().collect()
    }

    fn ink_drawings(&self, place: Place) -> Vec<Drawing> {
        self.drawn.iter().filter(|d| d.place == place).cloned().collect()
    }

    fn ink_step(&mut self, _: Did, all: Vec<Change>, _: &mut Window, cx: &mut Context<Self>) -> u64 {
        let put = self.show.update(cx, |s, cx| {
            let mut put = 0;
            s.marks.was.push(s.marks.drawn.clone());
            for change in all {
                match change {
                    Change::Put(mut d) => {
                        s.marks.next += 1;
                        (put, d.id) = (s.marks.next, s.marks.next);
                        s.marks.drawn.push(d);
                    }
                    Change::Set(d) => {
                        if let Some(was) = s.marks.drawn.iter_mut().find(|o| o.id == d.id) {
                            *was = d;
                        }
                    }
                    Change::Drop(_, id) => s.marks.drawn.retain(|d| d.id != id),
                    _ => {}
                }
            }
            cx.notify();
            put
        });
        self.drawn = self.show.read(cx).marks.drawn.clone();
        put
    }
}

impl Screen {
    /// The place in the row of the pen last used, or of the first marker.
    fn pen_of(kind: Kind) -> Option<usize> {
        let all = pens::pens();
        let is = |p: &Pen| (p.kind == Kind::Highlighter) == (kind == Kind::Highlighter);
        all.all.get(all.last).filter(|p| is(p)).map(|_| all.last).or_else(|| all.all.iter().position(is))
    }

    pub(super) fn take_up(&mut self, what: Take, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ink::hand;
        if self.show.read(cx).what != For::Seeing {
            return;
        }
        let lit = matches!(what, Take::Light) && !self.show.read(cx).marks.lit;
        if !matches!(what, Take::Undo | Take::Clear) {
            self.show.update(cx, |s, cx| {
                (s.marks.lit, s.marks.light) = (lit, None);
                cx.notify();
            });
        }
        match what {
            Take::Arrow | Take::Light => hand::put_down(self, cx),
            Take::Pen | Take::Marker => {
                if let Some(n) = Self::pen_of(if what == Take::Pen { Kind::Pen } else { Kind::Highlighter }) {
                    hand::take(self, Tool::Pen(n), window, cx);
                }
            }
            Take::Eraser => hand::take(self, Tool::Eraser(pens::Eraser::Stroke), window, cx),
            Take::Undo => {
                self.show.update(cx, |s, cx| {
                    if let Some(was) = s.marks.was.pop() {
                        s.marks.drawn = was;
                    }
                    cx.notify();
                });
            }
            Take::Clear => {
                let place = self.show.read(cx).place();
                hand::clear(self, place, window, cx);
            }
        }
        cx.notify();
    }

    /// Escape: what is in the hand is put down before the show is ended.
    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) -> bool {
        if crate::ink::escape(self, cx) {
            return true;
        }
        self.show.update(cx, |s, cx| {
            let was = std::mem::take(&mut s.marks.lit);
            s.marks.light = None;
            if was {
                cx.notify();
            }
            was
        })
    }

    /// What is drawn, the hand and the light, over a slide that stands at `corner` in the window, as large as this.
    pub(super) fn over_slide(&mut self, corner: Point<Pixels>, (w, h): (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let show = self.show.read(cx);
        let ok = show.drawable();
        let (place, wide, light) = (show.place(), show.deck.slide_size.width as f32, show.marks.light.filter(|_| ok && show.marks.lit));
        self.drawn = show.marks.drawn.clone();
        let scale = w / wide.max(1.);
        self.sheet.set(ok.then(|| Sheet { place, corner, scale, room: Bounds::new(corner, size(px(w), px(h))) }));
        if !ok {
            return Vec::new();
        }
        let mut out = vec![crate::ink::layer(self, window, cx)];
        if let Some(p) = light {
            let (x, y) = (f32::from(corner.x) + p.x as f32 * scale, f32::from(corner.y) + p.y as f32 * scale);
            let round = |r: f32, ink: Hsla| div().absolute().left(px(x - r)).top(px(y - r)).size(px(r * 2.)).rounded_full().bg(ink);
            let red = Hsla::from(rgb(0xFF2A1F));
            out.push(div().absolute().inset_0().children([round(13., red.opacity(0.18)), round(9., red.opacity(0.32)), round(5.5, red), round(2.4, white().opacity(0.85))]).into_any_element());
        }
        out
    }

    /// The pointer's own tools at the show's foot, out while the pointer moves or is something else.
    pub(super) fn hand_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let show = self.show.read(cx);
        let (tool, lit, captioned) = (self.ink.tool(), show.marks.lit, show.has_captions());
        if !show.drawable() || !(self.speaker || show.moved.elapsed() < REST || self.on_bar.get()) {
            return None;
        }
        let theme = cx.theme().clone();
        let (dark, some) = (!self.speaker, show.marks.drawn.iter().any(|d| d.place == show.place()));
        let (ink, ground, edge) = if dark { (white(), black().opacity(0.62), white().opacity(0.16)) } else { (theme.foreground, theme.popover, theme.border) };
        let press = |id: SharedString, icon: &'static str, words: SharedString, on: bool, tint: Option<Hsla>, act: Rc<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)>, cx: &mut Context<Self>| {
            div()
                .id(id.clone())
                .relative()
                .size(px(30.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(on, |d| d.bg(ink.opacity(0.2)))
                .lights(id, ink.opacity(0.12))
                .child(Icon::default().path(icon).with_size(px(17.)).text_color(ink))
                // A dark one on the dark bar has a light edge, or it is not seen.
                .children(tint.map(|c| div().absolute().bottom(px(2.)).left(px(7.)).right(px(7.)).h(px(4.)).rounded(px(2.)).bg(c).when(ink.l > 0.5 && c.l < 0.25, |d| d.border_1().border_color(white().opacity(0.7)))))
                .managed_tooltip(move |window, cx| crate::widgets::tip(words.clone(), window, cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    act(this, window, cx)
                }))
        };
        let take = |what: Take| -> Rc<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)> { Rc::new(move |this, window, cx| this.take_up(what, window, cx)) };
        let rule = || div().w(px(1.)).h(px(18.)).mx(px(2.)).bg(edge);
        let mut row = h_flex()
            .id("show-hand")
            .h(px(40.))
            .px(px(5.))
            .gap(px(2.))
            .items_center()
            .rounded(px(12.))
            .bg(ground)
            .border_1()
            .border_color(edge)
            .when(dark, |d| d.shadow_lg())
            .occlude()
            .on_hover({
                let on = self.on_bar.clone();
                move |over, _, _| on.set(*over)
            })
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation()
            })
            .child(press("hand-arrow".into(), "icons/pointer.svg", format!("{} (⌘A)", t("Pointer")).into(), tool.is_none() && !lit, None, take(Take::Arrow), cx))
            .child(press("hand-light".into(), "icons/zap.svg", format!("{} (⌘L)", t("Laser Pointer")).into(), lit, None, take(Take::Light), cx));
        if crate::hear::ready() {
            let act: Rc<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)> = Rc::new(|this, _, cx| this.show.update(cx, |s, cx| s.captions_turn(cx)));
            row = row.child(press("hand-captions".into(), "icons/subtitles.svg", format!("{} (J)", t("Subtitles")).into(), captioned, None, act, cx));
        }
        row = row.child(rule());
        for (n, p) in pens::pens().all.iter().enumerate() {
            let hue = crate::ink::paint::hue(p.brush().at([40., 0.]), 1.);
            let act: Rc<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)> = Rc::new(move |this, window, cx| {
                this.show.update(cx, |s, _| (s.marks.lit, s.marks.light) = (false, None));
                crate::ink::hand::take(this, Tool::Pen(n), window, cx)
            });
            row = row.child(press(SharedString::from(format!("hand-pen-{n}")), Pen::icon(p.kind), p.said().into(), tool == Some(Tool::Pen(n)), Some(hue), act, cx));
        }
        row = row.child(rule()).child(press("hand-eraser".into(), "icons/eraser.svg", format!("{} (⌘E)", t("Eraser")).into(), matches!(tool, Some(Tool::Eraser(_))), None, take(Take::Eraser), cx));
        if some {
            row = row.child(press("hand-clear".into(), "icons/trash.svg", t("Erase All Ink on Slide").into(), false, None, take(Take::Clear), cx));
        }
        Some(row.into_any_element())
    }

    /// Whether to keep what was drawn, asked over the last of the show.
    pub(super) fn keep_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.show.read(cx).marks.asked {
            return None;
        }
        let theme = cx.theme().clone();
        let say = |keep: bool| {
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                swallow_click(window, cx);
                this.show.update(cx, |s, cx| s.answer(keep, cx));
            })
        };
        let card = v_flex()
            .p(px(20.))
            .gap(px(18.))
            .rounded(px(14.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .text_color(theme.foreground)
            .child(div().text_size(px(15.)).font_weight(FontWeight::MEDIUM).child(t("Want to keep your ink annotations?")))
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(choice_pill("marks-discard", "icons/trash.svg", t("Discard"), Press::Quiet, false, &theme).on_click(say(false)))
                    .child(choice_pill("marks-keep", "icons/check.svg", t("Keep"), Press::Primary, false, &theme).on_click(say(true))),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .bg(black().opacity(0.35))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation()
                })
                .child(card)
                .into_any_element(),
        )
    }
}
