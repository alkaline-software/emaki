//! A model drawn as Office's camera sees it: from straight ahead, so far
//! away that all of it is in view however it is turned, and lit from over
//! the right shoulder, from the left and from behind. By the processor and
//! no graphics card, so it is the same on every system and off screen.

use image::RgbaImage;

use super::mesh::{linear, Scene};
use super::{Turn, SEES};

/// How far the camera is, with the model's longest side one: a ball round the model fills what it sees.
pub(super) fn away(scene: &Scene) -> f32 {
    scene.reach() / (SEES / 2.).to_radians().sin()
}

/// Where each corner stands: across and down the square the camera sees, from 0 to 1, and how near it is.
fn placed(scene: &Scene, turn: &Turn) -> Vec<Vec<[f32; 3]>> {
    let (middle, by) = scene.room();
    let far = away(scene);
    let half = (SEES / 2.).to_radians().tan();
    scene
        .meshes
        .iter()
        .map(|m| {
            m.at.iter()
                .map(|v| {
                    let v: [f32; 3] = std::array::from_fn(|k| (v[k] - middle[k]) * by);
                    let [x, y, z] = turned(turn, v);
                    let near = 1. / (far - z).max(1e-3);
                    [0.5 + x * near / half / 2., 0.5 - y * near / half / 2., near]
                })
                .collect()
        })
        .collect()
}

fn turned(t: &Turn, v: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| t[r][0] * v[0] + t[r][1] * v[1] + t[r][2] * v[2])
}

/// How much of that square the model fills: its left, its top, its right and its foot.
pub(super) fn fills(scene: &Scene, turn: &Turn) -> [f32; 4] {
    let mut out = [1f32, 1., 0., 0.];
    for (m, at) in scene.meshes.iter().zip(placed(scene, turn)) {
        for v in m.triangles.iter().flatten() {
            let [x, y, _] = at[*v as usize];
            out = [out[0].min(x), out[1].min(y), out[2].max(x), out[3].max(y)];
        }
    }
    out
}

/// Each light: where from, and how much of red, green and blue.
const LIGHTS: [([f32; 3], [f32; 3]); 3] = [([0.29, 0.93, 0.22], [0.62, 0.56, 0.5]), ([-0.44, 0.59, 0.67], [0.5, 0.56, 0.64]), ([-0.49, 0.75, -0.45], [0.2, 0.18, 0.22])];
/// What falls on every side, more from over it than from under it.
const ALL_ROUND: (f32, f32) = (0.3, 0.16);

/// The model with the camera's square `side` pixels across, of which the
/// part `fills` is drawn in the middle of a picture of `size`.
pub(super) fn shot(scene: &Scene, turn: &Turn, side: f32, fills: [f32; 4], (w, h): (u32, u32)) -> RgbaImage {
    /// Drawn so much finer, and made smaller: its edges are soft.
    const FINER: u32 = 2;
    let (fw, fh) = ((w * FINER) as usize, (h * FINER) as usize);
    let s = side * FINER as f32;
    let left = (fw as f32 - (fills[2] - fills[0]) * s) / 2. - fills[0] * s;
    let top = (fh as f32 - (fills[3] - fills[1]) * s) / 2. - fills[1] * s;
    let at: Vec<Vec<[f32; 3]>> = placed(scene, turn).into_iter().map(|m| m.into_iter().map(|[x, y, z]| [x * s + left, y * s + top, z]).collect()).collect();
    let look: Vec<Vec<[f32; 3]>> = scene.meshes.iter().map(|m| m.normal.iter().map(|n| turned(turn, *n)).collect()).collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8)).min(fh);
    let tall = fh.div_ceil(threads);
    let mut pixels = vec![[0f32; 4]; fw * fh];
    std::thread::scope(|scope| {
        for (k, band) in pixels.chunks_mut(tall * fw).enumerate() {
            let (at, look) = (&at, &look);
            scope.spawn(move || {
                let mut near = vec![0f32; band.len()];
                // What is solid first, then what is seen through over it.
                for clear in [false, true] {
                    for ((m, at), look) in scene.meshes.iter().zip(at).zip(look) {
                        let paint = &scene.materials[m.material];
                        if (paint.color[3] < 0.999 || paint.cut.is_none() && paint.texture.as_ref().is_some_and(|_| paint.color[3] < 1.)) != clear {
                            continue;
                        }
                        for t in &m.triangles {
                            triangle(m, paint, t, at, look, clear, (fw, k * tall), band, &mut near);
                        }
                    }
                }
            });
        }
    });
    let encode = |v: f32| {
        let v = v.clamp(0., 1.);
        ((if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 }) * 255.).round() as u8
    };
    RgbaImage::from_fn(w, h, |x, y| {
        let mut sum = [0f32; 4];
        for dy in 0..FINER {
            for dx in 0..FINER {
                let p = pixels[((y * FINER + dy) as usize) * fw + (x * FINER + dx) as usize];
                (0..4).for_each(|k| sum[k] += p[k]);
            }
        }
        let a = sum[3] / (FINER * FINER) as f32;
        if a <= 0. {
            return image::Rgba([0; 4]);
        }
        image::Rgba([encode(sum[0] / sum[3]), encode(sum[1] / sum[3]), encode(sum[2] / sum[3]), (a * 255.).round() as u8])
    })
}

/// One triangle in a band of the picture, which begins at the row `from`.
#[allow(clippy::too_many_arguments)]
fn triangle(m: &super::mesh::Mesh, paint: &super::mesh::Material, t: &[u32; 3], at: &[[f32; 3]], look: &[[f32; 3]], clear: bool, (fw, from): (usize, usize), band: &mut [[f32; 4]], near: &mut [f32]) {
    let [a, b, c] = t.map(|v| at[v as usize]);
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    // Down the picture is down here, so one that faces the camera runs the other way round.
    if area.abs() < 1e-9 || area > 0. && !paint.both {
        return;
    }
    let rows = band.len() / fw;
    let (low, high) = (a[1].min(b[1]).min(c[1]), a[1].max(b[1]).max(c[1]));
    let (left, right) = (a[0].min(b[0]).min(c[0]), a[0].max(b[0]).max(c[0]));
    let y0 = ((low - 0.5).ceil().max(from as f32)) as usize;
    let y1 = (high + 0.5).floor().min((from + rows) as f32 - 1.);
    let x0 = (left - 0.5).ceil().max(0.) as usize;
    let x1 = (right + 0.5).floor().min(fw as f32 - 1.);
    if y1 < y0 as f32 || x1 < x0 as f32 {
        return;
    }
    let normals = t.map(|v| look[v as usize]);
    let uv = (m.uv.len() == m.at.len()).then(|| t.map(|v| m.uv[v as usize]));
    for y in y0..=y1 as usize {
        let py = y as f32 + 0.5;
        for x in x0..=x1 as usize {
            let px = x as f32 + 0.5;
            let u = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
            let v = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
            let w = 1. - u - v;
            if u < 0. || v < 0. || w < 0. {
                continue;
            }
            // Nearness goes evenly over the picture, and the rest by it.
            let z = u * a[2] + v * b[2] + w * c[2];
            let spot = (y - from) * fw + x;
            if z <= near[spot] {
                continue;
            }
            let [u, v, w] = [u * a[2] / z, v * b[2] / z, w * c[2] / z];
            let mut color = paint.color;
            if let (Some(texture), Some(uv)) = (&paint.texture, &uv) {
                let at: [f32; 2] = std::array::from_fn(|k| u * uv[0][k] + v * uv[1][k] + w * uv[2][k]);
                let read = sampled(texture, at);
                (0..4).for_each(|k| color[k] *= read[k]);
            }
            if paint.cut.is_some_and(|cut| color[3] < cut) || color[3] < 0.004 {
                continue;
            }
            let mut n: [f32; 3] = std::array::from_fn(|k| u * normals[0][k] + v * normals[1][k] + w * normals[2][k]);
            let long = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
            n = n.map(|v| v / long);
            if n[2] < 0. && paint.both {
                n = n.map(|v| -v);
            }
            let lit = shaded(color, paint.metal, paint.glow, n);
            let p = &mut band[spot];
            if clear {
                let a = color[3];
                (0..3).for_each(|k| p[k] = lit[k] * a + p[k] * (1. - a));
                p[3] = a + p[3] * (1. - a);
            } else {
                *p = [lit[0], lit[1], lit[2], 1.];
                near[spot] = z;
            }
        }
    }
}

/// A color with the lights on it, on a side that looks this way.
fn shaded(color: [f32; 4], metal: f32, glow: [f32; 3], n: [f32; 3]) -> [f32; 3] {
    let round = ALL_ROUND.1 + (ALL_ROUND.0 - ALL_ROUND.1) * (n[1] * 0.5 + 0.5);
    let mut light = [round; 3];
    let mut shine = 0f32;
    for (from, how) in LIGHTS {
        let on = (n[0] * from[0] + n[1] * from[1] + n[2] * from[2]).max(0.);
        (0..3).for_each(|k| light[k] += how[k] * on);
        // Half way to the light and half to the eye, which is straight ahead.
        let half = [from[0], from[1], from[2] + 1.];
        let long = (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt().max(1e-6);
        let to = ((n[0] * half[0] + n[1] * half[1] + n[2] * half[2]) / long).max(0.);
        shine += to.powi(28) * how[1];
    }
    // Metal gives back what is round it, brighter over it than under it, in its own color.
    let sky = 0.35 + 0.65 * (n[1] * 0.5 + 0.5).powi(2);
    std::array::from_fn(|k| {
        let plain = color[k] * light[k] + shine * 0.06;
        let bright = color[k] * (light[k] * 0.35 + sky * 0.75) + color[k] * shine * 0.5;
        plain * (1. - metal) + bright * metal + glow[k]
    })
}

/// A texture's color at a spot, between its four nearest, gone round at its edges.
fn sampled(p: &RgbaImage, [u, v]: [f32; 2]) -> [f32; 4] {
    use std::sync::LazyLock;
    static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| std::array::from_fn(|k| linear(k as f32 / 255.)));
    let (w, h) = p.dimensions();
    let at = |t: f32, long: u32| {
        let t = (t - t.floor()) * long as f32 - 0.5;
        (t.floor().rem_euclid(long as f32) as u32 % long, t - t.floor())
    };
    let ((x, fx), (y, fy)) = (at(u, w), at(v, h));
    let get = |x: u32, y: u32| {
        let c = p.get_pixel(x % w, y % h).0;
        [LINEAR[usize::from(c[0])], LINEAR[usize::from(c[1])], LINEAR[usize::from(c[2])], f32::from(c[3]) / 255.]
    };
    let (a, b, c, d) = (get(x, y), get(x + 1, y), get(x, y + 1), get(x + 1, y + 1));
    std::array::from_fn(|k| (a[k] * (1. - fx) + b[k] * fx) * (1. - fy) + (c[k] * (1. - fx) + d[k] * fx) * fy)
}
