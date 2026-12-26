//! The parts of a file nobody changed, written back as they were. (Studio addition.)
//!
//! The model holds what the engine works with, and a style sheet, a theme, the lists or the
//! settings written from it alone come out poorer than they were read: a color's link to the
//! theme, a table style's paragraph spacing, each script's font. So the file's own text of these
//! parts is kept, with what this writer would have made of them on the day they were read. At a
//! save, what the writer makes now is laid beside that: a part, a style or a list it makes the
//! same is one nobody touched, and goes back in the file's own words.

use std::sync::Arc;

use wordcraft_doc::Document;

use crate::package::{ContentTypes, Package, Rels, rt};
use crate::write::{self, PartRels};

const FONT_TABLE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/fontTable";
const WEB_SETTINGS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/webSettings";
/// Most parts a font table may bring with it (the faces embedded in the file).
const MAX_FONTS: usize = 256;

fn key(name: &str) -> String {
    format!("wordcraft:kept.{name}")
}

/// What this writer makes of a part, to tell whether anything in it changed.
fn made(doc: &Document, name: &str) -> Vec<u8> {
    match name {
        "styles" => write::styles_xml(doc),
        "numbering" => write::numbering_xml(doc),
        "theme" => write::theme_xml(doc),
        // The notes' separators and the template are put in as they are when it is written.
        "settings" => [write::settings_xml(doc, false, false, None), doc.settings.attached_template.clone().unwrap_or_default().into_bytes()].concat(),
        _ => Vec::new(),
    }
}

/// Keeps what is to go back as it was, once a file is read.
pub(crate) fn keep(doc: &mut Document, pkg: &Package, root: &Rels, main: &Rels) {
    let text = |rels: &Rels, kind: &str| {
        let part = rels.by_type(kind).filter(|r| !r.external)?.target.clone();
        let bytes = pkg.get(&part)?;
        // A part written by the strict standard has other names for everything.
        let ours = std::str::from_utf8(bytes).is_ok_and(|t| !t.contains("purl.oclc.org"));
        ours.then(|| (part, bytes.to_vec()))
    };
    for (name, kind) in [("styles", rt::STYLES), ("numbering", rt::NUMBERING), ("theme", rt::THEME), ("settings", rt::SETTINGS)] {
        let Some((part, bytes)) = text(main, kind) else { continue };
        // One that points at others would point at nothing here; the settings' one is written anew.
        if name != "settings" && !pkg.rels(&part).list.is_empty() {
            continue;
        }
        let made = made(doc, name);
        doc.passthrough.insert(key(name), Arc::new(bytes));
        doc.passthrough.insert(key(&format!("{name}.made")), Arc::new(made));
    }
    if let Some((_, bytes)) = text(root, rt::APP) {
        doc.passthrough.insert(key("app"), Arc::new(bytes));
    }
    if let Some((_, bytes)) = text(root, rt::CORE) {
        doc.passthrough.insert(key("core"), Arc::new(bytes));
    }
    if let Some((part, bytes)) = text(main, WEB_SETTINGS)
        && pkg.rels(&part).list.is_empty()
    {
        doc.passthrough.insert(key("webSettings"), Arc::new(bytes));
    }
    if let Some((part, bytes)) = text(main, FONT_TABLE) {
        let types = ContentTypes::read(pkg);
        let mut fonts = String::new();
        let mut whole = true;
        for rel in &pkg.rels(&part).list {
            let file = rel.target.rsplit('/').next().unwrap_or("");
            match pkg.get(&rel.target) {
                Some(font) if !rel.external && fonts.lines().count() < MAX_FONTS && !file.is_empty() => {
                    let ct = types.of(&rel.target).unwrap_or("application/vnd.openxmlformats-officedocument.obfuscatedFont");
                    fonts.push_str(&format!("{}\t{}\t{file}\t{ct}\n", rel.id, rel.kind));
                    doc.passthrough.insert(key(&format!("font.{file}")), Arc::new(font.to_vec()));
                }
                _ => whole = false,
            }
        }
        if whole {
            doc.passthrough.insert(key("fontTable"), Arc::new(bytes));
            doc.passthrough.insert(key("fonts"), Arc::new(fonts.into_bytes()));
        }
    }
}

fn kept<'d>(doc: &'d Document, name: &str) -> Option<&'d str> {
    std::str::from_utf8(doc.passthrough.get(&key(name))?).ok().map(|t| t.trim_start_matches('\u{FEFF}'))
}

/// A part to be written: the file's own where nothing in it changed, the file's own with what
/// changed in it, or `now`, what this writer makes of it.
pub(crate) fn part(doc: &Document, name: &str, now: Vec<u8>) -> Vec<u8> {
    let own = || {
        let (own, before) = (kept(doc, name)?, doc.passthrough.get(&key(&format!("{name}.made")))?);
        let after = made(doc, name);
        match name {
            "settings" => {
                let now = std::str::from_utf8(&now).ok()?;
                (after == **before).then(|| settings(own, now)).flatten().or_else(|| changed_settings(own, std::str::from_utf8(before).ok()?, std::str::from_utf8(&after).ok()?, now))
            }
            _ if after == **before => Some(own.to_string()),
            "styles" => merged(own, std::str::from_utf8(before).ok()?, std::str::from_utf8(&now).ok()?, &[("w:style", "w:styleId")]),
            "numbering" => merged(own, std::str::from_utf8(before).ok()?, std::str::from_utf8(&now).ok()?, &[("w:abstractNum", "w:abstractNumId"), ("w:num", "w:numId")]),
            _ => None,
        }
    };
    own().map(String::into_bytes).unwrap_or(now)
}

/// The file's settings, with the parts that name others as they are named now.
fn settings(own: &str, now: &str) -> Option<String> {
    let (own, now) = (Xml::of(own)?, Xml::of(now)?);
    const NAMES: [&str; 3] = ["w:footnotePr", "w:endnotePr", "w:attachedTemplate"];
    let find = |x: &Xml<'_>, tag: &str| x.children.iter().find(|(t, _)| *t == tag).map(|(_, text)| text.to_string());
    let mut out = String::from(own.head);
    // The notes' separators where the file named none stand before its switches for older
    // documents, as the standard has them; a template it had none of has no such place.
    let new: String = NAMES[..2].iter().filter(|tag| find(&own, tag).is_none()).filter_map(|tag| find(&now, tag)).filter(|text| text.contains("w:id=")).collect();
    let compat = own.children.iter().any(|(tag, _)| *tag == "w:compat");
    if (!new.is_empty() && !compat) || (find(&own, NAMES[2]).is_none() && find(&now, NAMES[2]).is_some()) {
        return None;
    }
    for (tag, text) in &own.children {
        if *tag == "w:compat" {
            out.push_str(&new);
        }
        if NAMES.contains(tag) {
            out.push_str(&find(&now, tag).unwrap_or_default());
        } else if text.contains("r:id=") {
            return None;
        } else {
            out.push_str(text);
        }
    }
    out.push_str(own.tail);
    Some(out)
}

/// The settings with those that changed as they are now, those that did not in the file's own words,
/// and those only the file has where they stood. One switch turned lost every setting the model has
/// none of. `before` and `after` are what the writer made of them as they were read and makes now.
fn changed_settings(own: &str, before: &str, after: &str, now: &str) -> Option<String> {
    // The standard's order, which a new one goes in by.
    const ORDER: [&str; 26] = [
        "w:zoom", "w:displayBackgroundShape", "w:mirrorMargins", "w:attachedTemplate", "w:linkStyles", "w:mailMerge", "w:trackRevisions", "w:documentProtection", "w:defaultTabStop", "w:autoHyphenation",
        "w:consecutiveHyphenLimit", "w:hyphenationZone", "w:doNotHyphenateCaps", "w:evenAndOddHeaders", "w:drawingGridHorizontalSpacing", "w:drawingGridVerticalSpacing", "w:characterSpacingControl", "w:footnotePr",
        "w:endnotePr", "w:compat", "w:docVars", "w:rsids", "m:mathPr", "w:themeFontLang", "w:clrSchemeMapping", "w:shapeDefaults",
    ];
    let (own, before, after, now) = (Xml::of(own)?, Xml::of(before)?, Xml::of(after)?, Xml::of(now)?);
    let find = |x: &Xml<'_>, tag: &str| x.children.iter().find(|(t, _)| *t == tag).map(|(_, text)| text.to_string());
    let made = |tag: &str| now.children.iter().any(|(t, _)| *t == tag) || before.children.iter().any(|(t, _)| *t == tag);
    let points = |text: &str| text.contains("r:id=");
    let mut out: Vec<(String, String)> = Vec::new();
    for (tag, text) in &own.children {
        let same = find(&before, tag) == find(&after, tag);
        // The notes' separators are said as the notes are written now.
        let asked = matches!(*tag, "w:footnotePr" | "w:endnotePr") || points(text) || (made(tag) && !same);
        if !asked {
            out.push(((*tag).to_string(), (*text).to_string()));
        } else if let Some(text) = find(&now, tag) {
            out.push(((*tag).to_string(), text));
        }
    }
    for (tag, text) in &now.children {
        let new = find(&before, tag) != find(&after, tag) || matches!(*tag, "w:mailMerge" | "w:attachedTemplate") || (matches!(*tag, "w:footnotePr" | "w:endnotePr") && text.contains("w:id="));
        if !new || out.iter().any(|(t, _)| t == tag) {
            continue;
        }
        let rank = |tag: &str| ORDER.iter().position(|o| *o == tag);
        let mine = rank(tag)?;
        // Before the first of those that come after it.
        let at = out.iter().position(|(t, _)| rank(t).is_some_and(|r| r > mine)).unwrap_or(out.len());
        out.insert(at, ((*tag).to_string(), (*text).to_string()));
    }
    Some(format!("{}{}{}", head(own.head, now.head)?, out.into_iter().map(|(_, text)| text).collect::<String>(), own.tail))
}

/// `now`, each of its items that is as it was `before` in the file's own words, and with what
/// only the file has. An item is told by its tag and one attribute.
fn merged(own: &str, before: &str, now: &str, items: &[(&str, &str)]) -> Option<String> {
    let (own, before, now) = (Xml::of(own)?, Xml::of(before)?, Xml::of(now)?);
    let id = |tag: &str, text: &str| {
        let by = items.iter().find(|(t, _)| *t == tag)?.1;
        attribute(text, by)
    };
    let find = |x: &Xml<'_>, tag: &str, of: &Option<String>| x.children.iter().find(|(t, text)| *t == tag && id(t, text) == *of).map(|(_, text)| text.to_string());
    let mut out = head(own.head, now.head)?;
    // What only the file has stands before the items, as a list's pictures and the styles not in use do.
    let only: Vec<&(&str, &str)> = own.children.iter().filter(|(t, _)| id(t, "").is_none() && !items.iter().any(|(i, _)| i == t) && !now.children.iter().any(|(n, _)| n == t)).collect();
    let mut put = false;
    for (tag, text) in &now.children {
        let of = id(tag, text);
        if !put && items.iter().any(|(i, _)| i == tag) {
            only.iter().for_each(|(_, text)| out.push_str(text));
            put = true;
        }
        let same = find(&before, tag, &of).is_some_and(|b| b == *text);
        // A list is told by its number, which has to be the same one still.
        let theirs = find(&own, tag, &of).filter(|t| same && attribute(t.split("<w:numId ").nth(1).unwrap_or(""), "w:val") == attribute(text.split("<w:numId ").nth(1).unwrap_or(""), "w:val"));
        out.push_str(theirs.as_deref().unwrap_or(text));
    }
    if !put {
        only.iter().for_each(|(_, text)| out.push_str(text));
    }
    out.push_str(own.tail);
    Some(out)
}

/// The file's opening tag, with the names `now` uses that it does not declare.
fn head(own: &str, now: &str) -> Option<String> {
    let mut out = own.trim_end().strip_suffix('>')?.to_string();
    let root = now.rsplit('<').next()?;
    for (at, _) in root.match_indices("xmlns:") {
        let name = root[at..].split('=').next()?;
        let value = attribute(root, name)?;
        match attribute(own.rsplit('<').next()?, name) {
            None => out.push_str(&format!(" {name}=\"{value}\"")),
            // The same short name for something else: the two cannot be put together.
            Some(theirs) if theirs != value => return None,
            Some(_) => {}
        }
    }
    out.push('>');
    Some(out)
}

/// An attribute's value in the first tag of `text`, or in bare attributes.
fn attribute(text: &str, name: &str) -> Option<String> {
    let tag = &text[..text.find('>').unwrap_or(text.len())];
    let at = tag.match_indices(name).find(|(at, _)| (*at == 0 || tag[..*at].ends_with(char::is_whitespace)) && tag[at + name.len()..].trim_start().starts_with('='))?.0;
    let rest = tag[at + name.len()..].trim_start().strip_prefix('=')?.trim_start();
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    rest[1..].split(quote).next().map(str::to_string)
}

/// A part's text cut at its root's own elements.
struct Xml<'x> {
    /// To the end of the root's opening tag.
    head: &'x str,
    children: Vec<(&'x str, &'x str)>,
    tail: &'x str,
}

impl<'x> Xml<'x> {
    fn of(text: &'x str) -> Option<Xml<'x>> {
        let mut at = 0;
        // Past the declaration and any remark, to the root.
        loop {
            at += text.get(at..)?.find('<')?;
            match text.as_bytes().get(at + 1)? {
                b'?' | b'!' => at = skip(text, at)?,
                _ => break,
            }
        }
        let (_, end, closed) = tag(text, at)?;
        if closed {
            return None;
        }
        let head = &text[..end];
        let mut children = Vec::new();
        at = end;
        loop {
            at += text.get(at..)?.find('<')?;
            match text.as_bytes().get(at + 1)? {
                b'/' => return Some(Xml { head, children, tail: &text[at..] }),
                b'?' | b'!' => at = skip(text, at)?,
                _ => {
                    let (name, mut end, closed) = tag(text, at)?;
                    let mut deep = usize::from(!closed);
                    while deep > 0 {
                        end += text.get(end..)?.find('<')?;
                        match text.as_bytes().get(end + 1)? {
                            b'/' => {
                                deep -= 1;
                                end += text[end..].find('>')? + 1;
                            }
                            b'?' | b'!' => end = skip(text, end)?,
                            _ => {
                                let (_, to, closed) = tag(text, end)?;
                                deep += usize::from(!closed);
                                end = to;
                            }
                        }
                    }
                    children.push((name, &text[at..end]));
                    at = end;
                }
            }
        }
    }
}

/// Past a remark, a declaration or a block of plain text.
fn skip(text: &str, at: usize) -> Option<usize> {
    let end = if text[at..].starts_with("<!--") { "-->" } else if text[at..].starts_with("<![CDATA[") { "]]>" } else { ">" };
    Some(at + text[at..].find(end)? + end.len())
}

/// An opening tag's name, where it ends, and whether it closes itself.
fn tag(text: &str, at: usize) -> Option<(&str, usize, bool)> {
    let rest = &text[at + 1..];
    let name = &rest[..rest.find(|c: char| c.is_whitespace() || matches!(c, '/' | '>'))?];
    let mut quote = None;
    for (i, c) in rest.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if q == c => quote = None,
            (None, '>') => return Some((name, at + 1 + i + 1, rest[..i].ends_with('/'))),
            _ => {}
        }
    }
    None
}

/// The program's page of properties: the file's own, with the words counted now.
pub(crate) fn app(doc: &Document, now: Vec<u8>) -> Vec<u8> {
    let own = || {
        let own = kept(doc, "app")?;
        let words = doc.word_count().to_string();
        let Some((before, rest)) = own.split_once("<Words>") else { return Some(own.to_string()) };
        let (_, after) = rest.split_once("</Words>")?;
        Some(format!("{before}<Words>{words}</Words>{after}"))
    };
    own().map(String::into_bytes).unwrap_or(now)
}

/// The document's own properties, with those of the file's that are not in the model.
pub(crate) fn core(doc: &Document, now: Vec<u8>) -> Vec<u8> {
    let whole = || {
        let (own, text) = (Xml::of(kept(doc, "core")?)?, std::str::from_utf8(&now).ok()?);
        const KNOWN: [&str; 6] = ["cp:contentStatus", "cp:contentType", "cp:lastPrinted", "cp:version", "dc:identifier", "dc:language"];
        let more: String = own.children.iter().filter(|(tag, _)| KNOWN.contains(tag) && !text.contains(&format!("<{tag}"))).map(|(_, text)| *text).collect();
        let end = text.rfind("</")?;
        Some(format!("{}{more}{}", &text[..end], &text[end..]))
    };
    whole().map(String::into_bytes).unwrap_or(now)
}

/// The parts the model knows nothing of: name, bytes, content type and what each points at.
pub(crate) fn others(doc: &Document, rels: &mut PartRels) -> Vec<(String, Vec<u8>, String, PartRels)> {
    const WML: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.";
    let mut out = Vec::new();
    if let Some(text) = kept(doc, "webSettings") {
        rels.add(WEB_SETTINGS, "webSettings.xml", false);
        out.push(("word/webSettings.xml".into(), text.as_bytes().to_vec(), format!("{WML}webSettings+xml"), PartRels::default()));
    }
    if let (Some(text), Some(fonts)) = (kept(doc, "fontTable"), kept(doc, "fonts")) {
        let mut to = PartRels::default();
        for line in fonts.lines() {
            let mut of = line.split('\t');
            let (Some(id), Some(kind), Some(file), Some(ct)) = (of.next(), of.next(), of.next(), of.next()) else { continue };
            let Some(bytes) = doc.passthrough.get(&key(&format!("font.{file}"))) else { continue };
            to.add_with_id(id, kind, &format!("fonts/{file}"), false);
            out.push((format!("word/fonts/{file}"), bytes.to_vec(), ct.to_string(), PartRels::default()));
        }
        rels.add(FONT_TABLE, "fontTable.xml", false);
        out.push(("word/fontTable.xml".into(), text.as_bytes().to_vec(), format!("{WML}fontTable+xml"), to));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One setting turned, the rest are the file's own, and a new one stands where the standard has it.
    #[test]
    fn a_setting_turned_leaves_the_others() {
        let own = "<w:settings xmlns:w=\"m\"><w:view w:val=\"print\"/><w:zoom w:percent=\"90\"/><w:proofState/><w:defaultTabStop w:val=\"720\"/><w:compat><w:x/></w:compat><w:docVars/><w:rsids/><w:decimalSymbol w:val=\".\"/></w:settings>";
        let before = "<w:settings xmlns:w=\"m\"><w:zoom w:percent=\"100\"/><w:defaultTabStop w:val=\"720\"/><w:compat><w:y/></w:compat></w:settings>";
        let now = "<w:settings xmlns:w=\"m\"><w:zoom w:percent=\"100\"/><w:trackRevisions/><w:defaultTabStop w:val=\"400\"/><w:compat><w:y/></w:compat></w:settings>";
        assert_eq!(
            changed_settings(own, before, now, now).unwrap_or_default(),
            "<w:settings xmlns:w=\"m\"><w:view w:val=\"print\"/><w:zoom w:percent=\"90\"/><w:proofState/><w:trackRevisions/><w:defaultTabStop w:val=\"400\"/><w:compat><w:x/></w:compat><w:docVars/><w:rsids/><w:decimalSymbol w:val=\".\"/></w:settings>"
        );
    }

    #[test]
    fn only_what_changed_is_written_anew() {
        let own = "<?xml version=\"1.0\"?>\n<w:styles xmlns:w=\"m\" xmlns:x=\"y\">\n <w:latentStyles a=\"1>0\"><w:lsd/></w:latentStyles><w:style w:styleId=\"A\"><w:rsid/><w:b/></w:style>\n<w:style w:styleId=\"B\"><w:rsid/></w:style></w:styles>";
        let before = "<w:styles xmlns:w=\"m\"><w:style w:styleId=\"A\"><w:b/></w:style><w:style w:styleId=\"B\"/></w:styles>";
        let now = "<w:styles xmlns:w=\"m\" xmlns:v=\"z\"><w:style w:styleId=\"A\"><w:b/></w:style><w:style w:styleId=\"B\"><w:i/></w:style><w:style w:styleId=\"C\"/></w:styles>";
        let out = merged(own, before, now, &[("w:style", "w:styleId")]).unwrap_or_default();
        assert_eq!(
            out,
            "<?xml version=\"1.0\"?>\n<w:styles xmlns:w=\"m\" xmlns:x=\"y\" xmlns:v=\"z\"><w:latentStyles a=\"1>0\"><w:lsd/></w:latentStyles><w:style w:styleId=\"A\"><w:rsid/><w:b/></w:style><w:style w:styleId=\"B\"><w:i/></w:style><w:style w:styleId=\"C\"/></w:styles>"
        );
    }
}
