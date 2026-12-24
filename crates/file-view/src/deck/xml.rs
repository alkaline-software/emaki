//! XML as a tree that is written back as it was read: names with their
//! prefixes, values as they were escaped, text, comments and all. It is
//! for a deck's own parts (`keep.rs`), which a reader has already taken,
//! so what is not well formed is refused and nothing is repaired.

/// How deep a part's elements may stand in one another.
const DEPTH: usize = 400;

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    El(El),
    /// Text, a comment, an instruction: its bytes.
    Raw(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct El {
    pub name: String,
    /// Each value as it is written, still escaped.
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

/// A name without its prefix.
pub fn local(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, l)| l)
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

impl El {
    pub fn new(name: &str) -> Self {
        El { name: name.into(), ..Default::default() }
    }

    pub fn with(mut self, name: &str, value: impl Into<String>) -> Self {
        self.attrs.push((name.into(), value.into()));
        self
    }

    pub fn is(&self, name: &str) -> bool {
        local(&self.name) == name
    }

    /// An attribute by its whole name.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// An attribute of some namespace, by its name alone (`r:id`).
    pub fn spaced(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n.split_once(':').is_some_and(|(p, l)| p != "xmlns" && l == name)).map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, name: &str, value: impl Into<String>) {
        match self.attrs.iter_mut().find(|(n, _)| n == name) {
            Some((_, v)) => *v = value.into(),
            None => self.attrs.push((name.into(), value.into())),
        }
    }

    pub fn els(&self) -> impl Iterator<Item = &El> {
        self.children.iter().filter_map(|c| match c {
            Node::El(e) => Some(e),
            Node::Raw(_) => None,
        })
    }

    pub fn els_mut(&mut self) -> impl Iterator<Item = &mut El> {
        self.children.iter_mut().filter_map(|c| match c {
            Node::El(e) => Some(e),
            Node::Raw(_) => None,
        })
    }

    pub fn child(&self, name: &str) -> Option<&El> {
        self.els().find(|e| e.is(name))
    }

    pub fn child_mut(&mut self, name: &str) -> Option<&mut El> {
        self.els_mut().find(|e| e.is(name))
    }

    /// The first element of a name in it, however deep.
    pub fn find(&self, name: &str) -> Option<&El> {
        self.els().find_map(|e| if e.is(name) { Some(e) } else { e.find(name) })
    }

    /// Every element in it, itself first.
    pub fn each(&self, f: &mut dyn FnMut(&El)) {
        f(self);
        for e in self.els() {
            e.each(f);
        }
    }

    pub fn each_mut(&mut self, f: &mut dyn FnMut(&mut El)) {
        f(self);
        for e in self.els_mut() {
            e.each_mut(f);
        }
    }

    pub fn write(&self, out: &mut String) {
        out.push('<');
        out.push_str(&self.name);
        for (n, v) in &self.attrs {
            out.push(' ');
            out.push_str(n);
            out.push_str("=\"");
            out.push_str(&v.replace('"', "&quot;"));
            out.push('"');
        }
        if self.children.is_empty() {
            out.push_str("/>");
            return;
        }
        out.push('>');
        for c in &self.children {
            match c {
                Node::El(e) => e.write(out),
                Node::Raw(t) => out.push_str(t),
            }
        }
        out.push_str("</");
        out.push_str(&self.name);
        out.push('>');
    }
}

/// A part: what stands before its root, and the root.
#[derive(Clone, Debug)]
pub struct Doc {
    pub before: String,
    pub root: El,
}

impl Doc {
    pub fn text(&self) -> String {
        let mut out = self.before.clone();
        self.root.write(&mut out);
        out
    }
}

pub fn parse(bytes: &[u8]) -> Option<Doc> {
    let text = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).ok()?;
    // What opens an element first; instructions and comments before it.
    let mut at = 0;
    loop {
        let open = at + text[at..].find('<')?;
        match text[open..].as_bytes().get(1)? {
            b'?' => at = open + text[open..].find("?>")? + 2,
            b'!' if text[open..].starts_with("<!--") => at = open + text[open..].find("-->")? + 3,
            // A document type may declare entities, which are not read.
            b'!' => return None,
            _ => {
                let mut p = Reader { text, at: open };
                let root = p.element(0)?;
                return Some(Doc { before: text[..open].to_string(), root });
            }
        }
    }
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn element(&mut self, depth: usize) -> Option<El> {
        if depth > DEPTH {
            return None;
        }
        let text = self.text;
        let bytes = text.as_bytes();
        // Past `<`.
        let start = self.at + 1;
        let mut i = start;
        while !matches!(bytes.get(i)?, b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>') {
            i += 1;
        }
        let mut el = El::new(text.get(start..i)?);
        if el.name.is_empty() {
            return None;
        }
        loop {
            while bytes.get(i)?.is_ascii_whitespace() {
                i += 1;
            }
            match bytes[i] {
                b'/' => {
                    self.at = (*bytes.get(i + 1)? == b'>').then_some(i + 2)?;
                    return Some(el);
                }
                b'>' => {
                    i += 1;
                    break;
                }
                _ => {
                    let eq = i + text[i..].find('=')?;
                    let name = text[i..eq].trim_end();
                    i = eq + 1;
                    while bytes.get(i)?.is_ascii_whitespace() {
                        i += 1;
                    }
                    let quote = bytes[i];
                    if quote != b'"' && quote != b'\'' {
                        return None;
                    }
                    let end = i + 1 + text[i + 1..].find(quote as char)?;
                    el.attrs.push((name.to_string(), text[i + 1..end].to_string()));
                    i = end + 1;
                }
            }
        }
        loop {
            let next = i + text[i..].find('<')?;
            if next > i {
                el.children.push(Node::Raw(text[i..next].to_string()));
            }
            let rest = &text[next..];
            if let Some(close) = rest.strip_prefix("</") {
                let end = close.find('>')?;
                if close[..end].trim_end() != el.name {
                    return None;
                }
                self.at = next + 2 + end + 1;
                return Some(el);
            }
            let raw = |mark: &str, len: usize| rest.find(mark).map(|n| next + n + len);
            let to = if rest.starts_with("<!--") {
                raw("-->", 3)?
            } else if rest.starts_with("<![CDATA[") {
                raw("]]>", 3)?
            } else if rest.starts_with("<?") {
                raw("?>", 2)?
            } else {
                self.at = next;
                el.children.push(Node::El(self.element(depth + 1)?));
                i = self.at;
                continue;
            };
            el.children.push(Node::Raw(text[next..to].to_string()));
            i = to;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_written_back_as_it_was_read() {
        let text = "<?xml version=\"1.0\"?>\n<p:a xmlns:p=\"u\" b=\"1 &amp; 2\"><!-- c --><p:t>x &lt; 中文</p:t><q/><![CDATA[<z>]]></p:a>";
        let doc = parse(text.as_bytes()).unwrap();
        assert_eq!(doc.text(), text);
        assert_eq!(doc.root.child("t").unwrap().children, vec![Node::Raw("x &lt; 中文".into())]);
    }

    #[test]
    fn what_is_not_well_formed_is_refused() {
        for bad in ["<a>", "<a></b>", "<a b=1/>", "", "<!DOCTYPE a><a/>", "<a b=\"1/>"] {
            assert!(parse(bad.as_bytes()).is_none(), "{bad}");
        }
    }
}
