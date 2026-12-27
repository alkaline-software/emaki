//! A PDF as it is held: opened with no page of it read but its size, then
//! asked by page for its words and its links, and for its table of
//! contents. Everything here is slow enough to be off the main thread,
//! but for what is said to be kept.

use std::collections::HashMap;
use std::io::{Seek as _, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use hayro::hayro_interpret::util::TransformExt as _;
use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Name, Object, Rect as PdfRect, String as PdfString};
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::kurbo::Point;

use super::search::PageText;
use super::words::Words;
use crate::i18n::{t, tf};

/// The largest file opened.
const MOST: u64 = 4_000_000_000;

/// A file larger than this is not read into memory: its pages are read out
/// of a copy of it that takes no room (`sys::snapshot`), where the disk
/// can make one.
const READ_WHOLE: u64 = 32_000_000;

/// How many headings, and names of places, are read.
const HEADINGS: usize = 20_000;
const NAMES: usize = 200_000;

/// How many pages' words are kept.
const WORDS_KEPT: usize = 32;

/// A place in the file a link or a heading leads to: the page, and how far
/// down it in its own units where that is said.
pub(crate) type Dest = (usize, Option<f32>);

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Goes {
    Place(Dest),
    Web(String),
}

/// A link: where it is on its page, in the page's units, and where it goes.
#[derive(Clone, Debug)]
pub(crate) struct Link {
    pub(crate) at: [f32; 4],
    pub(crate) goes: Goes,
}

#[derive(Clone, Debug)]
pub(crate) struct Heading {
    pub(crate) title: String,
    pub(crate) to: Option<Dest>,
    pub(crate) depth: usize,
    /// It has headings under it, and whether the file shows them folded.
    pub(crate) kids: bool,
    pub(crate) folded: bool,
}

/// Why a file did not open.
#[derive(Clone, Debug)]
pub(crate) enum Shut {
    /// It asks for a password; true when one was given and it was wrong.
    Locked(bool),
    Why(String),
}

pub(crate) struct Doc {
    /// Another at each opening and at each change drawn, so what was drawn of
    /// the last one is never taken for this one's.
    pub(crate) id: u64,
    pub(crate) pdf: Arc<Pdf>,
    /// Each page's size in its units, as the file turns it.
    pub(crate) sizes: Arc<Vec<(f32, f32)>>,
    /// Each page's name while the file is open, wherever it goes, and what was
    /// drawn of it last changed with: a page that was not changed keeps its
    /// pictures.
    pub(crate) leaves: Vec<(u32, u64)>,
    places: HashMap<u32, usize>,
    /// The same for as long as the pages stand as they do.
    order: Arc<Order>,
    words: Mutex<Vec<(usize, Arc<Words>)>>,
    /// Each page as the find looks in it, once it has been read for that.
    pub(crate) texts: Vec<Arc<OnceLock<PageText>>>,
    /// The password it opened with, which an owner's is changed for.
    pub(crate) key: String,
    /// The one that was given, an owner's or not: what may be done goes by it.
    pub(crate) given: String,
    /// A large file's copy with no name, which each change is written after.
    room: Option<Arc<Mutex<std::fs::File>>>,
}

/// What leads to the pages by where they stand.
#[derive(Default)]
struct Order {
    names: OnceLock<HashMap<Vec<u8>, Dest>>,
    numbers: OnceLock<HashMap<(i32, i32), usize>>,
    headings: OnceLock<Vec<Heading>>,
}

/// The bytes of a file, mapped from a copy nobody else writes to.
struct Mapped(memmap2::Mmap);

impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// The file's bytes: read, or for a large one mapped from a snapshot. The
/// file itself is never mapped: a program that writes it anew (LaTeX does,
/// at every run) cuts it short first, and a page of a mapping past the end
/// of its file stops the app.
fn bytes_of(path: &Path, len: u64) -> std::io::Result<(hayro::hayro_syntax::PdfData, Option<Arc<Mutex<std::fs::File>>>)> {
    if len > READ_WHOLE {
        if let Some(file) = crate::sys::snapshot(path) {
            // SAFETY: the snapshot has no name on the disk any more, so nothing but this app reaches it, which writes after what is mapped and never in it (`Doc::changed`).
            if let Ok(map) = unsafe { memmap2::Mmap::map(&file) } {
                return Ok((Arc::new(Mapped(map)).into(), Some(Arc::new(Mutex::new(file)))));
            }
        }
    }
    Ok((std::fs::read(path)?.into(), None))
}

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A number nothing drawn has yet.
fn next() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn sizes_of(pdf: &Pdf) -> Vec<(f32, f32)> {
    pdf.pages().iter().map(|p| p.render_dimensions()).map(|(w, h)| (w.max(1.), h.max(1.))).collect()
}

pub(crate) fn open(path: &Path, password: &str) -> Result<Doc, Shut> {
    let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if len > MOST {
        return Err(Shut::Why(t("This PDF is too large to show here.").into()));
    }
    let (bytes, room) = bytes_of(path, len).map_err(|e| Shut::Why(tf("Could not read it: {e}", &[("e", &e)])))?;
    // The parser is someone else's, and a panic off the main thread aborts
    // the app: a file it stops on is said to be one that cannot be drawn.
    let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut key = password.to_string();
        let pdf = match Pdf::new_with_password(bytes.clone(), password) {
            // Its owner's password opens it too, by the one that gives.
            Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected)) if !password.is_empty() => match file_core::pdf_marks::users_password(bytes.as_ref(), password) {
                Some(users) => {
                    key = users;
                    Pdf::new_with_password(bytes, &key)?
                }
                None => return Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected)),
            },
            other => other?,
        };
        let sizes = sizes_of(&pdf);
        Ok((pdf, sizes, key))
    }));
    match opened {
        Ok(Ok((pdf, sizes, key))) if !sizes.is_empty() => {
            let id = next();
            Ok(Doc {
                id,
                pdf: Arc::new(pdf),
                texts: (0..sizes.len()).map(|_| Default::default()).collect(),
                leaves: (0..sizes.len()).map(|n| (n as u32, id)).collect(),
                places: (0..sizes.len()).map(|n| (n as u32, n)).collect(),
                sizes: Arc::new(sizes),
                order: Default::default(),
                words: Default::default(),
                key,
                given: password.to_string(),
                room,
            })
        }
        // The same letters written the one way a lock is made with.
        Ok(Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected))) if file_core::pdf_marks::password(password) != password => open(path, &file_core::pdf_marks::password(password)),
        Ok(Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected))) => Err(Shut::Locked(!password.is_empty())),
        _ => Err(Shut::Why(t("This PDF could not be drawn.").into())),
    }
}

/// A string of the file's own (a title, an address) as text.
fn text_of(bytes: &[u8]) -> String {
    let wide = |of: fn([u8; 2]) -> u16| String::from_utf16_lossy(&bytes[2..].chunks_exact(2).map(|c| of([c[0], c[1]])).collect::<Vec<u16>>());
    let text = if bytes.starts_with(&[0xfe, 0xff]) {
        wide(u16::from_be_bytes)
    } else if bytes.starts_with(&[0xff, 0xfe]) {
        wide(u16::from_le_bytes)
    } else if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        String::from_utf8_lossy(&bytes[3..]).to_string()
    } else {
        bytes.iter().map(|b| *b as char).collect()
    };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether an address is one the app opens: on the web or a mail's, with
/// nothing in it that hides or turns around what is shown of it.
/// (Darkline's rule, `crates/core/src/url.rs`, Copyright (c) 2026 Anomaly, MIT OR Apache-2.0.)
pub(crate) fn opens(url: &str) -> bool {
    let low = url.to_ascii_lowercase();
    let hides = |c: char| matches!(c as u32, 0xAD | 0x61C | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0xE0000..=0xE007F);
    let mail = low.starts_with("mailto:");
    // A mail may say its subject and words, never a file to attach.
    let heads = !mail || url.split_once('?').is_none_or(|(_, q)| q.split('&').all(|h| matches!(h.split('=').next().unwrap_or("").to_ascii_lowercase().as_str(), "subject" | "body" | "cc" | "bcc" | "to" | "")));
    url.len() <= 8192 && !url.chars().any(|c| c.is_control() || c.is_whitespace() || hides(c)) && ["http://", "https://", "mailto:"].iter().any(|s| low.starts_with(s) && low.len() > s.len()) && (mail || !url.contains('\\')) && heads
}

/// What a page's leaf is now: its name, and whether it looks as it did.
pub(crate) type Kept = (u32, bool);

/// What a file says of itself, and how its days are written in it.
#[derive(Default)]
pub(crate) struct Said {
    pub(crate) title: Option<String>,
    pub(crate) author: Option<String>,
    pub(crate) subject: Option<String>,
    pub(crate) keywords: Option<String>,
    pub(crate) made: Option<String>,
    pub(crate) changed: Option<String>,
    pub(crate) with: Option<String>,
    pub(crate) version: String,
}

impl Doc {
    /// Whether a file opens with a password.
    #[cfg(test)]
    pub(crate) fn opens_with(path: &Path, password: &str) -> bool {
        open(path, password).is_ok()
    }

    pub(crate) fn len(&self) -> usize {
        self.sizes.len()
    }

    /// Where a page is by its name.
    pub(crate) fn place_of(&self, leaf: u32) -> Option<usize> {
        self.places.get(&leaf).copied()
    }

    /// The file with a change written after it (`file_core::pdf_marks`), to be
    /// seen: `base` is the file as it was opened, and `self` as it was seen
    /// last, whose pages that look the same keep what was drawn and read of
    /// them. The change is written from `after` past the base's end. Off the
    /// main thread.
    pub(crate) fn changed(&self, base: &Doc, leaves: &[Kept], write: impl Fn(usize) -> Option<Vec<u8>>) -> Option<Doc> {
        let own: &[u8] = base.pdf.data().as_ref();
        let bytes: hayro::hayro_syntax::PdfData = match &base.room {
            // A large file is not copied for each change. The copy it is read
            // from grows by it, and what was mapped of it before stays as it is.
            Some(room) => {
                let mut file = room.lock().unwrap_or_else(|e| e.into_inner());
                let end = file.seek(std::io::SeekFrom::End(0)).ok()?;
                file.write_all(&write((end as usize).checked_sub(own.len())?)?).ok()?;
                // SAFETY: as in `bytes_of`.
                Arc::new(Mapped(unsafe { memmap2::Mmap::map(&*file) }.ok()?)).into()
            }
            None => [own, &write(0)?].concat().into(),
        };
        let read = || {
            let pdf = Pdf::new_with_password(bytes.clone(), &base.key).ok()?;
            let sizes = sizes_of(&pdf);
            (sizes.len() == leaves.len()).then_some((pdf, sizes))
        };
        let (pdf, sizes) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok().flatten()?;
        let id = next();
        let was: Vec<Option<(usize, u64)>> = leaves.iter().map(|(leaf, same)| self.place_of(*leaf).filter(|_| *same).map(|n| (n, self.leaves[n].1))).collect();
        let still = leaves.len() == self.len() && leaves.iter().zip(&self.leaves).all(|(a, b)| a.0 == b.0);
        let words = {
            let kept = self.words.lock().unwrap_or_else(|e| e.into_inner());
            kept.iter().filter_map(|(page, words)| Some((was.iter().position(|w| w.is_some_and(|w| w.0 == *page))?, words.clone()))).collect()
        };
        Some(Doc {
            id,
            pdf: Arc::new(pdf),
            sizes: if sizes == *self.sizes { self.sizes.clone() } else { Arc::new(sizes) },
            leaves: leaves.iter().zip(&was).map(|((leaf, _), was)| (*leaf, was.map_or(id, |w| w.1))).collect(),
            places: leaves.iter().enumerate().map(|(n, l)| (l.0, n)).collect(),
            order: if still { self.order.clone() } else { Default::default() },
            words: Mutex::new(words),
            texts: was.iter().map(|w| w.map_or_else(Default::default, |w| self.texts[w.0].clone())).collect(),
            key: base.key.clone(),
            given: base.given.clone(),
            room: None,
        })
    }

    fn root(&self) -> Option<Dict<'_>> {
        let xref = self.pdf.xref();
        xref.get::<Dict<'_>>(xref.root_id())
    }

    /// What the file says of itself.
    pub(crate) fn said(&self) -> Said {
        let read = || {
            let version = format!("{:?}", self.pdf.version()).trim_start_matches("Pdf").chars().map(String::from).collect::<Vec<_>>().join(".");
            let meta = self.pdf.metadata();
            let words = |w: &Option<Vec<u8>>| w.as_ref().map(|w| file_core::pdf_marks::said(w)).filter(|w| !w.trim().is_empty());
            macro_rules! time {
                ($d:expr) => {
                    $d.as_ref().map(|d| format!("D:{:04}{:02}{:02}", d.year, d.month, d.day))
                };
            }
            Said { title: words(&meta.title), author: words(&meta.author), subject: words(&meta.subject), keywords: words(&meta.keywords), made: time!(meta.creation_date), changed: time!(meta.modification_date), with: words(&meta.creator).or_else(|| words(&meta.producer)), version }
        };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).unwrap_or_default()
    }

    /// Each page's object, by which a destination names it.
    fn numbers(&self) -> &HashMap<(i32, i32), usize> {
        self.order.numbers.get_or_init(|| self.pdf.pages().iter().enumerate().filter_map(|(ix, p)| p.raw().obj_id().map(|id| ((id.obj_number, id.gen_number), ix))).collect())
    }

    /// Where a destination's own array leads: the page, and the top of
    /// what it asks to see, turned with the page.
    fn place(&self, dest: &Array<'_>) -> Option<Dest> {
        let mut parts = dest.raw_iter();
        let page = match parts.next()? {
            MaybeRef::Ref(r) => *self.numbers().get(&(r.obj_number, r.gen_number))?,
            MaybeRef::NotRef(Object::Number(n)) => n.as_f64() as usize,
            _ => return None,
        };
        let rest: Vec<Object<'_>> = dest.iter::<Object<'_>>().skip(1).take(5).collect();
        let number = |ix: usize| match rest.get(ix) {
            Some(Object::Number(n)) => Some(n.as_f64()),
            _ => None,
        };
        let corner = match rest.first() {
            Some(Object::Name(kind)) => match kind.as_str() {
                "XYZ" => number(2).map(|top| (number(1).unwrap_or(0.), top)),
                "FitH" | "FitBH" => number(1).map(|top| (0., top)),
                "FitR" => number(4).map(|top| (number(1).unwrap_or(0.), top)),
                _ => None,
            },
            _ => None,
        };
        let (_, tall) = *self.sizes.get(page)?;
        let top = corner.and_then(|(x, y)| {
            let at = self.pdf.pages().get(page)?.initial_transform(true).to_kurbo() * Point::new(x, y);
            Some((at.y as f32).clamp(0., tall))
        });
        Some((page, top))
    }

    /// A destination however it is written: an array, a dictionary around
    /// one, or a name for one.
    fn dest(&self, dest: Object<'_>, deep: usize) -> Option<Dest> {
        if deep > 4 {
            return None;
        }
        match dest {
            Object::Array(a) => self.place(&a),
            Object::Dict(d) => self.dest(d.get::<Object<'_>>("D")?, deep + 1),
            Object::String(s) => self.names().get(s.as_bytes()).copied(),
            Object::Name(n) => self.names().get(n.as_ref()).copied(),
            _ => None,
        }
    }

    /// Every named place of the file, read once: LaTeX names each section,
    /// figure and citation, and a link looked up by reading the tree anew
    /// reads thousands of names for it.
    fn names(&self) -> &HashMap<Vec<u8>, Dest> {
        self.order.names.get_or_init(|| {
            let mut out = HashMap::new();
            let Some(root) = self.root() else { return out };
            // The way of PDF 1.1, a dictionary.
            if let Some(dests) = root.get::<Dict<'_>>("Dests") {
                for name in dests.keys().take(NAMES) {
                    if let Some(place) = dests.get::<Object<'_>>(name.as_ref()).and_then(|d| self.direct(d)) {
                        out.insert(name.as_ref().to_vec(), place);
                    }
                }
            }
            if let Some(tree) = root.get::<Dict<'_>>("Names").and_then(|n| n.get::<Dict<'_>>("Dests")) {
                self.read_names(&tree, 0, &mut out);
            }
            out
        })
    }

    /// A destination with no name of its own to look up.
    fn direct(&self, dest: Object<'_>) -> Option<Dest> {
        match dest {
            Object::Array(a) => self.place(&a),
            Object::Dict(d) => self.place(&d.get::<Array<'_>>("D")?),
            _ => None,
        }
    }

    fn read_names(&self, node: &Dict<'_>, deep: usize, out: &mut HashMap<Vec<u8>, Dest>) {
        if deep > 24 || out.len() >= NAMES {
            return;
        }
        if let Some(names) = node.get::<Array<'_>>("Names") {
            let mut pairs = names.iter::<Object<'_>>();
            while let (Some(name), Some(value)) = (pairs.next(), pairs.next()) {
                if let (Object::String(name), Some(place)) = (name, self.direct(value)) {
                    out.insert(name.as_bytes().to_vec(), place);
                }
            }
        }
        for kid in node.get::<Array<'_>>("Kids").iter().flat_map(|kids| kids.iter::<Dict<'_>>()) {
            self.read_names(&kid, deep + 1, out);
        }
    }

    /// What an annotation or a heading does when it is pressed: goes to a
    /// place of the file, or to an address the app opens.
    fn goes(&self, of: &Dict<'_>) -> Option<Goes> {
        if let Some(dest) = of.get::<Object<'_>>("Dest") {
            return self.dest(dest, 0).map(Goes::Place);
        }
        let act = of.get::<Dict<'_>>("A")?;
        match act.get::<Name<'_>>("S")?.as_str() {
            "GoTo" => self.dest(act.get::<Object<'_>>("D")?, 0).map(Goes::Place),
            "URI" => Some(text_of(act.get::<PdfString<'_>>("URI")?.as_bytes())).filter(|url| opens(url)).map(Goes::Web),
            _ => None,
        }
    }

    /// The links of a page.
    pub(crate) fn links(&self, page: usize) -> Vec<Link> {
        let read = || {
            let p = self.pdf.pages().get(page)?;
            let up = p.initial_transform(true).to_kurbo();
            let annots = p.raw().get::<Array<'_>>("Annots")?;
            Some(
                annots
                    .iter::<Dict<'_>>()
                    .take(4000)
                    .filter(|a| a.get::<Name<'_>>("Subtype").is_some_and(|s| s.as_str() == "Link"))
                    .filter_map(|a| {
                        let r = a.get::<PdfRect>("Rect")?;
                        let (p, q) = (up * Point::new(r.x0, r.y0), up * Point::new(r.x1, r.y1));
                        let at = [p.x.min(q.x) as f32, p.y.min(q.y) as f32, p.x.max(q.x) as f32, p.y.max(q.y) as f32];
                        Some(Link { at, goes: self.goes(&a)? })
                    })
                    .collect::<Vec<_>>(),
            )
        };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok().flatten().unwrap_or_default()
    }

    /// The file's own table of contents, read once.
    pub(crate) fn headings(&self) -> &[Heading] {
        self.order.headings.get_or_init(|| {
            let read = || {
                let mut out = Vec::new();
                self.read_headings(self.root()?.get::<Dict<'_>>("Outlines")?.get::<Dict<'_>>("First"), 0, &mut out);
                Some(out)
            };
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok().flatten().unwrap_or_default()
        })
    }

    /// The headings where they were read already.
    pub(crate) fn headings_now(&self) -> &[Heading] {
        self.order.headings.get().map_or(&[], |h| h)
    }

    fn read_headings<'a>(&'a self, mut item: Option<Dict<'a>>, depth: usize, out: &mut Vec<Heading>) {
        while let Some(it) = item {
            if out.len() >= HEADINGS || depth > 24 {
                return;
            }
            let title = it.get::<PdfString<'_>>("Title").map(|s| text_of(s.as_bytes())).unwrap_or_default();
            if !title.is_empty() {
                let to = match self.goes(&it) {
                    Some(Goes::Place(to)) => Some(to),
                    _ => None,
                };
                let kids = it.contains_key("First");
                out.push(Heading { title, to, depth, kids, folded: kids && it.get::<i32>("Count").is_some_and(|n| n < 0) });
            }
            self.read_headings(it.get::<Dict<'_>>("First"), depth + 1, out);
            item = it.get::<Dict<'_>>("Next");
        }
    }

    /// A page's words if they are kept.
    pub(crate) fn words_now(&self, page: usize) -> Option<Arc<Words>> {
        let mut kept = self.words.lock().unwrap_or_else(|e| e.into_inner());
        let ix = kept.iter().position(|(p, _)| *p == page)?;
        let hit = kept.remove(ix);
        let words = hit.1.clone();
        kept.push(hit);
        Some(words)
    }

    pub(crate) fn keep_words(&self, page: usize, words: Arc<Words>) {
        let mut kept = self.words.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|(p, _)| *p != page);
        kept.push((page, words));
        if kept.len() > WORDS_KEPT {
            kept.remove(0);
        }
    }

    /// A page's words, read if they are not kept.
    pub(crate) fn words(&self, page: usize) -> Arc<Words> {
        self.words_now(page).unwrap_or_else(|| {
            let words = Arc::new(super::words::read(self, page, &hayro::hayro_interpret::InterpreterCache::new()));
            self.keep_words(page, words.clone());
            words
        })
    }
}

#[cfg(test)]
mod tests {
    use super::opens;

    #[test]
    fn only_the_web_and_mail_open() {
        for good in ["https://example.com/a?b=c#d", "HTTP://EXAMPLE.com", "mailto:a@b.c?subject=Hi&body=x"] {
            assert!(opens(good), "{good}");
        }
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "https://", "https://a b", "https://good.com\\@bad.com", "https://a\u{202E}moc", "mailto:a@b.c?attach=/etc/passwd", "ftp://x.y"] {
            assert!(!opens(bad), "{bad}");
        }
    }
}
