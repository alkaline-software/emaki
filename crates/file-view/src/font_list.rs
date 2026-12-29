//! The faces this computer has, as a list to choose one from has them: a family
//! once, by the name its letters are read in (仓耳今楷02), with its weights beside
//! it, found by any of its names in any language, by how a Chinese one sounds
//! (`cangerjinkai`, `cejk`), and with a weight after it (`仓耳 W04`).
//!
//! A choice is answered with the English name Word writes for that face: a
//! weight is a family of its own there (`TsangerJinKai02 W04`), so the file
//! says the same in Office, and bold and italic are the letters' own.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use file_browser::names::Finds;
use gpui::{App, SharedString};
use wordcraft_fonts::{InstalledFace, LocalName};

use crate::i18n::t;
use crate::office_ui::{Row, Stand};

/// One face of a family.
#[derive(Clone, Debug)]
pub struct Face {
    /// The family a file says for it.
    pub name: String,
    pub style: String,
    /// The style as the person reads it: 常规体, where the family is by a name of its own letters too.
    shown: String,
    pub bold: bool,
    pub italic: bool,
    weight: f32,
    finds: Arc<Finds>,
}

#[derive(Clone, Debug)]
pub struct Family {
    pub name: String,
    pub shown: String,
    pub faces: Vec<Face>,
    /// Office's own, with letters of one width.
    fixed: bool,
    finds: Arc<Finds>,
}

impl Family {
    /// The family a file is to say where the family itself is chosen. Word finds none by a name that no face of it has for its own (TsangerJinKai02, whose faces are TsangerJinKai02 W01 to W05), so there it is its plainest one, the middle of those of the plain weight.
    fn plain(&self) -> &str {
        if self.faces.iter().any(|f| f.name.eq_ignore_ascii_case(&self.name)) {
            return &self.name;
        }
        let far = |f: &Face| (f.weight - 400.).abs() + if f.italic { 1000. } else { 0. };
        let least = self.faces.iter().map(far).fold(f32::MAX, f32::min);
        let plain: Vec<&Face> = self.faces.iter().filter(|f| far(f) == least).collect();
        plain.get(plain.len().saturating_sub(1) / 2).map_or(&self.name, |f| &f.name)
    }
}

/// The languages a person reads whose faces have names in letters of their own, the first first: those the system is set to, as in Office, and then the window's.
fn reads() -> Vec<&'static str> {
    let said = crate::sys::languages().into_iter().chain([crate::i18n::lang().to_string()]);
    let mut out: Vec<&'static str> = Vec::new();
    for kind in said.filter_map(|tag| kind_of(&tag)) {
        // Who reads Chinese in one hand reads it in the other.
        let both: &[&'static str] = match kind {
            "hans" => &["hans", "hant"],
            "hant" => &["hant", "hans"],
            _ => &[kind],
        };
        both.iter().for_each(|k| if !out.contains(k) { out.push(k) });
    }
    out
}

/// Which of those a language is, by its tag.
fn kind_of(tag: &str) -> Option<&'static str> {
    let tag = tag.to_ascii_lowercase();
    let any = |of: &[&str]| tag.split(['-', '_']).any(|part| of.contains(&part));
    match tag.split(['-', '_']).next()? {
        "zh" | "yue" if any(&["hant", "tw", "hk", "mo"]) => Some("hant"),
        "zh" | "yue" => Some("hans"),
        "ja" => Some("ja"),
        "ko" => Some("ko"),
        _ => None,
    }
}

/// The name in letters of its own a family is shown by, where the person reads them: 仓耳今楷02 for one, TsangerJinKai02 for another.
fn native<'a>(local: impl Iterator<Item = &'a LocalName>, reads: &[&str]) -> Option<&'a str> {
    let named = local.filter(|l| !l.name.is_ascii()).filter_map(|l| Some((reads.iter().position(|r| Some(*r) == kind_of(&l.lang))?, l)));
    named.min_by_key(|(at, _)| *at).map(|(_, l)| l.name.as_str())
}

/// The families of this machine, those Office keeps for itself, and those of Office's a face here stands in for.
pub struct Faces {
    pub families: Vec<Family>,
    /// Every name of each, in small letters: the family's place, and the face's where the name is one weight's.
    names: HashMap<String, (usize, Option<usize>)>,
}

impl Faces {
    fn of(installed: Vec<InstalledFace>, reads: &[&str]) -> Self {
        let mut by: BTreeMap<String, Vec<InstalledFace>> = BTreeMap::new();
        for face in installed {
            let all = by.entry(face.family.to_lowercase()).or_default();
            if !all.iter().any(|f| f.style.eq_ignore_ascii_case(&face.style)) {
                all.push(face);
            }
        }
        let mut families: Vec<Family> = by.into_values().map(|mut all| {
            all.sort_by(|a, b| a.italic.cmp(&b.italic).then(a.weight.total_cmp(&b.weight)).then_with(|| a.style.cmp(&b.style)));
            let name = all[0].family.clone();
            let of = |english: &str| -> Vec<LocalName> { all.iter().flat_map(|f| f.local.iter()).filter(|l| l.english.eq_ignore_ascii_case(english)).cloned().collect() };
            let local = of(&name);
            let shown = native(local.iter(), reads).unwrap_or(&name).to_string();
            let faces = all.iter().map(|f| {
                let theirs = of(&f.legacy);
                let style = if shown == name { &f.style } else { native(f.styles.iter(), reads).unwrap_or(&f.style) };
                let words: Vec<String> = [&name, &shown].iter().flat_map(|n| [&f.style, style].map(|s| format!("{n} {s}"))).chain([f.legacy.clone()]).chain(theirs.iter().map(|l| l.name.clone())).collect();
                Face { name: f.legacy.clone(), style: f.style.clone(), shown: style.to_string(), bold: f.weight == 700. && style_says(&f.style, "bold"), italic: f.italic, weight: f.weight, finds: Arc::new(Finds::of(words.iter().map(String::as_str))) }
            }).collect();
            let finds = Arc::new(Finds::of([name.as_str(), &shown].into_iter().chain(local.iter().map(|l| l.name.as_str()))));
            Family { name, shown, faces, fixed: all.iter().any(|f| f.fixed), finds }
        }).collect();
        // Those in letters of the person's own first, by how they sound, as Word has them.
        families.sort_by_cached_key(|f| {
            let own = f.shown.chars().next().is_some_and(|c| !c.is_ascii());
            let sound = if own { file_browser::names::transformed(&f.shown, "Any-Latin; Latin-ASCII").map(|s| s.to_lowercase()) } else { None };
            (!own, sound.unwrap_or_else(|| f.shown.to_lowercase()), f.shown.clone())
        });
        let mut names = HashMap::new();
        for (at, family) in families.iter().enumerate() {
            for (n, face) in family.faces.iter().enumerate() {
                names.entry(face.name.to_lowercase()).or_insert((at, Some(n)));
            }
        }
        // A family's own name is the family, though a face of it says the same.
        for (at, family) in families.iter().enumerate() {
            names.insert(family.name.to_lowercase(), (at, None));
        }
        Faces { families, names }
    }

    /// Other languages' names of a family and of its faces lead to them.
    fn with_local(mut self, local: Vec<LocalName>) -> Self {
        for l in local {
            if let Some(at) = self.names.get(&l.english.to_lowercase()).copied() {
                self.names.entry(l.name.to_lowercase()).or_insert(at);
            }
        }
        self
    }

    fn find(&self, name: &str) -> Option<(&Family, Option<&Face>)> {
        let (at, face) = self.names.get(&name.trim().to_lowercase())?;
        let family = &self.families[*at];
        Some((family, face.map(|n| &family.faces[n])))
    }
}

fn style_says(style: &str, word: &str) -> bool {
    style.split(|c: char| !c.is_alphanumeric()).any(|w| w.eq_ignore_ascii_case(word))
}

type Key = (u32, usize, &'static str);
static LISTED: Mutex<Option<(Key, Arc<Faces>)>> = Mutex::new(None);

/// The families there are, listed again once a face came or went.
pub fn faces() -> Arc<Faces> {
    let key = (wordcraft_fonts::FontDb::global().scans(), crate::office_faces::arrivals(), crate::i18n::lang());
    let mut listed = LISTED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, faces)) = listed.as_ref().filter(|(of, _)| *of == key) {
        return faces.clone();
    }
    let installed = crate::office_faces::listed();
    let local = installed.iter().flat_map(|f| f.local.iter().cloned()).collect();
    let mut faces = Faces::of(installed, &reads()).with_local(local);
    // Of the system's own its collections say which are in them.
    let systems: HashSet<String> = wordcraft_fonts::FontDb::global().installed().into_iter().map(|f| f.family.to_lowercase()).collect();
    faces.families.iter_mut().for_each(|f| f.fixed &= !systems.contains(&f.name.to_lowercase()));
    let faces = Arc::new(faces);
    *listed = Some((key, faces.clone()));
    faces
}

/// Lists them off the main thread, before anyone asks.
pub fn warm(cx: &App) {
    cx.background_executor().spawn(async { drop(faces()) }).detach();
}

/// What a face named in a file is called in the window.
pub fn shown(name: &str) -> SharedString {
    let Some(faces) = LISTED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|l| l.1.clone()) else { return name.to_string().into() };
    match faces.find(name) {
        Some((family, None)) => family.shown.clone().into(),
        Some((family, Some(face))) if family.shown != family.name => format!("{} {}", family.shown, face.shown).into(),
        _ => name.to_string().into(),
    }
}

/// Whether a family of the system's is one that was typed for in a list of a product's own: by each of its names in any language, or by those `names` the product knows where it is not on the font folders' list.
pub fn goes_by(names: &[&str], typed: &str) -> bool {
    let listed = faces();
    let of = names.iter().find_map(|n| listed.find(n)).map(|(family, _)| family);
    of.is_some_and(|f| f.finds.found(typed).is_some() || f.faces.iter().any(|f| f.finds.found(typed).is_some())) || file_browser::names::goes_by(names, typed)
}

/// Whether a face has drawings where letters are: its name is written in the window's own, or no one could read it.
pub fn of_drawings(name: &str) -> bool {
    const NAMED: [&str; 12] = ["webdings", "wingdings", "symbol", "mt extra", "bookshelf symbol", "ms outlook", "ms reference specialty", "marlett", "zapf dingbats", "monotype sorts", "segoe mdl2", "segoe fluent icons"];
    let name = name.to_lowercase();
    // Wingdings 2 and Bookshelf Symbol 7 are of their kind.
    NAMED.iter().any(|n| name.strip_prefix(n).is_some_and(|rest| rest.is_empty() || rest.starts_with(' ')))
}

/// What a row of the list stands for: the family a file is to say, and whether its letters are bold and italic where one face was chosen.
pub fn asked(key: &str) -> (&str, Option<(bool, bool)>) {
    match key.split_once('\u{1f}') {
        Some((name, how)) => (name, Some((how.contains('b'), how.contains('i')))),
        None => (key, None),
    }
}

fn key_of(face: &Face) -> SharedString {
    format!("{}\u{1f}{}{}", face.name, if face.bold { "b" } else { "" }, if face.italic { "i" } else { "" }).into()
}

/// How many of the last chosen are kept, and shown.
const RECENT: usize = 8;

/// `key` was chosen: it is the first of the recent ones.
pub fn chose(key: &str) {
    let name = asked(key).0.to_string();
    // A theme's face by its place in the theme is the theme's.
    if name.starts_with('+') || name.is_empty() {
        return;
    }
    crate::host::on(|kept| {
        kept.recent_faces.retain(|f| !f.eq_ignore_ascii_case(&name));
        kept.recent_faces.insert(0, name);
        kept.recent_faces.truncate(RECENT);
    });
}

/// A face a theme or a file has, with what it is there.
pub struct Given {
    pub key: String,
    pub name: String,
    pub what: Option<&'static str>,
}

impl Given {
    pub fn theme(name: impl Into<String>, what: &'static str) -> Self {
        let name = name.into();
        Given { key: name.clone(), name, what: Some(what) }
    }
}

/// A list of faces: the machine's collections, each a card of its families, those of the document's theme, those of the file, the last chosen, and all. `now` is the one in use, by the name its file says, and whether it is bold and italic.
pub fn list(now: Option<&str>, look: (bool, bool), theme: Vec<Given>, used: Vec<String>) -> (crate::office_ui::List, crate::office_ui::Sets) {
    let faces = faces();
    let mut rows: Vec<Row> = Vec::new();
    let row = |name: &str, key: &str, stand: Stand| match faces.find(name) {
        Some((family, None)) => family_row(family, key, stand),
        _ => Row { key: key.to_string().into(), words: shown(name), face: Some(name.to_string().into()), stand, ..Default::default() },
    };
    let head = |words: &str| Row { words: words.to_string().into(), stand: Stand::Head, ..Default::default() };
    let mut seen = HashSet::new();
    let part = |rows: &mut Vec<Row>, words: &str, of: Vec<Row>| {
        if !of.is_empty() {
            rows.push(head(words));
            rows.extend(of);
        }
    };
    let theme: Vec<Row> = theme.into_iter().filter(|g| !g.name.is_empty() && seen.insert(g.key.to_lowercase())).map(|g| Row { aside: g.what.map(|w| t(w).into()), ..row(&g.name, &g.key, Stand::Aside) }).collect();
    part(&mut rows, t("Theme Fonts"), theme);
    let used = used.into_iter().filter(|n| !n.is_empty() && seen.insert(n.to_lowercase())).map(|n| row(&n, &n, Stand::Aside)).collect();
    part(&mut rows, t("In This File"), used);
    // The one in use is among them though it was not chosen here: a face that is not on this machine is in no other part.
    let absent = now.filter(|n| faces.find(n).is_none() && !seen.contains(&n.to_lowercase())).map(str::to_string);
    let mut once = HashSet::new();
    let recent = absent.into_iter().chain(crate::host::kept().recent_faces).filter(|n| once.insert(n.to_lowercase())).take(RECENT).map(|n| row(&n, &n, Stand::Aside)).collect();
    part(&mut rows, t("Recently Used Fonts"), recent);
    rows.push(head(t("All Fonts")));
    for family in &faces.families {
        rows.push(Row { finds: Some(family.finds.clone()), ..row(&family.name, family.plain(), Stand::Choice) });
        if family.faces.len() > 1 {
            // One face is come to by typing its weight.
            rows.extend(family.faces.iter().map(|f| Row { key: key_of(f), words: format!("{} {}", family.shown, f.shown).into(), face: Some(f.name.clone().into()), look: (f.bold, f.italic), stand: Stand::Found, finds: Some(f.finds.clone()), ..Default::default() }));
        }
    }
    let known = now.and_then(|n| faces.find(n));
    let chosen = now.map(|n| known.map_or(n.to_string(), |(family, face)| face.map_or_else(|| family.plain().to_string(), |f| f.name.clone())).into());
    // Which face it is: the one of that name that is as bold and as slanted.
    let face = known.and_then(|(family, face)| {
        let name = face.map_or(family.plain(), |f| &f.name);
        family.faces.iter().find(|f| f.name.eq_ignore_ascii_case(name) && (f.bold, f.italic) == look).map(key_of)
    });
    (crate::office_ui::List { rows, chosen, width: 280., entry: crate::office_ui::Entry::Filter }, crate::office_ui::Sets { face, sets: sets(&faces) })
}

/// A family as a row, with its faces in the card beside it.
fn family_row(family: &Family, key: &str, stand: Stand) -> Row {
    let faces = || Rc::new(family.faces.iter().map(|f| Row { key: key_of(f), words: f.shown.clone().into(), face: Some(f.name.clone().into()), look: (f.bold, f.italic), ..Default::default() }).collect());
    Row { key: key.to_string().into(), words: family.shown.clone().into(), face: Some(family.plain().to_string().into()), stand, more: (family.faces.len() > 1).then(faces), ..Default::default() }
}

/// The machine's collections as Font Book has them now, each with its families here, in the list's order. One of every face with letters of one width has Office's own such faces too, as in Office: the system knows nothing of those.
fn sets(faces: &Faces) -> Vec<(SharedString, Rc<Vec<Row>>)> {
    let of = |set: crate::sys::FontSet| {
        let named: HashSet<&str> = set.families.iter().filter_map(|f| faces.find(f)).map(|(family, _)| family.name.as_str()).collect();
        let rows: Vec<Row> = faces.families.iter().filter(|f| named.contains(f.name.as_str()) || (set.fixed && f.fixed)).map(|f| family_row(f, f.plain(), Stand::Choice)).collect();
        (SharedString::from(set.name), Rc::new(rows))
    };
    crate::sys::font_sets().into_iter().map(of).filter(|(_, rows)| !rows.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(family: &str, style: &str, legacy: &str, local: &[(&str, &str, &str)]) -> InstalledFace {
        let weight = if style.contains("Bold") { 700. } else { 400. };
        InstalledFace { family: family.into(), style: style.into(), legacy: legacy.into(), local: local.iter().map(|(lang, name, english)| LocalName { lang: (*lang).into(), name: (*name).into(), english: (*english).into() }).collect(), styles: Vec::new(), fixed: false, weight, italic: style.contains("Italic") }
    }

    fn some() -> Faces {
        let mut all: Vec<InstalledFace> = (1..=5).map(|n| face("TsangerJinKai02", &format!("W0{n}"), &format!("TsangerJinKai02 W0{n}"), &[("zh-cn", "仓耳今楷02", "TsangerJinKai02"), ("zh-cn", &format!("仓耳今楷02 W0{n}"), &format!("TsangerJinKai02 W0{n}"))])).collect();
        all.extend(["Regular", "Bold", "Italic", "Bold Italic"].map(|s| face("Georgia", s, "Georgia", &[])));
        all.push(face("MS Gothic", "Regular", "MS Gothic", &[("ja-jp", "ＭＳ ゴシック", "MS Gothic")]));
        let local = all.iter().flat_map(|f| f.local.iter().cloned()).collect();
        Faces::of(all, &["hans", "hant"]).with_local(local)
    }

    #[test]
    fn a_family_is_there_once_with_its_weights() {
        let faces = some();
        assert_eq!(faces.families.iter().map(|f| (f.shown.as_str(), f.faces.len())).collect::<Vec<_>>(), [("仓耳今楷02", 5), ("Georgia", 4), ("MS Gothic", 1)]);
        for (name, family, style) in [("仓耳今楷02", "TsangerJinKai02", None), ("tsangerjinkai02 w04", "TsangerJinKai02", Some("W04")), ("仓耳今楷02 W05", "TsangerJinKai02", Some("W05")), ("Georgia", "Georgia", None)] {
            let (f, face) = faces.find(name).unwrap();
            assert_eq!((f.name.as_str(), face.map(|f| f.style.as_str())), (family, style), "{name}");
        }
        let bold = &faces.families[1].faces.iter().find(|f| f.style == "Bold Italic").unwrap();
        assert_eq!(asked(&key_of(bold)), ("Georgia", Some((true, true))));
        assert_eq!(asked("Georgia"), ("Georgia", None));
        // What is written where the family itself is chosen is a name Word finds.
        assert_eq!(faces.families.iter().map(|f| f.plain()).collect::<Vec<_>>(), ["TsangerJinKai02 W03", "Georgia", "MS Gothic"]);
    }

    /// A family by its name in the letters the person reads has its faces by theirs, where the font has them.
    #[test]
    fn a_style_is_read_as_its_family_is() {
        let of = |reads: &[&str]| {
            let mut songti = face("Songti SC", "Regular", "Songti SC", &[("zh-hans", "宋体-简", "Songti SC")]);
            songti.styles = vec![LocalName { lang: "zh-hans".into(), name: "常规体".into(), english: "Regular".into() }];
            let faces = Faces::of(vec![songti], reads);
            (faces.families[0].shown.clone(), faces.families[0].faces[0].shown.clone(), faces.families[0].faces[0].style.clone())
        };
        assert_eq!(of(&["hans", "hant"]), ("宋体-简".into(), "常规体".into(), "Regular".into()));
        assert_eq!(of(&["ja"]), ("Songti SC".into(), "Regular".into(), "Regular".into()));
    }

    /// Each collection of the machine's has every one of its families that is here, in the list's order.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_collection_is_the_machines() {
        let faces = faces();
        let listed = sets(&faces);
        for set in crate::sys::font_sets() {
            let here: Vec<&str> = set.families.iter().filter_map(|f| faces.find(f)).map(|(f, _)| f.plain()).collect();
            let rows = listed.iter().find(|(name, _)| *name == set.name).map(|(_, rows)| rows.clone()).unwrap_or_default();
            assert!(here.iter().all(|f| rows.iter().any(|r| r.key == *f)), "{}", set.name);
            eprintln!("{}: {:?}", set.name, rows.iter().map(|r| r.words.as_ref()).collect::<Vec<_>>());
        }
        eprintln!("{:?}", faces.families.iter().map(|f| f.shown.as_str()).collect::<Vec<_>>());
    }

    #[test]
    fn a_face_of_drawings_is_known() {
        for name in ["Webdings", "Wingdings 3", "Symbol", "Bookshelf Symbol 7", "Segoe MDL2 Assets"] {
            assert!(of_drawings(name), "{name}");
        }
        for name in ["Symbola", "Georgia", "Segoe UI Symbol"] {
            assert!(!of_drawings(name), "{name}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_family_is_found_by_each_of_its_names() {
        let faces = some();
        let found = |typed: &str| faces.families.iter().filter(|f| f.finds.found(typed).is_some()).map(|f| f.name.as_str()).collect::<Vec<_>>();
        for typed in ["仓耳", "仓耳今楷", "今楷 02", "倉耳今楷", "TsangerJinKai", "tsanger jin", "jinkai02", "cangerjinkai", "cang er", "cejk"] {
            assert_eq!(found(typed), ["TsangerJinKai02"], "{typed}");
        }
        for typed in ["MS ゴ", "ｍｓゴシック", "msgothic", "ms gothic"] {
            assert_eq!(found(typed), ["MS Gothic"], "{typed}");
        }
        assert!(found("georgiana").is_empty());
        let weight = |typed: &str| faces.families[0].faces.iter().filter(|f| f.finds.found(typed).is_some()).map(|f| f.style.as_str()).collect::<Vec<_>>();
        for typed in ["仓耳 W04", "仓耳今楷02 w04", "tsangerjinkai02w04", "jinkai w04"] {
            assert_eq!(weight(typed), ["W04"], "{typed}");
        }
    }

    /// Every family the system lists from the font folders is in ours, on whatever machine this runs. A Mac that has not fetched PingFang lists the copy its own windows are drawn with, outside those folders and in outlines (`hvgl`) only the system draws: no page can be set in it.
    #[cfg(target_os = "macos")]
    #[test]
    fn no_family_of_the_system_is_missed() {
        let faces = faces();
        let folders = wordcraft_fonts::system_font_dirs();
        let ours = |d: &core_text::font_descriptor::CTFontDescriptor| d.font_path().is_none_or(|p| folders.iter().any(|f| p.starts_with(f)));
        let mut system: Vec<String> = core_text::font_collection::create_for_all_families().get_descriptors().unwrap().iter().filter(|d| ours(d)).filter_map(|d| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.family_name())).ok()).filter(|f| !f.starts_with('.')).collect();
        system.sort();
        system.dedup();
        let missed: Vec<&String> = system.iter().filter(|f| faces.find(f).is_none() && !crate::office_faces::stands_in(f)).collect();
        assert!(missed.len() * 50 <= system.len(), "{} of {}: {missed:?}", missed.len(), system.len());
        eprintln!("{} families, {} of the system's, not here: {missed:?}", faces.families.len(), system.len());
    }
}
