//! What the slides stand on: the four variants of the theme that is on, and the twelve background styles, both of a slide's master and so of every slide on it.
//!
//! PowerPoint keeps neither in a file of its own kind. A theme of its own has its variants beside it, and a deck made from it is only told which it was made from; in all of them the four are the theme on a light ground and on a dark one, each with its accents as they are and in another order, which is what is made here. A background style is a number of the theme's three fills for grounds and one of its four colors for them, the dark two with the light and the dark of the whole theme changed over (`p:bgRef` and `p:clrMap`, as PowerPoint was seen to write each of them).

use deckcraft_color::{Rgba, SchemeSlot};
use deckcraft_model::{Background, ColorRef, Master, MasterId};

use super::*;
use crate::office_ui::{Card, Cell, Cells, Face};

/// Where each accent of the other order is from. Done twice it is the first order again.
const TURNED: [usize; 6] = [2, 5, 0, 3, 4, 1];
/// Where the accents begin among a theme's twelve colors.
const ACCENTS: usize = 4;
pub(super) const STYLES: usize = 12;

/// The theme's light and dark in their places, or changed over.
fn map(dark: bool) -> Vec<(String, String)> {
    let over = if dark { [("bg1", "dk1"), ("tx1", "lt1"), ("bg2", "dk2"), ("tx2", "lt2")] } else { [("bg1", "lt1"), ("tx1", "dk1"), ("bg2", "lt2"), ("tx2", "dk2")] };
    let own = ["accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
    over.iter().map(|(k, v)| (k.to_string(), v.to_string())).chain(own.iter().map(|k| (k.to_string(), k.to_string()))).collect()
}

fn is_dark(m: &Master) -> bool {
    m.map_slot(SchemeSlot::Bg1) == SchemeSlot::Dk1
}

/// Which of the background styles a master has, from none.
pub(super) fn style_of(m: &Master) -> Option<usize> {
    let Some(Background::Ref { idx, color }) = &m.background else { return None };
    let fill = idx.checked_sub(1001).filter(|n| *n < 3)? as usize;
    let second = *color == ColorRef::scheme(SchemeSlot::Bg2);
    if !second && *color != ColorRef::scheme(SchemeSlot::Bg1) {
        return None;
    }
    let ground = match (is_dark(m), second) {
        (false, false) => 0,
        (false, true) => 1,
        (true, true) => 2,
        (true, false) => 3,
    };
    Some(fill * 4 + ground)
}

/// A background style on a master.
pub(super) fn stand_on(m: &mut Master, style: usize) {
    let (fill, ground) = (style / 4, style % 4);
    let second = matches!(ground, 1 | 2);
    m.background = Some(Background::Ref { idx: 1001 + fill as u32, color: ColorRef::scheme(if second { SchemeSlot::Bg2 } else { SchemeSlot::Bg1 }) });
    m.color_map = map(ground > 1);
}

/// One of the four: its theme's colors, and whether it is dark.
pub(super) type Variant = ([Rgba; 12], bool);

/// The four variants of a master's theme. `first` has the accents as they were before one was chosen, so the four stay in their places.
pub(super) fn variants(m: &Master, first: Option<&[Rgba; 12]>) -> [Variant; 4] {
    let now = m.theme.colors.colors;
    let turned = |of: &[Rgba; 12]| {
        let mut out = *of;
        TURNED.iter().enumerate().for_each(|(to, from)| out[ACCENTS + to] = of[ACCENTS + from]);
        out
    };
    let own = first.filter(|f| **f == turned(&now)).copied().unwrap_or(now);
    let other = turned(&own);
    [(own, false), (other, false), (own, true), (other, true)]
}

pub(super) fn vary(m: &mut Master, (colors, dark): &Variant) {
    m.theme.colors.colors = *colors;
    m.color_map = map(*dark);
    // A theme with a ground of its own keeps it, in the light or the dark it has now.
    if m.background.is_none() {
        stand_on(m, if *dark { 3 } else { 0 });
    }
}

impl DeckPane {
    /// The master the slide showing stands on.
    fn stood_on(&self) -> Option<(MasterId, Arc<Master>)> {
        let (deck, slide) = (self.deck()?, self.slide_now()?);
        let id = deck.master_for(slide)?.0.id;
        Some((id, deck.masters.iter().find(|m| m.id == id)?.clone()))
    }

    /// Its colors as the file had them.
    fn first_colors(&self, m: &Master) -> Option<[Rgba; 12]> {
        let Kept::File(base) = &self.kept else { return None };
        base.masters.iter().find(|x| x.id == m.id && x.theme.name == m.theme.name).map(|x| x.theme.colors.colors)
    }

    /// Four slides as the one showing would be, drawn off the main thread; the card drops with them.
    pub(super) fn drop_variants(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, m)) = self.stood_on() else { return };
        let Some(deck) = self.deck().cloned() else { return };
        let all = variants(&m, self.first_colors(&m).as_ref());
        let now = (m.theme.colors.colors, is_dark(&m));
        let (at, tall) = (self.slide(), (150. * deck.slide_size.height / deck.slide_size.width.max(1.)) as f32);
        let chosen = all.iter().position(|v| *v == now).map(|n| n.to_string().into());
        let drawn = cx.background_spawn(async move {
            all.iter()
                .map(|v| {
                    let mut deck = (*deck).clone();
                    if let Some(m) = deck.masters.iter_mut().find(|m| m.id == id) {
                        vary(Arc::make_mut(m), v);
                    }
                    let scale = 300. / deck.slide_size.width.max(1.);
                    draw::image(deckcraft_render::render_slide(&deck, at, &deckcraft_render::RenderOpts { scale, ..Default::default() }))
                })
                .collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let drawn = drawn.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let cells = drawn.into_iter().enumerate().map(|(n, picture)| Cell { key: n.to_string().into(), words: tf("Variant {n}", &[("n", &(n + 1))]).into(), face: Face::Picture(picture) }).collect();
                this.drop("deck-variants", Card::Cells(Cells { cells, across: 2, size: (162., tall.clamp(60., 170.) + 12.), named: false, chosen, more: Vec::new() }), window, cx);
            });
        })
        .detach();
    }

    pub(super) fn drop_grounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, m)) = self.stood_on() else { return };
        let Some(size) = self.deck().map(|d| d.slide_size) else { return };
        let chosen = style_of(&m).filter(|_| self.slide_now().is_some_and(|s| s.background.is_none())).map(|n| n.to_string().into());
        let drawn = cx.background_spawn(async move {
            (0..STYLES)
                .map(|n| {
                    let mut deck = deckcraft_model::defaults::blank_presentation(size, Default::default(), false);
                    let own = Arc::make_mut(deck.masters.first_mut()?);
                    (own.theme, own.shapes) = (m.theme.clone(), Vec::new());
                    stand_on(own, n);
                    let layout = own.layouts.last()?.id;
                    deck.slides = vec![Arc::new(deckcraft_model::Slide { id: SlideId(1), layout, show_master_shapes: false, ..Default::default() })];
                    draw::image(deckcraft_render::render_slide(&deck, 0, &deckcraft_render::RenderOpts { scale: 150. / size.width.max(1.), ..Default::default() }))
                })
                .collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let drawn = drawn.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let tall = (75. * size.height / size.width.max(1.)) as f32;
                let cells = drawn.into_iter().enumerate().map(|(n, picture)| Cell { key: n.to_string().into(), words: tf("Style {n}|background", &[("n", &(n + 1))]).into(), face: Face::Picture(picture) }).collect();
                this.drop("deck-grounds", Card::Cells(Cells { cells, across: 4, size: (86., tall.clamp(34., 90.) + 11.), named: false, chosen, more: Vec::new() }), window, cx);
            });
        })
        .detach();
    }

    /// One of them chosen. Whether it was of these.
    pub(super) fn ground_picked(&mut self, what: &str, key: &str, cx: &mut Context<Self>) -> bool {
        if !matches!(what, "deck-variants" | "deck-grounds") {
            return false;
        }
        let (Some((id, m)), Ok(n)) = (self.stood_on(), key.parse::<usize>()) else { return true };
        let styled = what == "deck-grounds";
        let graphics = self.themed_icons();
        let variant = variants(&m, self.first_colors(&m).as_ref()).get(n).copied();
        self.as_one(if styled { "Background Styles" } else { "Variants" }, |s| {
            s.edit(|deck, _| {
                let Some(own) = deck.masters.iter_mut().find(|m| m.id == id).map(Arc::make_mut) else { return Ok(()) };
                if styled {
                    stand_on(own, n);
                    // As PowerPoint does it: a slide with a ground of its own has the style's from now on.
                    let layouts: Vec<_> = own.layouts.iter().map(|l| l.id).collect();
                    for slide in deck.slides.iter_mut().filter(|s| layouts.contains(&s.layout) && s.background.is_some()) {
                        Arc::make_mut(slide).background = None;
                    }
                } else if let Some(v) = &variant {
                    vary(own, v);
                }
                things::redrawn(deck, &graphics);
                Ok(())
            })
            .is_ok()
        }, cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    #[test]
    fn a_style_is_known_again_and_kept_in_the_file() {
        let s = Session::with_new();
        let doc = &s.doc().unwrap().doc;
        let bytes = Arc::new(deckcraft_pptx::export(doc).unwrap());
        let read = deckcraft_pptx::import(&bytes).unwrap();
        for n in 0..STYLES {
            let mut deck = read.clone();
            stand_on(Arc::make_mut(&mut deck.masters[0]), n);
            assert_eq!(style_of(&deck.masters[0]), Some(n));
            // Written into the file it came from, as a save does it, and as a file made anew.
            let base = keep::Base::of(bytes.clone(), &read).unwrap();
            for out in [base.write(&deck, &Default::default(), "pptx").unwrap().0, deckcraft_pptx::export(&deck).unwrap()] {
                let back = deckcraft_pptx::import(&out).unwrap();
                assert_eq!(style_of(&back.masters[0]), Some(n));
                assert_eq!(is_dark(&back.masters[0]), n % 4 > 1);
            }
        }
    }

    #[test]
    fn the_four_variants_stay_in_their_places() {
        let s = Session::with_new();
        let mut m = (*s.doc().unwrap().doc.masters[0]).clone();
        let first = m.theme.colors.colors;
        let all = variants(&m, Some(&first));
        assert_eq!((all[0].0, all[2].1, all[1].0 == all[0].0), (first, true, false));
        for v in &all {
            vary(&mut m, v);
            assert_eq!(variants(&m, Some(&first)), all);
            assert_eq!((m.theme.colors.colors, is_dark(&m)), *v);
        }
    }
}
