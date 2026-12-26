//! Icons a person puts in a document: Kubai's (icons.kubai.design), whose
//! license, MIT, lets them be given out in a file. All of them are carried,
//! deflated, in under two hundred kilobytes, so nothing is fetched and a
//! picture of a heart is there on a train. Each is drawn in lines, and some
//! filled in too.
//!
//! One goes in as Office's own do: an SVG over a PNG of it, for a reader
//! that draws no SVG. Its colors are in its SVG, by the theme's name where
//! they are a theme's, as Office writes and reads them.

mod card;

use std::sync::{Arc, LazyLock};

use super::{part_id, pic, picture_part, xml, Frame, Paint, Piece, Theme, SLOTS};
use crate::i18n::{phrase, t};

pub use card::{IconsCard, IconsPicked};

/// The tool of the Insert page, its icon and its name, and the page of the thing it puts in.
pub const INSERT: (&str, &str) = ("icons/smile.svg", phrase("Icons"));
pub const PAGE: (&str, &str) = ("icons/shapes.svg", phrase("Graphic"));

/// The tools of a graphic's own page. Each drops the host's palette (`parts::palette`), and `recolored` does what is chosen.
pub fn tools<V>(fill: crate::ribbon::Act<V>, line: crate::ribbon::Act<V>) -> Vec<crate::ribbon::Tool<V>> {
    use crate::ribbon::call;
    vec![call("part-icon-fill", "icons/bucket-droplet.svg", phrase("Graphics Fill"), fill), call("part-icon-line", "icons/pencil.svg", phrase("Graphics Outline"), line)]
}

/// How an icon is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub enum Look {
    #[default]
    Lines,
    Filled,
}

pub struct Icon {
    /// Its name in the set, `chart-pie`.
    pub name: &'static str,
    pub group: &'static str,
    /// What else it is looked for by.
    tags: &'static str,
    lines: &'static str,
    filled: &'static str,
}

/// The groups, in the order they are shown: the set's name, an icon of it
/// that stands for it, and the window's.
pub const GROUPS: [(&str, &str, &str); 26] = [
    ("people", "smile", phrase("People")),
    ("communication", "message-circle", phrase("Communication")),
    ("commerce", "briefcase", phrase("Business")),
    ("charts", "chart-pie", phrase("Charts")),
    ("time", "clock", phrase("Time|icons")),
    ("files", "file", phrase("Files")),
    ("education", "graduation-cap", phrase("Education")),
    ("science", "flask", phrase("Science")),
    ("health", "heart-pulse", phrase("Health")),
    ("nature", "leaf", phrase("Nature")),
    ("weather", "cloud", phrase("Weather")),
    ("home", "armchair", phrase("Home|icons")),
    ("food", "coffee", phrase("Food and Drink")),
    ("travel", "map-pin", phrase("Travel")),
    ("transport", "car-front", phrase("Vehicles")),
    ("sports", "trophy", phrase("Sports")),
    ("media", "music", phrase("Media")),
    ("devices", "laptop", phrase("Technology")),
    ("development", "bug", phrase("Development")),
    ("security", "shield", phrase("Security")),
    ("tools", "hammer", phrase("Tools")),
    ("interface", "bell", phrase("Interface")),
    ("arrows", "arrow-right", phrase("Arrows")),
    ("shapes", "shapes", phrase("Shapes")),
    ("text", "bold", phrase("Text")),
    ("layout", "columns", phrase("Layout")),
];

static ALL: LazyLock<Vec<Icon>> = LazyLock::new(|| {
    let mut text = String::new();
    let read = std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&include_bytes!("../../assets/parts/icons.tsv.gz")[..]), &mut text);
    debug_assert!(read.is_ok());
    // Kept for as long as the app runs, once somebody asks for an icon.
    let text: &'static str = text.leak();
    text.lines()
        .filter_map(|l| {
            let mut of = l.split('\t');
            Some(Icon { name: of.next()?, group: of.next()?, tags: of.next()?, lines: of.next()?, filled: of.next().unwrap_or("") })
        })
        .collect()
});

/// What the words of the icons' names are in Chinese, the simplified and the
/// traditional: Kubai names them in English alone. The other languages find
/// an icon by its English name and by its group's in their own.
static CHINESE: LazyLock<std::collections::HashMap<&str, &str>> = LazyLock::new(|| include_str!("../../assets/parts/icon-words.tsv").lines().filter_map(|l| l.split_once('\t')).collect());

/// Every icon there is, by name.
pub fn all() -> &'static [Icon] {
    &ALL
}

pub fn named(name: &str) -> Option<&'static Icon> {
    all().iter().find(|i| i.name == name)
}

/// The icons of a group, or of all with none, that answer what is typed:
/// those of the name first, then those with it in their other names. Each
/// word typed has to be answered.
pub fn found(typed: &str, group: Option<&str>) -> Vec<&'static Icon> {
    let typed = typed.trim().to_lowercase();
    let words: Vec<&str> = typed.split_whitespace().collect();
    let within = |i: &&Icon| words.is_empty() && group.is_none_or(|g| g == i.group) || !words.is_empty();
    let mut out: Vec<(usize, &Icon)> = all()
        .iter()
        .filter(within)
        .filter_map(|i| {
            let mut worst = 0;
            for word in &words {
                worst = worst.max(rank(i, word)?);
            }
            Some((worst, i))
        })
        .collect();
    out.sort_by_key(|(r, _)| *r);
    out.into_iter().map(|(_, i)| i).collect()
}

/// How well an icon answers a word, the best first.
fn rank(icon: &Icon, word: &str) -> Option<usize> {
    let mut parts = icon.name.split('-');
    if icon.name == word || parts.clone().next() == Some(word) {
        return Some(0);
    }
    if !word.is_ascii() {
        // Chinese says it in words of its own, each looked for whole and by its beginning.
        let said = icon.name.split('-').enumerate().flat_map(|(at, p)| CHINESE.get(p).copied().unwrap_or("").split(' ').map(move |w| (at, w)));
        let near = said.filter(|(_, w)| w.contains(word)).map(|(at, w)| if w != word { 2 } else { at.min(1) }).min();
        let group = GROUPS.iter().any(|g| g.0 == icon.group && t(g.2).to_lowercase().contains(word));
        return near.or(group.then_some(3));
    }
    if parts.any(|p| p.starts_with(word)) || icon.name.replace('-', " ").contains(word) {
        return Some(1);
    }
    let begins = |tag: &str| tag.split([' ', '-']).any(|w| w.starts_with(word));
    if icon.tags.split(',').any(begins) {
        return Some(2);
    }
    let group = GROUPS.iter().find(|g| g.0 == icon.group).is_some_and(|g| t(g.2).to_lowercase() == word || g.0 == word);
    group.then_some(3)
}

/// How an icon is colored: what fills it, and its lines. None leaves that as it was drawn.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Colors {
    pub fill: Option<Paint>,
    pub line: Option<Paint>,
    /// Neither: `Graphics Fill` and `Graphics Outline` each have No Fill and No Outline.
    pub no_fill: bool,
    pub no_line: bool,
}

impl Icon {
    pub fn has(&self, look: Look) -> bool {
        look == Look::Lines || !self.filled.is_empty()
    }

    /// What it shows, said in words: `Chart pie`.
    pub fn said(&self) -> String {
        let words = self.name.replace('-', " ");
        let mut letters = words.chars();
        letters.next().map(|c| c.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
    }

    /// Its SVG in black, the theme's first dark color.
    pub fn svg(&self, look: Look) -> String {
        let (body, side) = if look == Look::Filled && self.has(look) { (self.filled, 16) } else { (self.lines, 24) };
        let body = body.replace(" ~", " stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"");
        let svg = format!("<svg viewBox=\"0 0 {side} {side}\" width=\"96\" height=\"96\" xmlns=\"http://www.w3.org/2000/svg\" overflow=\"hidden\">{body}</svg>").replace("currentColor", "#000000");
        let ink = Some(Paint::slot(0));
        let as_drawn = Colors { fill: ink, line: ink, ..Default::default() };
        painted(&svg, &as_drawn, &Theme::default(), true).unwrap_or(svg)
    }

    /// The icon as it is put in a document.
    pub fn piece(&self, look: Look, colors: &Colors, theme: &Theme, frame: &Frame) -> Option<Piece> {
        let svg = recolored(&self.svg(look), colors, theme)?;
        piece_of(&svg, frame)
    }
}

/// A picture drawn in lines (an SVG) as a document has it, over a PNG of it.
pub fn piece_of(svg: &str, frame: &Frame) -> Option<Piece> {
    /// How many pixels the PNG has a point: sharp on a screen of two, and printed.
    const FINE: f32 = 4.;
    let png = Arc::new(super::draw::svg_png(svg, (frame.size.0 * FINE).clamp(96., 2048.) as u32)?);
    let blip = svg_blip(&part_id(1), &part_id(2));
    Some(Piece { xml: pic(frame, &blip, ""), parts: vec![picture_part(1, "png", png.clone()), picture_part(2, "svg", Arc::new(svg.as_bytes().to_vec()))], picture: png, size: frame.size, fallback: None })
}

/// The `a:blip` of a drawing whose PNG and SVG are the parts of these ids.
pub fn svg_blip(png: &str, svg: &str) -> String {
    format!("<a:blip r:embed=\"{png}\"><a:extLst><a:ext uri=\"{{96DAC541-7B7A-43D3-8B79-37D633B846F1}}\"><asvg:svgBlip xmlns:asvg=\"http://schemas.microsoft.com/office/drawing/2016/SVG/main\" r:embed=\"{svg}\"/></a:ext></a:extLst></a:blip>")
}

/// The id of the part a picture's SVG is in, from its XML (`p:pic`,
/// `xdr:pic`, `pic:pic`): a picture that has one is a graphic, to be
/// recolored and never cropped by its pixels.
pub fn svg_of(pic: &str) -> Option<String> {
    xml::parse(pic.as_bytes())?.root.find("svgBlip").and_then(|b| b.spaced("embed")).map(str::to_string)
}

/// An SVG with other colors in it, any program's: every shape's fill and
/// every line's, as Office's Graphics Fill and Graphics Outline do it. None
/// where it cannot be read.
pub fn recolored(svg: &str, colors: &Colors, theme: &Theme) -> Option<String> {
    if *colors == Colors::default() { Some(svg.into()) } else { painted(svg, colors, theme, false) }
}

const SHAPES: [&str; 8] = ["path", "rect", "circle", "ellipse", "polygon", "polyline", "line", "text"];

/// A color's class as Office names it, and its rule.
fn class(paint: Paint, theme: &Theme, line: bool) -> Option<(String, String)> {
    let Paint::Theme { slot, keeps, adds } = paint else { return None };
    let name = match slot {
        0 => "Text1".to_string(),
        1 => "Background1".into(),
        2 => "Text2".into(),
        3 => "Background2".into(),
        10 => "Hyperlink".into(),
        11 => "FollowedHyperlink".into(),
        s => format!("Accent{}", s - 3),
    };
    let light = if adds > 0 { format!("_lumMod{}_lumOff{}", keeps / 1000, adds / 1000) } else if keeps < 100_000 { format!("_lumMod{}", keeps / 1000) } else { String::new() };
    let (what, property) = if line { ("Stroke", "stroke") } else { ("Fill", "fill") };
    let class = format!("MsftOfcThm_{name}{light}_{what}_v2");
    let rule = format!(".{class} {{\n {property}:#{:06X}; \n}}", paint.rgb(theme));
    Some((class, rule))
}

/// `drawn` colors what is drawn alone: a line's shape stays empty. A person
/// who fills an icon of lines fills its shapes, as in Office.
fn painted(svg: &str, colors: &Colors, theme: &Theme, drawn: bool) -> Option<String> {
    let mut doc = xml::parse(svg.as_bytes())?;
    let mut rules: Vec<String> = Vec::new();
    // What its style sheet says of a class, for shapes colored by one.
    let mut sheet = String::new();
    doc.root.each(&mut |e| {
        if e.is("style") {
            e.children.iter().for_each(|c| if let xml::Node::Raw(t) = c { sheet.push_str(t) });
        }
    });
    let said_by = |classes: &str, property: &str| {
        classes.split_whitespace().rev().find_map(|c| {
            let at = sheet.find(&format!(".{c}"))?;
            let rule = sheet[at..].split_once('{')?.1.split_once('}')?.0.to_string();
            rule.split(';').find_map(|d| d.split_once(':').filter(|(n, _)| n.trim() == property).map(|(_, v)| v.trim().to_string()))
        })
    };
    // What a shape has of its own or from what it is in.
    #[allow(clippy::too_many_arguments)]
    fn go(e: &mut xml::El, over: (&str, &str), colors: &Colors, theme: &Theme, drawn: bool, said_by: &dyn Fn(&str, &str) -> Option<String>, rules: &mut Vec<String>) {
        if e.is("defs") || e.is("clipPath") || e.is("mask") || e.is("style") {
            return;
        }
        let of = |e: &xml::El, what: &str| {
            let style = e.attr("style").and_then(|s| s.split(';').find_map(|d| d.split_once(':').filter(|(n, _)| n.trim() == what).map(|(_, v)| v.trim().to_string())));
            style.or_else(|| said_by(e.attr("class").unwrap_or(""), what)).or_else(|| e.attr(what).map(str::to_string))
        };
        let fill = of(e, "fill").unwrap_or_else(|| over.0.into());
        let line = of(e, "stroke").unwrap_or_else(|| over.1.into());
        if SHAPES.contains(&xml::local(&e.name)) {
            let mut classes: Vec<String> = e.attr("class").unwrap_or("").split_whitespace().filter(|c| !c.starts_with("MsftOfc")).map(str::to_string).collect();
            let mut set = |e: &mut xml::El, what: &str, now: &str, to: Option<Paint>, off: bool, all: bool| {
                let is = if off { Some("none".to_string()) } else { to.filter(|_| all || now != "none").map(|p| format!("#{:06X}", p.rgb(theme))) };
                // A class that is gone leaves its color behind it.
                let value = is.clone().unwrap_or_else(|| now.into());
                if let Some(style) = e.attr("style").map(str::to_string) {
                    let left: Vec<&str> = style.split(';').filter(|d| d.split_once(':').is_none_or(|(n, _)| n.trim() != what)).filter(|d| !d.trim().is_empty()).collect();
                    e.attrs.retain(|(n, _)| n != "style");
                    if !left.is_empty() {
                        e.set("style", left.join(";"));
                    }
                }
                e.set(what, value.clone());
                let theirs = if is.is_some() && value != "none" { to.and_then(|p| class(p, theme, what == "stroke")) } else { None };
                if let Some((name, rule)) = theirs {
                    classes.push(name);
                    if !rules.contains(&rule) {
                        rules.push(rule);
                    }
                } else if is.is_none() {
                    // As it was, by the theme too.
                    let kept = e.attr("class").unwrap_or("").split_whitespace().find(|c| c.starts_with("MsftOfc") && c.contains(if what == "stroke" { "_Stroke_" } else { "_Fill_" })).map(str::to_string);
                    if let Some((name, value)) = kept.and_then(|k| said_by(&k, what).map(|v| (k, v))) {
                        let rule = format!(".{name} {{\n {what}:{value}; \n}}");
                        classes.push(name);
                        if !rules.contains(&rule) {
                            rules.push(rule);
                        }
                    }
                }
            };
            set(e, "fill", &fill, colors.fill, colors.no_fill, !drawn);
            set(e, "stroke", &line, colors.line, colors.no_line, !drawn);
            if classes.is_empty() {
                e.attrs.retain(|(n, _)| n != "class");
            } else {
                e.set("class", classes.join(" "));
            }
        }
        for c in e.els_mut() {
            go(c, (&fill, &line), colors, theme, drawn, said_by, rules);
        }
    }
    go(&mut doc.root, ("#000000", "none"), colors, theme, drawn, &said_by, &mut rules);
    // Office's rules anew; anybody else's as they were.
    doc.root.children.retain(|c| !matches!(c, xml::Node::El(e) if e.is("style") && e.children.iter().any(|t| matches!(t, xml::Node::Raw(t) if t.contains(".MsftOfc")))));
    if !rules.is_empty() {
        let mut style = xml::El::new("style");
        style.children.push(xml::Node::Raw(format!("\n{}\n", rules.join("\n"))));
        doc.root.children.insert(0, xml::Node::El(style));
    }
    Some(doc.text())
}

/// The colors a graphic has now, for a palette to tick: its first shape's.
pub fn colors_of(svg: &str) -> Colors {
    let mut out = Colors::default();
    let Some(doc) = xml::parse(svg.as_bytes()) else { return out };
    doc.root.each(&mut |e| {
        if SHAPES.contains(&xml::local(&e.name)) {
            out.fill = out.fill.or_else(|| paint_of(e, "fill"));
            out.line = out.line.or_else(|| paint_of(e, "stroke"));
        }
    });
    out
}

/// What a shape's fill or its line is painted with, by the class Office gave it.
fn paint_of(e: &xml::El, what: &str) -> Option<Paint> {
    let mark = if what == "stroke" { "_Stroke_" } else { "_Fill_" };
    let class = e.attr("class").unwrap_or("").split_whitespace().find(|c| c.starts_with("MsftOfcThm_") && c.contains(mark));
    if let Some(name) = class.and_then(|c| c.strip_prefix("MsftOfcThm_")) {
        let of = |what: &str| name.split('_').find_map(|p| p.strip_prefix(what)).and_then(|v| v.parse::<u32>().ok());
        let slot = match name.split('_').next().unwrap_or("") {
            "Text1" => 0,
            "Background1" => 1,
            "Text2" => 2,
            "Background2" => 3,
            "Hyperlink" => 10,
            "FollowedHyperlink" => 11,
            accent => accent.strip_prefix("Accent").and_then(|n| n.parse::<u8>().ok()).map_or(0, |n| n + 3),
        };
        debug_assert!(usize::from(slot) < SLOTS.len());
        return Some(Paint::Theme { slot, keeps: of("lumMod").map_or(100_000, |v| v * 1000), adds: of("lumOff").map_or(0, |v| v * 1000) });
    }
    u32::from_str_radix(e.attr(what)?.strip_prefix('#')?, 16).ok().map(Paint::Rgb)
}

/// An SVG whose colors are the theme's by name, in the colors those have now. None where there is nothing to change.
pub fn rethemed(svg: &str, theme: &Theme) -> Option<String> {
    if !svg.contains("MsftOfcThm_") {
        return None;
    }
    let mut doc = xml::parse(svg.as_bytes())?;
    let mut rules: Vec<(String, String)> = Vec::new();
    doc.root.each_mut(&mut |e| {
        if !SHAPES.contains(&xml::local(&e.name)) {
            return;
        }
        for (what, line) in [("fill", false), ("stroke", true)] {
            let Some(paint @ Paint::Theme { .. }) = paint_of(e, what) else { continue };
            e.set(what, format!("#{:06X}", paint.rgb(theme)));
            rules.extend(class(paint, theme, line));
        }
    });
    doc.root.each_mut(&mut |e| {
        if e.is("style") {
            for c in &mut e.children {
                let xml::Node::Raw(text) = c else { continue };
                for (name, rule) in &rules {
                    let Some(from) = text.find(&format!(".{name} ")) else { continue };
                    let Some(to) = text[from..].find('}') else { continue };
                    text.replace_range(from..from + to + 1, rule);
                }
            }
        }
    });
    let mut out = String::new();
    doc.root.write(&mut out);
    (out != svg).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::{sample, Home};

    #[test]
    fn every_icon_is_drawn_in_each_of_its_looks() {
        assert!(all().len() > 1300);
        for icon in all() {
            assert!(GROUPS.iter().any(|g| g.0 == icon.group), "{} is of no group", icon.name);
            for look in [Look::Lines, Look::Filled].into_iter().filter(|l| icon.has(*l)) {
                let svg = icon.svg(look);
                assert!(!svg.contains("currentColor") && !svg.contains('~'), "{}", icon.name);
                let shot = crate::parts::draw::svg_image(&svg, 24).unwrap_or_else(|| panic!("{} is not drawn", icon.name));
                assert!(shot.as_bytes(0).unwrap().chunks_exact(4).any(|p| p[3] > 60), "{} is blank", icon.name);
            }
        }
        assert!(GROUPS.iter().all(|g| all().iter().any(|i| i.group == g.0)));
    }

    #[test]
    fn an_icon_is_found_by_its_name_and_by_its_others() {
        assert_eq!(found("heart", None)[0].name.split('-').next(), Some("heart"));
        assert!(found("helicop", None).iter().all(|i| i.name.contains("helicopter") || i.tags.contains("helicop")));
        assert!(found("arrow left", None).iter().take(3).all(|i| i.name.contains("arrow") && i.name.contains("left")));
        assert_eq!(found("爱心", None)[0].name.split('-').next(), Some("heart"));
        assert!(found("雨傘", None).iter().any(|i| i.name == "umbrella"));
        assert!(CHINESE.keys().all(|w| all().iter().any(|i| i.name.split('-').any(|p| p == *w))), "a word no icon has");
        assert!(found("nothing of the kind", None).is_empty());
        assert!(found("", Some("weather")).iter().all(|i| i.group == "weather"));
        // What is typed is looked for everywhere, whatever group shows.
        assert!(!found("heart", Some("weather")).is_empty());
    }

    #[test]
    fn a_graphic_takes_other_colors_and_says_them() {
        let theme = Theme::default();
        let black = named("folder").unwrap().svg(Look::Lines);
        assert_eq!(colors_of(&black).line, Some(Paint::slot(0)));
        let red = recolored(&black, &Colors { line: Some(Paint::Rgb(0xC00000)), ..Default::default() }, &theme).unwrap();
        assert!(red.contains("stroke=\"#C00000\"") && !red.contains("Text1_Stroke"), "{red}");
        // The theme's own, lighter, is written by its name and read back.
        let light = Paint::Theme { slot: 5, keeps: 40_000, adds: 60_000 };
        let made = recolored(&red, &Colors { fill: Some(light), ..Default::default() }, &theme).unwrap();
        assert!(made.contains("MsftOfcThm_Accent2_lumMod40_lumOff60_Fill_v2"), "{made}");
        assert_eq!(colors_of(&made), Colors { fill: Some(light), line: Some(Paint::Rgb(0xC00000)), ..Default::default() });
        // With another change what the theme colors stays the theme's.
        let again = recolored(&made, &Colors { no_line: true, ..Default::default() }, &theme).unwrap();
        assert_eq!(colors_of(&again).fill, Some(light));
        assert!(again.contains("stroke=\"none\""));
        // It is one style sheet, however often it is done, and still drawn.
        assert_eq!(again.matches("<style>").count(), 1);
        assert!(crate::parts::draw::svg_png(&again, 48).is_some());
    }

    /// As Office itself writes an icon: classes in a style sheet, a shape that says nothing of its fill.
    #[test]
    fn an_icon_of_offices_takes_other_colors() {
        let svg = "<svg viewBox=\"0 0 96 96\" xmlns=\"http://www.w3.org/2000/svg\" id=\"Icons_Heart\" overflow=\"hidden\"><style>\n.MsftOfcThm_Accent1_Fill_v2 {\n fill:#156082; \n}\n</style><g><path d=\"M0 0H40V40H0Z\" class=\"MsftOfcThm_Accent1_Fill_v2\"/><path d=\"M50 0H90V40H50Z\"/></g></svg>";
        assert_eq!(colors_of(svg).fill, Some(Paint::slot(4)));
        let made = recolored(svg, &Colors { fill: Some(Paint::slot(9)), ..Default::default() }, &Theme::default()).unwrap();
        assert_eq!(made.matches("class=\"MsftOfcThm_Accent6_Fill_v2\"").count(), 2);
        assert!(!made.contains("Accent1"));
    }

    #[test]
    fn an_icon_is_in_every_kind_of_file_as_office_has_it() {
        let icon = named("heart").unwrap();
        let theme = Theme::default();
        for home in sample::homes() {
            let frame = Frame { home, id: 4, name: "Graphic 3".into(), alt: icon.said(), at: (72., 72.), size: (72., 72.) };
            let piece = icon.piece(Look::Lines, &Colors::default(), &theme, &frame).unwrap();
            let (bytes, part) = match home {
                Home::Slide => (sample::deck(&theme, (960., 540.), &[vec![piece.clone()]]), "ppt/slides/slide1.xml"),
                Home::Sheet => (sample::sheet(&theme, &[piece.clone()], &[(72., 72.)]), "xl/drawings/drawing1.xml"),
                Home::Page => (sample::page(&theme, &[(piece.clone(), icon.said())]), "word/document.xml"),
            };
            let files = sample::read(&bytes);
            let xml = String::from_utf8_lossy(&files[part]);
            let id = svg_of(&xml).expect("no SVG");
            let (dir, name) = part.rsplit_once('/').unwrap();
            let rels = String::from_utf8_lossy(&files[&format!("{dir}/_rels/{name}.rels")]).into_owned();
            let to = rels.split("<Relationship ").find(|r| r.contains(&format!("Id=\"{id}\""))).unwrap();
            assert!(to.contains(".svg\""), "{to}");
            assert!(roxmltree::Document::parse(&xml).is_ok(), "{xml}");
        }
        let deck = deckcraft_pptx::import(&sample::deck(&theme, (960., 540.), &[vec![icon.piece(Look::Filled, &Colors::default(), &theme, &Frame { home: Home::Slide, id: 2, name: "a".into(), alt: "Heart".into(), at: (10., 10.), size: (72., 72.) }).unwrap()]])).unwrap();
        assert_eq!((deck.slides[0].shapes[0].kind_name(), deck.slides[0].shapes[0].descr.as_str()), ("picture", "Heart"));
    }

    /// A graphic in the theme's text color follows the theme from light to dark, and one in a color of its own stays.
    #[test]
    fn a_graphic_follows_the_theme() {
        let light = Theme::default();
        let mut dark = light.clone();
        dark.colors.swap(0, 1);
        let svg = named("heart").unwrap().svg(Look::Lines);
        let of_theme = recolored(&svg, &Colors { line: Some(Paint::slot(0)), ..Default::default() }, &light).unwrap();
        let hex = |t: &Theme| format!("#{:06X}", t.colors[0]);
        let now = rethemed(&of_theme, &dark).unwrap();
        assert!(now.contains(&format!("stroke=\"{}\"", hex(&dark))) && now.contains(&format!("stroke:{}", hex(&dark))) && !now.contains(&hex(&light)), "{now}");
        assert_eq!(rethemed(&now, &light).unwrap(), rethemed(&of_theme, &light).unwrap_or(of_theme));
        let own = recolored(&svg, &Colors { line: Some(Paint::Rgb(0x123456)), ..Default::default() }, &light).unwrap();
        assert_eq!(rethemed(&own, &dark), None);
    }
}
