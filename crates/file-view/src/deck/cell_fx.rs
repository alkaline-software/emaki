//! The effects of a table: a bevel on its cells, and a shadow or a reflection of the whole of it. The numbers are the ones PowerPoint 16 writes for each of its own, read out of a file it saved.

use deckcraft_model::style::{ColorRef, Effects, Reflection, Shadow};
use deckcraft_model::table::{Cell as TableCell, Table};

use super::*;
use crate::menu::Entry;
use crate::office_ui::{Card, Cell, Cells, Face, Row};
use crate::ribbon::row;

/// The bevels, by their names in the file, in PowerPoint's order.
const BEVELS: [(&str, &str); 12] = [
    ("circle", phrase("Round|bevel")),
    ("relaxedInset", phrase("Relaxed Inset|bevel")),
    ("cross", phrase("Cross|bevel")),
    ("coolSlant", phrase("Cool Slant|bevel")),
    ("angle", phrase("Angle|bevel")),
    ("softRound", phrase("Soft Round|bevel")),
    ("convex", phrase("Convex|bevel")),
    ("slope", phrase("Slope|bevel")),
    ("divot", phrase("Divot|bevel")),
    ("riblet", phrase("Riblet|bevel")),
    ("hardEdge", phrase("Hard Edge|bevel")),
    ("artDeco", phrase("Art Deco|bevel")),
];
/// How wide a bevel is where nothing else is said, in points.
const WIDE: f64 = 6.;

const OUTER: [&str; 9] = [phrase("Offset: Bottom Right"), phrase("Offset: Bottom"), phrase("Offset: Bottom Left"), phrase("Offset: Right"), phrase("Offset: Center"), phrase("Offset: Left"), phrase("Offset: Top Right"), phrase("Offset: Top"), phrase("Offset: Top Left")];
const INNER: [&str; 9] = [phrase("Inside: Top Left"), phrase("Inside: Top"), phrase("Inside: Top Right"), phrase("Inside: Left"), phrase("Inside: Center"), phrase("Inside: Right"), phrase("Inside: Bottom Left"), phrase("Inside: Bottom"), phrase("Inside: Bottom Right")];
const LEANING: [&str; 5] = [phrase("Perspective: Upper Left"), phrase("Perspective: Upper Right"), phrase("Perspective: Below"), phrase("Perspective: Lower Left"), phrase("Perspective: Lower Right")];
const MIRRORS: [&str; 9] = [
    phrase("Tight Reflection: Touching"),
    phrase("Half Reflection: Touching"),
    phrase("Full Reflection: Touching"),
    phrase("Tight Reflection: 4 point offset"),
    phrase("Half Reflection: 4 point offset"),
    phrase("Full Reflection: 4 point offset"),
    phrase("Tight Reflection: 8 point offset"),
    phrase("Half Reflection: 8 point offset"),
    phrase("Full Reflection: 8 point offset"),
];

fn black(alpha: f64) -> ColorRef {
    ColorRef::rgb(deckcraft_color::Rgba::BLACK).with(deckcraft_color::ColorTransform::Alpha((alpha * 100_000.).round() as _))
}

/// A shadow by its key: `outer:3`, `inner:0`, `leaning:2`.
fn shadow(key: &str) -> Option<Shadow> {
    let (kind, n) = key.split_once(':')?;
    let n: usize = n.parse().ok()?;
    let plain = Shadow { color: black(0.4), blur: 4., dist: 3., dir: 0., inner: false, sx: 1., sy: 1., kx: 0., ky: 0., align: String::new(), rotate_with_shape: false };
    Some(match kind {
        "outer" => {
            let (dir, align) = *[(45., "tl"), (90., "t"), (135., "tr"), (0., "l"), (0., "ctr"), (180., "r"), (315., "bl"), (270., "b"), (225., "br")].get(n)?;
            let all = n == 4;
            let (blur, dist, by) = if all { (5., 0., 1.02) } else { (4., 3., 1.) };
            Shadow { dir, blur, dist, sx: by, sy: by, align: align.into(), ..plain }
        }
        "inner" => {
            let dir = *[225., 270., 315., 180., 0., 0., 135., 90., 45.].get(n)?;
            if n == 4 { Shadow { color: black(1.), blur: 9., dist: 0., inner: true, ..plain } } else { Shadow { color: black(0.5), blur: 5., dist: 4., dir, inner: true, ..plain } }
        }
        "leaning" => {
            let of = |dir, dist, sy, kx, align: &str| Shadow { color: black(0.2), blur: 6., dist, dir, sy, kx, align: align.into(), ..plain.clone() };
            match n {
                0 => of(225., 0., 0.23, 20., "br"),
                1 => of(315., 0., 0.23, -20., "bl"),
                2 => Shadow { color: black(0.15), blur: 12., sx: 0.9, ..of(90., 25., -0.19, 0., "") },
                3 => of(135., 1., -0.23, 13.34, "br"),
                4 => of(45., 1., -0.23, -13.34, "bl"),
                _ => return None,
            }
        }
        _ => return None,
    })
}

fn mirror(n: usize) -> Option<Reflection> {
    let (start_alpha, end_alpha, end_pos, dist) = *[(0.52, 0.003, 0.35, 0.), (0.5, 0.003, 0.55, 0.), (0.5, 0.003, 0.9, 0.), (0.5, 0.003, 0.385, 4.), (0.5, 0.003, 0.555, 4.), (0.5, 0.003, 0.9, 4.), (0.5, 0.00275, 0.4, 8.), (0.5, 0.003, 0.555, 8.), (0.5, 0.00295, 0.92, 8.)].get(n)?;
    Some(Reflection { blur: 0.5, start_alpha, end_alpha, end_pos, dist })
}

/// Every shadow's key and name, a kind after another.
fn shadows() -> Vec<(String, &'static str)> {
    let of = |kind: &str, names: &[&'static str]| names.iter().enumerate().map(|(n, words)| (format!("{kind}:{n}"), *words)).collect::<Vec<_>>();
    [of("outer", &OUTER), of("inner", &INNER), of("leaning", &LEANING)].concat()
}

/// Whether two shadows are one, but for the rounding of a file.
fn alike(a: &Shadow, b: &Shadow) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < 0.06;
    let turned = |a: f64, b: f64| near(a.rem_euclid(360.), b.rem_euclid(360.));
    near(a.blur, b.blur) && near(a.dist, b.dist) && (turned(a.dir, b.dir) || a.dist == 0. && b.dist == 0. && a.sy > 0.5) && (a.sx - b.sx).abs() < 0.006 && (a.sy - b.sy).abs() < 0.006 && near(a.kx, b.kx) && (a.color.alpha() - b.color.alpha()).abs() < 0.012
}

/// A small table with an effect, twice as large as it is shown.
fn small(theme: &deckcraft_model::theme::Theme, cell: &dyn Fn(&mut TableCell), effects: Effects) -> Option<Arc<RenderImage>> {
    const SIZE: (f64, f64) = (116., 84.);
    let mut deck = deckcraft_model::defaults::blank_presentation(deckcraft_engine::geom::Size::new(SIZE.0, SIZE.1), Default::default(), false);
    if let Some(m) = deck.masters.first_mut() {
        Arc::make_mut(m).theme = theme.clone();
    }
    let mut table = Table { cols: vec![68.], style: "none".into(), first_row: false, band_row: false, ..Default::default() };
    let mut own = TableCell { fill: Some(Fill::solid(ColorRef::scheme(deckcraft_color::SchemeSlot::Accent1))), margins: Some([0.; 4]), ..TableCell::new("") };
    cell(&mut own);
    table.rows = vec![deckcraft_model::table::Row { height: 40., cells: vec![own] }];
    let shape = Shape { id: ShapeId(2), xfrm: Some(deckcraft_engine::geom::Xfrm::new(24., 20., 68., 40.)), kind: ShapeKind::Table(table), effects: Some(effects), ..Default::default() };
    let layout = deck.masters.first()?.layouts.last()?.id;
    deck.slides = vec![Arc::new(deckcraft_model::Slide { id: SlideId(1), layout, shapes: vec![shape], show_master_shapes: false, ..Default::default() })];
    draw::image(deckcraft_render::render_slide(&deck, 0, &deckcraft_render::RenderOpts { scale: 1.4, ..Default::default() }))
}

impl DeckPane {
    fn table_here(&self) -> Option<(&Table, Effects)> {
        let shape = self.thing_shape()?;
        let ShapeKind::Table(table) = &shape.kind else { return None };
        Some((table, shape.effects.clone().unwrap_or_default()))
    }

    /// The bevel of the cells meant, where they have one alike.
    fn bevel_here(&self) -> Option<String> {
        let (_, from, to) = self.cells_meant()?;
        let (table, _) = self.table_here()?;
        let mut all = super::cells::within(table, from, to).into_iter().filter_map(|(r, c)| table.cell(r, c)).filter(|c| !c.is_covered()).map(|c| c.bevel.as_ref().map(|b| b.0.clone()));
        let first = all.next()??;
        all.all(|b| b.as_deref() == Some(first.as_str())).then_some(first)
    }

    /// What the table can be given, each a gallery of its own.
    pub(super) fn table_effect_rows(&self) -> Vec<Entry> {
        let mut rows = vec![
            Entry::choice("go:fx-bevel", "icons/bevel.svg", t("Cell Bevel")),
            Entry::choice("go:fx-shadow", "icons/shadow.svg", t("Shadow")),
            Entry::choice("go:fx-mirror", "icons/flip-vertical.svg", t("Reflection")),
        ];
        rows.extend([Entry::Rule, row("table.effect", json!({ "none": true }), "icons/eraser.svg", t("No Effects"))]);
        rows
    }

    /// One of those rows chosen: its gallery, where the menu was. Whether it was one.
    pub(super) fn table_effect_act(&mut self, what: &'static str, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let card = match id {
            "go:fx-bevel" => "deck-fx-bevel",
            "go:fx-shadow" => "deck-fx-shadow",
            "go:fx-mirror" => "deck-fx-mirror",
            _ => return false,
        };
        let Some((_, now)) = self.table_here() else { return true };
        let Some(theme) = self.deck().and_then(|d| d.first_master()).map(|m| m.theme.clone()) else { return true };
        self.stand_in(card, what);
        let chosen: Option<SharedString> = match card {
            "deck-fx-bevel" => self.bevel_here().map(Into::into),
            "deck-fx-shadow" => now.outer_shadow.as_ref().or(now.inner_shadow.as_ref()).and_then(|s| shadows().into_iter().find(|(k, _)| shadow(k).is_some_and(|o| o.inner == s.inner && alike(s, &o)))).map(|(k, _)| k.into()),
            _ => now.reflection.as_ref().and_then(|r| (0..MIRRORS.len()).find(|n| mirror(*n).is_some_and(|m| (m.end_pos - r.end_pos).abs() < 0.003 && (m.dist - r.dist).abs() < 0.06 && (m.start_alpha - r.start_alpha).abs() < 0.003))).map(|n| n.to_string().into()),
        };
        // Drawn off the main thread, and the card drops with them.
        let drawn = cx.background_spawn(async move {
            let plain = |_: &mut TableCell| {};
            match card {
                "deck-fx-bevel" => BEVELS.iter().map(|(key, words)| (key.to_string(), *words, small(&theme, &|c| c.bevel = Some((key.to_string(), WIDE)), Effects::default()))).collect::<Vec<_>>(),
                "deck-fx-shadow" => shadows()
                    .into_iter()
                    .map(|(key, words)| {
                        let s = shadow(&key);
                        let fx = if s.as_ref().is_some_and(|s| s.inner) { Effects { inner_shadow: s, ..Default::default() } } else { Effects { outer_shadow: s, ..Default::default() } };
                        (key, words, small(&theme, &plain, fx))
                    })
                    .collect(),
                _ => MIRRORS.iter().enumerate().map(|(n, words)| (n.to_string(), *words, small(&theme, &plain, Effects { reflection: mirror(n), ..Default::default() }))).collect(),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let drawn = drawn.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let cells = drawn.into_iter().map(|(key, words, picture)| Cell { key: key.into(), words: t(words).into(), face: Face::Picture(picture) }).collect();
                let (across, none) = match card {
                    "deck-fx-bevel" => (4, t("No Bevel")),
                    "deck-fx-shadow" => (9, t("No Shadow")),
                    _ => (3, t("No Reflection")),
                };
                let named = card == "deck-fx-bevel";
                this.drop(card, Card::Cells(Cells { cells, across, size: if named { (88., 62.) } else { (64., 49.) }, named, chosen, more: vec![Row::new("none", none)] }), window, cx);
            });
        })
        .detach();
        true
    }

    /// A choice of those galleries. Whether it was one.
    pub(super) fn table_effect_picked(&mut self, what: &str, key: &str, cx: &mut Context<Self>) -> bool {
        match what {
            "deck-fx-bevel" => {
                let bevel = (key != "none").then(|| (key.to_string(), WIDE));
                self.each_cell("Cell Bevel", |cell| cell.bevel = bevel.clone(), cx);
            }
            "deck-fx-shadow" => {
                let new = shadow(key);
                self.table_effects("Shadow", move |e| {
                    let inner = new.as_ref().is_some_and(|s| s.inner);
                    (e.inner_shadow, e.outer_shadow) = if inner { (new.clone(), None) } else { (None, new.clone()) };
                }, cx);
            }
            "deck-fx-mirror" => {
                let new = key.parse().ok().and_then(mirror);
                self.table_effects("Reflection", move |e| e.reflection = new.clone(), cx);
            }
            _ => return false,
        }
        true
    }

    /// Every effect of the table taken off, its cells' bevels too.
    pub(super) fn table_effects_off(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.thing_shape().map(|s| s.id) else { return };
        self.as_one("No Effects", |s| {
            s.edit(|deck, sel| {
                if let Some(shape) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)) {
                    shape.effects = None;
                    if let ShapeKind::Table(t) = &mut shape.kind {
                        t.rows.iter_mut().flat_map(|r| &mut r.cells).for_each(|c| c.bevel = None);
                    }
                }
                Ok(())
            })
            .is_ok()
        }, cx);
    }

    fn table_effects(&mut self, label: &str, f: impl Fn(&mut Effects), cx: &mut Context<Self>) {
        let Some(id) = self.thing_shape().map(|s| s.id) else { return };
        self.as_one(label, |s| {
            s.edit(|deck, sel| {
                if let Some(shape) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)) {
                    let mut e = shape.effects.clone().unwrap_or_default();
                    f(&mut e);
                    shape.effects = (!e.is_empty()).then_some(e);
                }
                Ok(())
            })
            .is_ok()
        }, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    fn deck_of(shapes: Vec<Shape>) -> Presentation {
        let mut deck = deckcraft_model::defaults::blank_presentation(deckcraft_engine::geom::Size::new(960., 540.), Default::default(), false);
        let layout = deck.masters[0].layouts.last().unwrap().id;
        deck.slides = vec![Arc::new(deckcraft_model::Slide { id: SlideId(256), layout, shapes, ..Default::default() })];
        deck
    }

    fn table(n: u32, bevel: Option<&str>, effects: Effects) -> Shape {
        let cell = |t: &str| TableCell { bevel: bevel.map(|b| (b.into(), WIDE)), ..TableCell::new(t) };
        let rows = (0..2).map(|r| deckcraft_model::table::Row { height: 45., cells: vec![cell(&format!("A{r}")), cell(&format!("B{r}"))] }).collect();
        Shape { id: ShapeId(n), name: format!("T{n}"), xfrm: Some(deckcraft_engine::geom::Xfrm::new(40., 40., 200., 90.)), kind: ShapeKind::Table(Table { cols: vec![100.; 2], rows, ..Default::default() }), effects: (!effects.is_empty()).then_some(effects), ..Default::default() }
    }

    /// As PowerPoint wrote them for the same choices, letter for letter but for its word for black.
    #[test]
    fn effects_are_written_as_powerpoint_writes_them() {
        let written = |s: Shape| {
            let out = deckcraft_pptx::export(&deck_of(vec![s])).unwrap();
            String::from_utf8(crate::parts::sample::read(&out)["ppt/slides/slide1.xml"].clone()).unwrap()
        };
        let of = |key: &str| {
            let s = shadow(key);
            if s.as_ref().unwrap().inner { Effects { inner_shadow: s, ..Default::default() } } else { Effects { outer_shadow: s, ..Default::default() } }
        };
        for (xml, says) in [
            (written(table(2, Some("circle"), Effects::default())), "<a:cell3D prstMaterial=\"dkEdge\"><a:bevel/><a:lightRig rig=\"flood\" dir=\"t\"/></a:cell3D>"),
            (written(table(2, Some("relaxedInset"), Effects::default())), "<a:bevel prst=\"relaxedInset\"/>"),
            (written(table(2, None, Effects { reflection: mirror(6), ..Default::default() })), "<a:reflection blurRad=\"6350\" stA=\"50000\" endA=\"275\" endPos=\"40000\" dist=\"101600\" dir=\"5400000\" sy=\"-100000\" algn=\"bl\" rotWithShape=\"0\"/>"),
        ] {
            assert!(xml.contains(says), "{says}\n{xml}");
        }
        for (key, says) in [("leaning:0", "sy=\"23000\" kx=\"1200000\" algn=\"br\""), ("leaning:3", "dir=\"8100000\" sy=\"-23000\" kx=\"800400\" algn=\"br\""), ("inner:4", "<a:innerShdw blurRad=\"114300\""), ("outer:0", "blurRad=\"50800\" dist=\"38100\" dir=\"2700000\" algn=\"tl\"")] {
            assert!(written(table(2, None, of(key))).contains(says), "{key}: {says}\n{}", written(table(2, None, of(key))));
        }
    }

    #[test]
    fn every_effect_is_known_again_and_kept() {
        let mut shapes: Vec<Shape> = BEVELS.iter().enumerate().map(|(n, b)| table(n as u32 + 2, Some(b.0), Effects::default())).collect();
        for (key, _) in shadows() {
            let s = shadow(&key);
            let fx = if s.as_ref().unwrap().inner { Effects { inner_shadow: s, ..Default::default() } } else { Effects { outer_shadow: s, ..Default::default() } };
            shapes.push(table(shapes.len() as u32 + 2, None, fx));
        }
        shapes.extend((0..MIRRORS.len()).map(|n| table(n as u32 + 100, None, Effects { reflection: mirror(n), ..Default::default() })));
        let bytes = deckcraft_pptx::export(&deck_of(shapes.clone())).unwrap();
        if let Some(dir) = std::env::var_os("FILE_VIEW_PIECES") {
            // A slide for every nine, for PowerPoint to open.
            let mut all = deck_of(vec![]);
            let plain = all.slides[0].clone();
            all.slides = shapes.chunks(9).enumerate().map(|(n, some)| {
                let place = |(k, s): (usize, &Shape)| Shape { xfrm: Some(deckcraft_engine::geom::Xfrm::new(60. + (k % 3) as f64 * 290., 30. + (k / 3) as f64 * 170., 200., 90.)), ..s.clone() };
                Arc::new(deckcraft_model::Slide { id: SlideId(300 + n as u32), shapes: some.iter().enumerate().map(place).collect(), ..(*plain).clone() })
            }).collect();
            std::fs::write(std::path::Path::new(&dir).join("fxours.pptx"), deckcraft_pptx::export(&all).unwrap()).unwrap();
        }
        let back = deckcraft_pptx::import(&bytes).unwrap();
        for (a, b) in shapes.iter().zip(&back.slides[0].shapes) {
            let (ShapeKind::Table(x), ShapeKind::Table(y)) = (&a.kind, &b.kind) else { panic!() };
            assert_eq!(x.rows[1].cells[1].bevel, y.rows[1].cells[1].bevel);
            let (x, y) = (a.effects.clone().unwrap_or_default(), b.effects.clone().unwrap_or_default());
            for (s, o) in [(&x.outer_shadow, &y.outer_shadow), (&x.inner_shadow, &y.inner_shadow)] {
                assert_eq!(s.is_some(), o.is_some());
                if let (Some(s), Some(o)) = (s, o) {
                    // Each is told from every other.
                    assert!(alike(s, o) && shadows().iter().filter(|(k, _)| shadow(k).is_some_and(|k| k.inner == o.inner && alike(o, &k))).count() == 1, "{s:?} {o:?}");
                }
            }
            assert_eq!(x.reflection.map(|r| (r.dist, r.end_pos)), y.reflection.map(|r| (r.dist, r.end_pos)));
        }
        // What is not touched is saved as it was, and one cell's bevel changes that cell alone.
        let base = keep::Base::of(Arc::new(bytes.clone()), &back).unwrap();
        // By what is in the package: around it, Windows writes another system's mark.
        let read = crate::parts::sample::read;
        assert!(read(&base.write(&back, &Default::default(), "pptx").unwrap().0) == read(&bytes));
        let mut now = back.clone();
        if let ShapeKind::Table(t) = &mut Arc::make_mut(&mut now.slides[0]).shapes[0].kind {
            t.rows[0].cells[0].bevel = None;
        }
        let (out, _) = base.write(&now, &Default::default(), "pptx").unwrap();
        let count = |b: &[u8]| String::from_utf8_lossy(&crate::parts::sample::read(b)["ppt/slides/slide1.xml"]).matches("<a:cell3D").count();
        assert_eq!(count(&out) + 1, count(&bytes));
    }

    /// A deck drawn slide by slide, to be laid beside PowerPoint's: `FILE_VIEW_SEE=<a deck>` with `FILE_VIEW_SEE_AT=<a folder>`, two pixels a point, and as a PDF.
    #[test]
    fn a_deck_to_lay_beside_powerpoints() {
        let (Some(deck), Some(to)) = (std::env::var_os("FILE_VIEW_SEE"), std::env::var_os("FILE_VIEW_SEE_AT")) else { return };
        let read = deckcraft_pptx::import(&std::fs::read(&deck).unwrap()).unwrap();
        let by = 1900. / read.slide_size.width;
        let name = std::path::Path::new(&deck).file_stem().unwrap().to_string_lossy().into_owned();
        std::fs::write(std::path::Path::new(&to).join(format!("us-{name}.pdf")), deckcraft_pdf::export(&read, &Default::default()).unwrap()).unwrap();
        for n in 0..read.slides.len() {
            let shot = deckcraft_render::render_slide(&read, n, &deckcraft_render::RenderOpts { scale: by, ..Default::default() });
            image::RgbaImage::from_raw(shot.width, shot.height, shot.pixels).unwrap().save(std::path::Path::new(&to).join(format!("us-{name}-{}.png", n + 1))).unwrap();
        }
    }
}
