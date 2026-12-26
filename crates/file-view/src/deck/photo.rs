//! What is done to a picture's looks: lighter and sharper, more and less colored, warmer and cooler, in two colors, as a drawing or a painting, and made smaller for the file. What a file has a word for is said there; the rest is done once, off the main thread, and the outcome is in the file beside the picture as it came, as PowerPoint keeps both (`deckcraft_render::bake`).

use deckcraft_color::ColorTransform;
use deckcraft_model::style::{ColorRef, PictureAdjust, PictureFill};
use deckcraft_model::MediaId;

use super::*;
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as PickCell, Cells, Face as Drawn};
use crate::ribbon::row_on;

/// The artistic effects by Office's names, beside the file's.
const ARTS: [(&str, &str); 22] = [
    ("artisticMarker", phrase("Marker")),
    ("artisticPencilGrayscale", phrase("Pencil Grayscale")),
    ("artisticPencilSketch", phrase("Pencil Sketch")),
    ("artisticLineDrawing", phrase("Line Drawing")),
    ("artisticChalkSketch", phrase("Chalk Sketch")),
    ("artisticPaintStrokes", phrase("Paint Strokes")),
    ("artisticPaintBrush", phrase("Paint Brush")),
    ("artisticGlowDiffused", phrase("Glow Diffused")),
    ("artisticBlur", phrase("Blur")),
    ("artisticLightScreen", phrase("Light Screen")),
    ("artisticWatercolorSponge", phrase("Watercolor Sponge")),
    ("artisticFilmGrain", phrase("Film Grain")),
    ("artisticMosiaicBubbles", phrase("Mosaic Bubbles")),
    ("artisticGlass", phrase("Glass")),
    ("artisticCement", phrase("Cement")),
    ("artisticTexturizer", phrase("Texturizer")),
    ("artisticCrisscrossEtching", phrase("Crisscross Etching")),
    ("artisticPastelsSmooth", phrase("Pastels Smooth")),
    ("artisticPlasticWrap", phrase("Plastic Wrap")),
    ("artisticCutout", phrase("Cutout")),
    ("artisticPhotocopy", phrase("Photocopy")),
    ("artisticGlowEdges", phrase("Glow Edges")),
];

/// How many points of a picture go to an inch of the slide, by what it is for.
const SIZES: [(u32, &str); 4] = [(330, phrase("High fidelity (330 ppi)")), (220, phrase("Print (220 ppi)")), (150, phrase("Web (150 ppi)")), (96, phrase("E-mail (96 ppi)"))];
/// The shapes a picture is cropped to.
const SHAPES: [(u32, u32); 11] = [(1, 1), (2, 3), (3, 4), (3, 5), (4, 5), (3, 2), (4, 3), (5, 3), (5, 4), (16, 9), (16, 10)];

/// Whether a file has no word for some of what is done to a picture.
fn wordless(a: &PictureAdjust) -> bool {
    a.saturation.is_some_and(|s| s != 1.) || a.temperature.is_some_and(|t| t != 6500.) || a.sharpen != 0. || a.artistic.is_some()
}

/// Two colors a picture is drawn in, PowerPoint's own: an accent from dark to white, or from black to light, and its sepia.
fn two(key: &str) -> Option<(ColorRef, ColorRef)> {
    use deckcraft_color::{Rgba, SchemeSlot};
    let (black, white) = (ColorRef::rgb(Rgba::BLACK), ColorRef::rgb(Rgba::WHITE));
    if key == "sepia" {
        return Some((black, ColorRef::rgb(Rgba::rgb(0xD9, 0xC3, 0xA5)).with(ColorTransform::Tint(50000)).with(ColorTransform::SatMod(180000))));
    }
    let (way, slot) = key.split_once(':')?;
    let color = ColorRef::scheme(SchemeSlot::from_xml(slot)?);
    Some(if way == "dark" { (color.with(ColorTransform::Shade(45000)).with(ColorTransform::SatMod(135000)), white) } else { (black, color.with(ColorTransform::Tint(45000)).with(ColorTransform::SatMod(400000))) })
}

/// What a command asks of a picture's looks put into them.
fn asked(a: &mut PictureAdjust, alpha: &mut Option<f64>, with: &Value) {
    for (key, v) in with.as_object().into_iter().flatten() {
        let n = v.as_f64();
        match key.as_str() {
            "brightness" => a.brightness = n.unwrap_or(0.),
            "contrast" => a.contrast = n.unwrap_or(0.),
            "saturation" => a.saturation = n.filter(|n| *n != 1.),
            "temperature" => a.temperature = n.filter(|n| *n != 6500.),
            "sharpen" => a.sharpen = n.unwrap_or(0.),
            "grayscale" => (a.grayscale, a.duotone) = (v.as_bool().unwrap_or(false), None),
            "transparency" => *alpha = n.filter(|n| *n > 0.).map(|n| 1. - n),
            "artistic" => a.artistic = v.as_str().map(|s| (s.to_string(), 0.1)),
            "clear" => a.clear_color = None,
            "recolor" => {
                let key = v.as_str().unwrap_or("none");
                (a.grayscale, a.duotone) = (key == "gray", two(key));
                match key {
                    "washout" => (a.brightness, a.contrast) = (0.7, -0.7),
                    _ if (a.brightness, a.contrast) == (0.7, -0.7) => (a.brightness, a.contrast) = (0., 0.),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// A picture as small as it is seen needs, `ppi` points to an inch, with only the part that shows where that is asked. None where it is small enough as it is.
fn lessened(bytes: &[u8], crop: [f64; 4], (w, h): (f64, f64), ppi: u32, cut: bool) -> Option<(Vec<u8>, &'static str, [f64; 4])> {
    let photo = bytes.starts_with(&[0xFF, 0xD8]);
    if bytes.starts_with(b"GIF8") {
        return None;
    }
    let mut img = image::load_from_memory(bytes).ok()?;
    let part = |v: f64| v.clamp(0., 0.98);
    let own = [part(crop[0]), part(crop[1]), part(crop[2]), part(crop[3])];
    let cuts = cut && own.iter().any(|v| *v > 0.001);
    let mut left = crop;
    if cuts {
        let (iw, ih) = (img.width() as f64, img.height() as f64);
        img = img.crop_imm((own[0] * iw) as u32, (own[1] * ih) as u32, (((1. - own[0] - own[2]) * iw) as u32).max(1), (((1. - own[1] - own[3]) * ih) as u32).max(1));
        left = [0, 1, 2, 3].map(|i| crop[i].min(0.));
    }
    let seen = [1. - left[0].max(0.) - left[2].max(0.), 1. - left[1].max(0.) - left[3].max(0.)];
    let most = (w / 72. * ppi as f64 / seen[0].max(0.02), h / 72. * ppi as f64 / seen[1].max(0.02));
    let by = (most.0 / img.width() as f64).max(most.1 / img.height() as f64);
    if by >= 0.95 && !cuts {
        return None;
    }
    if by < 0.95 {
        img = img.resize_exact(((img.width() as f64 * by).round() as u32).max(1), ((img.height() as f64 * by).round() as u32).max(1), image::imageops::FilterType::Lanczos3);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    if photo {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&img.to_rgb8()).ok()?;
    } else {
        img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    }
    let out = out.into_inner();
    (out.len() < bytes.len() || cuts).then_some((out, if photo { "image/jpeg" } else { "image/png" }, left))
}

impl DeckPane {
    fn photo_here(&self) -> Option<(ShapeId, &PictureFill)> {
        let shape = self.thing_shape()?;
        match &shape.kind {
            ShapeKind::Picture { fill } => Some((shape.id, fill)),
            _ => None,
        }
    }

    pub(super) fn sharp_rows(&self) -> Vec<Entry> {
        let now = self.photo_here().map_or(0., |(_, f)| f.adjust.sharpen);
        [0.5, 0.25, -0.25, -0.5].map(|v: f64| {
            let on = (now - v).abs() < 0.005;
            row_on("picture.adjust", json!({ "sharpen": if on { 0. } else { v } }), "icons/focus-2.svg", tf(if v > 0. { phrase("Sharpen: {n}%") } else { phrase("Soften: {n}%") }, &[("n", &((v.abs() * 100.) as i32))]), on)
        })
        .into()
    }

    pub(super) fn color_rows(&self) -> Vec<Entry> {
        let Some((_, f)) = self.photo_here() else { return Vec::new() };
        let a = &f.adjust;
        let (sat, tone) = (a.saturation.unwrap_or(1.), a.temperature.unwrap_or(6500.));
        let mut rows = vec![Entry::Note(t("Color Saturation").into())];
        rows.extend([0., 0.33, 0.66, 1., 2., 4.].map(|v: f64| row_on("picture.adjust", json!({ "saturation": v }), "icons/droplet-half.svg", tf("Saturation: {n}%", &[("n", &((v * 100.) as i32))]), (sat - v).abs() < 0.005)));
        rows.extend([Entry::Rule, Entry::Note(t("Color Tone").into())]);
        rows.extend([4700., 5900., 6500., 7200., 8800., 11200.].map(|v: f64| row_on("picture.adjust", json!({ "temperature": v }), "icons/thermometer.svg", tf("Temperature: {n} K", &[("n", &(v as i32))]), (tone - v).abs() < 1.)));
        rows.extend([Entry::Rule, Entry::choice("go:recolor", "icons/swatch-book.svg", t("Recolor…")), Entry::choice("go:clearcolor", "icons/wand.svg", t("Set Transparent Color"))]);
        if a.clear_color.is_some() {
            rows.push(row_on("picture.adjust", json!({"clear": true}), "icons/eraser.svg", t("No Transparent Color"), false));
        }
        rows
    }

    pub(super) fn art_tool_lit(&self) -> bool {
        self.photo_here().is_some_and(|(_, f)| f.adjust.artistic.is_some())
    }

    pub(super) fn shrink_rows() -> Vec<Entry> {
        let of = |all: bool| SIZES.map(|(ppi, words)| row_on("photo.shrink", json!({"ppi": ppi, "all": all}), "icons/shrink.svg", t(words), false));
        let mut rows = vec![Entry::Note(t("Only This Picture").into())];
        rows.extend(of(false));
        rows.extend([Entry::Rule, Entry::Note(t("All Pictures in This File").into())]);
        rows.extend(of(true));
        rows
    }

    pub(super) fn crop_rows() -> Vec<Entry> {
        let mut rows: Vec<Entry> = SHAPES.iter().map(|(a, b)| row_on("photo.shape", json!({ "by": [a, b] }), if a == b { "icons/square.svg" } else if a < b { "icons/rectangle-vertical.svg" } else { "icons/rectangle.svg" }, format!("{a}:{b}"), false)).collect();
        rows.insert(5, Entry::Rule);
        rows.insert(1, Entry::Rule);
        rows
    }

    // -- the galleries

    /// Small pictures of this one with something done to it, for a gallery: made off the main thread, and the card drops with them.
    fn drop_looks_of(&mut self, what: &'static str, all: Vec<(String, SharedString, Value)>, across: usize, chosen: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, fill)) = self.photo_here() else { return };
        let Some(item) = self.deck().and_then(|d| d.media(fill.media)).cloned() else { return };
        let Some(scheme) = self.deck().and_then(|d| d.first_master().map(|m| m.scheme())) else { return };
        let was = fill.adjust.clone();
        let drawn = cx.background_spawn(async move {
            let img = image::load_from_memory(&item.data).ok()?.thumbnail(150, 110);
            let mut small = std::io::Cursor::new(Vec::new());
            img.write_to(&mut small, image::ImageFormat::Png).ok()?;
            let small = small.into_inner();
            let shape = (img.width(), img.height());
            Some((shape, all.into_iter().map(|(key, words, with)| {
                let mut a = was.clone();
                asked(&mut a, &mut None, &with);
                let resolve = |c: &ColorRef| ColorRef::rgb(c.resolve(&scheme, None));
                a.duotone = a.duotone.as_ref().map(|(x, y)| (resolve(x), resolve(y)));
                let made = deckcraft_render::look_of(&small, &a);
                (key, words, made.and_then(|(w, h, pixels)| draw::image(deckcraft_render::Image { width: w, height: h, pixels })))
            }).collect::<Vec<_>>()))
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some(((w, h), drawn)) = drawn.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                let cells = drawn.into_iter().map(|(key, words, picture)| PickCell { key: key.into(), words, face: Drawn::Picture(picture) }).collect();
                let wide = 104.;
                let tall = ((wide - 8.) * h as f32 / w.max(1) as f32 + 10.).clamp(40., 110.);
                this.drop(what, Card::Cells(Cells { cells, across, size: (wide, tall), named: true, chosen, more: Vec::new() }), window, cx);
            });
        })
        .detach();
    }

    pub(super) fn drop_arts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut all = vec![("none".to_string(), SharedString::from(t("None")), json!({"artistic": null}))];
        all.extend(ARTS.iter().map(|(key, words)| (key.to_string(), SharedString::from(t(words)), json!({ "artistic": key }))));
        let now = self.photo_here().and_then(|(_, f)| f.adjust.artistic.as_ref()).map_or("none".into(), |(n, _)| n.clone().into());
        self.drop_looks_of("deck-arts", all, 6, Some(now), window, cx);
    }

    fn drop_recolors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut all: Vec<(String, SharedString, Value)> = [("none", t("No Recolor")), ("gray", t("Grayscale")), ("sepia", t("Sepia")), ("washout", t("Washout"))].into_iter().map(|(k, w)| (k.to_string(), w.into(), json!({ "recolor": k }))).collect();
        for (way, words) in [("dark", phrase("Accent {n} Dark")), ("light", phrase("Accent {n} Light"))] {
            all.extend((1..=6).map(|n| (format!("{way}:accent{n}"), tf(words, &[("n", &n)]).into(), json!({ "recolor": format!("{way}:accent{n}") }))));
        }
        self.drop_looks_of("deck-recolor", all, 4, None, window, cx);
    }

    /// A choice of those galleries. Whether it was one.
    pub(super) fn photo_picked(&mut self, what: &str, key: &str, cx: &mut Context<Self>) -> bool {
        match what {
            "deck-arts" => self.photo_adjust(if key == "none" { json!({"artistic": null}) } else { json!({ "artistic": key }) }, cx),
            "deck-recolor" => self.photo_adjust(json!({ "recolor": key }), cx),
            _ => return false,
        }
        true
    }

    pub(super) fn photo_act(&mut self, what: &'static str, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match id {
            "go:recolor" => {
                self.stand_in("deck-recolor", what);
                self.drop_recolors(window, cx);
            }
            "go:clearcolor" => {
                self.picking = true;
                cx.notify();
            }
            "go:ratio" => self.drop_rows("deck-crop-ratio", what, Self::crop_rows(), cx),
            _ => return false,
        }
        true
    }

    // -- done

    /// One of the picture's own commands. Whether it was one.
    pub(super) fn photo_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        match cmd {
            "picture.adjust" => self.photo_adjust(with.clone(), cx),
            "picture.reset" => {
                self.cut_back(cx);
                self.as_one("Reset Picture", |s| {
                    let done = s.execute("picture.reset", &json!({})).is_ok();
                    let _ = each_photo(s, |f| f.baked = None);
                    done
                }, cx);
            }
            "photo.shrink" => self.shrink(with["ppi"].as_u64().unwrap_or(220) as u32, with["all"] == json!(true), cx),
            "photo.shape" => {
                let (Some(a), Some(b)) = (with["by"][0].as_f64(), with["by"][1].as_f64()) else { return true };
                let Some((id, x, was)) = self.state().and_then(|st| {
                    let (id, fill) = self.photo_here()?;
                    Some((id, deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, st.shape(id)?), fill.crop))
                }) else { return true };
                // The most of the whole picture that has that shape, in its middle.
                let all = crop::whole(&x, was);
                let (w, h) = if all.width() * b > all.height() * a { (all.height() * a / b, all.height()) } else { (all.width(), all.width() * b / a) };
                let c = all.center();
                let to = deckcraft_engine::geom::Rect::new(c.x - w / 2., c.y - h / 2., c.x + w / 2., c.y + h / 2.);
                self.as_one("Crop", |s| crop::put(s, id, crop::framed(&x, was, to)), cx);
            }
            _ => return false,
        }
        true
    }

    /// The looks of each picture chosen changed, with their outcome where a file has no word for them.
    pub(super) fn photo_adjust(&mut self, with: Value, cx: &mut Context<Self>) {
        let Some(st) = self.state() else { return };
        let writing: Vec<ShapeId> = self.photo_here().map(|(id, _)| id).into_iter().chain(st.selection.shapes.iter().copied()).collect();
        let mut jobs: Vec<(ShapeId, Arc<Vec<u8>>, PictureFill)> = Vec::new();
        for id in writing {
            if jobs.iter().any(|j| j.0 == id) {
                continue;
            }
            let Some(ShapeKind::Picture { fill }) = st.shape(id).map(|s| &s.kind) else { continue };
            let mut fill = fill.clone();
            asked(&mut fill.adjust, &mut fill.alpha, &with);
            fill.baked = None;
            let Some(item) = st.doc.media(fill.media) else { continue };
            jobs.push((id, item.data.clone(), fill));
        }
        let (slide, one) = (st.current_slide().map(|s| s.id), jobs.iter().any(|j| wordless(&j.2.adjust)));
        if !one {
            return self.photo_put(slide, jobs.into_iter().map(|(id, _, fill)| (id, fill, None)).collect(), cx);
        }
        self.photos += 1;
        let turn = self.photos;
        let made = cx.background_spawn(async move {
            jobs.into_iter()
                .map(|(id, bytes, fill)| {
                    let made = wordless(&fill.adjust).then(|| deckcraft_render::bake(&bytes, &fill.adjust)).flatten();
                    (id, fill, made)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                // One asked for since is the one to come.
                if this.photos == turn {
                    this.photo_put(slide, made, cx);
                }
            });
        })
        .detach();
    }

    fn photo_put(&mut self, slide: Option<SlideId>, all: Vec<(ShapeId, PictureFill, Option<Vec<u8>>)>, cx: &mut Context<Self>) {
        if self.state().and_then(|st| st.current_slide()).map(|s| s.id) != slide {
            return;
        }
        self.as_one("Picture", |s| {
            s.edit(|deck, sel| {
                for (id, mut fill, made) in all {
                    fill.baked = made.map(|png| deck.add_media("image.png", "image/png", png));
                    if let Some(ShapeKind::Picture { fill: own }) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)).map(|s| &mut s.kind) {
                        *own = PictureFill { crop: own.crop, mode: own.mode.clone(), ..fill };
                    }
                }
                Ok(())
            })
            .is_ok()
        }, cx);
    }

    /// The color under a point of the picture chosen made see-through.
    pub(super) fn pick_color(&mut self, p: deckcraft_engine::geom::Point, cx: &mut Context<Self>) {
        self.picking = false;
        let color = self.state().and_then(|st| {
            let (id, fill) = self.photo_here()?;
            let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, st.shape(id)?);
            let q = x.affine().inverse() * p;
            let (u, v) = (q.x / x.w.max(0.1), q.y / x.h.max(0.1));
            if !(0. ..1.).contains(&u) || !(0. ..1.).contains(&v) {
                return None;
            }
            let c = fill.crop;
            let img = image::load_from_memory(&st.doc.media(fill.baked.unwrap_or(fill.media))?.data).ok()?.to_rgba8();
            let at = |t: f64, from: f64, to: f64, n: u32| (((from + t * (1. - from - to)) * n as f64) as u32).min(n - 1);
            let px = img.get_pixel(at(u, c[0], c[2], img.width()), at(v, c[1], c[3], img.height()));
            Some((id, deckcraft_color::Rgba::rgb(px[0], px[1], px[2])))
        });
        if let Some((_, color)) = color {
            self.as_one("Transparent Color", |s| each_photo(s, |f| f.adjust.clear_color = Some(color)), cx);
        }
        cx.notify();
    }

    /// Pictures made as small as they are seen, off the main thread, and how much that came to said.
    fn shrink(&mut self, ppi: u32, all: bool, cx: &mut Context<Self>) {
        let Some(st) = self.state() else { return };
        let deck = st.doc.clone();
        let one = self.photo_here().map(|(id, _)| (st.selection.slide, id));
        let made = cx.background_spawn(async move {
            // A picture in two places is as large as the larger needs it, and is cut by neither.
            let mut found: Vec<(MediaId, Vec<(usize, ShapeId, [f64; 4], (f64, f64))>)> = Vec::new();
            for (n, slide) in deck.slides.iter().enumerate() {
                let Some(ctx) = deckcraft_model::resolve::Ctx::for_slide(&deck, slide) else { continue };
                deckcraft_model::walk(&slide.shapes, &mut |s, _| {
                    if let ShapeKind::Picture { fill } = &s.kind {
                        if !all && one != Some((n, s.id)) {
                            return;
                        }
                        let x = deckcraft_model::resolve::xfrm(&ctx, s);
                        for id in [Some(fill.media), fill.baked].into_iter().flatten() {
                            match found.iter_mut().find(|f| f.0 == id) {
                                Some(f) => f.1.push((n, s.id, fill.crop, (x.w, x.h))),
                                None => found.push((id, vec![(n, s.id, fill.crop, (x.w, x.h))])),
                            }
                        }
                    }
                });
            }
            let mut out = Vec::new();
            for (id, places) in found {
                let Some(item) = deck.media(id) else { continue };
                let baked = places.iter().any(|(n, s, ..)| matches!(deck.slides[*n].shape(*s).map(|s| &s.kind), Some(ShapeKind::Picture { fill }) if fill.baked.is_some()));
                let size = places.iter().fold((0f64, 0f64), |m, p| (m.0.max(p.3 .0), m.1.max(p.3 .1)));
                if let Some((bytes, kind, crop)) = lessened(&item.data, places[0].2, size, ppi, places.len() == 1 && !baked) {
                    out.push((id, places.into_iter().map(|p| (p.0, p.1)).collect::<Vec<_>>(), item.data.len(), bytes, kind, crop));
                }
            }
            out
        });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                let less: usize = made.iter().map(|m| m.2.saturating_sub(m.3.len())).sum();
                if made.is_empty() {
                    return cx.emit(DeckEvent::Done(t("The pictures are as small as that already").into()));
                }
                this.as_one("Compress Pictures", |s| s.edit(|deck, _| {
                    for (id, places, _, bytes, kind, crop) in made {
                        let cut = places.len() == 1;
                        let new = deck.add_media(if kind == "image/png" { "image.png" } else { "image.jpeg" }, kind, bytes);
                        for (n, shape) in places {
                            if let Some(ShapeKind::Picture { fill }) = deck.slides.get_mut(n).and_then(|s| Arc::make_mut(s).shape_mut(shape)).map(|s| &mut s.kind) {
                                if fill.media == id {
                                    fill.media = new;
                                    if cut && fill.baked.is_none() {
                                        fill.crop = crop;
                                    }
                                } else if fill.baked == Some(id) {
                                    fill.baked = Some(new);
                                }
                            }
                        }
                    }
                    Ok(())
                }).is_ok(), cx);
                cx.emit(DeckEvent::Done(tf("{size} MB less", &[("size", &format!("{:.1}", less as f64 / 1_048_576.))])));
            });
        })
        .detach();
    }
}

/// Every picture chosen changed.
fn each_photo(s: &mut Session, f: impl Fn(&mut PictureFill)) -> bool {
    s.edit(|deck, sel| {
        for id in sel.shapes.clone() {
            if let Some(ShapeKind::Picture { fill }) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)).map(|s| &mut s.kind) {
                f(fill);
            }
        }
        Ok(())
    })
    .is_ok()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    fn picture(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x * 7 % 256) as u8, (y * 5 % 256) as u8, ((x ^ y) % 256) as u8]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95).encode_image(&img).unwrap();
        out.into_inner()
    }

    /// The picture chosen given looks a file has no word for, and their outcome.
    pub(crate) fn dressed(s: &mut Session, with: &Value) {
        let (id, mut fill) = match &s.doc().unwrap().selected_shapes()[0] {
            Shape { id, kind: ShapeKind::Picture { fill }, .. } => (*id, fill.clone()),
            _ => unreachable!(),
        };
        asked(&mut fill.adjust, &mut fill.alpha, with);
        let bytes = s.doc().unwrap().doc.media(fill.media).unwrap().data.clone();
        s.edit(|deck, sel| {
            fill.baked = wordless(&fill.adjust).then(|| deck.add_media("image.png", "image/png", deckcraft_render::bake(&bytes, &fill.adjust).unwrap()));
            if let Some(shape) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)) {
                shape.kind = ShapeKind::Picture { fill };
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_picture_is_made_as_small_as_it_is_seen() {
        let bytes = picture(1200, 800);
        let size = |b: &[u8]| image::load_from_memory(b).map(|i| (i.width(), i.height())).unwrap();
        // Two inches wide at 150 to an inch.
        let (less, kind, _) = lessened(&bytes, [0.; 4], (144., 96.), 150, true).unwrap();
        assert_eq!((size(&less), kind), ((300, 200), "image/jpeg"));
        assert!(lessened(&less, [0.; 4], (144., 96.), 150, true).is_none());
        // The half that shows is all there is of it then.
        let (less, _, crop) = lessened(&bytes, [0.5, 0., 0., 0.], (144., 192.), 150, true).unwrap();
        assert_eq!((size(&less), crop), ((300, 400), [0.; 4]));
        let (less, _, crop) = lessened(&bytes, [0.5, 0., 0., 0.], (144., 192.), 150, false).unwrap();
        assert_eq!((size(&less), crop[0]), ((600, 400), 0.5));
    }

    /// The same picture plain and with something done to it is two parts, which stay told apart: PowerPoint makes one of two alike, and cannot read what it saved then.
    #[test]
    fn an_original_is_never_the_same_part_as_a_picture() {
        let png = deckcraft_engine::cmd::base64_encode(include_bytes!("../../tests/files/picture.png"));
        let first = deckcraft_pptx::export(&Session::with_new().doc().unwrap().doc).unwrap();
        let read = deckcraft_pptx::import(&first).unwrap();
        let base = keep::Base::of(Arc::new(first), &read).unwrap();
        let mut s = Session::new();
        s.add_document(DocState::new(read, None, "x".into()));
        for with in [json!({"recolor": "sepia"}), json!({"saturation": 0., "sharpen": 0.25}), json!({"artistic": "artisticGlass"})] {
            s.execute("insert.picture", &json!({"data": png, "rect": [60, 100, 110, 110]})).unwrap();
            dressed(&mut s, &with);
        }
        let looks = |d: &Presentation| {
            let of = |x: &Shape| match &x.kind {
                ShapeKind::Picture { fill } => Some((fill.adjust.saturation, fill.adjust.sharpen, fill.adjust.artistic.clone().map(|a| a.0), fill.baked.is_some(), d.media(fill.media).unwrap().data.clone())),
                _ => None,
            };
            d.slides[0].shapes.iter().filter_map(of).collect::<Vec<_>>()
        };
        let apart = |out: &[u8]| {
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(out)).unwrap();
            let names: Vec<String> = zip.file_names().filter(|n| n.starts_with("ppt/media/")).map(str::to_string).collect();
            let mut all = Vec::new();
            for n in &names {
                let mut b = Vec::new();
                std::io::Read::read_to_end(&mut zip.by_name(n).unwrap(), &mut b).unwrap();
                all.push(b);
            }
            let n = all.len();
            all.sort();
            all.dedup();
            assert_eq!(all.len(), n, "{names:?}");
            assert_eq!(names.iter().filter(|n| n.contains("hdphoto")).count(), 1, "{names:?}");
        };
        let was = s.doc().unwrap().doc.clone();
        let (out, base) = base.write(&was, &Default::default(), "pptx").unwrap();
        apart(&out);
        let back = deckcraft_pptx::import(&out).unwrap();
        assert_eq!(looks(&back), looks(&was));
        // One of them reset, in the file as it is read again, and by the save that follows this one.
        for (deck, base) in [(back.clone(), keep::Base::of(Arc::new(out.clone()), &back).unwrap()), ((*was).clone(), base)] {
            let mut deck = deck;
            if let ShapeKind::Picture { fill } = &mut Arc::make_mut(&mut deck.slides[0]).shapes.last_mut().unwrap().kind {
                (fill.adjust, fill.baked) = (Default::default(), None);
            }
            let (out, _) = base.write(&deck, &Default::default(), "pptx").unwrap();
            apart(&out);
            assert_eq!(looks(&deckcraft_pptx::import(&out).unwrap()), looks(&deck));
        }
    }

    #[test]
    fn every_effect_is_one_the_engine_has() {
        assert!(ARTS.iter().map(|a| a.0).eq(deckcraft_render::EFFECTS));
        for key in ["sepia", "dark:accent1", "light:accent6"] {
            assert!(two(key).is_some());
        }
        assert!(two("none").is_none());
    }
}
