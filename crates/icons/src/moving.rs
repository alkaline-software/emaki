//! The icons that move: a button's as the pointer comes to it, a switch's as
//! it is turned. Kubai's own motions, taken a sixtieth of a second apart by
//! `draw/motion.mjs` into `assets/icons/motion/`: an icon with blanks, and a
//! line a frame of what goes in them. A frame is an icon like any other to
//! what draws it, at `icons/motion/<name>/<frame>.svg`. What starts one is
//! the product's (`widgets::lively` and `widgets::turned` in the template).

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Duration;

use gpui::SharedString;

const DIR: &str = "icons/motion/";
/// How long a frame shows.
const STEP: Duration = Duration::from_nanos(1_000_000_000 / 60);

struct Motion {
    icon: String,
    frames: Vec<Vec<String>>,
}

static MOTIONS: LazyLock<HashMap<String, Motion>> = LazyLock::new(|| {
    let read = |path: std::borrow::Cow<'static, str>| {
        let name = path.strip_prefix(DIR)?.strip_suffix(".txt")?.to_string();
        let file = crate::Window::get(&path)?;
        let mut lines = std::str::from_utf8(&file.data).ok()?.lines();
        let icon = lines.next()?.to_string();
        Some((name, Motion { icon, frames: lines.map(|l| l.split('\t').map(str::to_string).collect()).collect() }))
    };
    crate::Window::iter().filter_map(read).collect()
});

/// What a frame's asset path holds.
pub fn load(path: &str) -> Option<Vec<u8>> {
    let (name, frame) = path.strip_prefix(DIR)?.strip_suffix(".svg")?.split_once('/')?;
    let motion = MOTIONS.get(name)?;
    let mut icon = motion.icon.clone();
    for (i, value) in motion.frames.get(frame.parse::<usize>().ok()?)?.iter().enumerate() {
        icon = icon.replace(&format!("{{{i}}}"), value);
    }
    Some(icon.into_bytes())
}

/// The name an icon's motion has, by the icon's asset path.
fn name(icon: &str) -> Option<String> {
    let name = icon.strip_prefix("icons/")?.strip_suffix(".svg")?.replace('/', "-");
    MOTIONS.contains_key(&name).then_some(name)
}

/// How long an icon moves, if it does.
pub fn length(icon: &str) -> Option<Duration> {
    Some(STEP * MOTIONS.get(&name(icon)?)?.frames.len() as u32)
}

/// The icon as it stands this long after it set off; at rest past the end.
pub fn at(icon: &'static str, since: Duration) -> SharedString {
    let frame = (since.as_nanos() / STEP.as_nanos()) as usize;
    match name(icon).filter(|n| frame < MOTIONS[n].frames.len()) {
        Some(name) => format!("{DIR}{name}/{frame}.svg").into(),
        None => icon.into(),
    }
}

/// The icon a switch wears while it is on: filled, where there is such a one.
pub fn worn(icon: &'static str, on: bool) -> &'static str {
    static FILLED: LazyLock<HashMap<String, &'static str>> = LazyLock::new(|| crate::Window::iter().filter_map(|p| Some((format!("icons/{}", p.strip_prefix("icons/on/")?), &*Box::leak(p.to_string().into_boxed_str())))).collect());
    if on { FILLED.get(icon).copied().unwrap_or(icon) } else { icon }
}

/// The icons a product's sources give a control that moves its icon, and that
/// have nothing to play there: `buttons` are the functions whose icon moves
/// under the pointer, `switches` the ones whose icon is filled in and moves as
/// it is chosen. One of a row that stands still beside others that move reads
/// as broken, so a test in the product holds this to be empty. A call given its
/// icon by name is read from where the name was bound; one that maps a table is
/// for a test beside the table (`plays`, `turns`).
pub fn unmoved(src: impl Into<std::path::PathBuf>, buttons: &[&str], switches: &[&str]) -> Vec<String> {
    let mut found = std::collections::BTreeSet::new();
    crate::sources(src.into(), &mut |text| {
        for (names, moves) in [(buttons, plays as fn(&str) -> bool), (switches, turns)] {
            for name in names {
                for (at, _) in text.match_indices(&format!("{name}(")) {
                    let before = &text[..at];
                    if before.ends_with("fn ") || before.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let call = call(&text[at + name.len()..]);
                    let mut icons = named(call);
                    if icons.is_empty() {
                        // `let (icon, words) = match …`, in the function this is in.
                        let within = &before[before.rfind("fn ").unwrap_or(0)..];
                        let bound = within.match_indices("let ").filter(|(i, _)| within[*i..].split('=').next().is_some_and(|l| l.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == "icon"))).last();
                        icons = bound.map_or_else(Vec::new, |(i, _)| named(within[i..].split(";\n").next().unwrap_or_default()));
                    }
                    found.extend(icons.into_iter().filter(|icon| !moves(icon)));
                }
            }
        }
    });
    found.into_iter().collect()
}

/// Whether an icon has a motion to play.
pub fn plays(icon: &str) -> bool {
    name(icon).is_some()
}

/// Whether an icon is filled in while it is on, so that it is seen to be, and
/// moves both ways. One of lines alone (a list) is the same filled in.
pub fn turns(icon: &str) -> bool {
    let on = icon.replacen("icons/", "icons/on/", 1);
    plays(icon) && plays(&on) && crate::load(&on) != crate::load(icon)
}

/// What stands between a call's parentheses, the words in it passed over.
fn call(text: &str) -> &str {
    let (mut deep, mut words, mut escaped) = (0, false, false);
    for (i, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => words = !words,
            '(' if !words => deep += 1,
            ')' if !words => deep -= 1,
            _ => {}
        }
        if deep == 0 {
            return &text[..i];
        }
    }
    text
}

fn named(text: &str) -> Vec<String> {
    text.split('"').filter(|w| w.starts_with("icons/") && w.ends_with(".svg") && !w.contains('{')).map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_stands_still_among_the_moving_is_said() {
        let dir = std::env::temp_dir().join(format!("icons-unmoved-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.rs"), "fn pill(icon: &str) {}\nfn a() { pill(\"icons/settings.svg\", t(\"A (b\")); pill(\"icons/bold.svg\"); tool(\"icons/italic.svg\"); }\nfn b() { let (icon, words) = if x { (\"icons/underline.svg\", 1) } else { (\"icons/trash.svg\", 2) };\n pill(id, icon, words); }\nfn c() { ways(vec![(\"icons/moon.svg\", 1), (\"icons/trash.svg\", 2)]) }").unwrap();
        assert_eq!(unmoved(&dir, &["pill"], &["ways"]), ["icons/bold.svg", "icons/trash.svg", "icons/underline.svg"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// One drawn here says how it moves, whether or not it stands where icons
    /// move today: a row or a button that takes it later finds it ready.
    #[test]
    fn every_drawn_icon_says_how_it_moves() {
        let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for table in ["draw/own.tsv", "../file-view/draw/own.tsv"] {
            let Ok(rows) = std::fs::read_to_string(here.join(table)) else { continue };
            let still: Vec<&str> = rows.lines().skip(1).filter(|r| r.split('\t').nth(4).is_none_or(str::is_empty)).filter_map(|r| r.split('\t').next()).collect();
            assert!(still.is_empty(), "{table}: {still:?}");
        }
    }

    /// Every frame of every motion fills all its blanks, is drawn by what
    /// draws the window's icons, and ends at the icon at rest.
    #[test]
    fn every_frame_is_an_icon() {
        assert!(MOTIONS.len() > 30);
        for (name, motion) in MOTIONS.iter() {
            for i in 0..motion.frames.len() {
                let drawn = String::from_utf8(load(&format!("{DIR}{name}/{i}.svg")).unwrap()).unwrap();
                assert!(!drawn.contains(['{', '}']) && !drawn.contains("var("), "{name}/{i}: {drawn}");
            }
            assert!(load(&format!("{DIR}{name}/{}.svg", motion.frames.len())).is_none());
        }
        assert_eq!(at("icons/settings.svg", Duration::from_secs(5)), "icons/settings.svg");
        assert_eq!(at("icons/settings.svg", Duration::ZERO), "icons/motion/settings/0.svg");
        assert_eq!(at("icons/bold.svg", Duration::ZERO), "icons/bold.svg");
        assert_eq!((worn("icons/moon.svg", true), worn("icons/moon.svg", false), worn("icons/bold.svg", true)), ("icons/on/moon.svg", "icons/moon.svg", "icons/bold.svg"));
        assert!(length("icons/on/moon.svg").is_some());
    }
}
