//! A link on a line of its own as a card, in three sizes: small, a row of its
//! icon, its name and where it is; medium, its name, a few words of it and
//! where it is, its picture beside them; large, its picture over them. The line
//! holds the link alone, `<a href data-card>words</a>`, so any app reads it as
//! the link it is.
//!
//! A card of a file says its kind and size, with a PDF's first page, a picture
//! itself or the start of a text's words. A card of a page of the web says what
//! the page's head does (`file_core::link_card`), read once over the network and
//! kept in the cache; until then, and with no network, the link's words and its
//! site.

use std::path::Path;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _, StyledExt as _};

use file_core::link_card::{self, LinkCard};
use file_core::notes::{card_meta, plain_start, CardSize};

use super::{Body, Figure, Place, What, ROUND};

const SMALL_H: f32 = 52.;
const MEDIUM_H: f32 = 116.;
const LARGE_W: f32 = 520.;
/// The words' part of a large one.
const LARGE_WORDS: f32 = 100.;
/// The picture beside a medium one's words, by its height.
const MEDIUM_PICTURE: f32 = 1.5;
/// How much of a text a card shows.
const EXCERPT: usize = 600;
/// How large a picture on a card is kept.
const COVER: u32 = 1040;

pub(super) fn size_of(size: CardSize, room: f32) -> (f32, f32) {
    match size {
        CardSize::Small => (room, SMALL_H),
        CardSize::Medium => (room, MEDIUM_H),
        CardSize::Large => {
            let w = if crate::touch::full_width() { room } else { room.min(LARGE_W) }.round();
            (w, (w * 0.5).round() + LARGE_WORDS)
        }
    }
}

/// What is known of what it leads to.
#[derive(Default)]
pub(super) struct Facts {
    page: Option<LinkCard>,
    meta: String,
    excerpt: Option<String>,
    icon: Option<ImageSource>,
    cover: Option<ImageSource>,
}

fn picture(path: std::path::PathBuf) -> ImageSource {
    ImageSource::Resource(Resource::Path(path.into()))
}

fn of_page(page: LinkCard) -> Facts {
    Facts { icon: page.icon.clone().map(picture), cover: page.image.clone().map(picture), page: Some(page), ..Default::default() }
}

/// A file's, read off the window's thread.
fn of_file(path: &Path) -> (String, Option<String>, Option<Cover>) {
    let name = path.to_string_lossy();
    if crate::pictures::is_picture(&name) {
        return (card_meta(path), None, crate::pictures::drawable(path).map(Cover::File));
    }
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        let page = std::fs::read(path).ok().and_then(|b| file_core::export::Pages::made(b).ok()).and_then(|p| {
            let (w, _) = p.size(0)?;
            p.draw(0, COVER as f32 * 0.7 / w.max(1.))
        });
        return (card_meta(path), None, page.map(Cover::Page));
    }
    let words = match file_core::export::read_plain(path) {
        Some(file_core::export::Reads::Note { text, .. } | file_core::export::Reads::File(text)) => Some(plain_start(&text, EXCERPT)).filter(|s| !s.is_empty()),
        None => None,
    };
    (card_meta(path), words, None)
}

enum Cover {
    File(std::path::PathBuf),
    Page(file_core::export::Picture),
}

impl Figure {
    pub(super) fn read_card(&mut self, cx: &mut Context<Self>) {
        if let Some(file) = self.file.clone() {
            let reading = cx.background_executor().spawn(async move { of_file(&file) });
            cx.spawn(async move |this, cx| {
                let (meta, excerpt, cover) = reading.await;
                let cover = cover.and_then(|c| match c {
                    Cover::File(path) => Some(picture(path)),
                    Cover::Page(p) => {
                        let mut pixels = p.rgba;
                        crate::widgets::blue_first(&mut pixels);
                        let frame = image::Frame::new(image::RgbaImage::from_raw(p.width, p.height, pixels)?);
                        Some(ImageSource::Render(Arc::new(RenderImage::new(vec![frame]))))
                    }
                });
                let _ = this.update(cx, |this, cx| this.card_is(Facts { meta, excerpt, cover, ..Default::default() }, cx));
            })
            .detach();
            return;
        }
        let href = self.facts.lone.src.clone();
        cx.spawn(async move |this, cx| {
            let kept = cx.background_spawn({
                let href = href.clone();
                async move { link_card::cached(&href) }
            });
            let kept = kept.await;
            // One that could not be reached a moment ago is let be for now.
            let stale = kept.as_ref().is_none_or(LinkCard::stale);
            if let Some(page) = kept.filter(|k| !k.failed) {
                let _ = this.update(cx, |this, cx| this.card_is(of_page(page), cx));
            }
            if stale {
                if let Ok(page) = cx.background_spawn(async move { link_card::fetch(&href) }).await {
                    let _ = this.update(cx, |this, cx| this.card_is(of_page(page), cx));
                }
            }
        })
        .detach();
    }

    fn card_is(&mut self, facts: Facts, cx: &mut Context<Self>) {
        if let Body::Card(was) = &mut self.body {
            // A page of a PDF drawn here is no one's else to let go of.
            if let Some(ImageSource::Render(old)) = std::mem::replace(was, facts).cover {
                cx.defer(move |cx| cx.drop_image(old, None));
            }
        }
        cx.notify();
    }

    /// The page's title, else the link's words, else its site; a file's words,
    /// else its name.
    fn card_title(&self) -> String {
        let lone = &self.facts.lone;
        let words = Some(lone.words.trim()).filter(|w| !w.is_empty() && *w != lone.src).map(str::to_string);
        let Body::Card(facts) = &self.body else { return String::new() };
        match &self.file {
            Some(_) => words.unwrap_or_else(|| self.name()),
            None => facts.page.as_ref().and_then(|p| p.title.clone()).filter(|t| !t.is_empty()).or(words).unwrap_or_else(|| self.name()),
        }
    }

    pub(super) fn draw_card(&self, place: Place, cx: &mut Context<Self>) -> AnyElement {
        let (Body::Card(facts), What::Card(size)) = (&self.body, self.facts.what) else { return div().into_any_element() };
        let theme = cx.theme().clone();
        let web = self.file.is_none();
        let quiet = theme.muted_foreground;
        let icon = |side: f32| match (web, &facts.icon) {
            (true, Some(icon)) => img(crate::pictures::through(&self.kept, icon.clone(), 128)).size(px(side)).rounded(px(side * 0.22)).flex_shrink_0().into_any_element(),
            (true, None) => Icon::default().path("icons/globe.svg").with_size(px(side)).text_color(quiet).flex_shrink_0().into_any_element(),
            _ => div().flex_shrink_0().child(icons::icon(icons::files::path(&self.name(), theme.mode.is_dark()), px(side))).into_any_element(),
        };
        let meta = if web { facts.page.as_ref().and_then(|p| p.site.clone()).unwrap_or_else(|| self.name()) } else { facts.meta.clone() };
        let words = if web { facts.page.as_ref().and_then(|p| p.description.clone()) } else { facts.excerpt.clone().filter(|_| size != CardSize::Large) };
        let title = |px_: f32| div().flex_shrink_0().min_w_0().text_size(px(px_)).line_height(px(px_ + 5.)).font_weight(FontWeight::SEMIBOLD).truncate().child(self.card_title());
        let words = words.map(|w| div().flex_shrink_0().min_w_0().text_size(px(13.)).line_height(px(18.)).text_color(quiet).line_clamp(2).text_ellipsis().child(w));
        let foot = h_flex().flex_shrink_0().h(px(18.)).gap(px(6.)).min_w_0().child(icon(14.)).child(div().min_w_0().truncate().text_size(px(12.)).text_color(quiet).child(meta.clone()));
        let cover = |round: Corners<Pixels>| {
            let ground = div().size_full().overflow_hidden().corner_radii(round).bg(theme.muted.opacity(0.6));
            match (&facts.cover, &facts.excerpt) {
                (Some(cover), _) => ground.child(img(crate::pictures::through(&self.kept, cover.clone(), COVER)).size_full().object_fit(ObjectFit::Cover).corner_radii(round)),
                (None, Some(words)) if size == CardSize::Large => ground.px(px(16.)).py(px(12.)).child(div().text_size(px(11.)).line_height(px(16.)).text_color(quiet).child(words.clone())),
                _ => ground.flex().items_center().justify_center().child(icon(32.)),
            }
        };
        let round = px(ROUND - 1.);
        let lit = crate::widgets::lit(&format!("figure-{}-card", cx.entity_id()));
        let body = match size {
            CardSize::Small => h_flex()
                .size_full()
                .px(px(14.))
                .gap(px(10.))
                .child(icon(20.))
                .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child(self.card_title()))
                .child(div().flex_shrink_0().max_w(px(place.w * 0.4)).truncate().text_size(px(12.5)).text_color(quiet).child(meta))
                .into_any_element(),
            CardSize::Medium => {
                let side = (place.h * MEDIUM_PICTURE).round().min(place.w * 0.4);
                h_flex()
                    .size_full()
                    .child(v_flex().flex_1().min_w_0().h_full().px(px(16.)).py(px(14.)).gap(px(4.)).child(title(15.)).children(words).child(div().flex_1()).child(foot))
                    .when(facts.cover.is_some() || !web, |d| d.child(div().w(px(side)).h_full().flex_shrink_0().border_l_1().border_color(theme.border).child(cover(Corners { top_right: round, bottom_right: round, ..Default::default() }))))
                    .into_any_element()
            }
            CardSize::Large => v_flex()
                .size_full()
                .child(div().w_full().h(px((place.h - LARGE_WORDS).max(0.))).flex_shrink_0().border_b_1().border_color(theme.border).child(cover(Corners { top_left: round, top_right: round, ..Default::default() })))
                .child(v_flex().flex_1().min_w_0().px(px(16.)).py(px(12.)).gap(px(4.)).child(title(16.)).children(words).child(div().flex_1()).child(foot))
                .into_any_element(),
        };
        div()
            .relative()
            .size_full()
            .text_color(theme.foreground)
            .child(div().absolute().inset_0().rounded(round).bg(theme.foreground.opacity(0.03 * lit)))
            .child(crate::widgets::hover_layer(format!("figure-{}-card", cx.entity_id())))
            .child(body)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_card_says_what_a_text_reads_as() {
        assert_eq!(plain_start("---\ntitle: x\n---\n# Head\n\n- one\n- **two** [[Home|way back]] ^id\n\n```\ncode\n```", 100), "Head one two way back code");
    }

    #[test]
    fn a_card_is_as_tall_as_its_size_says() {
        assert_eq!(size_of(CardSize::Small, 700.), (700., SMALL_H));
        assert_eq!(size_of(CardSize::Medium, 300.), (300., MEDIUM_H));
        assert_eq!(size_of(CardSize::Large, 800.), (LARGE_W, LARGE_W / 2. + LARGE_WORDS));
    }
}
