//! What a model is made of, read from a `.glb`, an `.obj` and an `.stl`, and
//! written as a `.glb`, the one kind Office's documents have. What a `.glb`
//! says of motion, of bones and of light is left to who plays it: the file
//! goes in a document whole.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use image::RgbaImage;
use serde_json::{json, Value};

/// The most triangles read: more would hold the window for seconds at each turn.
const MOST: usize = 4_000_000;

pub(super) struct Material {
    /// Red, green, blue and how solid it is, light added up as light is (linear).
    pub color: [f32; 4],
    pub texture: Option<Arc<RgbaImage>>,
    /// The texture's own bytes, for a file made of it.
    pub bytes: Option<(&'static str, Arc<Vec<u8>>)>,
    pub metal: f32,
    pub glow: [f32; 3],
    /// Seen from behind as well.
    pub both: bool,
    /// Under so much it is not there at all.
    pub cut: Option<f32>,
}

impl Default for Material {
    fn default() -> Self {
        Material { color: [0.62, 0.64, 0.68, 1.], texture: None, bytes: None, metal: 0., glow: [0.; 3], both: true, cut: None }
    }
}

#[derive(Default)]
pub(super) struct Mesh {
    pub at: Vec<[f32; 3]>,
    pub normal: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub triangles: Vec<[u32; 3]>,
    pub material: usize,
}

pub(super) struct Scene {
    pub meshes: Vec<Mesh>,
    pub materials: Vec<Material>,
    low: [f32; 3],
    high: [f32; 3],
}

impl Scene {
    fn new(mut meshes: Vec<Mesh>, mut materials: Vec<Material>) -> Result<Scene, String> {
        meshes.retain(|m| !m.triangles.is_empty());
        let all: usize = meshes.iter().map(|m| m.triangles.len()).sum();
        if all == 0 {
            return Err("there is no model in the file".into());
        }
        if all > MOST {
            return Err("the model is too large".into());
        }
        if materials.is_empty() {
            materials.push(Material::default());
        }
        let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
        for m in &mut meshes {
            m.material = m.material.min(materials.len() - 1);
            if m.normal.len() != m.at.len() {
                m.normal = normals(m);
            }
            for t in &m.triangles {
                for v in t {
                    for k in 0..3 {
                        low[k] = low[k].min(m.at[*v as usize][k]);
                        high[k] = high[k].max(m.at[*v as usize][k]);
                    }
                }
            }
        }
        if low.iter().chain(&high).any(|v| !v.is_finite()) {
            return Err("the model could not be read".into());
        }
        Ok(Scene { meshes, materials, low, high })
    }

    /// Its middle, and what makes its longest side one.
    pub fn room(&self) -> ([f32; 3], f32) {
        let long = (0..3).map(|k| self.high[k] - self.low[k]).fold(0., f32::max).max(1e-9);
        (std::array::from_fn(|k| (self.low[k] + self.high[k]) / 2.), 1. / long)
    }

    /// Half the way across it, corner to corner, with its longest side one.
    pub fn reach(&self) -> f32 {
        let (_, by) = self.room();
        (0..3).map(|k| ((self.high[k] - self.low[k]) * by).powi(2)).sum::<f32>().sqrt() / 2.
    }
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let long = v.iter().map(|c| c * c).sum::<f32>().sqrt();
    if long > 1e-12 { v.map(|c| c / long) } else { [0., 0., 1.] }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Which way each corner looks, for a model that says none: the way its faces do.
fn normals(m: &Mesh) -> Vec<[f32; 3]> {
    let mut out = vec![[0f32; 3]; m.at.len()];
    for t in &m.triangles {
        let [a, b, c] = t.map(|v| m.at[v as usize]);
        let n = cross(std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
        for v in t {
            (0..3).for_each(|k| out[*v as usize][k] += n[k]);
        }
    }
    out.into_iter().map(unit).collect()
}

/// A picture's color as light adds up, and back.
pub(super) fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

// -- glb

type Mat = [[f32; 4]; 4];

fn mul(a: &Mat, b: &Mat) -> Mat {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

fn numbers(v: &Value) -> Vec<f32> {
    v.as_array().map(|a| a.iter().map(|n| n.as_f64().unwrap_or(0.) as f32).collect()).unwrap_or_default()
}

pub(super) fn read(bytes: &[u8]) -> Result<Scene, String> {
    let bad = || "the model could not be read".to_string();
    let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if !bytes.starts_with(b"glTF") || word(4) != Some(2) {
        return Err(bad());
    }
    let long = word(12).ok_or_else(bad)?;
    let told: Value = serde_json::from_slice(bytes.get(20..20 + long).ok_or_else(bad)?).map_err(|_| bad())?;
    let bin = 20 + long;
    let data = word(bin).and_then(|n| bytes.get(bin + 8..bin + 8 + n)).unwrap_or(&[]);
    let needs: Vec<&str> = told["extensionsRequired"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if let Some(no) = needs.iter().find(|n| n.contains("draco") || n.contains("meshopt")) {
        return Err(format!("the model is packed in a way that is not read here ({no})"));
    }
    let view = |ix: &Value| -> Option<(&[u8], usize)> {
        let v = told["bufferViews"].get(ix.as_u64()? as usize)?;
        let from = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        Some((data.get(from..from + v["byteLength"].as_u64()? as usize)?, v["byteStride"].as_u64().unwrap_or(0) as usize))
    };
    // An accessor's numbers, `wide` of them a place, whole ones made parts where it says so.
    let get = |ix: &Value, wide: usize| -> Option<Vec<f32>> {
        let a = told["accessors"].get(ix.as_u64()? as usize)?;
        let count = a["count"].as_u64()? as usize;
        let (kind, parts) = (a["componentType"].as_u64()?, a["normalized"].as_bool().unwrap_or(false));
        let size = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            _ => 4,
        };
        let own = match a["type"].as_str()? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => return None,
        };
        if own < wide || count > MOST * 3 {
            return None;
        }
        let (of, stride) = view(&a["bufferView"])?;
        let from = a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = if stride == 0 { own * size } else { stride };
        let mut out = Vec::with_capacity(count * wide);
        for k in 0..count {
            for c in 0..wide {
                let b = of.get(from + k * stride + c * size..from + k * stride + (c + 1) * size)?;
                out.push(match kind {
                    5120 => f32::from(b[0] as i8) / if parts { 127. } else { 1. },
                    5121 => f32::from(b[0]) / if parts { 255. } else { 1. },
                    5122 => f32::from(i16::from_le_bytes([b[0], b[1]])) / if parts { 32767. } else { 1. },
                    5123 => f32::from(u16::from_le_bytes([b[0], b[1]])) / if parts { 65535. } else { 1. },
                    5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32,
                    _ => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                });
            }
        }
        Some(out)
    };
    // Counts past what a float tells apart are read as they are.
    let index = |ix: &Value| -> Option<Vec<u32>> {
        let a = told["accessors"].get(ix.as_u64()? as usize)?;
        if a["componentType"].as_u64()? != 5125 {
            return get(ix, 1).map(|v| v.into_iter().map(|n| n as u32).collect());
        }
        let (of, _) = view(&a["bufferView"])?;
        let from = a["byteOffset"].as_u64().unwrap_or(0) as usize;
        Some(of.get(from..from + a["count"].as_u64()? as usize * 4)?.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
    };
    let mut pictures: HashMap<u64, Option<(Arc<RgbaImage>, &'static str, Arc<Vec<u8>>)>> = HashMap::new();
    let mut picture = |texture: &Value| {
        let source = &told["textures"].get(texture["index"].as_u64()? as usize)?["source"];
        pictures
            .entry(source.as_u64()?)
            .or_insert_with(|| {
                let (of, _) = view(&told["images"].get(source.as_u64()? as usize)?["bufferView"])?;
                let read = image::load_from_memory(of).ok()?.into_rgba8();
                Some((Arc::new(read), if of.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" }, Arc::new(of.to_vec())))
            })
            .clone()
    };
    let materials: Vec<Material> = told["materials"].as_array().map_or(&[][..], |a| &a[..]).iter().map(|m| {
        let pbr = &m["pbrMetallicRoughness"];
        let color = numbers(&pbr["baseColorFactor"]);
        let found = picture(&pbr["baseColorTexture"]);
        let glow = numbers(&m["emissiveFactor"]);
        let mode = m["alphaMode"].as_str().unwrap_or("OPAQUE");
        let mut color: [f32; 4] = std::array::from_fn(|k| color.get(k).copied().unwrap_or(1.));
        if mode != "BLEND" && mode != "MASK" {
            color[3] = 1.;
        }
        Material {
            color,
            texture: found.as_ref().map(|f| if mode == "OPAQUE" { solid(&f.0) } else { f.0.clone() }),
            bytes: found.map(|f| (f.1, f.2)),
            metal: pbr["metallicFactor"].as_f64().unwrap_or(1.) as f32 * if pbr["metallicRoughnessTexture"].is_object() { 0.5 } else { 1. },
            glow: std::array::from_fn(|k| if m["emissiveTexture"].is_object() { 0. } else { glow.get(k).copied().unwrap_or(0.) }),
            both: m["doubleSided"].as_bool().unwrap_or(false),
            cut: (mode == "MASK").then(|| m["alphaCutoff"].as_f64().unwrap_or(0.5) as f32),
        }
    }).collect();
    let mut meshes = Vec::new();
    let mut stack: Vec<(usize, Mat, usize)> = Vec::new();
    const SAME: Mat = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]];
    let scene = told["scene"].as_u64().unwrap_or(0) as usize;
    let first = told["scenes"].get(scene).map(|s| &s["nodes"]).and_then(Value::as_array).cloned().unwrap_or_else(|| (0..told["nodes"].as_array().map_or(0, Vec::len)).map(|n| json!(n)).collect());
    stack.extend(first.iter().filter_map(|n| Some((n.as_u64()? as usize, SAME, 0))));
    let mut spare = materials.len();
    while let Some((at, over, deep)) = stack.pop() {
        let Some(node) = told["nodes"].get(at).filter(|_| deep < 64) else { continue };
        let own: Mat = match numbers(&node["matrix"])[..] {
            // By columns, as the format has it.
            [..] if node["matrix"].is_array() => {
                let m = numbers(&node["matrix"]);
                std::array::from_fn(|r| std::array::from_fn(|c| m.get(c * 4 + r).copied().unwrap_or(0.)))
            }
            _ => {
                let (t, r, s) = (numbers(&node["translation"]), numbers(&node["rotation"]), numbers(&node["scale"]));
                let t: [f32; 3] = std::array::from_fn(|k| t.get(k).copied().unwrap_or(0.));
                let s: [f32; 3] = std::array::from_fn(|k| s.get(k).copied().unwrap_or(1.));
                let [x, y, z, w]: [f32; 4] = std::array::from_fn(|k| r.get(k).copied().unwrap_or(if k == 3 { 1. } else { 0. }));
                let r = [[1. - 2. * (y * y + z * z), 2. * (x * y - z * w), 2. * (x * z + y * w)], [2. * (x * y + z * w), 1. - 2. * (x * x + z * z), 2. * (y * z - x * w)], [2. * (x * z - y * w), 2. * (y * z + x * w), 1. - 2. * (x * x + y * y)]];
                std::array::from_fn(|row| std::array::from_fn(|c| if row == 3 { if c == 3 { 1. } else { 0. } } else if c == 3 { t[row] } else { r[row][c] * s[c] }))
            }
        };
        let m = mul(&over, &own);
        for c in node["children"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
            stack.push((c as usize, m, deep + 1));
        }
        let Some(mesh) = node["mesh"].as_u64().and_then(|ix| told["meshes"].get(ix as usize)) else { continue };
        for p in mesh["primitives"].as_array().into_iter().flatten() {
            let mode = p["mode"].as_u64().unwrap_or(4);
            if !(4..=6).contains(&mode) {
                continue;
            }
            let of = &p["attributes"];
            let Some(at) = get(&of["POSITION"], 3) else { continue };
            let place = |v: &[f32]| std::array::from_fn(|r| (0..3).map(|c| m[r][c] * v[c]).sum::<f32>() + m[r][3]);
            // A side squeezed looks another way: the way a corner looks goes by the turn's cofactors.
            let col = |c: usize| [m[0][c], m[1][c], m[2][c]];
            let co = [cross(col(1), col(2)), cross(col(2), col(0)), cross(col(0), col(1))];
            let look = |v: &[f32]| unit(std::array::from_fn(|r| (0..3).map(|c| co[c][r] * v[c]).sum()));
            let at: Vec<[f32; 3]> = at.chunks_exact(3).map(place).collect();
            let normal = get(&of["NORMAL"], 3).map(|n| n.chunks_exact(3).map(look).collect()).unwrap_or_default();
            let uv = get(&of["TEXCOORD_0"], 2).map(|v| v.chunks_exact(2).map(|p| [p[0], p[1]]).collect()).unwrap_or_default();
            let list = index(&p["indices"]).unwrap_or_else(|| (0..at.len() as u32).collect());
            let mut triangles: Vec<[u32; 3]> = match mode {
                4 => list.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect(),
                5 => list.windows(3).enumerate().map(|(k, t)| if k % 2 == 0 { [t[0], t[1], t[2]] } else { [t[1], t[0], t[2]] }).collect(),
                _ => list.get(1..).unwrap_or(&[]).windows(2).map(|t| [list[0], t[0], t[1]]).collect(),
            };
            triangles.retain(|t| t.iter().all(|v| (*v as usize) < at.len()));
            let material = p["material"].as_u64().map_or_else(|| {
                spare = materials.len();
                spare
            }, |m| m as usize);
            meshes.push(Mesh { at, normal, uv, triangles, material });
        }
    }
    let mut materials = materials;
    if meshes.iter().any(|m| m.material >= materials.len()) {
        materials.push(Material::default());
    }
    Scene::new(meshes, materials)
}

/// A texture of something solid, whatever its own clearness says.
fn solid(p: &Arc<RgbaImage>) -> Arc<RgbaImage> {
    if p.pixels().all(|p| p.0[3] == 255) {
        return p.clone();
    }
    let mut out = (**p).clone();
    out.pixels_mut().for_each(|p| p.0[3] = 255);
    Arc::new(out)
}

/// A scene as a `.glb`.
pub(super) fn glb(scene: &Scene) -> Vec<u8> {
    let mut data: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut primitives) = (Vec::new(), Vec::new(), Vec::new());
    let mut view = |bytes: &[u8], target: Option<u32>| {
        while !data.len().is_multiple_of(4) {
            data.push(0);
        }
        let mut one = json!({ "buffer": 0, "byteOffset": data.len(), "byteLength": bytes.len() });
        if let Some(t) = target {
            one["target"] = json!(t);
        }
        data.extend_from_slice(bytes);
        views.push(one);
        views.len() - 1
    };
    let floats = |v: &mut dyn Iterator<Item = f32>| v.flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
    for m in &scene.meshes {
        let mut add = |bytes: Vec<u8>, target: u32, count: usize, kind: &str, of: u32, ends: Option<([f32; 3], [f32; 3])>| {
            let mut one = json!({ "bufferView": view(&bytes, Some(target)), "componentType": of, "count": count, "type": kind });
            if let Some((low, high)) = ends {
                (one["min"], one["max"]) = (json!(low), json!(high));
            }
            accessors.push(one);
            accessors.len() - 1
        };
        let ends = m.at.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(l, h), v| (std::array::from_fn(|k| l[k].min(v[k])), std::array::from_fn(|k| h[k].max(v[k]))));
        let mut attributes = json!({ "POSITION": add(floats(&mut m.at.iter().flatten().copied()), 34962, m.at.len(), "VEC3", 5126, Some(ends)), "NORMAL": add(floats(&mut m.normal.iter().flatten().copied()), 34962, m.normal.len(), "VEC3", 5126, None) });
        if m.uv.len() == m.at.len() {
            attributes["TEXCOORD_0"] = json!(add(floats(&mut m.uv.iter().flatten().copied()), 34962, m.uv.len(), "VEC2", 5126, None));
        }
        let list: Vec<u8> = m.triangles.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        primitives.push(json!({ "attributes": attributes, "indices": add(list, 34963, m.triangles.len() * 3, "SCALAR", 5125, None), "material": m.material }));
    }
    let (mut images, mut textures) = (Vec::new(), Vec::new());
    let materials: Vec<Value> = scene
        .materials
        .iter()
        .map(|m| {
            let mut pbr = json!({ "baseColorFactor": m.color, "metallicFactor": m.metal, "roughnessFactor": 0.7 });
            if let Some((kind, bytes)) = &m.bytes {
                images.push(json!({ "bufferView": view(bytes, None), "mimeType": kind }));
                textures.push(json!({ "source": images.len() - 1 }));
                pbr["baseColorTexture"] = json!({ "index": textures.len() - 1 });
            }
            let mut one = json!({ "pbrMetallicRoughness": pbr, "doubleSided": m.both, "emissiveFactor": m.glow });
            if m.color[3] < 1. {
                one["alphaMode"] = json!("BLEND");
            }
            one
        })
        .collect();
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
    let mut told = json!({ "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [0] }], "nodes": [{ "mesh": 0 }], "meshes": [{ "primitives": primitives }], "materials": materials, "accessors": accessors, "bufferViews": views, "buffers": [{ "byteLength": data.len() }] });
    if !images.is_empty() {
        (told["images"], told["textures"]) = (json!(images), json!(textures));
    }
    let mut head = told.to_string().into_bytes();
    while !head.len().is_multiple_of(4) {
        head.push(b' ');
    }
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend((12 + 8 + head.len() as u32 + 8 + data.len() as u32).to_le_bytes());
    out.extend((head.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(head);
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(data);
    out
}

// -- obj

/// An `.obj` and the materials it names beside it, whose pictures are there
/// too, or in the package the model came in.
pub(super) fn obj(text: &str, folder: &Path, package: Option<&Path>) -> Result<Scene, String> {
    let mut package = package.and_then(|p| zip::ZipArchive::new(std::fs::File::open(p).ok()?).ok());
    let mut picture = |name: &str| -> Option<(Arc<RgbaImage>, &'static str, Arc<Vec<u8>>)> {
        // `model.usdz[0/wood.png]` is a picture in the package.
        let within = name.rsplit_once('[').map(|(_, n)| n.trim_end_matches(']'));
        let file = within.unwrap_or(name).replace('\\', "/");
        let last = file.rsplit('/').next()?.to_string();
        let beside = std::fs::read(folder.join(&file)).or_else(|_| std::fs::read(folder.join(&last))).ok();
        let bytes = beside.or_else(|| {
            use std::io::Read as _;
            let zip = package.as_mut()?;
            let at = (0..zip.len()).find(|i| zip.by_index(*i).is_ok_and(|f| f.name() == file || f.name().ends_with(&last)))?;
            let mut out = Vec::new();
            zip.by_index(at).ok()?.read_to_end(&mut out).ok()?;
            Some(out)
        })?;
        let read = image::load_from_memory(&bytes).ok()?;
        let kind = if bytes.starts_with(b"\x89PNG") { "image/png" } else if bytes.starts_with(&[0xFF, 0xD8]) { "image/jpeg" } else { "" };
        // A `.glb` holds a PNG or a JPEG and no other.
        let bytes = if kind.is_empty() { crate::parts::draw::png_of(&read.to_rgba8())? } else { bytes };
        Some((Arc::new(read.into_rgba8()), if kind.is_empty() { "image/png" } else { kind }, Arc::new(bytes)))
    };
    let (mut at, mut uv, mut normal) = (Vec::<[f32; 3]>::new(), Vec::<[f32; 2]>::new(), Vec::<[f32; 3]>::new());
    let mut materials: Vec<Material> = vec![Material::default()];
    let mut named: HashMap<String, usize> = HashMap::new();
    let mut meshes: Vec<Mesh> = vec![Mesh::default()];
    // A corner is a place, a spot of the picture and a way it looks, each by its number.
    let mut corners: HashMap<(i64, i64, i64), u32> = HashMap::new();
    let mut now = 0;
    for line in text.lines() {
        let mut of = line.split_whitespace();
        let what = of.next().unwrap_or("");
        let rest: Vec<&str> = of.collect();
        let n = |k: usize| rest.get(k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.);
        match what {
            "v" => at.push([n(0), n(1), n(2)]),
            // Its pictures begin at the foot, a `.glb`'s at the top.
            "vt" => uv.push([n(0), 1. - n(1)]),
            "vn" => normal.push([n(0), n(1), n(2)]),
            "mtllib" => {
                let name = rest.join(" ");
                let told = std::fs::read(folder.join(&name)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                for line in told.lines() {
                    let (what, rest) = line.trim().split_once(char::is_whitespace).unwrap_or((line.trim(), ""));
                    let of: Vec<f32> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                    match (what, materials.last_mut()) {
                        ("newmtl", _) => {
                            named.insert(rest.trim().to_string(), materials.len());
                            materials.push(Material::default());
                        }
                        ("Kd", Some(m)) if of.len() > 2 => (0..3).for_each(|k| m.color[k] = linear(of[k].clamp(0., 1.))),
                        ("d", Some(m)) if !of.is_empty() => m.color[3] = of[0].clamp(0., 1.),
                        ("Tr", Some(m)) if !of.is_empty() => m.color[3] = 1. - of[0].clamp(0., 1.),
                        ("map_Kd", Some(m)) => {
                            // Its options come before its name.
                            let name = rest.trim();
                            let found = picture(name).or_else(|| picture(name.split_whitespace().last()?));
                            if let Some((p, kind, bytes)) = found {
                                (m.texture, m.bytes) = (Some(p), Some((kind, bytes)));
                                m.color[..3].fill(1.);
                            }
                        }
                        _ => {}
                    }
                }
            }
            "usemtl" => {
                let to = named.get(&rest.join(" ")).copied().unwrap_or(0);
                now = meshes.iter().position(|m| m.material == to && !m.triangles.is_empty()).unwrap_or(meshes.len());
                if now == meshes.len() {
                    meshes.push(Mesh { material: to, ..Default::default() });
                }
                corners.clear();
            }
            "f" => {
                let mesh = &mut meshes[now];
                let whole = |v: Option<&str>, all: usize| v.and_then(|v| v.parse::<i64>().ok()).map_or(0, |v| if v < 0 { all as i64 + v + 1 } else { v });
                let face: Vec<u32> = rest
                    .iter()
                    .filter_map(|c| {
                        let mut p = c.split('/');
                        let key = (whole(p.next(), at.len()), whole(p.next(), uv.len()), whole(p.next(), normal.len()));
                        let place = *at.get(usize::try_from(key.0 - 1).ok()?)?;
                        Some(*corners.entry(key).or_insert_with(|| {
                            mesh.at.push(place);
                            if let Some(t) = usize::try_from(key.1 - 1).ok().and_then(|k| uv.get(k)) {
                                mesh.uv.push(*t);
                            }
                            if let Some(n) = usize::try_from(key.2 - 1).ok().and_then(|k| normal.get(k)) {
                                mesh.normal.push(unit(*n));
                            }
                            mesh.at.len() as u32 - 1
                        }))
                    })
                    .collect();
                for k in 1..face.len().saturating_sub(1) {
                    mesh.triangles.push([face[0], face[k], face[k + 1]]);
                }
            }
            _ => {}
        }
    }
    for m in &mut meshes {
        // Faces that say no way are flat: a corner of theirs is no other's.
        if m.normal.len() != m.at.len() {
            flat(m);
        }
        if m.uv.len() != m.at.len() {
            m.uv.clear();
        }
    }
    Scene::new(meshes, materials)
}

/// Each triangle with corners of its own, that all look the way it does.
fn flat(m: &mut Mesh) {
    let with_uv = m.uv.len() == m.at.len();
    let (mut at, mut uv, mut normal) = (Vec::new(), Vec::new(), Vec::new());
    for t in &mut m.triangles {
        let [a, b, c] = t.map(|v| m.at[v as usize]);
        let n = unit(cross(std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k])));
        if with_uv {
            uv.extend(t.map(|v| m.uv[v as usize]));
        }
        let from = at.len() as u32;
        at.extend([a, b, c]);
        normal.extend([n; 3]);
        *t = [from, from + 1, from + 2];
    }
    (m.at, m.uv, m.normal) = (at, uv, normal);
}

// -- stl

/// An `.stl`, of numbers or of words. It stands on its Z, and here on its Y.
pub(super) fn stl(bytes: &[u8]) -> Result<Scene, String> {
    let mut mesh = Mesh::default();
    let mut corner = |v: [f32; 3]| {
        mesh.at.push([v[0], v[2], -v[1]]);
        if mesh.at.len().is_multiple_of(3) {
            let n = mesh.at.len() as u32;
            mesh.triangles.push([n - 3, n - 2, n - 1]);
        }
    };
    let count = bytes.get(80..84).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if let Some(n) = count.filter(|n| bytes.len() >= 84 + n * 50 && *n > 0) {
        for t in bytes[84..84 + n * 50].chunks_exact(50) {
            for v in t[12..48].chunks_exact(12) {
                corner(std::array::from_fn(|k| f32::from_le_bytes([v[k * 4], v[k * 4 + 1], v[k * 4 + 2], v[k * 4 + 3]])));
            }
        }
    } else {
        for line in String::from_utf8_lossy(bytes).lines() {
            if let Some(rest) = line.trim().strip_prefix("vertex") {
                let v: Vec<f32> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                if let [x, y, z] = v[..] {
                    corner([x, y, z]);
                }
            }
        }
    }
    mesh.normal.clear();
    let mut one = mesh;
    flat(&mut one);
    Scene::new(vec![one], Vec::new())
}
