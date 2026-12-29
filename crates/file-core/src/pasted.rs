//! What another app put on the clipboard as HTML, read into the few things a
//! text and a slide have: headings, paragraphs, lists, quotes, code, tables,
//! and words with their looks. `markdown` writes it as a person would.
//!
//! A page's HTML holds far more than what was selected in it: styles, scripts,
//! words only a screen reader is given, line numbers, pictures a point wide
//! that tell a server the page was read. All of that is left out here, and no
//! address is ever asked for. Word writes a list as paragraphs that say in
//! their style which level they are on; Google Docs puts every document in a
//! bold tag that says it is not bold; Excel says its looks by class. Each is
//! read for what it means.

use std::collections::HashMap;

use crate::export::html::{attr, attrs, entities, name_of, tree, Node, BLOCKS};

/// How words look.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub marked: bool,
    pub code: bool,
    pub sub: bool,
    pub sup: bool,
    pub link: Option<String>,
    /// How large they are set, in quarters of a point, while a page is read; of
    /// what is read it says nothing.
    pub size: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Word {
    Text(String, Look),
    Break,
    /// A picture at an address, with its words and the link it is.
    Picture { src: String, words: String, link: Option<String> },
    /// A formula's LaTeX, and whether it stands apart.
    Formula(String, bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Bullet,
    Number(u64),
    Task(bool),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Side {
    #[default]
    Start,
    Center,
    End,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(u8, Vec<Word>),
    Para(Vec<Word>),
    /// An item of a list, how deep it is in others from 0, and its first words.
    Item(usize, Mark, Vec<Word>),
    /// What else is in the item before it, that deep.
    Under(usize, Box<Block>),
    Quote(Vec<Block>),
    Code { lang: String, text: String },
    /// Rows of cells, the first of them the head.
    Table(Vec<Vec<Vec<Word>>>, Vec<Side>),
    Rule,
}

/// The faces code is set in, by how their names begin or what is in them.
fn is_mono(family: &str) -> bool {
    let first = family.split(',').next().unwrap_or("").trim().trim_matches(['"', '\'']).to_ascii_lowercase();
    ["courier", "consolas", "menlo", "monaco", "source code", "fira code", "cascadia", "andale mono", "lucida console", "inconsolata"].iter().any(|f| first.starts_with(f)) || first.contains("mono") && !first.contains("monotype")
}

/// The declarations of a `style`, by their names in small letters.
fn declarations(css: &str) -> Vec<(String, String)> {
    css.split(';').filter_map(|d| d.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.replace("!important", "").trim().to_string())).collect()
}

/// What a tag's style says, where it says it.
#[derive(Clone, Debug, Default)]
struct Styled {
    bold: Option<bool>,
    italic: Option<bool>,
    strike: bool,
    underline: bool,
    marked: bool,
    mono: Option<bool>,
    sub: bool,
    sup: bool,
    hidden: bool,
    pre: bool,
    side: Option<Side>,
    size: Option<f32>,
    /// Word's list: its level from 0.
    level: Option<usize>,
    /// Word's bullet or number, written out before an item's words.
    lead: bool,
}

impl Styled {
    fn take(&mut self, css: &str) {
        for (name, value) in declarations(css) {
            let v = value.to_ascii_lowercase();
            match name.as_str() {
                "font-weight" => self.bold = Some(v.starts_with("bold") || v.parse::<f32>().is_ok_and(|w| w >= 600.)),
                "font-style" => self.italic = Some(v.starts_with("italic") || v.starts_with("oblique")),
                "text-decoration" | "text-decoration-line" => {
                    self.strike |= v.contains("line-through");
                    self.underline |= v.contains("underline");
                }
                "font-family" => self.mono = Some(is_mono(&v)),
                "vertical-align" => (self.sub, self.sup) = (v == "sub", v == "super"),
                "mso-highlight" => self.marked = true,
                "display" => self.hidden |= v == "none",
                "visibility" => self.hidden |= v == "hidden",
                "mso-hide" => self.hidden |= v == "all",
                "font-size" => {
                    let number = v.trim_end_matches(|c: char| c.is_alphabetic() || c == '%').parse::<f32>().ok();
                    self.hidden |= number == Some(0.);
                    self.size = match (number, v.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.')) {
                        (Some(n), "pt") => Some(n),
                        (Some(n), "px") => Some(n * 0.75),
                        _ => self.size,
                    };
                }
                "opacity" => self.hidden |= v.parse::<f32>().is_ok_and(|o| o == 0.),
                // Line numbers and their like, which a browser copies all the same.
                "user-select" | "-webkit-user-select" => self.hidden |= v == "none",
                "white-space" => self.pre |= v.starts_with("pre") && v != "pre-line" || v == "break-spaces",
                "text-align" => self.side = match v.as_str() {
                    "center" => Some(Side::Center),
                    "right" | "end" => Some(Side::End),
                    _ => Some(Side::Start),
                },
                "mso-list" => {
                    self.lead |= v.starts_with("ignore");
                    self.level = v.split_whitespace().find_map(|w| w.strip_prefix("level")?.parse::<usize>().ok()).map(|n| n.saturating_sub(1)).or(self.level);
                }
                _ => {}
            }
        }
    }
}

/// Tags with nothing of a text in them.
const DROPPED: &[&str] = &["style", "head", "title", "meta", "link", "iframe", "object", "embed", "video", "audio", "svg", "canvas", "noscript", "template", "select", "textarea", "button", "xml", "map"];

/// The classes words have that only a screen reader is given.
const UNSEEN: &[&str] = &["sr-only", "visually-hidden", "visuallyhidden", "screen-reader-text", "screen-reader-only", "show-for-sr", "a11y-hidden"];

struct Reader {
    /// What a style sheet in it says of its classes: Excel's and Word's.
    classes: HashMap<String, String>,
    out: Vec<Block>,
    words: Vec<Word>,
    heading: Option<u8>,
    /// How many lists it is in, and in an item its mark, until that is written.
    depth: usize,
    item: Option<(usize, Option<Mark>)>,
    /// The language what stands round a block of code says it is in.
    lang: Option<String>,
}

/// What of a copy is read, at the most: past it a page is a book.
const MOST: usize = 8_000_000;

/// The blocks of a copy's HTML.
pub fn read(html: &str) -> Vec<Block> {
    if html.len() > MOST {
        return Vec::new();
    }
    let nodes = tree(html);
    let mut reader = Reader { classes: sheets(html), out: Vec::new(), words: Vec::new(), heading: None, depth: 0, item: None, lang: None };
    reader.walk(&nodes, &Look::default(), false);
    reader.flush();
    headed(&mut reader.out);
    for block in &mut reader.out {
        unsized_words(block);
    }
    reader.out
}

fn words_of(block: &Block) -> &[Word] {
    match block {
        Block::Heading(_, w) | Block::Para(w) | Block::Item(_, _, w) => w,
        _ => &[],
    }
}

/// A line set larger than the rest and bold is a heading, whatever its tag says:
/// a page of Notes, a letter and RTF have headings of no other kind.
fn headed(blocks: &mut [Block]) {
    if blocks.iter().any(|b| matches!(b, Block::Heading(..))) {
        return;
    }
    // The size most letters have, which a line by itself has nothing to be told
    // from.
    let mut by: Vec<(u32, usize)> = Vec::new();
    for w in blocks.iter().flat_map(words_of) {
        if let Word::Text(t, Look { size: Some(size), .. }) = w {
            match by.iter_mut().find(|(s, _)| s == size) {
                Some((_, n)) => *n += t.len(),
                None => by.push((*size, t.len())),
            }
        }
    }
    let Some((usual, _)) = by.iter().copied().max_by_key(|(_, n)| *n) else { return };
    // The size of a paragraph that is one, all of it so.
    let large = |b: &Block| -> Option<u32> {
        let Block::Para(words) = b else { return None };
        let mut size = u32::MAX;
        let mut letters = 0;
        for w in words {
            let Word::Text(t, look) = w else { return None };
            if t.trim().is_empty() {
                continue;
            }
            let own = look.size?;
            if own * 10 < usual * if look.bold { 11 } else { 15 } {
                return None;
            }
            size = size.min(own);
            letters += t.len();
        }
        (letters > 0 && letters < 200).then_some(size)
    };
    let mut sizes: Vec<u32> = blocks.iter().filter_map(large).collect();
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    sizes.dedup();
    for block in blocks.iter_mut() {
        let Some(level) = large(block).and_then(|size| sizes.iter().position(|s| *s == size)) else { continue };
        if let Block::Para(words) = block {
            let words = settled(std::mem::take(words), true);
            *block = Block::Heading((level + 1).min(6) as u8, words);
        }
    }
}

/// How large words are is said of no text and no slide.
fn unsized_words(block: &mut Block) {
    let join = |words: &mut Vec<Word>| {
        let mut out: Vec<Word> = Vec::with_capacity(words.len());
        for mut w in std::mem::take(words) {
            if let Word::Text(_, look) = &mut w {
                look.size = None;
            }
            match (out.last_mut(), w) {
                (Some(Word::Text(a, l)), Word::Text(b, look)) if *l == look => a.push_str(&b),
                (_, w) => out.push(w),
            }
        }
        *words = out;
    };
    match block {
        Block::Heading(_, w) | Block::Para(w) | Block::Item(_, _, w) => join(w),
        Block::Under(_, b) => unsized_words(b),
        Block::Quote(all) => all.iter_mut().for_each(unsized_words),
        Block::Table(rows, _) => rows.iter_mut().flatten().for_each(join),
        Block::Code { .. } | Block::Rule => {}
    }
}

/// Lines of code that stand as paragraphs, two and more, are a block of it.
fn gathered(blocks: Vec<Block>) -> Vec<Block> {
    let line = |b: &Block| -> Option<String> {
        let Block::Para(words) = b else { return None };
        let mut out = String::new();
        for w in words {
            match w {
                Word::Text(t, look) if look.code => out.push_str(t),
                Word::Break => out.push('\n'),
                _ => return None,
            }
        }
        Some(out)
    };
    let mut out: Vec<Block> = Vec::new();
    let mut run: Vec<(Block, String)> = Vec::new();
    let end = |run: &mut Vec<(Block, String)>, out: &mut Vec<Block>| {
        if run.len() > 1 {
            out.push(Block::Code { lang: String::new(), text: run.drain(..).map(|(_, l)| l).collect::<Vec<_>>().join("\n") });
        } else {
            out.extend(run.drain(..).map(|(b, _)| b));
        }
    };
    for block in blocks {
        match line(&block) {
            Some(l) => run.push((block, l)),
            None => {
                end(&mut run, &mut out);
                out.push(block);
            }
        }
    }
    end(&mut run, &mut out);
    out
}

/// The rules of its style sheets that are of one class, which is all Office uses.
/// Read off the text itself: Office has them in a comment, which is no part of
/// the tree.
fn sheets(html: &str) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    let mut rest = html;
    while let Some(at) = rest.find("<style").or_else(|| rest.find("<STYLE")) {
        rest = &rest[at..];
        let Some(from) = rest.find('>') else { break };
        let end = rest.find("</style").or_else(|| rest.find("</STYLE")).filter(|end| *end > from).unwrap_or(rest.len());
        for rule in rest[from + 1..end].replace("<!--", "").replace("-->", "").split('}') {
            let Some((names, body)) = rule.split_once('{') else { continue };
            for name in names.split(',') {
                let class = name.trim().trim_start_matches(|c: char| c.is_ascii_alphanumeric());
                if let Some(class) = class.strip_prefix('.').filter(|c| !c.is_empty() && c.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))) {
                    out.entry(class.to_string()).or_default().push_str(&format!("{};", body.trim()));
                }
            }
        }
        rest = &rest[end..];
        rest = rest.get(1..).unwrap_or("");
    }
    out
}

fn of<'a>(raw: &'a str, name: &str) -> Option<&'a str> {
    let inner = raw.strip_prefix('<')?;
    let (_, end) = name_of(inner);
    let list = attrs(inner, end);
    attr(inner, &list, name)
}

fn has(raw: &str, name: &str) -> bool {
    let Some(inner) = raw.strip_prefix('<') else { return false };
    let (_, end) = name_of(inner);
    attrs(inner, end).iter().any(|(n, _)| n == name)
}

/// The address a link leads to from anywhere: one with a scheme a document may
/// have, and out of the search page's own that stands before it.
fn address(href: &str) -> Option<String> {
    let url = entities(href.trim());
    let small = url.to_ascii_lowercase();
    if !["http://", "https://", "mailto:", "tel:", "ftp://"].iter().any(|s| small.starts_with(s)) {
        return None;
    }
    for before in ["https://www.google.com/url?", "http://www.google.com/url?"] {
        let to = url.strip_prefix(before).and_then(|q| q.split('&').find_map(|p| p.strip_prefix("q=").or_else(|| p.strip_prefix("url="))));
        if let Some(to) = to.map(crate::export::decoded).filter(|to| to.starts_with("http")) {
            return Some(to);
        }
    }
    Some(url)
}

/// A formula's LaTeX as a page keeps it: Wikipedia's in a group that says how
/// large it is.
fn formula(tex: &str) -> Option<String> {
    let tex = entities(tex);
    let tex = tex.trim();
    let bare = ["{\\displaystyle", "{\\textstyle"].iter().find_map(|s| tex.strip_prefix(s)?.strip_suffix('}')).unwrap_or(tex).trim();
    (!bare.is_empty()).then(|| bare.to_string())
}

/// The LaTeX a `<math>` says it was written as.
fn annotated(nodes: &[Node]) -> Option<String> {
    nodes.iter().find_map(|n| {
        let Node::Element { name, raw, kids } = n else { return None };
        if name == "annotation" && of(raw, "encoding").is_some_and(|e| e.contains("tex")) {
            return formula(&text_of(kids));
        }
        annotated(kids)
    })
}

/// The words in a tree, as they are written there, a `<br>` a line's end.
fn text_of(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            Node::Text(t) => out.push_str(&entities(t)),
            Node::Element { name, .. } if name == "br" => out.push('\n'),
            Node::Element { raw, kids, name } => {
                let mut styled = Styled::default();
                styled.take(&of(raw, "style").map(entities).unwrap_or_default());
                if styled.hidden || DROPPED.contains(&name.as_str()) || name == "script" {
                    continue;
                }
                let block = matches!(name.as_str(), "div" | "p" | "li" | "tr");
                if block && !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(&text_of(kids));
            }
        }
    }
    out.replace('\u{a0}', " ")
}

/// The first of a kind of tag in a tree.
fn find<'a>(nodes: &'a [Node], wanted: &str) -> Option<&'a Node> {
    nodes.iter().find_map(|n| match n {
        Node::Element { name, .. } if name == wanted => Some(n),
        Node::Element { kids, .. } => find(kids, wanted),
        _ => None,
    })
}

/// The language a block of code says it is in.
fn language(raw: &str) -> Option<String> {
    let clean = |s: &str| Some(s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty() && s.len() < 24 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '#' | '-' | '_')));
    if let Some(lang) = of(raw, "data-lang").or_else(|| of(raw, "data-language")).and_then(clean) {
        return Some(lang);
    }
    of(raw, "class")?.split_whitespace().find_map(|c| ["language-", "lang-", "highlight-source-"].iter().find_map(|p| clean(c.strip_prefix(p)?)))
}

impl Reader {
    fn styled(&self, raw: &str) -> Styled {
        let mut s = Styled::default();
        for class in of(raw, "class").unwrap_or("").split_whitespace() {
            if let Some(css) = self.classes.get(class) {
                s.take(css);
            }
            s.hidden |= UNSEEN.contains(&class);
        }
        if let Some(side) = of(raw, "align") {
            s.take(&format!("text-align: {side}"));
        }
        s.take(&of(raw, "style").map(entities).unwrap_or_default());
        s.hidden |= has(raw, "hidden") || of(raw, "aria-hidden").is_some_and(|v| v == "true");
        s
    }

    /// A block done, in the item it is in.
    fn push(&mut self, block: Block) {
        match &mut self.item {
            None => self.out.push(block),
            Some((depth, mark)) => {
                let depth = *depth;
                match (mark.take(), block) {
                    (Some(mark), Block::Para(words) | Block::Heading(_, words)) => self.out.push(Block::Item(depth, mark, words)),
                    (Some(mark), block) => {
                        self.out.push(Block::Item(depth, mark, Vec::new()));
                        self.out.push(Block::Under(depth, Box::new(block)));
                    }
                    (None, block) => self.out.push(Block::Under(depth, Box::new(block))),
                }
            }
        }
    }

    /// The words so far are a block.
    fn flush(&mut self) {
        let words = settled(std::mem::take(&mut self.words), self.heading.is_some());
        if words.is_empty() {
            return;
        }
        self.push(match self.heading {
            Some(n) => Block::Heading(n, words),
            None => Block::Para(words),
        });
    }

    fn walk(&mut self, nodes: &[Node], look: &Look, pre: bool) {
        for node in nodes {
            match node {
                Node::Text(t) => {
                    let t = entities(t).replace('\u{a0}', " ").replace(['\u{200b}', '\u{feff}', '\u{ad}'], "");
                    if pre {
                        for (n, line) in t.split('\n').enumerate() {
                            if n > 0 {
                                self.words.push(Word::Break);
                            }
                            self.words.push(Word::Text(line.to_string(), look.clone()));
                        }
                    } else {
                        self.words.push(Word::Text(t, look.clone()));
                    }
                }
                Node::Element { name, raw, kids } => self.element(name, raw, kids, look, pre),
            }
        }
    }

    fn element(&mut self, name: &str, raw: &str, kids: &[Node], look: &Look, pre: bool) {
        if name == "math" {
            let apart = of(raw, "display") == Some("block");
            if let Some(tex) = annotated(kids) {
                return self.words.push(Word::Formula(tex, apart));
            }
        }
        if name == "script" {
            if let Some(kind) = of(raw, "type").filter(|t| t.starts_with("math/tex")) {
                if let Some(tex) = formula(&text_of(kids)) {
                    self.words.push(Word::Formula(tex, kind.contains("display")));
                }
            }
            return;
        }
        let styled = self.styled(raw);
        if DROPPED.contains(&name) || styled.hidden || styled.lead {
            return;
        }
        let mut look = look.clone();
        match name {
            "b" | "strong" => look.bold = true,
            "i" | "em" | "cite" | "dfn" | "var" => look.italic = true,
            "s" | "del" | "strike" => look.strike = true,
            "u" | "ins" => look.underline = true,
            "mark" => look.marked = true,
            "code" | "kbd" | "samp" | "tt" => look.code = true,
            "sub" => look.sub = true,
            "sup" => look.sup = true,
            "a" => look.link = of(raw, "href").and_then(address).or(look.link),
            _ => {}
        }
        look.bold = styled.bold.unwrap_or(look.bold);
        look.italic = styled.italic.unwrap_or(look.italic);
        look.size = styled.size.map(|s| (s * 4.).round() as u32).or(look.size);
        look.strike |= styled.strike;
        // A link's own line is no underline of the writer's.
        look.underline |= styled.underline && look.link.is_none() && name != "a";
        look.marked |= styled.marked;
        look.sub |= styled.sub;
        look.sup |= styled.sup;
        if name == "span" || name == "font" {
            look.code |= styled.mono == Some(true);
        }
        let pre = pre || styled.pre && name != "pre";
        match name {
            "br" => {
                if of(raw, "class") != Some("Apple-interchange-newline") {
                    self.words.push(Word::Break);
                }
            }
            "wbr" => {}
            "hr" => {
                self.flush();
                self.push(Block::Rule);
            }
            "img" => self.picture(raw, &look),
            "input" => {
                if of(raw, "type") == Some("checkbox") {
                    if let Some((_, Some(mark))) = &mut self.item {
                        *mark = Mark::Task(has(raw, "checked"));
                    }
                }
            }
            "pre" => {
                self.flush();
                let text = text_of(kids);
                let text = text.strip_prefix('\n').unwrap_or(&text).trim_end().to_string();
                let lang = language(raw).or_else(|| match find(kids, "code") {
                    Some(Node::Element { raw, .. }) => language(raw),
                    _ => None,
                }).or_else(|| self.lang.clone());
                if !text.trim().is_empty() {
                    self.push(Block::Code { lang: lang.unwrap_or_default(), text });
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                let was = self.heading.replace(name.as_bytes()[1] - b'0');
                self.walk(kids, &look, pre);
                self.flush();
                self.heading = was;
            }
            "blockquote" => {
                self.flush();
                let mut inner = Reader { classes: std::mem::take(&mut self.classes), out: Vec::new(), words: Vec::new(), heading: None, depth: 0, item: None, lang: None };
                inner.walk(kids, &look, pre);
                inner.flush();
                self.classes = inner.classes;
                if !inner.out.is_empty() {
                    self.push(Block::Quote(inner.out));
                }
            }
            "ul" | "ol" | "menu" | "dir" => {
                self.flush();
                let item = self.item.take();
                // Google Docs has a list within a list beside its item.
                let mut next = of(raw, "start").and_then(|n| n.trim().parse::<u64>().ok()).unwrap_or(1);
                self.depth += 1;
                for kid in kids {
                    match kid {
                        Node::Element { name: li, raw, kids } if li == "li" => {
                            let own = self.styled(raw);
                            if own.hidden {
                                continue;
                            }
                            let number = of(raw, "value").and_then(|n| n.trim().parse::<u64>().ok()).unwrap_or(next);
                            next = number + 1;
                            let mark = match of(raw, "aria-checked").or_else(|| of(raw, "data-checked")) {
                                Some(done) if of(raw, "role").is_none_or(|r| r == "checkbox") => Mark::Task(done == "true"),
                                _ if name == "ol" => Mark::Number(number),
                                _ => Mark::Bullet,
                            };
                            self.item = Some((self.depth - 1, Some(mark)));
                            let mut look = look.clone();
                            look.bold = own.bold.unwrap_or(look.bold);
                            look.italic = own.italic.unwrap_or(look.italic);
                            look.strike |= own.strike;
                            self.walk(kids, &look, pre);
                            self.flush();
                            self.item = None;
                        }
                        Node::Element { name, .. } if matches!(name.as_str(), "ul" | "ol") => self.walk(std::slice::from_ref(kid), &look, pre),
                        Node::Text(t) if t.trim().is_empty() => {}
                        other => {
                            self.item = Some((self.depth - 1, Some(Mark::Bullet)));
                            self.walk(std::slice::from_ref(other), &look, pre);
                            self.flush();
                            self.item = None;
                        }
                    }
                }
                self.depth -= 1;
                self.item = item;
            }
            "table" => self.table(kids, &look),
            "p" | "div" if styled.level.is_some() => {
                self.flush();
                let was = self.item.replace((styled.level.unwrap_or(0), Some(listed(kids, |raw| self.styled(raw).lead))));
                self.walk(kids, &look, pre);
                self.flush();
                self.item = was;
            }
            "p" if of(raw, "class").is_some_and(|c| c.contains("MsoTitle")) => {
                self.flush();
                let was = self.heading.replace(1);
                self.walk(kids, &look, pre);
                self.flush();
                self.heading = was;
            }
            _ if BLOCKS.contains(&name) || matches!(name, "tr" | "td" | "th" | "caption" | "body" | "form" | "fieldset") => {
                self.flush();
                let was = self.lang.clone();
                self.lang = language(raw).or(self.lang.take());
                self.walk(kids, &look, pre);
                self.flush();
                self.lang = was;
            }
            _ => self.walk(kids, &look, pre),
        }
    }

    fn picture(&mut self, raw: &str, look: &Look) {
        let src = of(raw, "src").map(|s| entities(s.trim())).unwrap_or_default();
        let words = of(raw, "alt").map(entities).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        let class = of(raw, "class").unwrap_or("");
        if class.contains("mwe-math") || class.contains("latex") {
            if let Some(tex) = formula(&words) {
                return self.words.push(Word::Formula(tex, class.contains("display")));
            }
        }
        // A sign drawn as a picture is that sign.
        let sign = !words.is_empty() && words.chars().count() <= 8 && words.chars().all(|c| !c.is_alphanumeric() && !c.is_ascii() || matches!(c, '\u{200d}' | '\u{fe0f}'));
        if sign {
            return self.words.push(Word::Text(words, look.clone()));
        }
        // A point wide, it is there for a server to know the page was read.
        let css = declarations(&of(raw, "style").map(entities).unwrap_or_default());
        let side = |name: &str| {
            let said = of(raw, name).map(str::to_string).or_else(|| css.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()))?;
            said.trim().trim_end_matches("px").parse::<f32>().ok()
        };
        let dot = [side("width"), side("height")].into_iter().flatten().any(|s| s <= 2.);
        let small = src.to_ascii_lowercase();
        if dot || !(small.starts_with("https://") || small.starts_with("http://")) {
            return;
        }
        self.words.push(Word::Picture { src, words, link: look.link.clone() });
    }

    fn table(&mut self, kids: &[Node], look: &Look) {
        let mut rows: Vec<(&str, &[Node])> = Vec::new();
        rows_of(kids, &mut rows);
        let cells = |row: &[Node]| row.iter().filter(|n| matches!(n, Node::Element { name, .. } if name == "td" || name == "th")).count();
        let wide = rows.iter().map(|(_, r)| cells(r)).max().unwrap_or(0);
        let holds = |what: &str| find(kids, what).is_some();
        self.flush();
        // Many a page and every letter is laid out with tables: what is in one of
        // those is read as if it were not there.
        if wide < 2 || holds("table") || ["h1", "h2", "h3", "blockquote", "pre"].iter().any(|b| holds(b)) {
            for node in kids {
                self.walk(std::slice::from_ref(node), look, false);
                self.flush();
            }
            return;
        }
        let mut out: Vec<Vec<Vec<Word>>> = Vec::new();
        let mut sides: Vec<Side> = Vec::new();
        // What a cell that is several rows tall takes of those under it.
        let mut taken: Vec<usize> = Vec::new();
        for (raw, row) in rows {
            if self.styled(raw).hidden {
                continue;
            }
            let mut line: Vec<Vec<Word>> = Vec::new();
            let skip = |line: &mut Vec<Vec<Word>>, taken: &mut Vec<usize>| {
                while taken.get(line.len()).is_some_and(|n| *n > 0) {
                    taken[line.len()] -= 1;
                    line.push(Vec::new());
                }
            };
            for cell in row {
                let Node::Element { name, raw, kids } = cell else { continue };
                if name != "td" && name != "th" {
                    continue;
                }
                skip(&mut line, &mut taken);
                let styled = self.styled(raw);
                let mut own = look.clone();
                (own.bold, own.italic, own.strike) = (styled.bold.unwrap_or(false) && name == "td", styled.italic.unwrap_or(own.italic), own.strike || styled.strike);
                let mut inner = Reader { classes: std::mem::take(&mut self.classes), out: Vec::new(), words: Vec::new(), heading: None, depth: 0, item: None, lang: None };
                if !styled.hidden {
                    inner.walk(kids, &own, false);
                    inner.flush();
                }
                self.classes = inner.classes;
                let at = line.len();
                if sides.len() <= at {
                    sides.resize(at + 1, Side::Start);
                }
                // The first row that has words in a column says where it stands.
                if sides[at] == Side::Start {
                    sides[at] = styled.side.unwrap_or_default();
                }
                let span = |name: &str| of(raw, name).and_then(|n| n.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, 200);
                let (across, down) = (span("colspan"), span("rowspan"));
                line.push(in_cell(inner.out));
                line.extend((1..across).map(|_| Vec::new()));
                if taken.len() < line.len() {
                    taken.resize(line.len(), 0);
                }
                for n in &mut taken[at..at + across] {
                    *n = down - 1;
                }
            }
            skip(&mut line, &mut taken);
            if !line.is_empty() {
                out.push(line);
            }
        }
        // Rows and columns with nothing in them, which a selection of whole
        // columns brings by the thousand.
        while out.last().is_some_and(|r| r.iter().all(Vec::is_empty)) {
            out.pop();
        }
        let wide = out.iter().map(|r| r.iter().rposition(|c| !c.is_empty()).map_or(0, |i| i + 1)).max().unwrap_or(0);
        if wide == 0 {
            return;
        }
        for row in &mut out {
            row.resize(wide, Vec::new());
        }
        // A head is drawn as one.
        if let Some(head) = out.first_mut() {
            for w in head.iter_mut().flatten() {
                if let Word::Text(_, look) = w {
                    look.bold = false;
                }
            }
        }
        sides.resize(wide, Side::Start);
        self.push(Block::Table(out, sides));
    }
}

/// The rows of a table, in whatever parts it has.
fn rows_of<'a>(nodes: &'a [Node], out: &mut Vec<(&'a str, &'a [Node])>) {
    for node in nodes {
        if let Node::Element { name, raw, kids } = node {
            match name.as_str() {
                "tr" => out.push((raw, kids)),
                "thead" | "tbody" | "tfoot" => rows_of(kids, out),
                _ => {}
            }
        }
    }
}

/// What a cell holds as the words of one: its blocks a line each.
fn in_cell(blocks: Vec<Block>) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    for block in blocks {
        let words = match block {
            Block::Para(w) | Block::Heading(_, w) => w,
            Block::Item(_, mark, mut w) => {
                let lead = match mark {
                    Mark::Number(n) => format!("{n}. "),
                    _ => "• ".to_string(),
                };
                w.insert(0, Word::Text(lead, Look::default()));
                w
            }
            Block::Under(_, inner) => in_cell(vec![*inner]),
            Block::Quote(inner) => in_cell(inner),
            Block::Code { text, .. } => text.split('\n').enumerate().flat_map(|(n, l)| (n > 0).then_some(Word::Break).into_iter().chain([Word::Text(l.to_string(), Look { code: true, ..Default::default() })])).collect(),
            Block::Table(..) | Block::Rule => Vec::new(),
        };
        if !out.is_empty() && !words.is_empty() {
            out.push(Word::Break);
        }
        out.extend(words);
    }
    out
}

/// What Word wrote before an item's words, which says what kind it is.
fn listed(nodes: &[Node], lead: impl Fn(&str) -> bool + Copy) -> Mark {
    fn written(nodes: &[Node], lead: impl Fn(&str) -> bool + Copy) -> Option<String> {
        nodes.iter().find_map(|n| {
            let Node::Element { raw, kids, .. } = n else { return None };
            if lead(raw) { Some(text_of(kids)) } else { written(kids, lead) }
        })
    }
    let words = written(nodes, lead).unwrap_or_default();
    let words = words.trim().trim_start_matches('(');
    let digits: String = words.chars().take_while(char::is_ascii_digit).collect();
    if let Ok(n) = digits.parse() {
        return Mark::Number(n);
    }
    // `a.` and `iv)`: a letter alone is a bullet in one of Word's own faces.
    let letters = words.chars().take_while(char::is_ascii_alphabetic).count();
    if letters > 0 && words[letters..].starts_with(['.', ')']) {
        let first = words.as_bytes()[0].to_ascii_lowercase();
        let roman = ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x"].iter().position(|r| *r == words[..letters].to_ascii_lowercase());
        return Mark::Number(roman.map_or((first - b'a') as u64 + 1, |r| r as u64 + 1));
    }
    if matches!(words.chars().next(), Some('☐' | '□')) {
        return Mark::Task(false);
    }
    if matches!(words.chars().next(), Some('☑' | '☒')) {
        return Mark::Task(true);
    }
    Mark::Bullet
}

/// A block's words as they are read: a run of spaces and lines one space, none
/// at its ends nor at a line's.
fn settled(words: Vec<Word>, heading: bool) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    // Whether a space here is one more, or stands at a line's beginning.
    let mut open = true;
    for word in words {
        match word {
            Word::Text(text, mut look) => {
                if heading {
                    (look.bold, look.underline) = (false, false);
                }
                let mut now = String::with_capacity(text.len());
                for c in text.chars() {
                    if c.is_whitespace() {
                        if !open {
                            now.push(' ');
                        }
                        open = true;
                    } else {
                        now.push(c);
                        open = false;
                    }
                }
                if now.is_empty() {
                    continue;
                }
                match out.last_mut() {
                    Some(Word::Text(t, l)) if *l == look => t.push_str(&now),
                    _ => out.push(Word::Text(now, look)),
                }
            }
            Word::Break if heading => {
                if !open {
                    out.push(Word::Text(" ".into(), Look::default()));
                }
                open = true;
            }
            Word::Break => {
                trim_end(&mut out);
                if !out.is_empty() {
                    out.push(Word::Break);
                }
                open = true;
            }
            other => {
                open = false;
                out.push(other);
            }
        }
    }
    while matches!(out.last(), Some(Word::Break)) || trim_end(&mut out) {
        if matches!(out.last(), Some(Word::Break)) {
            out.pop();
        }
    }
    // Two breaks and more are how some pages part paragraphs.
    out
}

/// The spaces at the end taken off, and a run that was only those: whether any
/// were.
fn trim_end(words: &mut Vec<Word>) -> bool {
    let Some(Word::Text(t, _)) = words.last_mut() else { return false };
    let to = t.trim_end().len();
    if to == t.len() {
        return false;
    }
    t.truncate(to);
    if t.is_empty() {
        words.pop();
    }
    true
}

// -- what it is ---------------------------------------------------------------

fn each_word<'a>(blocks: &'a [Block], to: &mut dyn FnMut(&'a Word)) {
    for block in blocks {
        match block {
            Block::Heading(_, w) | Block::Para(w) | Block::Item(_, _, w) => w.iter().for_each(&mut *to),
            Block::Under(_, b) => each_word(std::slice::from_ref(b), to),
            Block::Quote(b) => each_word(b, to),
            Block::Table(rows, _) => rows.iter().flatten().flatten().for_each(&mut *to),
            Block::Code { .. } | Block::Rule => {}
        }
    }
}

/// Whether there is anything in it that words alone would not say.
pub fn has_looks(blocks: &[Block]) -> bool {
    if blocks.iter().any(|b| !matches!(b, Block::Para(_))) {
        return true;
    }
    let mut looks = false;
    each_word(blocks, &mut |w| looks |= !matches!(w, Word::Break) && !matches!(w, Word::Text(_, l) if *l == Look::default()));
    looks
}

/// Whether it is lines of an editor of code or of a terminal: every word in a
/// face whose letters are one width, and nothing but lines.
fn is_editors(blocks: &[Block]) -> bool {
    let mut code = true;
    each_word(blocks, &mut |w| code &= matches!(w, Word::Break) || matches!(w, Word::Text(t, l) if l.code || t.trim().is_empty()));
    code && blocks.len() > 1 && blocks.iter().all(|b| matches!(b, Block::Para(_)))
}

/// Whether a text is markdown as it is written: a mark in it that nobody types
/// for its own sake.
fn is_marked(text: &str) -> bool {
    let line = |l: &str| {
        let l = l.trim_start();
        let sharps = l.len() - l.trim_start_matches('#').len();
        (1..=6).contains(&sharps) && l[sharps..].starts_with(' ') || l.starts_with("```") || l.starts_with("|") && l.trim_end().ends_with('|') && l.contains("---")
    };
    let pair = |mark: &str| text.split_once(mark).is_some_and(|(_, rest)| rest.split_once(mark).is_some_and(|(in_it, _)| !in_it.trim().is_empty() && !in_it.contains('\n') && in_it.trim() == in_it));
    text.lines().any(line) || text.contains("](http") || pair("**")
}

/// The blocks a copy is to be pasted as where formatting can be had, `plain`
/// the words it is beside: none where the words alone are the better of the two.
/// Those are a text already written in markdown, whatever a page made of it, the
/// lines of an editor of code, and words with no look at all.
pub fn formatted(html: &str, plain: &str) -> Option<Vec<Block>> {
    let blocks = read(html);
    if !has_looks(&blocks) || is_editors(&blocks) {
        return None;
    }
    let blocks = gathered(blocks);
    // Lines of code on a page may begin with a sharp for their own reasons.
    let mut code: Vec<&str> = Vec::new();
    fn codes<'a>(blocks: &'a [Block], out: &mut Vec<&'a str>) {
        for b in blocks {
            match b {
                Block::Code { text, .. } => out.extend(text.lines().map(str::trim)),
                Block::Under(_, b) => codes(std::slice::from_ref(b), out),
                Block::Quote(b) => codes(b, out),
                _ => {}
            }
        }
    }
    let alone = matches!(&blocks[..], [Block::Code { .. }]);
    if alone {
        // A page that is one text, or a line of code taken from one.
        if !plain.trim().contains('\n') {
            return None;
        }
    } else {
        codes(&blocks, &mut code);
    }
    let rest: Vec<&str> = plain.lines().filter(|l| !code.contains(&l.trim())).collect();
    if is_marked(&rest.join("\n")) {
        return None;
    }
    Some(blocks)
}

// -- as markdown ----------------------------------------------------------------

/// Where words are written, for what has to be escaped there.
#[derive(Clone, Copy, PartialEq)]
enum In {
    Lines,
    /// After other words on their line.
    Middle,
    Cell,
}

/// The blocks as markdown, an empty line between two but for a list's items.
pub fn markdown(blocks: &[Block]) -> String {
    let mut out = String::new();
    let mut last: Option<&Block> = None;
    // Whether the items of each level before this one were numbered: a list of
    // another kind right after one is a list of its own.
    let mut counted: Vec<bool> = Vec::new();
    for block in blocks {
        let mut tight = matches!((last, block), (Some(Block::Item(..)), Block::Item(..)));
        match block {
            Block::Item(depth, mark, _) => {
                let number = matches!(mark, Mark::Number(_));
                tight &= counted.get(*depth).is_none_or(|was| *was == number);
                counted.resize(*depth + 1, number);
                counted[*depth] = number;
            }
            Block::Under(..) => {}
            _ => counted.clear(),
        }
        if last.is_some() {
            out.push_str(if tight { "\n" } else { "\n\n" });
        }
        out.push_str(&one(block));
        last = Some(block);
    }
    out
}

/// How far an item is set in, and what is under it.
pub const STEP: usize = 4;

fn set_in(text: &str, by: &str) -> String {
    text.split('\n').map(|l| if l.is_empty() { String::new() } else { format!("{by}{l}") }).collect::<Vec<_>>().join("\n")
}

/// Words of one line as markdown, to go on in the middle of others.
pub fn inline(words: &[Word]) -> String {
    written(words, In::Middle)
}

fn one(block: &Block) -> String {
    match block {
        Block::Heading(n, words) => format!("{} {}", "#".repeat(*n as usize), written(words, In::Lines).replace('\n', " ")),
        Block::Para(words) => written(words, In::Lines),
        Block::Item(depth, mark, words) => {
            let lead = match mark {
                Mark::Bullet => "- ".to_string(),
                Mark::Number(n) => format!("{n}. "),
                Mark::Task(done) => format!("- [{}] ", if *done { "x" } else { " " }),
            };
            let words = written(words, In::Lines);
            let mut lines = words.split('\n');
            let first = format!("{}{lead}{}", " ".repeat(STEP * depth), lines.next().unwrap_or(""));
            lines.fold(first, |all, l| format!("{all}\n{}{l}", " ".repeat(STEP * (depth + 1))))
        }
        Block::Under(depth, inner) => set_in(&one(inner), &" ".repeat(STEP * (depth + 1))),
        Block::Quote(inner) => markdown(inner).split('\n').map(|l| if l.is_empty() { ">".to_string() } else { format!("> {l}") }).collect::<Vec<_>>().join("\n"),
        Block::Code { lang, text } => {
            let most = text.lines().map(|l| l.trim_start()).filter(|l| l.starts_with("```")).map(|l| l.len() - l.trim_start_matches('`').len()).max().unwrap_or(0);
            let fence = "`".repeat(most.max(2) + 1);
            format!("{fence}{lang}\n{text}\n{fence}")
        }
        Block::Table(rows, sides) => {
            let line = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
            let mut out: Vec<String> = rows.iter().map(|row| line(row.iter().map(|c| written(c, In::Cell)).collect())).collect();
            let bar = sides
                .iter()
                .map(|s| match s {
                    Side::Start => "---".to_string(),
                    Side::Center => ":---:".to_string(),
                    Side::End => "---:".to_string(),
                })
                .collect();
            out.insert(1.min(out.len()), line(bar));
            out.join("\n")
        }
        Block::Rule => "---".to_string(),
    }
}

/// A run that is a line's end, and how one begins that is written as it stands.
const LINE: char = '\u{1}';
const WHOLE: char = '\u{2}';

/// One of the marks round words, from the outermost in: always in this order, so
/// two never cross.
#[derive(Clone, Debug, PartialEq)]
enum Round {
    Link(String),
    Bold,
    Italic,
    Strike,
    Underline,
    Marked,
    Sub,
    Sup,
    Code,
}

impl Round {
    fn open(&self) -> &'static str {
        match self {
            Round::Link(_) => "[",
            Round::Bold => "**",
            Round::Italic => "*",
            Round::Strike => "~~",
            Round::Underline => "<u>",
            Round::Marked => "==",
            Round::Sub => "<sub>",
            Round::Sup => "<sup>",
            Round::Code => "`",
        }
    }

    fn close(&self) -> String {
        match self {
            Round::Link(url) if url.contains([' ', '(', ')', '<', '>']) => format!("](<{}>)", url.replace(['<', '>'], "")),
            Round::Link(url) => format!("]({url})"),
            Round::Underline => "</u>".into(),
            Round::Sub => "</sub>".into(),
            Round::Sup => "</sup>".into(),
            other => other.open().into(),
        }
    }

    /// One of the marks markdown reads by the letters beside it.
    fn leans(&self) -> bool {
        matches!(self, Round::Bold | Round::Italic | Round::Strike | Round::Marked)
    }
}

fn rounds(look: &Look) -> Vec<Round> {
    let mut out: Vec<Round> = look.link.clone().map(Round::Link).into_iter().collect();
    // Code has no other look in it, and a link's words have no line under them.
    for (on, round) in [(look.bold, Round::Bold), (look.italic, Round::Italic), (look.strike, Round::Strike), (look.underline && !look.code, Round::Underline), (look.marked && !look.code, Round::Marked), (look.sub && !look.code, Round::Sub), (look.sup && !look.code, Round::Sup), (look.code, Round::Code)] {
        if on {
            out.push(round);
        }
    }
    out
}

fn is_mark(c: char) -> bool {
    c.is_ascii_punctuation() || matches!(c as u32, 0x2010..=0x2027 | 0x2030..=0x205E | 0x3001..=0x3003 | 0x3008..=0x3011 | 0x3014..=0x301F | 0xFF01..=0xFF0F | 0xFF1A..=0xFF20 | 0xFF3B..=0xFF40 | 0xFF5B..=0xFF65)
}

fn written(words: &[Word], place: In) -> String {
    // The runs with what is round each, the spaces at a run's ends given to the
    // words beside them: a mark leans on a letter.
    let mut runs: Vec<(String, Vec<Round>)> = Vec::new();
    let put = |runs: &mut Vec<(String, Vec<Round>)>, text: &str, round: &[Round]| {
        if text.is_empty() {
            return;
        }
        match runs.last_mut() {
            Some((t, r)) if r == round && !t.starts_with([LINE, WHOLE]) => t.push_str(text),
            _ => runs.push((text.to_string(), round.to_vec())),
        }
    };
    for (n, word) in words.iter().enumerate() {
        match word {
            Word::Break => runs.push((LINE.to_string(), Vec::new())),
            Word::Picture { src, words, link } => {
                let src = if src.contains([' ', '(', ')']) { format!("<{src}>") } else { src.clone() };
                let one = format!("![{}]({src})", words.replace(['[', ']'], ""));
                let one = link.as_ref().map_or(one.clone(), |to| format!("[{one}]({to})"));
                runs.push((format!("{WHOLE}{one}"), Vec::new()));
            }
            Word::Formula(tex, apart) => runs.push((if *apart && place == In::Lines { format!("{WHOLE}$${tex}$$") } else { format!("{WHOLE}${tex}$") }, Vec::new())),
            Word::Text(text, look) => {
                let own = rounds(look);
                let beside = |w: Option<&Word>| match w {
                    Some(Word::Text(_, l)) => rounds(l),
                    _ => Vec::new(),
                };
                let both = |other: Vec<Round>| -> Vec<Round> { own.iter().zip(&other).take_while(|(a, b)| a == b).map(|(a, _)| a.clone()).collect() };
                let core = text.trim();
                if core.is_empty() {
                    let (before, after) = (n.checked_sub(1).and_then(|n| words.get(n)), words.get(n + 1));
                    let shared: Vec<Round> = both(beside(before)).into_iter().zip(beside(after)).take_while(|(a, b)| a == b).map(|(a, _)| a).collect();
                    put(&mut runs, text, &shared);
                    continue;
                }
                let lead = &text[..text.len() - text.trim_start().len()];
                let tail = &text[text.trim_end().len()..];
                put(&mut runs, lead, &both(beside(n.checked_sub(1).and_then(|n| words.get(n)))));
                // `**好。**后` is read as four asterisks: a mark that closes right
                // after a sign, with a letter after it, closes nothing. The sign
                // goes out of it, as one at its beginning does.
                let joined = |w: Option<&Word>, first: bool| match w {
                    Some(Word::Text(t, _)) => if first { t.chars().next() } else { t.chars().next_back() }.is_some_and(char::is_alphanumeric),
                    _ => false,
                };
                let leans = own.iter().any(Round::leans) && !look.code;
                let out: Vec<Round> = own.iter().filter(|r| !r.leans()).cloned().collect();
                let mut middle = core;
                let mut ends = ("", "");
                if leans && lead.is_empty() && joined(n.checked_sub(1).and_then(|n| words.get(n)), false) {
                    let at = core.find(|c| !is_mark(c)).unwrap_or(0);
                    (ends.0, middle) = middle.split_at(at);
                }
                if leans && tail.is_empty() && joined(words.get(n + 1), true) {
                    let at = middle.rfind(|c| !is_mark(c)).map_or(middle.len(), |i| i + middle[i..].chars().next().map_or(1, char::len_utf8));
                    (middle, ends.1) = middle.split_at(at);
                }
                put(&mut runs, ends.0, &out);
                put(&mut runs, middle, &own);
                put(&mut runs, ends.1, &out);
                put(&mut runs, tail, &both(beside(words.get(n + 1))));
            }
        }
    }
    let mut out = String::new();
    let mut open: Vec<Round> = Vec::new();
    let mut space = String::new();
    let shut = |out: &mut String, open: &mut Vec<Round>, to: usize| {
        while open.len() > to {
            if let Some(r) = open.pop() {
                out.push_str(&r.close());
            }
        }
    };
    let whole: Vec<String> = runs.iter().map(|(t, _)| t.clone()).collect();
    for (n, (text, round)) in runs.iter().enumerate() {
        if text.starts_with(LINE) {
            shut(&mut out, &mut open, 0);
            space.clear();
            out.push_str(if place == In::Cell { "<br>" } else { "\n" });
            continue;
        }
        let same = open.iter().zip(round).take_while(|(a, b)| a == b).count();
        shut(&mut out, &mut open, same);
        out.push_str(&std::mem::take(&mut space));
        let body = text.trim_start();
        let lead = &text[..text.len() - body.len()];
        let word = body.trim_end();
        if word.is_empty() {
            space.push_str(lead);
            continue;
        }
        out.push_str(lead);
        for r in &round[same..] {
            if matches!(r, Round::Code) {
                break;
            }
            out.push_str(r.open());
            open.push(r.clone());
        }
        if round.contains(&Round::Code) {
            // One run of code is written whole, in as many ticks as it needs.
            let most = word.split(|c| c != '`').map(str::len).max().unwrap_or(0);
            let ticks = "`".repeat(most + 1);
            let pad = if word.starts_with('`') || word.ends_with('`') { " " } else { "" };
            let word = if place == In::Cell { word.replace('|', "\\|") } else { word.to_string() };
            out.push_str(&format!("{ticks}{pad}{word}{pad}{ticks}"));
        } else if let Some(whole) = word.strip_prefix(WHOLE) {
            out.push_str(&if place == In::Cell { whole.replace('|', "\\|") } else { whole.to_string() });
        } else {
            let after: String = whole[n + 1..].iter().take_while(|t| !t.starts_with(LINE)).map(String::as_str).collect();
            escape(word, &after, place, &mut out);
        }
        space.push_str(&body[word.len()..]);
    }
    shut(&mut out, &mut open, 0);
    out.trim_end().to_string()
}

/// Words that markdown would read as a mark, with a backslash before them, and
/// no others: an escape nobody needed is a thing to be cleaned up. `after` is
/// what follows them on their line, and `out` what stands before.
fn escape(text: &str, after: &str, place: In, out: &mut String) {
    let line_start = out.rfind('\n').map_or(0, |i| i + 1);
    let begins = (place == In::Lines || place == In::Middle && line_start > 0) && out[line_start..].trim().is_empty();
    let chars: Vec<char> = text.chars().collect();
    let from = |n: usize| -> String { chars[n..].iter().collect::<String>() + after };
    if begins {
        let sharps = chars.iter().take_while(|c| **c == '#').count();
        let digits = chars.iter().take_while(|c| c.is_ascii_digit()).count();
        let spaced = |n: usize| chars.get(n).is_none_or(|c| c.is_whitespace());
        if (1..=6).contains(&sharps) && spaced(sharps) || matches!(chars[0], '-' | '+') && spaced(1) || chars[0] == '>' || text.starts_with("---") || text.starts_with(":::") || text.starts_with("===") {
            out.push('\\');
        } else if (1..=9).contains(&digits) && matches!(chars.get(digits), Some('.' | ')')) && spaced(digits + 1) {
            out.extend(&chars[..digits]);
            out.push('\\');
            return escape_in(&chars[digits..], &from, digits, place, out);
        }
    }
    escape_in(&chars, &from, 0, place, out)
}

fn escape_in(chars: &[char], from: &dyn Fn(usize) -> String, base: usize, place: In, out: &mut String) {
    for (n, &c) in chars.iter().enumerate() {
        let next = chars.get(n + 1).copied();
        let before = if n > 0 { Some(chars[n - 1]) } else { out.chars().next_back() };
        let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let spaced = |c: Option<char>| c.is_none_or(char::is_whitespace);
        let mark = match c {
            '\\' => next.is_some_and(|c| c.is_ascii_punctuation()),
            '*' => !(spaced(before) && spaced(next)),
            // Within a word it is a letter of a name.
            '_' => !(word(before) && word(next)) && !(spaced(before) && spaced(next)),
            '`' => true,
            '~' | '=' => next == Some(c) && before != Some(c),
            '<' => next.is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')),
            '[' => {
                let rest = from(base + n);
                rest.starts_with("[[") || rest.starts_with("[^") || rest.contains("](") || rest.contains("]:")
            }
            // Pandoc's rule, which the editor reads formulas by: two prices are
            // two prices.
            '$' => {
                let rest = from(base + n + 1);
                !spaced(rest.chars().next()) && rest.char_indices().any(|(i, c)| c == '$' && !rest[..i].ends_with(char::is_whitespace) && !rest[i + 1..].starts_with(|c: char| c.is_ascii_digit()))
            }
            '|' => place == In::Cell,
            '&' => {
                let rest = from(base + n + 1);
                rest.find(';').is_some_and(|i| i > 0 && i < 10 && rest[..i].trim_start_matches('#').chars().all(|c| c.is_ascii_alphanumeric()))
            }
            _ => false,
        };
        if mark {
            out.push('\\');
        }
        out.push(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn md(html: &str) -> String {
        markdown(&read(html))
    }

    #[test]
    fn a_page_keeps_what_was_seen_of_it() {
        let html = "<meta charset='utf-8'><h2 style=\"color: rgb(0,0,0); font-weight: 600\">A <b>head</b></h2><p>One <strong>two</strong>, <em>three</em> and <a href=\"https://a.b/c\"><b>four</b></a>.<br>Next&nbsp;line <code>x|y</code> <del>gone</del></p>\n<ul>\n<li>a</li><li>b<ol start=\"3\"><li>c</li><li><p>d</p><p>more</p></li></ol></li></ul><hr><blockquote><p>q</p><p>r</p></blockquote><pre><code class=\"language-rust\">fn a() {\n    1\n}\n</code></pre>";
        assert_eq!(md(html), "## A head\n\nOne **two**, *three* and [**four**](https://a.b/c).\nNext line `x|y` ~~gone~~\n\n- a\n- b\n    3. c\n    4. d\n\n        more\n\n---\n\n> q\n>\n> r\n\n```rust\nfn a() {\n    1\n}\n```");
    }

    #[test]
    fn what_a_page_hides_stays_there() {
        let html = "<style>.x{color:red}</style><script>track()</script><p>Seen<span style='display:none'>hidden</span><span class=\"sr-only\">read out</span><img src=\"https://t.co/p.gif\" width=\"1\" height=\"1\"><img src=\"https://t.co/q.gif\" style=\"width:1px\"><img src=\"data:image/png;base64,AAAA\" alt=\"x\"><span aria-hidden=\"true\">#</span></p><p><img src=\"https://a.b/pic.png\" alt=\"A [pic]\"></p><p>Go <a href=\"javascript:x()\">there</a> <a href=\"/on/this/site\">here</a> <a href=\"https://www.google.com/url?q=https%3A%2F%2Fc.d%2Fe&sa=D\">out</a></p>";
        assert_eq!(md(html), "Seen\n\n![A pic](https://a.b/pic.png)\n\nGo there here [out](https://c.d/e)");
    }

    #[test]
    fn google_docs() {
        let html = "<meta charset='utf-8'><b style=\"font-weight:normal;\" id=\"docs-internal-guid-1\"><h1 dir=\"ltr\"><span style=\"font-size:20pt;font-weight:400;\">Title</span></h1><p dir=\"ltr\"><span style=\"font-weight:400;\">Plain </span><span style=\"font-weight:700;font-style:italic;\">both</span><span style=\"font-weight:400;\"> and </span><a href=\"https://a.b/\" style=\"text-decoration:none;\"><span style=\"text-decoration:underline;color:#1155cc\">a link</span></a></p><ul><li dir=\"ltr\" aria-level=\"1\"><p role=\"presentation\"><span>one</span></p></li><ul><li aria-level=\"2\"><p><span>under</span></p></li></ul><li role=\"checkbox\" aria-checked=\"true\"><img src=\"data:image/png;base64,AA\" alt=\"checked\"><p><span style=\"text-decoration:line-through\">done</span></p></li></ul></b><br class=\"Apple-interchange-newline\">";
        assert_eq!(md(html), "# Title\n\nPlain ***both*** and [a link](https://a.b/)\n\n- one\n    - under\n- [x] ~~done~~");
    }

    #[test]
    fn word() {
        let html = "<html xmlns:o=\"urn:schemas-microsoft-com:office:office\"><head><style><!-- p.MsoNormal {margin:0} .Strong1 {font-weight:bold} --></style></head><body><!--StartFragment--><h1>Report<o:p></o:p></h1><p class=MsoNormal>Some <b>bold</b> <span class=Strong1>class</span> words.<o:p></o:p></p><p class=MsoListParagraphCxSpFirst style='text-indent:-.25in;mso-list:l0 level1 lfo1'><![if !supportLists]><span style='font-family:Symbol;mso-list:Ignore'>·<span style='font:7.0pt \"Times New Roman\"'>&nbsp;&nbsp; </span></span><![endif]>first</p><p class=MsoListParagraphCxSpMiddle style='mso-list:l0 level2 lfo1'><span style='mso-list:Ignore'>a.<span>&nbsp; </span></span>second</p><p class=MsoListParagraphCxSpLast style='mso-list:l1 level1 lfo2'><span style='mso-list:Ignore'>2.</span>third</p><!--EndFragment--></body></html>";
        assert_eq!(md(html), "# Report\n\nSome **bold** **class** words.\n\n- first\n    1. second\n\n2. third");
    }

    #[test]
    fn excel_and_a_table_on_a_page() {
        let html = "<html><head><style>.xl65 {font-weight:700;} .xl66 {text-align:right;}</style></head><body><table border=0><!--StartFragment--><col width=87><tr height=21><td class=xl65>Name</td><td class=xl65>a|b</td></tr><tr><td>Ann <b>B</b></td><td class=xl66>1,200</td></tr><tr><td></td><td></td></tr><!--EndFragment--></table></body></html>";
        assert_eq!(md(html), "| Name | a\\|b |\n| --- | ---: |\n| Ann **B** | 1,200 |");
        let html = "<table><thead><tr><th rowspan=2>a</th><th colspan=2>b</th></tr><tr><th>c</th><th>d</th></tr></thead><tbody><tr><td><p>1</p><p>2</p></td><td><ul><li>x</li><li>y</li></ul></td><td>3</td></tr></tbody></table>";
        assert_eq!(md(html), "| a | b |  |\n| --- | --- | --- |\n|  | c | d |\n| 1<br>2 | • x<br>• y | 3 |");
        // One a page is laid out with is no table.
        assert_eq!(md("<table><tr><td><h2>In</h2><p>it</p></td><td>side</td></tr></table>"), "## In\n\nit\n\nside");
        assert_eq!(md("<table><tr><td>one <b>cell</b></td></tr></table>"), "one **cell**");
    }

    #[test]
    fn marks_lean_on_letters() {
        assert_eq!(md("<p>a<b> b </b>c <i>d</i><b><i>e</i></b></p>"), "a **b** c *d****e***");
        assert_eq!(md("<p><b>好。</b>后面</p>"), "**好**。后面");
        assert_eq!(md("<p>前<b>“中”</b>后</p>"), "前“**中**”后");
        assert_eq!(md("<p><b>End.</b> Next</p>"), "**End.** Next");
        assert_eq!(md("<p><b>one </b><b><i>two</i></b> three</p>"), "**one *two*** three");
        assert_eq!(md("<p><code>a `b`</code> <kbd>⌘K</kbd></p>"), "`` a `b` `` `⌘K`");
        assert_eq!(md("<p>H<sub>2</sub>O <u>under</u> <mark>seen</mark></p>"), "H<sub>2</sub>O <u>under</u> ==seen==");
    }

    #[test]
    fn words_that_look_like_marks_stay_words() {
        assert_eq!(md("<p>2 * 3 *4* snake_case _x_ $5 and $10 `t` &lt;b&gt; [a](b) a &amp; b</p><p># no head</p><p>1. no list</p><p>- nor this</p><p>&gt; quote</p>"), "2 * 3 \\*4\\* snake_case \\_x\\_ $5 and $10 \\`t\\` \\<b> \\[a](b) a & b\n\n\\# no head\n\n1\\. no list\n\n\\- nor this\n\n\\> quote");
        assert_eq!(md("<p>It is $x$ here</p>"), "It is \\$x$ here");
    }

    #[test]
    fn formulas_are_the_latex_they_were_written_as() {
        let katex = "<p>So <span class=\"katex\"><span class=\"katex-mathml\"><math><semantics><mrow><mi>x</mi></mrow><annotation encoding=\"application/x-tex\">x^2 &lt; 1</annotation></semantics></math></span><span class=\"katex-html\" aria-hidden=\"true\">x2</span></span> holds.</p>";
        assert_eq!(md(katex), "So $x^2 < 1$ holds.");
        let wiki = "<p><span class=\"mwe-math-element\"><span style=\"display: none;\"><math alttext=\"a\"><mi>a</mi></math></span><img src=\"https://w/x.svg\" class=\"mwe-math-fallback-image-inline\" alt=\"{\\displaystyle a_{1}}\"></span></p>";
        assert_eq!(md(wiki), "$a_{1}$");
    }

    #[test]
    fn github() {
        let html = "<ul class=\"contains-task-list\"><li class=\"task-list-item\"><input type=\"checkbox\" checked disabled> done</li><li class=\"task-list-item\"><input type=\"checkbox\"> not</li></ul><div class=\"highlight highlight-source-shell\"><pre># install\nbrew x</pre></div><h2>Use<a class=\"anchor\" aria-hidden=\"true\" href=\"#use\"><svg><path/></svg></a></h2>";
        assert_eq!(md(html), "- [x] done\n- [ ] not\n\n```shell\n# install\nbrew x\n```\n\n## Use");
        // A sharp in code is the code's.
        assert!(formatted(html, "done\nnot\n# install\nbrew x\nUse").is_some());
    }

    #[test]
    fn a_heading_that_is_only_larger_is_one() {
        let html = "<p><b><span style='font-size:18pt'>Bread</span></b></p><p><span style='font-size:12pt'>Mix the flour and the water and leave it.</span></p><p><b><span style='font-size:14pt'>Bake</span></b></p><p style='font-size:12pt'>Hot, and <b>not</b> long.</p>";
        assert_eq!(md(html), "# Bread\n\nMix the flour and the water and leave it.\n\n## Bake\n\nHot, and **not** long.");
        // One line by itself is as large as it is.
        assert_eq!(md("<p style='font-size:40px'><b>Big</b></p>"), "**Big**");
    }

    #[test]
    fn lines_of_code_are_a_block() {
        let html = "<p>Then run</p><p style='margin:0'><span style='font-family:Courier New'>cargo test</span></p><p><span style='font-family:Courier New'>cargo run</span></p><p>and <b>wait</b>.</p>";
        assert_eq!(markdown(&formatted(html, "Then run\ncargo test\ncargo run\nand wait.").unwrap()), "Then run\n\n```\ncargo test\ncargo run\n```\n\nand **wait**.");
    }

    #[test]
    fn words_are_taken_where_they_are_the_better_of_the_two() {
        // Markdown as it is written, on a page that shows it so or beside what an
        // app made of it.
        assert!(formatted("<pre style=\"white-space: pre-wrap\"># Head\n\nWords</pre>", "# Head\n\nWords").is_none());
        assert!(formatted("<h1>Head</h1><p>a <b>b</b></p>", "# Head\n\na **b**").is_none());
        // An editor of code's lines.
        assert!(formatted("<div style=\"font-family: Menlo, monospace; white-space: pre;\"><div><span style=\"font-family: Menlo\">let</span></div><div><span style=\"font-family: Menlo\">b</span></div></div>", "let\nb").is_none());
        // Nothing to keep, and a word of code taken from a page.
        assert!(formatted("<p>Only</p><p>words</p>", "Only\n\nwords").is_none());
        assert!(formatted("<pre>cargo test</pre>", "cargo test").is_none());
        assert!(formatted("<p>a <b>b</b></p>", "a b").is_some());
        assert!(formatted("<pre>one\ntwo</pre>", "one\ntwo").is_some());
    }

    #[test]
    fn a_list_of_another_kind_is_another_list() {
        assert_eq!(md("<ol><li>a<ul><li>b</li></ul></li></ol><ul><li>c</li><li>d</li></ul>"), "1. a\n    - b\n\n- c\n- d");
    }

    #[test]
    fn broken_markup_is_read_all_the_same() {
        for html in ["", "<", "<p", "<ul><li><ul></li>", "</p></p>", "<table><tr><td rowspan=9 colspan=900>x<td>y", "<a href=", "<p><b><i>x</b></i>", "<li>alone</li>", "<math>", "<img>"] {
            let _ = md(html);
        }
        assert_eq!(md("<li>alone</li>"), "alone");
    }
}
