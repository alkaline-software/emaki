//! Markdown as the HTML a copy of it puts on the clipboard, for a letter, a
//! Word document or a page of notes to take its looks from.
//!
//! It goes into another's document, under that one's style, so what it says is
//! what the words are (a heading, a list, bold) and never how large or in what
//! face. The few looks that are lost without a style sheet, a table's lines,
//! code's face, a highlight's wash, are said on the tag itself, which is the one
//! place every app reads. A task is a sign before its words and a formula the
//! LaTeX it is written in: a letter's reader sees neither a page's boxes nor a
//! picture written into its text.

use std::path::Path;

use super::html::Width;
use super::read::{self as reading, Align, Block, Doc, Inline, Mark, Pic};
use super::web::{callout_name, esc};
use super::{Links, Text};
use crate::math::Dialect;

/// How much of pictures on the disk a copy carries, before a picture is its
/// words.
const PICTURES: usize = 3 << 20;

const MONO: &str = "font-family: Menlo, Consolas, monospace";

struct Writer<'a> {
    doc: &'a Doc,
    room: usize,
    out: String,
}

impl Writer<'_> {
    fn round(&mut self, open: &str, words: &[Inline], close: &str) {
        self.out.push_str(open);
        self.words(words);
        self.out.push_str(close);
    }

    fn words(&mut self, words: &[Inline]) {
        for w in words {
            match w {
                Inline::Text(t) => self.out.push_str(&esc(t)),
                Inline::Code(t) => self.out += &format!("<code style=\"{MONO}\">{}</code>", esc(t)),
                Inline::Math(m, apart) => self.out += &esc(&if *apart { format!("$${m}$$") } else { format!("${m}$") }),
                Inline::Break => self.out.push_str("<br>"),
                Inline::Marked(mark, inner) => {
                    let (open, close) = match mark {
                        Mark::Strong => ("<b>".to_string(), "</b>"),
                        Mark::Em => ("<i>".to_string(), "</i>"),
                        Mark::Strike => ("<s>".to_string(), "</s>"),
                        Mark::Underline => ("<u>".to_string(), "</u>"),
                        Mark::Highlight => ("<span style=\"background-color: #F7E2B0\">".to_string(), "</span>"),
                        Mark::Code => (format!("<code style=\"{MONO}\">"), "</code>"),
                        Mark::Sub => ("<sub>".to_string(), "</sub>"),
                        Mark::Sup => ("<sup>".to_string(), "</sup>"),
                        Mark::Small => ("<small>".to_string(), "</small>"),
                        Mark::Ink(r, g, b) => (format!("<span style=\"color: #{r:02X}{g:02X}{b:02X}\">"), "</span>"),
                        Mark::Wash(r, g, b) => (format!("<span style=\"background-color: #{r:02X}{g:02X}{b:02X}\">"), "</span>"),
                    };
                    self.round(&open, inner, close);
                }
                Inline::Link(Some(url), inner) => self.round(&format!("<a href=\"{}\">", esc(url)), inner, "</a>"),
                // One that leads to a file beside this one leads nowhere from there.
                Inline::Link(None, inner) | Inline::Jump(_, _, inner) => self.words(inner),
                Inline::Picture(p) => self.picture(p),
                Inline::Card(c) => self.out.push_str(&esc(&c.title)),
                Inline::Note(n, _) => self.out += &format!("<sup>{n}</sup>"),
            }
        }
    }

    fn picture(&mut self, p: &Pic) {
        let src = match p.found.map(|n| &self.doc.pictures[n]) {
            Some(pic) if pic.bytes.len() <= self.room => {
                self.room -= pic.bytes.len();
                format!("data:{};base64,{}", pic.mime(), reading::base64(&pic.bytes))
            }
            None if p.address => p.src.clone(),
            _ => return self.out.push_str(&esc(&p.alt)),
        };
        let width = match p.width {
            Some(Width::Px(w)) => format!(" width=\"{w}\""),
            _ => String::new(),
        };
        self.out += &format!("<img src=\"{}\" alt=\"{}\"{width}>", esc(&src), esc(&p.alt));
    }

    fn blocks(&mut self, blocks: &[Block]) {
        for b in blocks {
            self.block(b);
        }
    }

    fn block(&mut self, b: &Block) {
        match b {
            Block::Para(words) => self.round("<p>", words, "</p>\n"),
            Block::Heading(n, words) => self.round(&format!("<h{n}>"), words, &format!("</h{n}>\n")),
            Block::Quote(inner) => {
                self.out.push_str("<blockquote>\n");
                self.blocks(inner);
                self.out.push_str("</blockquote>\n");
            }
            Block::Callout(kind, title, inner) => {
                self.out += &format!("<blockquote>\n<p><b>{}</b></p>\n", esc(if title.is_empty() { callout_name(kind) } else { title }));
                self.blocks(inner);
                self.out.push_str("</blockquote>\n");
            }
            Block::Code { lang, text } => {
                let class = if lang.is_empty() { String::new() } else { format!(" class=\"language-{}\"", esc(lang)) };
                self.out += &format!("<pre style=\"{MONO}\"><code{class}>{}</code></pre>\n", esc(text));
            }
            Block::Math(m) => self.out += &format!("<p>{}</p>\n", esc(&format!("$${}$$", m.trim()))),
            Block::List { start, items } => {
                let (open, close) = match start {
                    Some(n) if *n != 1 => (format!("<ol start=\"{n}\">\n"), "</ol>\n"),
                    Some(_) => ("<ol>\n".to_string(), "</ol>\n"),
                    None => ("<ul>\n".to_string(), "</ul>\n"),
                };
                self.out.push_str(&open);
                for item in items {
                    self.out.push_str("<li>");
                    if let Some(done) = item.task {
                        self.out.push_str(if done { "☑ " } else { "☐ " });
                    }
                    match &item.blocks[..] {
                        [Block::Para(words), rest @ ..] => {
                            self.words(words);
                            if !rest.is_empty() {
                                self.out.push('\n');
                            }
                            self.blocks(rest);
                        }
                        all => self.blocks(all),
                    }
                    self.out.push_str("</li>\n");
                }
                self.out.push_str(close);
            }
            Block::Table { aligns, head, rows } => {
                let align = |i: usize| match aligns.get(i) {
                    Some(Align::Center) => " align=\"center\"",
                    Some(Align::Right) => " align=\"right\"",
                    _ => " align=\"left\"",
                };
                self.out.push_str("<table border=\"1\" cellspacing=\"0\" cellpadding=\"6\" style=\"border-collapse: collapse\">\n");
                for (tag, row) in std::iter::once(("th", head)).chain(rows.iter().map(|r| ("td", r))) {
                    self.out.push_str("<tr>");
                    for (i, cell) in row.iter().enumerate() {
                        self.round(&format!("<{tag}{}>", align(i)), cell, &format!("</{tag}>"));
                    }
                    self.out.push_str("</tr>\n");
                }
                self.out.push_str("</table>\n");
            }
            Block::Rule => self.out.push_str("<hr>\n"),
            Block::Picture(p, _) | Block::Leaf(p) => {
                self.out.push_str("<p>");
                self.picture(p);
                self.out.push_str("</p>\n");
            }
            Block::Card(c) => self.out += &format!("<p>{}</p>\n", esc(&c.title)),
            Block::Placed(align, inner) => {
                let side = match align {
                    Align::Center => "center",
                    Align::Right => "right",
                    Align::Left => "left",
                };
                self.out += &format!("<div align=\"{side}\">\n");
                self.blocks(inner);
                self.out.push_str("</div>\n");
            }
            Block::Beside(cells) => cells.iter().for_each(|(_, inner)| self.blocks(inner)),
            Block::Quiet(inner) => self.blocks(inner),
            Block::Page => {}
        }
    }
}

/// A stretch of a text as HTML. `alone` is words of one line, which come into a
/// line of another's.
pub fn html(text: &str, path: &Path, links: &dyn Links, quarto: bool, alone: bool) -> String {
    let doc = reading::read(&Text { text, title: "", path, links, quarto, math: Dialect::Tex }, false, &[], 0);
    let mut w = Writer { doc: &doc, room: PICTURES, out: "<meta charset=\"utf-8\">".into() };
    match &doc.blocks[..] {
        [Block::Para(words)] if alone => w.words(words),
        all => w.blocks(all),
    }
    if !doc.notes.is_empty() {
        w.out.push_str("<hr>\n");
        for (n, note) in doc.notes.iter().enumerate() {
            match &note[..] {
                [Block::Para(words), rest @ ..] => {
                    w.round(&format!("<p><sup>{}</sup> ", n + 1), words, "</p>\n");
                    w.blocks(rest);
                }
                all => w.blocks(all),
            }
        }
    }
    w.out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::Beside;

    fn of(text: &str, alone: bool) -> String {
        html(text, Path::new("/nowhere/a.md"), &Beside, false, alone).trim_start_matches("<meta charset=\"utf-8\">").trim_end().to_string()
    }

    #[test]
    fn a_copy_says_what_its_words_are() {
        assert_eq!(of("some **bold** [link](https://a.b)", true), "some <b>bold</b> <a href=\"https://a.b\">link</a>");
        assert_eq!(of("# Head\n\nOne *two*", false), "<h1>Head</h1>\n<p>One <i>two</i></p>");
        assert_eq!(of("- a\n    - b\n- [x] c", false), "<ul>\n<li>a\n<ul>\n<li>b</li>\n</ul>\n</li>\n<li>☑ c</li>\n</ul>");
        let table = of("| a | b |\n| --- | ---: |\n| 1 | 2 |", false);
        assert!(table.contains("<table border=\"1\"") && table.contains("<td align=\"right\">2</td>"), "{table}");
    }

    #[test]
    fn what_goes_out_comes_back_as_it_was() {
        for text in ["## Head\n\nOne **two *three*** ~~four~~ `five`\nsix\n\n- a\n    - b\n        1. c\n- d\n\n> quote\n>\n> more\n\n```rust\nlet a = \"<b>\";\n```\n\n| a | b |\n| --- | :---: |\n| 1 | *2* |\n\n---\n\nend [link](https://a.b/c)", "3. three\n4. four", "中文**粗体**和*斜体*"] {
            assert_eq!(crate::pasted::markdown(&crate::pasted::read(&of(text, false))), text);
        }
    }

    #[test]
    fn a_picture_that_is_not_there_is_its_words() {
        assert_eq!(of("![A pier](pier.png)", false), "<p>A pier</p>");
        assert_eq!(of("![A pier](https://a.b/pier.png)", false), "<p><img src=\"https://a.b/pier.png\" alt=\"A pier\"></p>");
    }
}
