//! The file marks are put on, as it was opened: where its table of objects ends, so that more can be written after it, what its lock lets be done, and its objects read.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use hayro_syntax::object::{Array, Dict, FromBytes as _, Name, Object, ObjectIdentifier, Rect, Stream, String as PdfString};
use hayro_syntax::Pdf;

use super::lock::Lock;
use super::val::{Dic, Id, Val};

/// How many tables a file is made of at most, each a time it was saved.
const TABLES: usize = 512;

/// The end of a file: its last table, and what the next one says after it.
#[derive(Clone, Debug)]
pub(super) struct End {
    /// Where the last table begins.
    pub(super) table: usize,
    /// It is a stream, as the next one then is.
    pub(super) stream: bool,
    /// The first number no object has.
    pub(super) next: i32,
}

/// What may be done to a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct May {
    pub mark: bool,
    pub fill: bool,
    /// Its pages may be turned, moved, taken out and others put in.
    pub pages: bool,
    pub print: bool,
    /// Its words and its pages may be copied out of it.
    pub copy: bool,
}

pub struct Base {
    pub(super) pdf: Arc<Pdf>,
    /// None where the tables are broken, and the file is written anew whole.
    pub(super) end: Option<End>,
    pub(super) trailer: Dic,
    pub(super) lock: Option<Lock>,
    /// The lock as the file has it, whose own words are not locked.
    pub(super) crypt: Option<Dic>,
    pub(super) may: May,
    /// Each page's own object, none for one written into the list of pages itself.
    pub(super) ids: Vec<Option<Id>>,
    /// What each list of pages gives to those in it, once it was asked for: a list may be of ten thousand.
    lists: Mutex<HashMap<Id, Arc<Dic>>>,
    /// Pages' own drawings in one piece, for the loupes on those that have theirs in several.
    papers: Mutex<HashMap<usize, Arc<Val>>>,
}

/// What a page has from the lists it is in, where it does not say it.
pub(super) const PASSED: [&str; 4] = ["Resources", "MediaBox", "CropBox", "Rotate"];

/// Why a file cannot be marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Its owner forbids it, or its lock is of a kind not known.
    Locked,
    /// It is damaged past what can be written after.
    Broken,
}

impl Base {
    /// Reads what writing needs. Off the main thread, where the parser may stop on a stranger's file.
    pub fn read(pdf: Arc<Pdf>, password: &str) -> Result<Self, Why> {
        let bytes = pdf.data().clone();
        let bytes: &[u8] = bytes.as_ref();
        let ends = end_of(bytes, pdf.xref().root_id());
        let (end, trailer) = match ends {
            Some((end, trailer)) => (Some(end), trailer),
            None => (None, last_trailer(bytes).unwrap_or_default()),
        };
        let (mut lock, mut crypt) = (None, None);
        if let Some(enc) = trailer.get("Encrypt") {
            // Its own strings are not locked, which the parser would undo of one that has a number.
            let own;
            let dict = match enc {
                Val::Ref(id) => object_bytes(bytes, &pdf, *id),
                Val::Dict(d) => {
                    let mut out = Vec::new();
                    d.write(&mut out, None);
                    own = out;
                    Some(&own[..])
                }
                _ => None,
            };
            let id = match trailer.get("ID") {
                Some(Val::Arr(all)) => all.first().and_then(|v| if let Val::Str(s) = v { Some(s.clone()) } else { None }).unwrap_or_default(),
                _ => Vec::new(),
            };
            let dict = dict.and_then(Dict::from_bytes).ok_or(Why::Locked)?;
            crypt = Some(Dic::of(&dict));
            let by = |password: &[u8]| Lock::open(&dict, &id, password);
            // Its owner may do anything, by the password of the rest, which theirs gives. Asked first: one password may be both.
            let owners = || super::lock::users(&dict, password.as_bytes()).filter(|_| !password.is_empty()).and_then(|p| by(&p)).map(|mut l| {
                l.owner = true;
                l
            });
            lock = Some(owners().or_else(|| by(password.as_bytes())).or_else(|| by(b"")).ok_or(Why::Locked)?);
            if end.is_none() {
                return Err(Why::Broken);
            }
        }
        let ids: Vec<Option<Id>> = pdf
            .pages()
            .iter()
            .map(|p| {
                let id = p.raw().obj_id()?;
                let own = pdf.xref().get::<Dict<'_>>(id)?;
                (own.data() == p.raw().data() && own.data().as_ptr() == p.raw().data().as_ptr()).then_some((id.obj_number, id.gen_number))
            })
            .collect();
        let bits = lock.as_ref().map_or(!0, |l| if l.owner { !0 } else { l.may });
        let mut may = May { mark: bits & 32 != 0, fill: bits & (32 | 256) != 0, pages: bits & (8 | 1024) != 0, print: bits & 4 != 0, copy: bits & 16 != 0 };
        // A signature may say what the file bears after it.
        if let Some(level) = certified(&pdf) {
            may = May { mark: may.mark && level >= 3, fill: may.fill && level >= 2, pages: false, ..may };
        }
        Ok(Base { pdf, end, trailer, lock, crypt, may, ids, lists: Default::default(), papers: Default::default() })
    }

    pub fn may(&self) -> May {
        self.may
    }

    /// Whether it is locked, with a password or with what its owner lets the rest do.
    pub fn locked(&self) -> bool {
        self.lock.is_some()
    }

    /// Whether nobody's word is over what is done here: it has no lock, or was opened by its owner.
    pub fn owned(&self) -> bool {
        self.lock.as_ref().is_none_or(|l| l.owner)
    }

    /// The same file with its owner's rights, where that is the password.
    pub fn owned_by(&self, password: &str) -> Option<Self> {
        let read = || [password.to_string(), super::lock::password(password)].iter().find_map(|word| Self::read(self.pdf.clone(), word).ok().filter(|b| b.owned()));
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok().flatten()
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn bytes(&self) -> &[u8] {
        self.pdf.data().as_ref()
    }

    pub(super) fn dict(&self, id: Id) -> Option<Dict<'_>> {
        self.pdf.xref().get::<Dict<'_>>(ObjectIdentifier::new(id.0, id.1))
    }

    pub(super) fn object(&self, id: Id) -> Option<Object<'_>> {
        self.pdf.xref().get::<Object<'_>>(ObjectIdentifier::new(id.0, id.1))
    }

    pub(super) fn root(&self) -> Id {
        let id = self.pdf.xref().root_id();
        (id.obj_number, id.gen_number)
    }

    /// The whole of a page's paper, what a crop leaves out included.
    pub fn whole_paper(&self, page: usize) -> [f64; 4] {
        self.pdf.pages().get(page).map_or([0., 0., 612., 792.], |p| {
            let b = p.media_box();
            [b.x0, b.y0, b.x1, b.y1]
        })
    }

    /// A page's place on the paper and how far the file turns it, in quarters.
    pub(super) fn paper(&self, page: usize) -> Option<([f64; 4], u8)> {
        let p = self.pdf.pages().get(page)?;
        let b: Rect = p.intersected_crop_box();
        let turn = p.raw().get::<i32>("Rotate").or_else(|| self.above(page, "Rotate").and_then(|v| if let Val::Int(n) = v { Some(n as i32) } else { None })).unwrap_or(0);
        Some(([b.x0, b.y0, b.x1, b.y1], (turn.rem_euclid(360) / 90) as u8))
    }

    /// What a page has from the lists it is in, by its key.
    pub(super) fn above(&self, page: usize, key: &str) -> Option<Val> {
        let raw = self.pdf.pages().get(page)?.raw();
        let list = raw.get_ref("Parent").map(|r| (r.obj_number, r.gen_number));
        let kept = |id: &Id| self.lists.lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned();
        if let Some(gives) = list.as_ref().and_then(kept) {
            return gives.get(key).cloned();
        }
        let mut gives = Dic::default();
        let mut at = raw.get::<Dict<'_>>("Parent");
        for _ in 0..64 {
            let Some(dict) = at else { break };
            for key in PASSED {
                if gives.get(key).is_none() {
                    gives.set(key, Dic::one(&dict, key));
                }
            }
            at = dict.get::<Dict<'_>>("Parent");
        }
        let found = gives.get(key).cloned();
        if let Some(id) = list {
            self.lists.lock().unwrap_or_else(|e| e.into_inner()).insert(id, Arc::new(gives));
        }
        found
    }

    /// A page's own drawing in one piece, squeezed: as the file has it where that is one stream.
    pub(super) fn drawing_of(&self, page: usize) -> Val {
        let Some(p) = self.pdf.pages().get(page) else { return super::typeset::squeezed(&[]) };
        if let Some(Val::Stream(d, data)) = p.raw().get::<Object<'_>>("Contents").filter(|o| matches!(o, Object::Stream(_))).map(|o| Val::of(&o)) {
            return Val::Stream(d, data);
        }
        let kept = self.papers.lock().unwrap_or_else(|e| e.into_inner()).get(&page).cloned();
        kept.unwrap_or_else(|| {
            let made = Arc::new(super::typeset::squeezed(p.page_stream().unwrap_or_default()));
            self.papers.lock().unwrap_or_else(|e| e.into_inner()).insert(page, made.clone());
            made
        })
        .as_ref()
        .clone()
    }
}

/// What a file's own certifying signature lets be changed after it: 1 nothing, 2 its form, 3 marks too. None where none says.
fn certified(pdf: &Pdf) -> Option<i32> {
    let xref = pdf.xref();
    let mdp = xref.get::<Dict<'_>>(xref.root_id())?.get::<Dict<'_>>("Perms")?.get::<Dict<'_>>("DocMDP")?;
    let refs = mdp.get::<Array<'_>>("Reference")?;
    let level = refs.iter::<Dict<'_>>().find(|r| r.get::<Name<'_>>("TransformMethod").is_some_and(|n| n.as_str() == "DocMDP")).and_then(|r| r.get::<Dict<'_>>("TransformParams")?.get::<i32>("P"));
    Some(level.unwrap_or(2))
}

/// The bytes of an object that stands by itself in the file, after its number.
fn object_bytes<'a>(bytes: &'a [u8], pdf: &Pdf, id: Id) -> Option<&'a [u8]> {
    let dict = pdf.xref().get::<Dict<'_>>(ObjectIdentifier::new(id.0, id.1))?;
    let at = (dict.data().as_ptr() as usize).checked_sub(bytes.as_ptr() as usize)?;
    // The parser keeps a dictionary without the marks at its two ends.
    let from = at.checked_sub(2).filter(|from| bytes.get(*from..at) == Some(&b"<<"[..])).unwrap_or(at);
    bytes.get(from..)
}

pub(super) struct Eyes<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) at: usize,
}

impl Eyes<'_> {
    pub(super) fn blank(&mut self) {
        while let Some(b) = self.bytes.get(self.at) {
            match b {
                b'\0' | b'\t' | b'\n' | 12 | b'\r' | b' ' => self.at += 1,
                b'%' => self.at += self.bytes[self.at..].iter().take_while(|b| !matches!(b, b'\r' | b'\n')).count(),
                _ => return,
            }
        }
    }

    fn word(&mut self, word: &[u8]) -> bool {
        self.blank();
        let there = self.bytes.get(self.at..).is_some_and(|b| b.starts_with(word));
        self.at += if there { word.len() } else { 0 };
        there
    }

    fn number(&mut self) -> Option<usize> {
        self.blank();
        let n = self.bytes.get(self.at..)?.iter().take(12).take_while(|b| b.is_ascii_digit()).count();
        let v = std::str::from_utf8(&self.bytes[self.at..self.at + n]).ok()?.parse().ok()?;
        self.at += n;
        Some(v)
    }
}

/// A file's last table and what its trailer says, where every table before it can be read as well: a reader takes a file with a broken one by looking through all of it, and would then not go by what is written after.
fn end_of(bytes: &[u8], root: ObjectIdentifier) -> Option<(End, Dic)> {
    let from = rfind(bytes, b"startxref")?;
    let mut eyes = Eyes { bytes, at: from + 9 };
    let table = eyes.number()?;
    let mut end = End { table, stream: false, next: 1 };
    let mut trailer: Option<Dic> = None;
    let (mut seen, mut due) = (BTreeSet::new(), vec![table]);
    // Where the first object of the file is said to be, by the newest table that has it.
    let mut first: Option<Option<usize>> = None;
    while let Some(at) = due.pop() {
        if !seen.insert(at) || seen.len() > TABLES {
            return None;
        }
        let mut eyes = Eyes { bytes, at };
        let mut had = |id: i32, at: Option<usize>| {
            if id == root.obj_number && first.is_none() {
                first = Some(at);
            }
        };
        let (dict, stream) = if eyes.word(b"xref") {
            loop {
                let here = eyes.at;
                let (Some(start), Some(n)) = (eyes.number(), eyes.number()) else {
                    eyes.at = here;
                    break;
                };
                eyes.blank();
                let rows = bytes.get(eyes.at..eyes.at.checked_add(n.checked_mul(20)?)?)?;
                for (k, row) in rows.chunks_exact(20).enumerate() {
                    let id = i32::try_from(start + k).ok()?;
                    if row[17] == b'n' {
                        end.next = end.next.max(id.checked_add(1)?);
                        had(id, std::str::from_utf8(&row[..10]).ok()?.trim().parse().ok());
                    }
                }
                eyes.at += rows.len();
            }
            eyes.word(b"trailer").then_some(())?;
            eyes.blank();
            (Dict::from_bytes(&bytes[eyes.at..])?, false)
        } else {
            (eyes.number()?, eyes.number()?);
            eyes.word(b"obj").then_some(())?;
            eyes.blank();
            let stream = Stream::from_bytes(&bytes[eyes.at..])?;
            let dict = stream.dict().clone();
            let wide: Vec<usize> = dict.get::<Array<'_>>("W")?.iter::<i32>().map(|w| w.clamp(0, 8) as usize).collect();
            let [a, b, c] = wide[..] else { return None };
            let data = stream.decoded().ok()?;
            let mut rows = data.chunks_exact((a + b + c).max(1));
            let index: Vec<i32> = dict.get::<Array<'_>>("Index").map_or_else(|| vec![0, dict.get::<i32>("Size").unwrap_or(0)], |i| i.iter::<i32>().collect());
            for part in index.chunks_exact(2) {
                for id in part[0]..part[0].checked_add(part[1])? {
                    let Some(row) = rows.next() else { break };
                    let of = |b: &[u8]| b.iter().fold(0usize, |v, b| v << 8 | *b as usize);
                    let kind = if a == 0 { 1 } else { of(&row[..a]) };
                    if kind != 0 {
                        end.next = end.next.max(id.checked_add(1)?);
                        had(id, (kind == 1).then(|| of(&row[a..a + b])));
                    }
                }
            }
            (dict, true)
        };
        end.next = end.next.max(dict.get::<i32>("Size").unwrap_or(0));
        due.extend(dict.get::<i32>("Prev").and_then(|p| usize::try_from(p).ok()));
        due.extend(dict.get::<i32>("XRefStm").and_then(|p| usize::try_from(p).ok()));
        if trailer.is_none() {
            end.stream = stream;
            trailer = Some(Dic::of(&dict));
        }
    }
    // Tables counted from another place than the file's beginning name nothing that is there.
    if let Some(at) = first? {
        let mut eyes = Eyes { bytes, at };
        let there = eyes.number() == Some(root.obj_number as usize) && eyes.number().is_some() && eyes.word(b"obj");
        there.then_some(())?;
    }
    // Room for what is added.
    (end.next < i32::MAX - 10_000_000).then_some(())?;
    Some((end, trailer?))
}

/// The last trailer that names a root, looked for through the file.
fn last_trailer(bytes: &[u8]) -> Option<Dic> {
    let mut to = bytes.len();
    while let Some(at) = rfind(&bytes[..to], b"trailer") {
        let mut eyes = Eyes { bytes, at: at + 7 };
        eyes.blank();
        if let Some(d) = Dict::from_bytes(&bytes[eyes.at..]).filter(|d| d.contains_key("Root")) {
            return Some(Dic::of(&d));
        }
        to = at;
    }
    // In a file of streams alone each has it in its own words.
    rfind(bytes, b"/Encrypt").map(|_| Dic::new([("Encrypt", Val::Null)]))
}

fn rfind(bytes: &[u8], what: &[u8]) -> Option<usize> {
    memchr::memmem::rfind(bytes, what)
}

pub(super) fn text(dict: &Dict<'_>, key: &str) -> Option<String> {
    dict.get::<PdfString<'_>>(key).map(|s| super::val::said(s.as_bytes()))
}

/// The password others open a file with, by its owner's (`lock::users`).
pub(super) fn users(bytes: &[u8], owner: &[u8]) -> Option<Vec<u8>> {
    // The parser opens nothing of it yet, so its lock is found by itself: named by the last trailer, or in it.
    let from = rfind(bytes, b"startxref")?;
    let mut eyes = Eyes { bytes, at: from + 9 };
    let mut eyes = Eyes { bytes, at: eyes.number()? };
    if eyes.word(b"xref") {
        eyes.at += memchr::memmem::find(bytes.get(eyes.at..)?, b"trailer")? + 7;
    } else {
        (eyes.number()?, eyes.number()?);
        eyes.word(b"obj").then_some(())?;
    }
    eyes.blank();
    let trailer = Dict::from_bytes(bytes.get(eyes.at..)?)?;
    let own = match trailer.get_ref("Encrypt") {
        None => trailer.get::<Dict<'_>>("Encrypt")?,
        Some(r) => {
            let head = format!("{} {} obj", r.obj_number, r.gen_number);
            let at = memchr::memmem::rfind_iter(bytes, head.as_bytes()).find(|at| *at == 0 || !bytes[at - 1].is_ascii_digit())?;
            let mut eyes = Eyes { bytes, at: at + head.len() };
            eyes.blank();
            Dict::from_bytes(bytes.get(eyes.at..)?)?
        }
    };
    super::lock::users(&own, owner)
}
