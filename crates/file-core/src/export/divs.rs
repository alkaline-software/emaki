//! A text's events as the writers here walk them (`set.rs`, `read.rs`), one
//! reading for both. Quarto's syntax over markdown is not the parser's: its
//! fenced divs are given as events of their own (`Sign`), what stands
//! between two of their lines being read as a text by itself, and the
//! attributes after a picture, a link, a span or a chunk's fence are taken
//! into the picture's width or let go, as the file's pane reads them
//! (`format/quarto.rs` of the toolkit).

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd, TextMergeStream};

use super::html;

/// What a div's line, or a break of the page, is among a text's events: raw
/// HTML that begins with a letter no text has.
const MARK: char = '\u{E000}';

/// What such an event says.
pub(crate) enum Sign<'a> {
    Open(&'a str),
    Close,
    Page,
}

pub(crate) fn sign<'a>(ev: &'a Event) -> Option<Sign<'a>> {
    let Event::Html(s) = ev else { return None };
    let said = s.strip_prefix(MARK)?;
    Some(match said {
        "close" => Sign::Close,
        "page" => Sign::Page,
        attrs => Sign::Open(attrs),
    })
}

/// A set of attributes, `{#id .class key="value"}`, or a class by itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Attrs {
    pub id: String,
    pub classes: Vec<String>,
    pub pairs: Vec<(String, String)>,
}

impl Attrs {
    pub fn read(text: &str) -> Self {
        let inner = text.trim();
        let mut rest = inner.strip_prefix('{').and_then(|t| t.strip_suffix('}')).unwrap_or(inner).trim();
        let mut out = Attrs::default();
        while !rest.is_empty() {
            let mut quote = None;
            let end = rest
                .char_indices()
                .find(|(_, c)| match quote {
                    Some(q) => {
                        if *c == q {
                            quote = None;
                        }
                        false
                    }
                    None if matches!(c, '"' | '\'') => {
                        quote = Some(*c);
                        false
                    }
                    None => c.is_whitespace(),
                })
                .map_or(rest.len(), |(i, _)| i);
            let word = &rest[..end];
            rest = rest[end..].trim_start();
            if let Some(id) = word.strip_prefix('#') {
                out.id = id.into();
            } else if let Some((key, value)) = word.split_once('=') {
                out.pairs.push((key.into(), value.trim_matches(['"', '\'']).into()));
            } else {
                out.classes.push(word.trim_start_matches('.').into());
            }
        }
        out
    }

    pub fn has(&self, class: &str) -> bool {
        self.classes.iter().any(|c| c == class)
    }

    pub fn value(&self, key: &str) -> Option<&str> {
        self.pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// What a div is on paper.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Div {
    /// A callout, by its kind (`note`, `tip`, `warning`, `caution`,
    /// `important`) and its title, where it has one of its own.
    Callout(String, String),
    /// Blocks side by side, so many to a row.
    Grid(usize),
    /// Side by side as well, each a column of its own with its share.
    Columns,
    Column(Option<f32>),
    /// A note in the margin, an abstract: set small and quiet.
    Quiet,
    Center,
    Right,
    Plain,
}

impl Div {
    pub fn of(attrs: &Attrs) -> Div {
        let kind = attrs.classes.iter().find_map(|c| c.strip_prefix("callout-")).filter(|k| ["note", "tip", "warning", "caution", "important"].contains(k));
        if let Some(kind) = kind {
            return Div::Callout(kind.into(), attrs.value("title").unwrap_or("").into());
        }
        // `[[1, 1], [1]]`, a row in each of the inner ones.
        let rows = attrs.value("layout").map(|l| l.split('[').map(|r| r.split(']').next().unwrap_or("").split(',').filter(|n| n.trim().parse::<f32>().is_ok()).count()).max().unwrap_or(0).to_string());
        if let Some(n) = attrs.value("layout-ncol").or(rows.as_deref()).and_then(|n| n.parse().ok()).filter(|n| (2..=12).contains(n)) {
            return Div::Grid(n);
        }
        if attrs.has("columns") {
            return Div::Columns;
        }
        if attrs.has("column") {
            return Div::Column(attrs.value("width").and_then(|w| w.strip_suffix('%')).and_then(|w| w.parse().ok()).filter(|w| *w > 0.));
        }
        if ["column-margin", "aside", "abstract"].iter().any(|c| attrs.has(c)) {
            return Div::Quiet;
        }
        let style = attrs.value("style").unwrap_or("").replace(' ', "");
        if attrs.has("center") || style.contains("text-align:center") {
            return Div::Center;
        }
        if style.contains("text-align:right") {
            return Div::Right;
        }
        Div::Plain
    }
}

pub(crate) fn options(quarto: bool) -> Options {
    let all = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_MATH | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS | Options::ENABLE_FOOTNOTES | Options::ENABLE_GFM;
    // `[[Name]]` is a note's link where notes are, and Quarto's words.
    if quarto { all | Options::ENABLE_HEADING_ATTRIBUTES } else { all | Options::ENABLE_WIKILINKS }
}

/// Every event of a text, in order.
pub(crate) fn events(text: &str, quarto: bool) -> Vec<Event<'static>> {
    let parse = |text: &str| -> Vec<Event<'static>> { html::parts(text, options(quarto)).into_iter().flat_map(|r| TextMergeStream::new(Parser::new_ext(&text[r], options(quarto))).map(Event::into_static)).collect() };
    if !quarto {
        return titled(parse(text));
    }
    let (pieces, given) = cut(text);
    let mut out = Vec::new();
    for piece in pieces {
        match piece {
            Piece::Said(said) => out.push(Event::Html(format!("{MARK}{said}").into())),
            // A piece names footnotes and addresses given in another.
            Piece::Text(t) if t.contains('[') && !given.is_empty() && !t.contains(&given) => out.extend(tidy(parse(&format!("{t}\n\n{given}")))),
            Piece::Text(t) => out.extend(tidy(parse(&t))),
        }
    }
    out
}

/// An alert with a title of its own (`> [!note] Title`), as Obsidian writes
/// one: GitHub's reading of markdown has it a plain quote, so it is told as the
/// callout it is.
fn titled(events: Vec<Event<'static>>) -> Vec<Event<'static>> {
    let mut out: Vec<Event<'static>> = Vec::with_capacity(events.len());
    let mut quotes = Vec::new();
    let mut events = events.into_iter().peekable();
    while let Some(ev) = events.next() {
        match &ev {
            Event::Start(Tag::BlockQuote(_)) => quotes.push(false),
            Event::End(TagEnd::BlockQuote(_)) if quotes.pop() == Some(true) => {
                out.push(Event::Html(format!("{MARK}close").into()));
                continue;
            }
            Event::Text(words) if matches!(out[..], [.., Event::Start(Tag::BlockQuote(None)), Event::Start(Tag::Paragraph)]) => {
                if let Some((kind, title)) = alert(words) {
                    let mut title = title.to_string();
                    // The rest of its line, dressed or not, is the title too.
                    while let Some(more) = events.next_if(|e| !matches!(e, Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::Paragraph))) {
                        if let Event::Text(t) | Event::Code(t) = more {
                            title.push_str(&t);
                        }
                    }
                    out.truncate(out.len() - 2);
                    out.push(Event::Html(format!("{MARK}{{.callout-{kind} title=\"{}\"}}", title.trim().replace('"', "\u{201d}")).into()));
                    if !matches!(events.next(), Some(Event::End(_)) | None) {
                        out.push(Event::Start(Tag::Paragraph));
                    }
                    if let Some(titled) = quotes.last_mut() {
                        *titled = true;
                    }
                    continue;
                }
            }
            _ => {}
        }
        out.push(ev);
    }
    out
}

/// The kind of an alert and what follows its mark.
fn alert(words: &str) -> Option<(String, &str)> {
    let (kind, after) = words.strip_prefix("[!")?.split_once(']')?;
    let kind = kind.to_ascii_lowercase();
    let title = after.trim_start_matches(['-', '+']);
    (["note", "tip", "warning", "caution", "important"].contains(&kind.as_str()) && (title.is_empty() || title.starts_with(' '))).then_some((kind, title))
}

enum Piece {
    Text(String),
    Said(String),
}

/// What a div's fence opens, by the line it is: nothing where it closes one,
/// and none for a line that is no fence.
fn fence(line: &str) -> Option<&str> {
    let body = line.trim_start();
    let colons = body.len() - body.trim_start_matches(':').len();
    if colons < 3 || line.len() - body.len() > 3 {
        return None;
    }
    let rest = body[colons..].trim().trim_end_matches(':').trim();
    (rest.is_empty() || rest.starts_with('{') || rest.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))).then_some(rest)
}

/// A line with each note written in it (`^[words]`) named instead, and what
/// the notes say added to what the text gives.
fn notes_out(line: &str, given: &mut String, count: &mut usize) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some(at) = rest.find("^[") {
        let mut depth = 0;
        let end = rest[at + 1..].char_indices().find_map(|(i, c)| {
            depth += i32::from(c == '[') - i32::from(c == ']');
            (depth == 0).then_some(at + 1 + i)
        });
        let Some(end) = end.filter(|_| rest[..at].matches('`').count() % 2 == 0) else { break };
        *count += 1;
        out.push_str(&format!("{}[^written-here-{count}]", &rest[..at]));
        given.push_str(&format!("[^written-here-{count}]: {}\n\n", &rest[at + 2..end]));
        rest = &rest[end + 1..];
    }
    out + rest
}

/// A text cut at the lines of its divs, and what it gives for all of it: its
/// footnotes and the addresses of its links.
fn cut(text: &str) -> (Vec<Piece>, String) {
    fn settle(held: &mut String, pieces: &mut Vec<Piece>) {
        let text = std::mem::take(held);
        if !text.trim().is_empty() {
            pieces.push(Piece::Text(text));
        }
    }
    let (mut pieces, mut held, mut given) = (Vec::new(), String::new(), String::new());
    let mut code: Option<(char, usize)> = None;
    let (mut math, mut giving, mut open, mut notes) = (false, false, 0usize, 0usize);
    for line in text.split_inclusive('\n') {
        let bare = line.trim();
        let ticks = |c: char| bare.len() - bare.trim_start_matches(c).len();
        if let Some((c, n)) = code {
            if ticks(c) >= n && bare.trim_start_matches(c).is_empty() {
                code = None;
            }
            held.push_str(line);
            continue;
        }
        code = if ticks('`') >= 3 && !bare.trim_start_matches('`').contains('`') { Some(('`', ticks('`'))) } else { (ticks('~') >= 3).then(|| ('~', ticks('~'))) };
        if code.is_none() && bare.matches("$$").count() % 2 == 1 {
            math = !math;
        }
        if code.is_some() || math {
            held.push_str(line);
            continue;
        }
        if let Some(opens) = fence(line.trim_end_matches(['\n', '\r'])) {
            if opens.is_empty() && open == 0 {
                continue;
            }
            settle(&mut held, &mut pieces);
            open = if opens.is_empty() { open - 1 } else { open + 1 };
            pieces.push(Piece::Said(if opens.is_empty() { "close".into() } else if opens.starts_with('{') { opens.into() } else { format!("{{.{opens}}}") }));
            giving = false;
            continue;
        }
        if let Some(short) = bare.strip_prefix("{{<").and_then(|s| s.strip_suffix(">}}")).map(str::trim) {
            let (name, rest) = short.split_once(char::is_whitespace).unwrap_or((short, ""));
            let with = rest.split_whitespace().next().unwrap_or("").trim_matches('"');
            match name {
                "pagebreak" => {
                    settle(&mut held, &mut pieces);
                    pieces.push(Piece::Said("page".into()));
                    continue;
                }
                "video" | "embed" if with.contains("://") => {
                    held.push_str(&format!("<{with}>\n"));
                    continue;
                }
                _ => {}
            }
        }
        let gives = bare.starts_with('[') && bare.find("]:").is_some_and(|at| !bare[1..at].contains(']'));
        giving = gives || (giving && !bare.is_empty() && line.starts_with([' ', '\t']));
        if giving {
            given.push_str(line);
        }
        held.push_str(&notes_out(line, &mut given, &mut notes));
    }
    settle(&mut held, &mut pieces);
    pieces.extend((0..open).map(|_| Piece::Said("close".into())));
    (pieces, given)
}

/// How far a set of attributes at a text's start goes.
fn attrs_end(text: &str) -> Option<usize> {
    let (mut depth, mut quote) = (0, None);
    for (i, c) in text.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if matches!(c, '"' | '\'') && depth > 0 => quote = Some(c),
            None if c == '{' => depth += 1,
            None if depth == 0 => return None,
            None if c == '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            None => {}
        }
    }
    None
}

/// A width as an attribute gives one, as a picture's words say it: a share of
/// the room, or pixels.
fn width(value: &str) -> Option<String> {
    let number = |s: &str| s.trim().parse::<f32>().ok().filter(|n| *n > 0.);
    if let Some(share) = value.strip_suffix('%').and_then(number) {
        return Some(format!("{}%", share.round().clamp(1., 100.)));
    }
    let units = [("px", 1.), ("in", 96.), ("cm", 37.8), ("mm", 3.78), ("pt", 4. / 3.), ("rem", 16.), ("em", 16.)];
    let measured = units.iter().find_map(|(unit, by)| Some(value.strip_suffix(unit).and_then(number)? * by)).or_else(|| number(value))?;
    Some(format!("{}", measured.round().max(1.)))
}

fn tidy(events: Vec<Event<'static>>) -> Vec<Event<'static>> {
    let mut out: Vec<Event<'static>> = Vec::with_capacity(events.len());
    // Whether the code is a chunk's, whose options in its first lines are
    // not its code, whether it is raw HTML, and whether it is code at all.
    let (mut chunk, mut raw, mut code) = (false, false, false);
    for ev in events {
        match ev {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                code = true;
                let info = info.trim();
                raw = info.starts_with("{=html");
                chunk = info.starts_with('{') && !info.starts_with("{=");
                if raw {
                    out.push(Event::Start(Tag::HtmlBlock));
                    continue;
                }
                let lang = info.trim_start_matches(['{', '=', '.']).split([' ', ',', '}']).next().unwrap_or("").to_string();
                out.push(Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(lang.into()))));
            }
            Event::End(TagEnd::CodeBlock) => {
                out.push(Event::End(if raw { TagEnd::HtmlBlock } else { TagEnd::CodeBlock }));
                (chunk, raw, code) = (false, false, false);
            }
            Event::Text(t) if raw => out.push(Event::Html(t)),
            Event::Text(t) if chunk => {
                let code: String = t.split_inclusive('\n').filter(|l| !["#|", "//|", "%%|", "--|"].iter().any(|m| l.starts_with(m))).collect();
                out.push(Event::Text(code.into()));
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)) => {
                code = true;
                out.push(ev);
            }
            Event::Text(t) if code => out.push(Event::Text(t)),
            Event::Text(t) => said(&t, &mut out),
            ev => out.push(ev),
        }
    }
    out
}

/// Words, with the attributes in them read.
fn said(text: &str, out: &mut Vec<Event<'static>>) {
    let mut rest = text;
    // After a picture, a link or code among the words.
    let after = matches!(out.last(), Some(Event::End(TagEnd::Image | TagEnd::Link) | Event::Code(_)));
    if let Some(end) = attrs_end(rest).filter(|_| after) {
        let attrs = Attrs::read(&rest[..end]);
        match out.last() {
            Some(Event::End(TagEnd::Image)) => {
                if let Some(w) = attrs.value("width").and_then(width) {
                    out.insert(out.len() - 1, Event::Text(format!("|{w}").into()));
                }
            }
            // Raw words, for one kind of page alone.
            Some(Event::Code(_)) if rest.starts_with("{=") => {
                if let Some(Event::Code(raw)) = out.pop().filter(|_| rest.starts_with("{=html")) {
                    out.push(Event::InlineHtml(raw));
                }
            }
            _ => {}
        }
        rest = &rest[end..];
    }
    // A span, `[words]{.class}`, is its words.
    let mut kept = String::new();
    while let Some(at) = rest.find("]{") {
        let Some(end) = attrs_end(&rest[at + 1..]) else { break };
        kept.push_str(&rest[..at]);
        if let Some(open) = kept.rfind('[') {
            kept.remove(open);
        } else {
            // It began before what stands among its words.
            let begun = out.iter_mut().rev().take_while(|e| !matches!(e, Event::Start(Tag::Paragraph))).find_map(|e| match e {
                Event::Text(t) if t.contains('[') => Some(t),
                _ => None,
            });
            match begun {
                Some(t) => {
                    let open = t.rfind('[').unwrap_or(0);
                    *t = format!("{}{}", &t[..open], &t[open + 1..]).into();
                }
                None => kept.push(']'),
            }
        }
        rest = &rest[at + 1 + end..];
    }
    kept.push_str(rest);
    // A div's line that stands in a list or a quote is no word of it.
    if !kept.is_empty() && !(kept.trim_start().starts_with(":::") && fence(kept.trim_start()).is_some()) {
        out.push(Event::Text(kept.into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said_of(text: &str) -> String {
        events(text, true)
            .iter()
            .filter_map(|e| match (sign(e), e) {
                (Some(Sign::Open(a)), _) => Some(format!("<{a}>")),
                (Some(Sign::Close), _) => Some("</>".into()),
                (Some(Sign::Page), _) => Some("<page>".into()),
                (_, Event::Text(t) | Event::Code(t)) => Some(t.to_string()),
                (_, Event::FootnoteReference(l)) => Some(format!("[{l}]")),
                (_, Event::End(TagEnd::Paragraph)) => Some("/".into()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_alert_with_a_title_is_a_callout() {
        let of = |text: &str| {
            events(text, false)
                .iter()
                .filter_map(|e| match (sign(e), e) {
                    (Some(Sign::Open(a)), _) => Some(format!("<{a}>")),
                    (Some(Sign::Close), _) => Some("</>".into()),
                    (_, Event::Text(t)) => Some(t.to_string()),
                    (_, Event::Start(Tag::BlockQuote(k))) => Some(format!("({}", if k.is_some() { "!" } else { "" })),
                    (_, Event::End(TagEnd::BlockQuote(_))) => Some(")".into()),
                    (_, Event::End(TagEnd::Paragraph)) => Some("/".into()),
                    _ => None,
                })
                .collect::<String>()
        };
        assert_eq!(of("> [!note] A *b*\n> in\n>\n> > deep\n\nout\n"), "<{.callout-note title=\"A b\"}>in/(deep/)</>out/");
        assert_eq!(of("> [!tip]- Alone\n"), "<{.callout-tip title=\"Alone\"}></>");
        assert_eq!(of("> [!note]\n> in\n"), "(!in/)");
        assert_eq!(of("> [!nope] A\n"), "([!nope] A/)");
    }

    #[test]
    fn divs_are_told_and_their_attributes_go() {
        assert_eq!(said_of("a\n\n::: {.callout-tip title=\"B c\"}\nin[^1]\n:::\n\nout\n\n[^1]: Note\n"), "a/<{.callout-tip title=\"B c\"}>in[1]/Note/</>out/Note/");
        assert_eq!(said_of("[two *words*]{.big} [one]{.x} ![p](a.png){width=50%}\n"), "two words one p|50%/");
        assert_eq!(said_of("a^[b [c]] d\n"), "a[written-here-1] d/b [c]/");
        assert_eq!(said_of("a\n\n{{< pagebreak >}}\n\nb"), "a/<page>b/");
        // A fence in code is code.
        assert_eq!(said_of("```\n::: {.x}\n```\n"), "::: {.x}\n");
        assert_eq!(said_of("```{r}\n#| echo: false\nx <- 1\n```\n"), "x <- 1\n");
    }

    #[test]
    fn a_div_is_known_by_its_attributes() {
        let of = |s: &str| Div::of(&Attrs::read(s));
        assert_eq!(of("{.callout-warning title='A b'}"), Div::Callout("warning".into(), "A b".into()));
        assert_eq!(of("{#fig-x layout-ncol=3}"), Div::Grid(3));
        assert_eq!(of("{layout=\"[[1,1],[1]]\"}"), Div::Grid(2));
        assert_eq!(of("{.column width=\"40%\"}"), Div::Column(Some(40.)));
        assert_eq!(of("{style=\"text-align: center;\"}"), Div::Center);
        assert_eq!(of("{.panel-tabset}"), Div::Plain);
    }

    #[test]
    fn a_width_is_said_as_a_picture_says_it() {
        assert_eq!(width("50%").as_deref(), Some("50%"));
        assert_eq!(width("300").as_deref(), Some("300"));
        assert_eq!(width("2in").as_deref(), Some("192"));
        assert_eq!(width("wide"), None);
    }
}
