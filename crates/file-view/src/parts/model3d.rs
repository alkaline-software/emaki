//! Models in three dimensions: a `.glb` as it is, and an `.obj`, an `.stl`
//! or, on a Mac, a `.usdz` made one, since Office's documents hold no other
//! kind. It is drawn here, by the camera Office has for it, so the picture
//! beside it in the file is what shows here and what shows in a reader that
//! draws none. It is turned with the pointer and by ready views, and written
//! as Office writes one (`am3d:model3d`).

mod draw;
mod mesh;
mod view;

use std::path::Path;
use std::sync::Arc;

use super::xml::{self, El, Node};
use super::{emu, part_id, picture_part, Frame, Home, Part, Piece, NS_A, REL};
use crate::i18n::phrase;

pub use view::{owns, page, ModelEvent, ModelView, Turns};

/// The tool of the Insert page, and the page of the thing.
pub const INSERT: (&str, &str) = ("icons/cube.svg", phrase("3D Models"));
pub const PAGE: (&str, &str) = ("icons/cube.svg", phrase("3D Model"));

const NS_AM3D: &str = "http://schemas.microsoft.com/office/drawing/2017/model3d";
const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
/// A meter of the model's room, in a drawing's units.
const METER: f64 = 36_000_000.;
/// How wide the camera sees, in degrees.
const SEES: f32 = 45.;

/// A turn, by rows.
pub type Turn = [[f32; 3]; 3];
const STRAIGHT: Turn = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];

fn times(a: &Turn, b: &Turn) -> Turn {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

/// About the picture's level line, and about the upright one.
fn tip(deg: f32) -> Turn {
    let (s, c) = deg.to_radians().sin_cos();
    [[1., 0., 0.], [0., c, -s], [0., s, c]]
}

fn spin(deg: f32) -> Turn {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, 0., s], [0., 1., 0.], [-s, 0., c]]
}

/// The ready views, Office's 3D Model Views: how far each is spun and tipped.
pub const VIEWS: [(&str, &str, f32, f32); 14] = [
    ("front", phrase("Front|view"), 0., 0.),
    ("back", phrase("Back|view"), 180., 0.),
    ("left", phrase("Left|view"), 90., 0.),
    ("right", phrase("Right|view"), -90., 0.),
    ("top", phrase("Top|view"), 0., 90.),
    ("bottom", phrase("Bottom|view"), 0., -90.),
    ("above-front", phrase("Above Front"), 0., 30.),
    ("above-front-left", phrase("Above Front Left"), 45., 30.),
    ("above-front-right", phrase("Above Front Right"), -45., 30.),
    ("above-back", phrase("Above Back"), 180., 30.),
    ("above-back-left", phrase("Above Back Left"), 135., 30.),
    ("above-back-right", phrase("Above Back Right"), -135., 30.),
    ("below-front-left", phrase("Below Front Left"), 45., -30.),
    ("below-front-right", phrase("Below Front Right"), -45., -30.),
];

#[derive(Clone)]
pub struct Model {
    /// The model as a file has it, a `.glb`.
    glb: Arc<Vec<u8>>,
    scene: Arc<mesh::Scene>,
    turn: Turn,
    /// The side of the square its camera sees, in points: the frame is as much of it as the model fills.
    port: f32,
    /// What Office wrote of it, with its lights.
    kept: Option<Arc<El>>,
}

impl PartialEq for Model {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.glb, &other.glb) && self.turn == other.turn && self.port == other.port
    }
}

const REL_MODEL: &str = "http://schemas.microsoft.com/office/2017/06/relationships/model3d";

/// A model's part by its relationship, as `diagram::part_of` has the others.
pub fn part_of(id: &str, rel: &str) -> Option<Part> {
    rel.ends_with("/model3d").then(|| Part { id: id.into(), rel: REL_MODEL, kind: "model/gltf-binary", folder: "media", stem: "model3d", ext: "glb", bytes: Default::default(), own: Vec::new() })
}

/// The kinds of file a model is read from, for the file browser.
pub fn is_model(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "glb" | "obj" | "stl") || cfg!(target_os = "macos") && matches!(ext.as_str(), "usdz" | "usdc" | "usda" | "dae" | "ply" | "abc")
}

impl Model {
    /// A model's file, read and made a `.glb` where it is none. Off the main thread: a large one takes a while.
    pub fn open(path: &Path) -> Result<Model, String> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let read = || std::fs::read(path).map_err(|e| e.to_string());
        if ext == "glb" {
            return Model::of(read()?);
        }
        let scene = match ext.as_str() {
            "obj" => mesh::obj(&String::from_utf8_lossy(&read()?), path.parent().unwrap_or(Path::new(".")), None)?,
            "stl" => mesh::stl(&read()?)?,
            _ => {
                static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let folder = std::env::temp_dir().join(format!("file-model-{}-{}", std::process::id(), COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
                let made = super::sys::model_as_obj(path, &folder).and_then(|to| {
                    let text = std::fs::read(&to).map_err(|e| e.to_string())?;
                    // Its pictures are still in the package it came in.
                    mesh::obj(&String::from_utf8_lossy(&text), &folder, Some(path))
                });
                let _ = std::fs::remove_dir_all(&folder);
                made?
            }
        };
        let glb = Arc::new(mesh::glb(&scene));
        Ok(Model { glb, scene: Arc::new(scene), turn: STRAIGHT, port: 300., kept: None })
    }

    /// The bytes of a `.glb`.
    pub fn of(glb: Vec<u8>) -> Result<Model, String> {
        let scene = Arc::new(mesh::read(&glb)?);
        Ok(Model { glb: Arc::new(glb), scene, turn: STRAIGHT, port: 300., kept: None })
    }

    /// One in a document, from its XML (the `mc:AlternateContent`, the frame,
    /// or the page's graphic): `part` gives the bytes a relationship names.
    pub fn read(markup: &str, part: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Model> {
        let doc = xml::parse(markup.as_bytes())?;
        let own = if doc.root.is("model3d") { &doc.root } else { doc.root.find("model3d")? };
        let mut model = Model::of(part(own.spaced("embed")?)?).ok()?;
        let number = |e: &El, name: &str| e.attr(name).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.);
        if let Some(rot) = own.child("trans").and_then(|t| t.child("rot")) {
            let [x, y, z] = ["ax", "ay", "az"].map(|n| (number(rot, n) / 60_000.) as f32);
            model.turn = from_angles(x, y, z);
        }
        if let Some(port) = own.child("objViewport") {
            model.port = (number(port, "viewportSz") / 12_700.) as f32;
        }
        model.kept = Some(Arc::new(own.clone()));
        Some(model)
    }

    /// How many triangles it has.
    pub fn triangles(&self) -> usize {
        self.scene.meshes.iter().map(|m| m.triangles.len()).sum()
    }

    /// Turned by the pointer: so far across and down, in points.
    pub fn turned(&self, across: f32, down: f32) -> Model {
        const BY: f32 = 0.5;
        Model { turn: times(&times(&tip(down * BY), &spin(across * BY)), &self.turn), ..self.clone() }
    }

    /// In one of the ready views, by its id.
    pub fn viewed(&self, id: &str) -> Model {
        let (spun, tipped) = VIEWS.iter().find(|v| v.0 == id).map_or((0., 0.), |v| (v.2, v.3));
        Model { turn: times(&tip(tipped), &spin(spun)), ..self.clone() }
    }

    /// Its frame in points: as much of what the camera sees as it fills, so it is another size at every turn. The host keeps the middle where it was.
    pub fn size(&self) -> (f32, f32) {
        let [x0, y0, x1, y1] = draw::fills(&self.scene, &self.turn);
        (((x1 - x0) * self.port).max(4.), ((y1 - y0) * self.port).max(4.))
    }

    /// Made as large as fits a box, as its frame is drawn to another size.
    pub fn fitted(&self, (w, h): (f32, f32)) -> Model {
        let now = self.size();
        Model { port: self.port * (w / now.0).min(h / now.1).max(0.01), ..self.clone() }
    }

    /// The model drawn on nothing, filling a frame of so many pixels across and down.
    pub fn picture(&self, (w, h): (u32, u32)) -> Option<image::RgbaImage> {
        let fills = draw::fills(&self.scene, &self.turn);
        let side = (w as f32 / (fills[2] - fills[0]).max(0.001)).min(h as f32 / (fills[3] - fills[1]).max(0.001)).min(4096.);
        Some(draw::shot(&self.scene, &self.turn, side, fills, (w.max(1), h.max(1))))
    }

    /// The model as Office has one in a document, with its picture.
    pub fn piece(&self, frame: &Frame) -> Option<Piece> {
        const FINE: f32 = 3.;
        let (w, h) = frame.size;
        let picture = Arc::new(super::draw::png_of(&self.picture(((w * FINE) as u32, (h * FINE) as u32))?)?);
        let n = frame.home.prefix();
        let (glb, raster) = (part_id(1), part_id(2));
        let mut own = String::new();
        self.fitted(frame.size).element(frame, &glb, &raster).write(&mut own);
        let graphic = super::graphic(NS_AM3D, &own);
        let (name, alt) = (xml::escape(&frame.name), xml::escape(&frame.alt));
        let slide = if frame.home == Home::Slide { "<p:nvPr/>" } else { "" };
        let locks = "<a:picLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\" noMove=\"1\" noResize=\"1\" noEditPoints=\"1\" noAdjustHandles=\"1\" noChangeArrowheads=\"1\" noChangeShapeType=\"1\" noCrop=\"1\"/>";
        let still = super::pic(frame, &format!("<a:blip r:embed=\"{raster}\"/>"), "").replace("<a:picLocks noChangeAspect=\"1\"/>", locks);
        let (xml, fallback) = if frame.home == Home::Page {
            (graphic, Some(still))
        } else {
            let macro_ = if frame.home == Home::Sheet { " macro=\"\"" } else { "" };
            let place = format!("<a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/>", emu(frame.at.0), emu(frame.at.1), emu(w), emu(h));
            let live = format!("<{n}:graphicFrame{macro_}><{n}:nvGraphicFramePr><{n}:cNvPr id=\"{}\" name=\"{name}\" descr=\"{alt}\"/><{n}:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect=\"1\"/></{n}:cNvGraphicFramePr>{slide}</{n}:nvGraphicFramePr><{n}:xfrm>{place}</{n}:xfrm>{graphic}</{n}:graphicFrame>", frame.id);
            (format!("<mc:AlternateContent xmlns:mc=\"{NS_MC}\"><mc:Choice xmlns:am3d=\"{NS_AM3D}\" Requires=\"am3d\">{live}</mc:Choice><mc:Fallback>{still}</mc:Fallback></mc:AlternateContent>"), None)
        };
        let model = Part { id: glb, rel: REL_MODEL, kind: "model/gltf-binary", folder: "media", stem: "model3d", ext: "glb", bytes: self.glb.clone(), own: Vec::new() };
        Some(Piece { xml, parts: vec![model, picture_part(2, "png", picture.clone())], picture, size: frame.size, fallback })
    }

    /// The `am3d:model3d` element: Office's own with its turn and its size, or one of the same make.
    fn element(&self, frame: &Frame, glb: &str, raster: &str) -> El {
        let number = |v: f64| format!("{}", v.round() as i64);
        let [ax, ay, az] = to_angles(&self.turn).map(|v| number(f64::from(v.rem_euclid(360.)) * 60_000.));
        let port = number(f64::from(self.port) * 12_700.);
        let (cx, cy) = (emu(frame.size.0).to_string(), emu(frame.size.1).to_string());
        if let Some(kept) = &self.kept {
            let mut e = (**kept).clone();
            for (name, value) in &mut e.attrs {
                if name.ends_with(":embed") {
                    *value = glb.into();
                }
            }
            e.each_mut(&mut |c| match xml::local(&c.name) {
                "rot" => c.attrs = vec![("ax".into(), ax.clone()), ("ay".into(), ay.clone()), ("az".into(), az.clone())],
                "objViewport" => c.set("viewportSz", port.clone()),
                "ext" if c.name == "a:ext" && c.attr("cx").is_some() => {
                    c.set("cx", cx.clone());
                    c.set("cy", cy.clone());
                }
                "blip" if c.name != "a:blip" || c.spaced("embed").is_some() => {
                    for (name, value) in &mut c.attrs {
                        if name.ends_with(":embed") {
                            *value = raster.into();
                        }
                    }
                }
                _ => {}
            });
            // The names it uses are said on it: what it stood in may have said them.
            for (name, of) in [("xmlns:am3d", NS_AM3D), ("xmlns:r", REL)] {
                e.set(name, of);
            }
            return e;
        }
        let (middle, scale) = self.scene.room();
        let away = number(f64::from(draw::away(&self.scene)) * METER);
        // Its middle at the room's, and its longest side a meter.
        let [dx, dy, dz] = middle.map(|v| number(-f64::from(v * scale) * METER));
        let light = |(r, g, b): (u32, u32, u32), n: u32, (x, y, z): (i64, i64, i64)| format!("<am3d:ptLight rad=\"0\"><am3d:clr><a:scrgbClr r=\"{r}\" g=\"{g}\" b=\"{b}\"/></am3d:clr><am3d:intensity n=\"{n}\" d=\"1000000\"/><am3d:pos x=\"{x}\" y=\"{y}\" z=\"{z}\"/></am3d:ptLight>");
        let one = "n=\"1000000\" d=\"1000000\"";
        let text = format!(
            "<am3d:model3d xmlns:am3d=\"{NS_AM3D}\" xmlns:a=\"{NS_A}\" xmlns:r=\"{REL}\" r:embed=\"{glb}\"><am3d:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></am3d:spPr><am3d:camera><am3d:pos x=\"0\" y=\"0\" z=\"{away}\"/><am3d:up dx=\"0\" dy=\"36000000\" dz=\"0\"/><am3d:lookAt x=\"0\" y=\"0\" z=\"0\"/><am3d:perspective fov=\"{}\"/></am3d:camera><am3d:trans><am3d:meterPerModelUnit n=\"{}\" d=\"1000000\"/><am3d:preTrans dx=\"{dx}\" dy=\"{dy}\" dz=\"{dz}\"/><am3d:scale><am3d:sx {one}/><am3d:sy {one}/><am3d:sz {one}/></am3d:scale><am3d:rot ax=\"{ax}\" ay=\"{ay}\" az=\"{az}\"/><am3d:postTrans dx=\"0\" dy=\"0\" dz=\"0\"/></am3d:trans><am3d:raster rName=\"Office3DRenderer\" rVer=\"16.0.8326\"><am3d:blip r:embed=\"{raster}\"/></am3d:raster><am3d:objViewport viewportSz=\"{port}\"/><am3d:ambientLight><am3d:clr><a:scrgbClr r=\"50000\" g=\"50000\" b=\"50000\"/></am3d:clr><am3d:illuminance n=\"500000\" d=\"1000000\"/></am3d:ambientLight>{}{}{}</am3d:model3d>",
            number(f64::from(SEES) * 60_000.),
            number(f64::from(scale) * 1_000_000.).parse::<i64>().unwrap_or(1).max(1),
            light((100_000, 75_000, 50_000), 9_765_625, (21_959_998, 70_920_001, 16_344_003)),
            light((40_000, 60_000, 95_000), 12_250_000, (-37_964_106, 51_130_435, 57_631_972)),
            light((86_837, 72_700, 100_000), 3_125_000, (-37_739_122, 58_056_624, -34_769_649)),
        );
        // Written two lines above, it is read.
        xml::parse(text.as_bytes()).map(|d| d.root).unwrap_or_else(|| {
            let mut e = El::new("am3d:model3d");
            e.children.push(Node::Raw(String::new()));
            e
        })
    }
}

/// Office turns a model about its own three lines in their order: X first,
/// then Y, then Z, in degrees.
fn from_angles(x: f32, y: f32, z: f32) -> Turn {
    let (s, c) = z.to_radians().sin_cos();
    times(&[[c, -s, 0.], [s, c, 0.], [0., 0., 1.]], &times(&spin(y), &tip(x)))
}

fn to_angles(t: &Turn) -> [f32; 3] {
    let y = (-t[2][0]).clamp(-1., 1.).asin();
    let (x, z) = if y.cos() > 1e-4 { (t[2][1].atan2(t[2][2]), t[1][0].atan2(t[0][0])) } else { ((-t[1][2]).atan2(t[1][1]), 0.) };
    [x, y, z].map(f32::to_degrees)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::parts::sample;

    /// A box of three colors, as an `.obj` with its materials.
    pub(in crate::parts) fn cube() -> Model {
        let dir = std::env::temp_dir().join(format!("file-view-cube-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("c.mtl"), "newmtl red\nKd 0.8 0.1 0.1\nnewmtl blue\nKd 0.1 0.2 0.9\nnewmtl green\nKd 0.1 0.7 0.2\n").unwrap();
        std::fs::write(
            dir.join("c.obj"),
            "mtllib c.mtl\nv 0 0 0\nv 2 0 0\nv 2 1 0\nv 0 1 0\nv 0 0 1\nv 2 0 1\nv 2 1 1\nv 0 1 1\nusemtl red\nf 5 6 7 8\nf 2 1 4 3\nusemtl blue\nf 4 8 7 3\nf 1 2 6 5\nusemtl green\nf 6 2 3 7\nf 1 5 8 4\n",
        )
        .unwrap();
        let m = Model::open(&dir.join("c.obj")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        m
    }

    fn middle(m: &Model) -> [u8; 4] {
        m.picture((120, 120)).unwrap().get_pixel(60, 60).0
    }

    #[test]
    fn each_view_shows_the_side_it_names() {
        let m = cube();
        assert_eq!(m.triangles(), 12);
        let most = |p: [u8; 4]| p[..3].iter().enumerate().max_by_key(|c| *c.1).unwrap().0;
        assert_eq!(most(middle(&m)), 0, "the front is red");
        assert_eq!(most(middle(&m.viewed("top"))), 2, "the top is blue");
        assert_eq!(most(middle(&m.viewed("right"))), 1, "the right is green");
        // Twice as wide as it is tall from the front, and square from its side.
        let ratio = |m: &Model| m.size().0 / m.size().1;
        assert!((ratio(&m) - 2.).abs() < 0.05, "{:?}", m.size());
        assert!((ratio(&m.viewed("left")) - 1.).abs() < 0.05);
    }

    #[test]
    fn a_turn_is_written_as_three_angles_and_read_back() {
        for (across, down) in [(0., 0.), (70., 30.), (-200., 55.), (400., -120.), (0., 180.)] {
            let t = cube().turned(across, down).turn;
            let [x, y, z] = to_angles(&t);
            let back = from_angles(x, y, z);
            for r in 0..3 {
                for c in 0..3 {
                    assert!((t[r][c] - back[r][c]).abs() < 1e-3, "{across},{down}: {t:?} {back:?}");
                }
            }
        }
    }

    #[test]
    fn a_model_is_in_every_kind_of_file_and_comes_back_turned() {
        let theme = crate::parts::Theme::default();
        let m = cube().viewed("above-front-left").fitted((200., 200.));
        let size = m.size();
        for home in sample::homes() {
            let frame = Frame { home, id: 4, name: "3D Model 3".into(), alt: "A box".into(), at: (40., 40.), size };
            let piece = m.piece(&frame).unwrap();
            let (bytes, part) = match home {
                Home::Slide => (sample::deck(&theme, (960., 540.), &[vec![piece]]), "ppt/slides/slide1.xml"),
                Home::Sheet => (sample::sheet(&theme, &[piece], &[(40., 40.)]), "xl/drawings/drawing1.xml"),
                Home::Page => (sample::page(&theme, &[(piece, "A box".into())]), "word/document.xml"),
            };
            let files = sample::read(&bytes);
            let xml = String::from_utf8_lossy(&files[part]).into_owned();
            roxmltree::Document::parse(&xml).unwrap();
            let get = |id: &str| {
                let (dir, name) = part.rsplit_once('/').unwrap();
                let rels = String::from_utf8_lossy(&files[&format!("{dir}/_rels/{name}.rels")]).into_owned();
                let one = rels.split("<Relationship ").find(|r| r.contains(&format!("Id=\"{id}\"")))?.to_string();
                let to = one.split("Target=\"").nth(1)?.split('"').next()?.trim_start_matches("../").to_string();
                files.iter().find(|(n, _)| n.ends_with(&to)).map(|f| f.1.clone())
            };
            let again = Model::read(&xml, &get).expect("no model");
            assert!(again.turn.iter().flatten().zip(m.turn.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-3));
            assert!((again.size().0 - size.0).abs() < 1. && (again.size().1 - size.1).abs() < 1.);
            // Turned again, Office's lights stay.
            let piece = again.viewed("top").piece(&frame).unwrap();
            assert!(piece.xml.contains("21959998") && piece.xml.contains("ax=\"5400000\""), "{}", piece.xml);
        }
    }

    #[test]
    fn a_glb_made_here_is_read_as_what_it_was_made_of() {
        let m = cube();
        let again = Model::of(m.glb.to_vec()).unwrap();
        assert_eq!(again.triangles(), 12);
        let (a, b) = (m.picture((80, 80)).unwrap(), again.picture((80, 80)).unwrap());
        assert!(a.pixels().zip(b.pixels()).all(|(a, b)| a.0.iter().zip(b.0).all(|(a, b)| a.abs_diff(b) < 4)));
        assert!(Model::of(b"glTF nothing".to_vec()).is_err());
    }

    #[test]
    fn an_stl_is_read_in_both_its_ways() {
        let words = "solid a\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid a\n";
        assert_eq!(mesh::stl(words.as_bytes()).unwrap().meshes[0].triangles.len(), 1);
        let mut bytes = vec![0u8; 80];
        bytes.extend(1u32.to_le_bytes());
        for v in [0f32, 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0.] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.extend([0, 0]);
        assert_eq!(mesh::stl(&bytes).unwrap().meshes[0].triangles.len(), 1);
        assert!(mesh::stl(b"nothing").is_err());
    }
}
