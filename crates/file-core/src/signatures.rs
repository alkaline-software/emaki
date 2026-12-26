//! A person's signatures: ink out of a hand's movement or a picture of one on paper, and where the ones they keep are, one set for every app of the studio beside their name and picture.
//!
//! A signature is the outlines of its ink, each closed and all wound one way, so that what is inside any of them is ink (the nonzero rule): one form for a pen's strokes and for a picture's. Points go right and down.
//!
//! Each is a file of its own that the person alone can read. Nothing of one is ever printed, logged or sent.

use std::path::PathBuf;

use serde_json::{json, Value};

use crate::paths;
use crate::pdf_marks::{thinned, Spot};

/// The most points one has, and outlines.
const POINTS: usize = 60_000;
/// The largest file read as one.
const BYTES: u64 = 8 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Signature {
    /// Its file's name, empty while it is not kept.
    pub id: String,
    pub wide: f64,
    pub tall: f64,
    pub ink: Vec<Vec<Spot>>,
}

impl Signature {
    /// Outlines brought to the corner of the box they fill, none where there is no ink to speak of.
    pub fn of(mut ink: Vec<Vec<Spot>>) -> Option<Self> {
        ink.retain(|l| l.len() > 2 && l.iter().flatten().all(|v| v.is_finite()));
        let b = ink.iter().flatten().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        let (wide, tall) = (b[2] - b[0], b[3] - b[1]);
        if ink.is_empty() || wide.max(tall) < 1. || ink.iter().map(Vec::len).sum::<usize>() > POINTS {
            return None;
        }
        ink.iter_mut().flatten().for_each(|p| *p = [p[0] - b[0], p[1] - b[1]]);
        Some(Signature { id: String::new(), wide: wide.max(0.1), tall: tall.max(0.1), ink })
    }
}

// -- kept ---------------------------------------------------------------------------

/// Where they are: with the person's name and picture, by the rule those go by.
pub fn folder() -> PathBuf {
    let you = std::env::var_os("ALKALINE_YOU").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        let root = paths::root();
        if root.starts_with(paths::studio()) { paths::studio().join("you") } else { root.join("you") }
    });
    you.join("signatures")
}

fn read(path: &std::path::Path) -> Option<Signature> {
    if std::fs::metadata(path).ok()?.len() > BYTES {
        return None;
    }
    let v: Value = paths::read_json(path)?;
    let line = |l: &Value| l.as_array().map(|l| l.chunks_exact(2).filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect::<Vec<Spot>>());
    let ink = v.get("ink")?.as_array()?.iter().filter_map(line).collect();
    Some(Signature { id: path.file_stem()?.to_string_lossy().into(), ..Signature::of(ink)? })
}

/// Those kept, the last made first.
pub fn all() -> Vec<Signature> {
    let Ok(files) = std::fs::read_dir(folder()) else { return Vec::new() };
    let mut names: Vec<PathBuf> = files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    names.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    names.iter().filter_map(|p| read(p)).collect()
}

/// Kept, whole or not at all, under the name it has or a new one.
pub fn keep(one: &Signature) -> std::io::Result<Signature> {
    let id = if one.id.is_empty() { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or_default().to_string() } else { one.id.clone() };
    let near = |v: f64| (v * 100.).round() / 100.;
    let ink: Vec<Vec<f64>> = one.ink.iter().map(|l| l.iter().flatten().map(|v| near(*v)).collect()).collect();
    let folder = folder();
    std::fs::create_dir_all(&folder)?;
    let (to, part) = (folder.join(format!("{id}.json")), folder.join(format!("{id}.tmp{}", std::process::id())));
    let put = || {
        use std::io::Write as _;
        let mut how = std::fs::File::options();
        how.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700))?;
            how.mode(0o600);
        }
        let mut file = how.open(&part)?;
        file.write_all(json!({ "ink": ink }).to_string().as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&part, &to)
    };
    if let Err(e) = put() {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    Ok(Signature { id, ..one.clone() })
}

/// Taken from those kept. `keep` puts it back where it was.
pub fn remove(id: &str) -> std::io::Result<()> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Ok(());
    }
    std::fs::remove_file(folder().join(format!("{id}.json")))
}

// -- a pen --------------------------------------------------------------------------

/// Where the pen was, and when, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub at: Spot,
    pub when: f64,
}

/// How wide a pen at rest draws, and one in a hurry, in points; and how fast each is, in points a second.
const NIB: (f64, f64) = (3.1, 1.25);
const PACE: (f64, f64) = (60., 1500.);
/// How far apart the points of a stroke's way are.
const STEP: f64 = 0.8;

/// Which places of a hand's way are the points of a sharp turn.
pub fn turns(put: &[Spot]) -> Vec<bool> {
    let turn = |n: usize| {
        let away = |to: Option<&Spot>| to.map(|p| [p[0] - put[n][0], p[1] - put[n][1]]);
        let past = |p: &&Spot| far(**p, put[n]) >= 4.;
        match (away(put[..n].iter().rev().find(past)), away(put[n..].iter().find(past))) {
            (Some(a), Some(b)) => std::f64::consts::PI - (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]).abs(),
            _ => 0.,
        }
    };
    let turns: Vec<f64> = (0..put.len()).map(turn).collect();
    let sharp = |n: usize| turns[n] > 1.4 && (n.saturating_sub(3)..(n + 4).min(turns.len())).all(|k| if k < n { turns[k] < turns[n] } else { turns[k] <= turns[n] });
    (0..put.len()).map(sharp).collect()
}

/// The way of a hand with its tremble and the pointer's whole steps evened out. The ends stay where they were, and so do the places that are held.
pub fn evened_out(mut put: Vec<Spot>, held: &[bool]) -> Vec<Spot> {
    for _ in 0..3 {
        let was = put.clone();
        for n in (1..put.len().saturating_sub(1)).filter(|n| !held[*n]) {
            put[n] = [0, 1].map(|k| (was[n - 1][k] + 2. * was[n][k] + was[n + 1][k]) / 4.);
        }
    }
    put
}

/// The outline of one stroke of a pen that draws a thinner line the faster it goes. `up` is a pen that has left the paper: its line runs out as it goes.
pub fn stroke(dots: &[Dot], up: bool) -> Vec<Spot> {
    let mut all: Vec<Dot> = Vec::with_capacity(dots.len());
    for d in dots {
        if all.last().is_none_or(|l| far(l.at, d.at) > 0.4) {
            all.push(*d);
        }
    }
    let Some(first) = all.first().copied() else { return Vec::new() };
    if all.len() == 1 {
        return round(first.at, NIB.0 * 0.62);
    }
    // The point of a sharp turn stays where it is, or it would be a round one.
    let put: Vec<Spot> = all.iter().map(|d| d.at).collect();
    let held = turns(&put);
    let put = evened_out(put, &held);
    all.iter_mut().zip(put).for_each(|(d, at)| d.at = at);
    // How fast it goes at each, told over a few of them.
    let pace: Vec<f64> = (0..all.len())
        .map(|n| {
            let (a, b) = (n.saturating_sub(2), (n + 2).min(all.len() - 1));
            let long: f64 = all[a..=b].windows(2).map(|w| far(w[0].at, w[1].at)).sum();
            long / (all[b].when - all[a].when).max(0.004)
        })
        .collect();
    let wide = |pace: f64| {
        let t = ((pace.max(1.) / PACE.0).ln() / (PACE.1 / PACE.0).ln()).clamp(0., 1.);
        NIB.0 + (NIB.1 - NIB.0) * t
    };
    // Its way in small even steps along the curve through them.
    let line: Vec<Spot> = all.iter().map(|d| d.at).collect();
    let mut way: Vec<(Spot, f64)> = vec![(line[0], wide(pace[0]))];
    for (n, [a, b, c]) in crate::pdf_marks::curves(&line).into_iter().enumerate() {
        let from = line[n];
        let steps = (far(from, c) / STEP).ceil().max(1.) as usize;
        for k in 1..=steps {
            let (t, u) = (k as f64 / steps as f64, 1. - k as f64 / steps as f64);
            let at = [0, 1].map(|i| u * u * u * from[i] + 3. * u * u * t * a[i] + 3. * u * t * t * b[i] + t * t * t * c[i]);
            way.push((at, wide(pace[n] + (pace[n + 1] - pace[n]) * t)));
        }
    }
    // No width comes at once.
    for back in [false, true] {
        let mut now = if back { way.last() } else { way.first() }.map_or(0., |w| w.1);
        let mut ease = |w: &mut (Spot, f64)| {
            now += (w.1 - now) * 0.12;
            w.1 = now;
        };
        if back { way.iter_mut().rev().for_each(&mut ease) } else { way.iter_mut().for_each(&mut ease) }
    }
    // It is set down lightly, and lifted in its going where it was in a hurry.
    let long = way.len() as f64 * STEP;
    let (come, go) = (6f64.min(long / 4.), (4. + pace[pace.len() - 1] / 60.).min(22.).min(long / 3.));
    let count = way.len();
    for (n, w) in way.iter_mut().enumerate() {
        let (from, left) = (n as f64 * STEP, (count - 1 - n) as f64 * STEP);
        let set = 0.55 + 0.45 * (from / come.max(0.1)).min(1.).sqrt();
        let lift = if up { 0.34 + 0.66 * (left / go.max(0.1)).min(1.).sqrt() } else { 1. };
        w.1 *= set.min(lift);
    }
    outline(&way)
}

/// The ink of a whole signature's strokes.
pub fn drawn(strokes: &[Vec<Dot>]) -> Vec<Vec<Spot>> {
    strokes.iter().map(|s| stroke(s, true)).filter(|l| l.len() > 2).collect()
}

fn far(a: Spot, b: Spot) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn round([x, y]: Spot, r: f64) -> Vec<Spot> {
    (0..16).map(|n| (n as f64 / 16. * std::f64::consts::TAU).sin_cos()).map(|(s, c)| [x + r * c, y + r * s]).collect()
}

/// Down one side of a way and back up the other, round at its ends and wherever it turns hard: each place of the way with how wide it is there.
pub fn outline(way: &[(Spot, f64)]) -> Vec<Spot> {
    let turns: Vec<f64> = way.windows(2).map(|w| (w[1].0[1] - w[0].0[1]).atan2(w[1].0[0] - w[0].0[0])).collect();
    let (Some(first), Some(last)) = (turns.first(), turns.last()) else { return Vec::new() };
    let mut out = Vec::with_capacity(way.len() * 2 + 16);
    let mut arc = |(at, wide): (Spot, f64), from: f64, by: f64| {
        let steps = (by.abs() / 0.5).ceil().max(1.) as usize;
        for k in 0..=steps {
            let (s, c) = (from + by * k as f64 / steps as f64).sin_cos();
            out.push([at[0] + c * wide / 2., at[1] + s * wide / 2.]);
        }
    };
    const QUARTER: f64 = std::f64::consts::FRAC_PI_2;
    const HALF: f64 = std::f64::consts::PI;
    let between = |a: f64, b: f64| (b - a + 3. * HALF).rem_euclid(2. * HALF) - HALF;
    // The beginning's round end, from the far side to the near one, then along it.
    arc(way[0], first + QUARTER, HALF);
    let side = |arc: &mut dyn FnMut((Spot, f64), f64, f64), at: (Spot, f64), a: f64, b: f64| {
        let by = between(a, b);
        if by.abs() < 0.35 { arc(at, a + by / 2., 0.) } else { arc(at, a, by) }
    };
    for n in 1..way.len() - 1 {
        side(&mut arc, way[n], turns[n - 1] - QUARTER, turns[n] - QUARTER);
    }
    arc(way[way.len() - 1], last - QUARTER, HALF);
    for n in (1..way.len() - 1).rev() {
        side(&mut arc, way[n], turns[n] + QUARTER, turns[n - 1] + QUARTER);
    }
    slim(out, 0.035)
}

/// A closed line with the points that say nothing taken out.
fn slim(mut line: Vec<Spot>, off: f64) -> Vec<Spot> {
    line.dedup_by(|a, b| far(*a, *b) < 1e-3);
    if line.len() < 8 {
        return line;
    }
    // In two halves, since its two ends are one.
    let half = line.len() / 2;
    let mut out = thinned(&line[..=half], off);
    out.pop();
    let mut rest = line[half..].to_vec();
    rest.push(line[0]);
    out.extend(thinned(&rest, off));
    out.pop();
    out
}

// -- a picture of one on paper --------------------------------------------------------

/// The longest side a picture is read at.
const SIDE: u32 = 1400;

/// The ink of a signature on paper, taken from the ground it is on, whatever light is on it: none where there is none. For a thread that may wait.
pub fn lifted(picture: &image::DynamicImage) -> Option<Vec<Vec<Spot>>> {
    let picture = if picture.width().max(picture.height()) > SIDE { picture.resize(SIDE, SIDE, image::imageops::FilterType::Triangle) } else { picture.clone() };
    let mut rgba = picture.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    if w < 8 || h < 8 {
        return None;
    }
    // The darkest of its three, so blue ink is as dark as black; what is clear is paper.
    let dark: Vec<f32> = rgba.pixels_mut().map(|p| if p.0[3] < 128 { 255. } else { p.0[..3].iter().copied().min().unwrap_or(255) as f32 }).collect();
    let ground = ground(&dark, w, h);
    let mut ink: Vec<f32> = dark.iter().zip(&ground).map(|(v, g)| (v / g.max(24.)).min(1.)).collect();
    soften(&mut ink, w, h);
    let line = parted(&ink)?;
    keep_ink(&mut ink, w, h, line)?;
    let mut out = traced(&ink, w, h, line as f64);
    out.retain(|l| area(l).abs() > 5.);
    let out: Vec<Vec<Spot>> = out.into_iter().map(|l| slim(evened(l), 0.22)).filter(|l| l.len() > 3).collect();
    // As large as one drawn, whatever the camera.
    let b = out.iter().flatten().fold([f64::MAX, f64::MIN], |b, p| [b[0].min(p[0]), b[1].max(p[0])]);
    let k = 300. / (b[1] - b[0]).max(1.);
    (!out.is_empty()).then(|| out.into_iter().map(|l| l.into_iter().map(|p| [p[0] * k, p[1] * k]).collect()).collect())
}

/// How bright the paper is at each point: the bright end of what is round it, which ink is too little of to change.
fn ground(dark: &[f32], w: usize, h: usize) -> Vec<f32> {
    let cell = (w.max(h) / 24).max(8);
    let (across, down) = (w.div_ceil(cell), h.div_ceil(cell));
    let mut cells = vec![0f32; across * down];
    for cy in 0..down {
        for cx in 0..across {
            // Wider than its own cell, so a thick stroke does not fill it.
            let (x0, y0) = ((cx * cell).saturating_sub(cell / 2), (cy * cell).saturating_sub(cell / 2));
            let (x1, y1) = (((cx + 1) * cell + cell / 2).min(w), ((cy + 1) * cell + cell / 2).min(h));
            let mut seen: Vec<f32> = (y0..y1).step_by(2).flat_map(|y| (x0..x1).step_by(2).map(move |x| dark[y * w + x])).collect();
            let at = (seen.len() * 4 / 5).min(seen.len() - 1);
            cells[cy * across + cx] = *seen.select_nth_unstable_by(at, f32::total_cmp).1;
        }
    }
    let of = |v: usize, n: usize| {
        let v = ((v as f32 + 0.5) / cell as f32 - 0.5).clamp(0., n as f32 - 1.);
        (v as usize, (v as usize + 1).min(n - 1), v.fract())
    };
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let (a, b, v) = of(y, down);
        for x in 0..w {
            let (c, d, u) = of(x, across);
            let row = |r: usize| cells[r * across + c] * (1. - u) + cells[r * across + d] * u;
            out.push(row(a) * (1. - v) + row(b) * v);
        }
    }
    out
}

/// Each point with its neighbors: what a camera adds of its own goes.
fn soften(v: &mut [f32], w: usize, h: usize) {
    let mut turn = vec![0f32; v.len()];
    for y in 0..h {
        for x in 0..w {
            turn[y * w + x] = (v[y * w + x.saturating_sub(1)] + 2. * v[y * w + x] + v[y * w + (x + 1).min(w - 1)]) / 4.;
        }
    }
    for y in 0..h {
        for x in 0..w {
            v[y * w + x] = (turn[y.saturating_sub(1) * w + x] + 2. * turn[y * w + x] + turn[(y + 1).min(h - 1) * w + x]) / 4.;
        }
    }
}

/// Where ink ends and paper begins, by the two heaps the points fall in (Otsu's way); none where they are one heap.
fn parted(ink: &[f32]) -> Option<f32> {
    let mut heap = [0f64; 256];
    ink.iter().for_each(|v| heap[(v * 255.) as usize] += 1.);
    let all: f64 = ink.len() as f64;
    let sum: f64 = heap.iter().enumerate().map(|(n, c)| n as f64 * c).sum();
    let (mut under, mut below, mut best) = (0., 0., (0., 0, 0., 0.));
    for (n, c) in heap.iter().enumerate() {
        under += c;
        below += n as f64 * c;
        if under == 0. || under == all {
            continue;
        }
        let (a, b) = (below / under, (sum - below) / (all - under));
        let apart = under * (all - under) * (a - b) * (a - b);
        if apart > best.0 {
            best = (apart, n, a, b);
        }
    }
    let (_, at, a, b) = best;
    (b - a > 34.).then_some((at as f32 / 255.).clamp(0.4, 0.86))
}

/// All but the ink made paper: specks, and what comes in from the picture's edge, a shadow or the table under the sheet. None where nothing is left.
fn keep_ink(ink: &mut [f32], w: usize, h: usize, line: f32) -> Option<()> {
    let mut of = vec![0u32; ink.len()];
    // How much each has, and whether it is at the edge.
    let mut all: Vec<(usize, bool)> = vec![(0, false)];
    let mut due = Vec::new();
    for start in 0..ink.len() {
        if of[start] != 0 || ink[start] >= line {
            continue;
        }
        let name = all.len() as u32;
        let mut one = (0, false);
        of[start] = name;
        due.push(start);
        while let Some(at) = due.pop() {
            let (x, y) = (at % w, at / w);
            one.0 += 1;
            one.1 |= x == 0 || y == 0 || x + 1 == w || y + 1 == h;
            for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                if nx < w && ny < h && of[ny * w + nx] == 0 && ink[ny * w + nx] < line {
                    of[ny * w + nx] = name;
                    due.push(ny * w + nx);
                }
            }
        }
        all.push(one);
    }
    let inner = all.iter().filter(|a| !a.1).map(|a| a.0).max().unwrap_or(0);
    // A signature cut close touches the edge as well: only where there is one inside does the edge's go.
    let edge = inner > 60;
    let most = all.iter().filter(|a| !(edge && a.1)).map(|a| a.0).max().unwrap_or(0);
    let least = (most / 400).max(14);
    let stays: Vec<bool> = all.iter().map(|a| a.0 >= least && !(edge && a.1)).collect();
    let mut left = 0;
    for (v, n) in ink.iter_mut().zip(&of) {
        if *n != 0 && !stays[*n as usize] {
            *v = 1.;
        } else if *n != 0 {
            left += 1;
        }
    }
    // More than a third of it is no writing.
    (left > 40 && left < w * h / 3).then_some(())
}

/// The lines round what is darker than `line`, between the points where they cross, the ink always on the same side (marching squares).
fn traced(ink: &[f32], w: usize, h: usize, line: f64) -> Vec<Vec<Spot>> {
    // Paper all round, so every line closes.
    let at = |x: i64, y: i64| if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 { 1. } else { ink[y as usize * w + x as usize] as f64 };
    let mut next = std::collections::HashMap::<(i64, i64, bool), (i64, i64, bool)>::new();
    let mut order = Vec::new();
    for y in -1..h as i64 {
        for x in -1..w as i64 {
            let c = [at(x, y), at(x + 1, y), at(x + 1, y + 1), at(x, y + 1)].map(|v| v < line);
            let kind = c.iter().enumerate().fold(0, |k, (n, on)| k | u8::from(*on) << n);
            // A side by the point it begins at, and whether it goes down.
            let (top, right, foot, left) = ((x, y, false), (x + 1, y, true), (x, y + 1, false), (x, y, true));
            let sides: &[_] = match kind {
                1 => &[(top, left)],
                2 => &[(right, top)],
                3 => &[(right, left)],
                4 => &[(foot, right)],
                5 => &[(top, left), (foot, right)],
                6 => &[(foot, top)],
                7 => &[(foot, left)],
                8 => &[(left, foot)],
                9 => &[(top, foot)],
                10 => &[(right, top), (left, foot)],
                11 => &[(right, foot)],
                12 => &[(left, right)],
                13 => &[(top, right)],
                14 => &[(left, top)],
                _ => &[],
            };
            for (a, b) in sides {
                next.insert(*a, *b);
                order.push(*a);
            }
        }
    }
    let place = |(x, y, down): (i64, i64, bool)| {
        let (a, b) = (at(x, y), if down { at(x, y + 1) } else { at(x + 1, y) });
        let t = if (b - a).abs() < 1e-9 { 0.5 } else { ((line - a) / (b - a)).clamp(0., 1.) };
        if down { [x as f64, y as f64 + t] } else { [x as f64 + t, y as f64] }
    };
    let mut out = Vec::new();
    for start in order {
        let mut one = Vec::new();
        let mut now = start;
        while let Some(to) = next.remove(&now) {
            one.push(place(now));
            now = to;
        }
        if one.len() > 2 {
            out.push(one);
        }
    }
    out
}

fn area(line: &[Spot]) -> f64 {
    let n = line.len();
    (0..n).map(|k| (line[k], line[(k + 1) % n])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>() / 2.
}

/// A closed line with the steps of the picture's points out of it.
fn evened(mut line: Vec<Spot>) -> Vec<Spot> {
    let n = line.len();
    if n < 12 {
        return line;
    }
    for _ in 0..2 {
        let was = line.clone();
        for k in 0..n {
            line[k] = [0, 1].map(|i| (was[(k + n - 1) % n][i] + 2. * was[k][i] + was[(k + 1) % n][i]) / 4.);
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many times the outlines go round a point.
    fn wound(ink: &[Vec<Spot>], [x, y]: Spot) -> i32 {
        ink.iter()
            .map(|l| {
                (0..l.len())
                    .map(|k| (l[k], l[(k + 1) % l.len()]))
                    .map(|(a, b)| {
                        let side = (b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1]);
                        if a[1] <= y && b[1] > y && side > 0. { 1 } else if a[1] > y && b[1] <= y && side < 0. { -1 } else { 0 }
                    })
                    .sum::<i32>()
            })
            .sum()
    }

    fn loops(pace: f64) -> Vec<Dot> {
        // A loop that crosses itself, a turn on a point, and a straight run.
        let mut at: Vec<Spot> = (0..60).map(|n| n as f64 / 60. * 7.).map(|t| [60. + 40. * t.cos() + t * 6., 60. + 30. * t.sin()]).collect();
        for (x, y) in [(4., -3.), (0.5, 3.)] {
            let from = at[at.len() - 1];
            at.extend((1..20).map(|n| [from[0] + n as f64 * x, from[1] + n as f64 * y]));
        }
        let mut when = 0.;
        let mut last = at[0];
        at.into_iter()
            .map(|p| {
                when += far(last, p) / pace;
                last = p;
                Dot { at: p, when }
            })
            .collect()
    }

    #[test]
    fn a_pen_leaves_ink_where_it_went() {
        for pace in [80., 1200.] {
            let dots = loops(pace);
            let ink = vec![stroke(&dots, true)];
            let off: Vec<Spot> = dots[2..dots.len() - 6].iter().map(|d| d.at).filter(|at| wound(&ink, *at) == 0).collect();
            assert!(off.is_empty(), "{pace} {off:?}");
            assert_eq!(wound(&ink, [58., 60.]), 0);
            assert!(ink[0].len() < 900, "{}", ink[0].len());
        }
        let wide = |pace| area(&stroke(&loops(pace), true)).abs();
        // In a hurry it is thinner.
        assert!(wide(1200.) < wide(80.) * 0.7, "{} {}", wide(1200.), wide(80.));
        assert!(stroke(&[], true).is_empty() && stroke(&[Dot { at: [3., 3.], when: 0. }; 2], true).len() > 8);
    }

    /// A hand's writing put down as a picture to look at: `FILE_CORE_INK_TO=<file.svg> cargo test -p file-core as_ink_looks -- --ignored`.
    #[test]
    #[ignore]
    fn as_ink_looks() {
        let Some(to) = std::env::var_os("FILE_CORE_INK_TO") else { return };
        // Letters joined, by a pen quick on the long ways and slow in the turns, its places whole points as a pointer's are.
        let hand = |scale: f64, back: f64| -> Vec<Dot> {
            let mut when = 0.;
            (0..260)
                .map(|n| n as f64 / 260.)
                .map(|t| {
                    let a = t * 34.;
                    let tall = (22. + 26. * (t * 9.).sin().max(0.) + if t < 0.12 { 34. } else { 0. }) * scale;
                    when += 0.008;
                    Dot { at: [(20. + t * 330. * scale + (a * 0.98).cos() * 13. - back).round(), (90. - tall * a.sin() * (1. - t * 0.45) + t * 12.).round()], when }
                })
                .collect()
        };
        let under: Vec<Dot> = (0..18).map(|n| Dot { at: [60. + n as f64 * 15., 142. - (n as f64 / 17. * 3.).sin() * 9.], when: n as f64 * 0.008 }).collect();
        let all = [hand(1., 0.), under, vec![Dot { at: [262., 40.], when: 0. }]];
        let of = |line: &Vec<Spot>| {
            let at = |p: &Spot| format!("{:.2} {:.2}", p[0], p[1]);
            format!("M{}{}Z", at(&line[0]), crate::pdf_marks::closed_curves(line).iter().map(|c| format!("C{} {} {}", at(&c[0]), at(&c[1]), at(&c[2]))).collect::<String>())
        };
        let ink = drawn(&all);
        println!("{} points", ink.iter().map(Vec::len).sum::<usize>());
        std::fs::write(to, format!("<svg xmlns='http://www.w3.org/2000/svg' width='1600' height='760' viewBox='0 0 400 190'><rect width='400' height='190' fill='#fff'/><path fill-rule='nonzero' d='{}'/></svg>", ink.iter().map(of).collect::<String>())).unwrap();
    }

    #[test]
    fn a_signature_is_kept_for_its_person_alone() {
        // The one test here that asks for the folder, so no other sees it change.
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("ALKALINE_YOU", home.path());
        assert!(all().is_empty());
        let one = keep(&Signature::of(drawn(&[loops(300.)])).unwrap()).unwrap();
        assert!(!one.id.is_empty());
        let kept = all();
        assert!(kept.len() == 1 && kept[0].id == one.id && (kept[0].wide - one.wide).abs() < 0.02);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&folder()), mode(&folder().join(format!("{}.json", one.id)))), (0o700, 0o600));
        }
        remove(&one.id).unwrap();
        assert!(all().is_empty() && std::fs::read_dir(folder()).unwrap().next().is_none());
        assert_eq!(keep(&one).unwrap().id, one.id);
        assert_eq!(all().len(), 1);
        remove("../you").unwrap();
        std::fs::write(folder().join("9.json"), "{\"ink\":[[1,2,\"x\"]]}").unwrap();
        assert_eq!(all().len(), 1);
        std::env::remove_var("ALKALINE_YOU");
    }

    #[test]
    fn ink_is_lifted_from_paper_in_uneven_light() {
        let ink = drawn(&[loops(300.)]);
        // Blue ink on a warm sheet, a shadow over half of it, specks, and a dark table at its foot.
        let picture = image::RgbImage::from_fn(520, 420, |x, y| {
            let light = 1. - 0.45 * (x as f64 / 520.) - if y > 200 { 0.12 } else { 0. };
            let on = wound(&ink, [x as f64 / 2.2 - 12., y as f64 / 2.2 - 12.]) != 0;
            let c = if y > 396 { [40., 30., 25.] } else if on { [40., 60., 150.] } else if x % 97 == 3 && y % 83 == 5 { [90.; 3] } else { [240., 232., 214.] };
            image::Rgb(c.map(|v: f64| (v * light) as u8))
        });
        let got = Signature::of(lifted(&image::DynamicImage::ImageRgb8(picture)).unwrap()).unwrap();
        let want = Signature::of(ink).unwrap();
        assert!((got.wide / got.tall - want.wide / want.tall).abs() < 0.06, "{} {} {} {}", got.wide, got.tall, want.wide, want.tall);
        let k = want.wide / got.wide;
        let ink: Vec<Vec<Spot>> = got.ink.iter().map(|l| l.iter().map(|p| [p[0] * k, p[1] * k]).collect()).collect();
        let (mut same, mut all) = (0, 0);
        for y in 0..want.tall as i32 {
            for x in 0..want.wide as i32 {
                let p = [x as f64 + 0.5, y as f64 + 0.5];
                all += 1;
                same += i32::from((wound(&ink, p) != 0) == (wound(&want.ink, p) != 0));
            }
        }
        assert!(same * 100 > all * 97, "{same} of {all}");
        let bare = image::RgbImage::from_fn(300, 200, |x, _| image::Rgb([220 - (x / 5) as u8; 3]));
        assert!(lifted(&image::DynamicImage::ImageRgb8(bare)).is_none());
    }
}
