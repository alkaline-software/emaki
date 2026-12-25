//! A file of code, or of plain text, on paper and as a web page: its colors
//! are the light appearance's, whatever the window's, and its lines are
//! numbered where that is asked. A long line goes on under itself, standing
//! in from where it began.

use std::ops::Range;
use std::sync::Arc;

use gpui_component::highlighter::{HighlightTheme, SyntaxHighlighter};
use serde::{Deserialize, Serialize};

use super::paper::{Faces, Ink, Leaf, Letters, Paper};

/// How code is put on paper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct How {
    pub size: f32,
    pub lines: bool,
    pub color: bool,
    /// The file's name over each page.
    pub name: bool,
}

impl Default for How {
    fn default() -> Self {
        How { size: 9., lines: true, color: true, name: true }
    }
}

/// What is set: its words, their language, its name, and the light
/// appearance's inks.
pub(crate) struct Code<'a> {
    pub text: &'a str,
    pub lang: &'a str,
    pub title: &'a str,
    pub inks: &'a Arc<HighlightTheme>,
    pub mono: &'a str,
}

const INK: Ink = [0x1F, 0x1F, 0x1F];
const QUIET: Ink = [0x8A, 0x87, 0x7E];

/// A file larger than this is set in one ink: a parser takes too long over
/// it, and nobody reads that far for its colors.
const COLORED: usize = 4 << 20;
/// The most pages one file is.
const PAGES: usize = 5_000;

/// The runs of a text in inks of their own, in order.
fn inked(of: &Code, color: bool) -> Vec<(Range<usize>, Ink, bool)> {
    if !color || of.text.len() > COLORED || of.lang.is_empty() || of.lang == "text" {
        return Vec::new();
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut read = SyntaxHighlighter::new(of.lang);
        read.update(None, &ropey::Rope::from_str(of.text), None);
        read.styles(&(0..of.text.len()), &**of.inks)
            .into_iter()
            .filter_map(|(range, look)| {
                let c = gpui::Rgba::from(look.color?);
                Some((range, [c.r, c.g, c.b].map(|v| (v * 255.).round() as u8), look.font_style == Some(gpui::FontStyle::Italic)))
            })
            .filter(|(r, ..)| r.start < r.end && of.text.is_char_boundary(r.start) && of.text.is_char_boundary(r.end))
            .collect()
    }))
    .unwrap_or_default()
}

/// A line's own spaces and tabs as spaces, and where each of its letters came
/// from.
fn spread(line: &str) -> (String, Vec<usize>) {
    const TAB: usize = 4;
    let (mut out, mut from, mut at) = (String::with_capacity(line.len()), Vec::with_capacity(line.len()), 0);
    for (i, c) in line.char_indices() {
        if c == '\t' {
            let n = TAB - at % TAB;
            out.extend(std::iter::repeat_n(' ', n));
            from.extend(std::iter::repeat_n(i, n));
            at += n;
        } else {
            let c = if c.is_control() { '\u{FFFD}' } else { c };
            from.extend(std::iter::repeat_n(i, c.len_utf8()));
            out.push(c);
            at += if crate::sheet::data::width_of(c.encode_utf8(&mut [0; 4])) > 1 { 2 } else { 1 };
        }
    }
    (out, from)
}

/// Where a line of `text` is cut so none is longer than `most` letters of
/// one width, the first going on for `first`: at a space where there is one
/// near.
fn cut(text: &str, first: usize, most: usize) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let (mut start, mut wide, mut room, mut gap) = (0, 0, first.max(8), None);
    for (i, c) in text.char_indices() {
        let w = crate::sheet::data::width_of(c.encode_utf8(&mut [0; 4])).max(usize::from(!c.is_control()));
        if wide + w > room && i > start {
            let at = gap.filter(|(g, had)| *g > start && *had * 2 > room).map_or(i, |(g, _)| g);
            out.push(start..at);
            wide = text[at..i].chars().map(|c| crate::sheet::data::width_of(c.encode_utf8(&mut [0; 4])).max(1)).sum();
            (start, room, gap) = (at, most.max(8), None);
        }
        wide += w;
        if matches!(c, ' ' | ',' | ';') {
            gap = Some((i + c.len_utf8(), wide));
        }
    }
    out.push(start..text.len());
    out
}

/// The file's pages as a PDF.
pub(crate) fn pdf(of: &Code, how: &How, (w, h): (f32, f32), margin: f32, numbers: bool, go_on: &dyn Fn(usize, usize) -> bool) -> Result<Vec<u8>, String> {
    let inks = inked(of, how.color);
    let mut faces = Faces::default();
    let style = Letters::new(of.mono, how.size, false, false);
    let slant = Letters::new(of.mono, how.size, false, true);
    let small = Letters::new(of.mono, (how.size * 0.85).max(6.), false, false);
    let each = faces.line("0", &style).wide.max(0.5);
    let tall = how.size * 1.45;
    let count = of.text.lines().count().max(1);
    let gutter = if how.lines { (count.to_string().len() as f32 + 2.) * each } else { 0. };
    let room = ((w - margin * 2. - gutter) / each).floor().max(10.) as usize;
    let head = if how.name { tall * 2. } else { 0. };
    let top = margin + head;
    let on_page = (((h - margin - top) / tall).floor() as usize).max(1);
    let stand = faces.stand(&style, tall);

    // Every line of paper: the line of the file it begins, and its part.
    struct Row {
        line: Option<usize>,
        start: usize,
        part: Range<usize>,
        aside: usize,
    }
    let mut rows: Vec<Row> = Vec::with_capacity(count);
    let mut start = 0;
    for (n, line) in of.text.split_inclusive('\n').enumerate() {
        let bare = line.trim_end_matches(['\n', '\r']);
        let (text, _) = spread(bare);
        let own = text.len() - text.trim_start().len();
        let aside = (own + 2).min(room / 2);
        for (i, part) in cut(&text, room, room - aside).into_iter().enumerate() {
            rows.push(Row { line: (i == 0).then_some(n + 1), start, part, aside: if i == 0 { 0 } else { aside } });
        }
        start += line.len();
        if rows.len() > PAGES * on_page {
            break;
        }
    }
    let pages = rows.len().div_ceil(on_page).clamp(1, PAGES);
    let mut paper = Paper::new(of.title);
    let mut ink_at = 0;
    for page in 0..pages {
        if !go_on(page, pages) {
            return Err(String::new());
        }
        let shown = &rows[(page * on_page).min(rows.len())..((page + 1) * on_page).min(rows.len())];
        paper.page((w, h), |leaf| {
            if how.name {
                let name = faces.line(of.title, &small);
                leaf.words(margin, margin + small.size(), &name, QUIET);
            }
            if numbers && pages > 1 {
                let n = faces.line(&format!("{}", page + 1), &small);
                leaf.words((w - n.wide) / 2., h - margin / 2., &n, QUIET);
            }
            for (i, row) in shown.iter().enumerate() {
                let y = top + i as f32 * tall + stand;
                if let Some(n) = row.line.filter(|_| how.lines) {
                    let n = faces.line(&n.to_string(), &style);
                    leaf.words(margin + gutter - each * 2. - n.wide, y, &n, QUIET);
                }
                let line = of.text[row.start..].split(['\n', '\r']).next().unwrap_or("");
                let (text, from) = spread(line);
                let mut x = margin + gutter + row.aside as f32 * each;
                // The first run that reaches this line; the rest are after it.
                while inks.get(ink_at).is_some_and(|(r, ..)| r.end <= row.start) {
                    ink_at += 1;
                }
                let mut run = |leaf: &mut Leaf, part: Range<usize>, ink: Ink, slanted: bool, x: &mut f32| {
                    if !part.is_empty() {
                        let set = faces.line(&text[part], if slanted { &slant } else { &style });
                        leaf.words(*x, y, &set, ink);
                        *x += set.wide;
                    }
                };
                let mut at = row.part.start;
                let mut k = ink_at;
                while at < row.part.end {
                    // Where in the file this letter is, and the run it is in.
                    let here = row.start + from[at];
                    while inks.get(k).is_some_and(|(r, ..)| r.end <= here) {
                        k += 1;
                    }
                    let (ink, slanted, until) = match inks.get(k) {
                        Some((r, ink, slanted)) if r.start <= here => (*ink, *slanted, r.end),
                        Some((r, ..)) => (INK, false, r.start),
                        None => (INK, false, usize::MAX),
                    };
                    let end = (at..row.part.end).find(|i| row.start + from[*i] >= until).unwrap_or(row.part.end);
                    run(leaf, at..end.max(at + 1), ink, slanted, &mut x);
                    at = end.max(at + 1);
                }
            }
        });
    }
    paper.done()
}

fn escaped(s: &str) -> String {
    file_core::table::export::html(s)
}

/// The file as one web page, with its colors in it.
pub(crate) fn html(of: &Code, how: &How) -> String {
    let inks = inked(of, how.color);
    let mut body = String::with_capacity(of.text.len() * 2);
    let mut k = 0;
    let mut start = 0;
    for line in of.text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        body.push_str("<li>");
        let mut at = start;
        let end = start + bare.len();
        while inks.get(k).is_some_and(|(r, ..)| r.end <= at) {
            k += 1;
        }
        let mut j = k;
        while at < end {
            match inks.get(j) {
                Some((r, ..)) if r.end <= at => j += 1,
                Some((r, [red, green, blue], slanted)) if r.start <= at => {
                    let to = r.end.min(end);
                    body += &format!("<span style=\"color:#{red:02x}{green:02x}{blue:02x}{}\">{}</span>", if *slanted { ";font-style:italic" } else { "" }, escaped(&of.text[at..to]));
                    at = to;
                }
                next => {
                    let to = next.map_or(end, |(r, ..)| r.start.min(end));
                    body.push_str(&escaped(&of.text[at..to]));
                    at = to;
                }
            }
        }
        body.push_str("</li>\n");
        start += line.len();
    }
    let digits = of.text.lines().count().max(1).to_string().len();
    let (pad, numbers) = if how.lines { (digits as f32 * 0.62 + 2.4, "li::before { counter-increment: line; content: counter(line); position: absolute; left: 0; width: var(--gutter); box-sizing: border-box; padding-right: 1.4em; text-align: right; color: #8A877E; user-select: none; }") } else { (0., "") };
    let name = if how.name { format!("<p>{}</p>\n", escaped(of.title)) } else { String::new() };
    format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>\n:root {{ color-scheme: light; --gutter: {pad}em; }}\nbody {{ margin: 0; padding: 2em; background: #fff; color: #1F1F1F; font: {}pt/1.5 \"{}\", ui-monospace, \"SF Mono\", Menlo, Consolas, monospace; tab-size: 4; }}\np {{ margin: 0 0 1.4em; color: #77746B; }}\nol {{ margin: 0; padding: 0; list-style: none; counter-reset: line; }}\nli {{ position: relative; min-height: 1.5em; padding-left: var(--gutter); white-space: pre-wrap; overflow-wrap: anywhere; }}\n{numbers}\n@media print {{ body {{ padding: 0; }} }}\n</style>\n</head>\n<body>\n{name}<ol>\n{body}</ol>\n</body>\n</html>\n",
        escaped(of.title),
        how.size.max(8.) + 1.,
        of.mono.replace('"', "")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code<'a>(text: &'a str, inks: &'a Arc<HighlightTheme>) -> Code<'a> {
        Code { text, lang: "rust", title: "a.rs", inks, mono: "Menlo" }
    }

    #[test]
    fn a_long_line_goes_on_at_a_space() {
        assert_eq!(cut("let a = 1;", 40, 40), [0..10]);
        let text = "aaaa bbbb cccc dddd";
        let parts = cut(text, 12, 10);
        assert_eq!(parts.iter().map(|r| &text[r.clone()]).collect::<Vec<_>>(), ["aaaa bbbb ", "cccc dddd"]);
        assert_eq!(spread("\ta").0, "    a");
        assert_eq!(cut("", 10, 10), [0..0]);
    }

    #[test]
    fn code_is_put_on_pages_and_a_web_page() {
        let inks = HighlightTheme::default_light();
        let text = "fn main() {\n\tlet s = \"a <b>\";\n}\n".repeat(100);
        let made = pdf(&code(&text, &inks), &How::default(), (595., 842.), 40., true, &|_, _| true).unwrap();
        let pages = file_core::export::Pages::made(made).unwrap();
        assert!((4..9).contains(&pages.len()), "{}", pages.len());
        let page = html(&code("let s = \"a <b>\"; // 中\n", &inks), &How::default());
        assert!(page.contains("a &lt;b&gt;") && page.contains("中") && page.contains("<li>"));
        let bare = html(&code("x", &inks), &How { lines: false, ..How::default() });
        assert!(!bare.contains("counter(line)"));
        assert!(pdf(&code("", &inks), &How::default(), (595., 842.), 40., true, &|_, _| true).is_ok());
    }
}
