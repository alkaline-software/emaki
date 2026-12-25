//! The fields of a form: what each is and holds, and one filled in written as its value and as what is seen of it.

use hayro_syntax::object::{Array, Dict, Name, Object, Rect, String as PdfString};

use super::base::{text, Base};
use super::look::{form, upright};
use super::mark::{type_of, Rgb, Type};
use super::typeset::{self, Faces};
use super::val::{name, num, said, words, Dic, Id, Val};

#[derive(Clone, Debug, PartialEq)]
pub enum FieldKind {
    Words { lines: bool, most: Option<usize>, secret: bool, comb: bool },
    /// Ticked or not; the name its file has for ticked.
    Check(String),
    /// One of several, one of which holds.
    Radio(String),
    /// Out of a list: what is written and what is shown of each, whether others may be typed, and whether the list itself stands on the page.
    Choice { all: Vec<(String, String)>, typed: bool, listed: bool },
}

/// What is filled in.
#[derive(Clone, Debug, PartialEq)]
pub enum Filled {
    Words(String),
    On(Option<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// Its place among the things on its page.
    pub at: usize,
    /// What holds its value: several boxes of one field have one.
    pub of: Id,
    pub rect: [f64; 4],
    pub turn: u8,
    pub kind: FieldKind,
    pub value: Filled,
    pub face: Type,
    pub name: String,
}

/// How many steps up a field's own fields are followed.
const UP: usize = 32;

/// The first that says a thing, of a field and what it is part of.
fn up<'a, T>(dict: &Dict<'a>, of: impl Fn(&Dict<'a>) -> Option<T>) -> Option<T> {
    let mut at = dict.clone();
    for _ in 0..UP {
        if let Some(v) = of(&at) {
            return Some(v);
        }
        at = at.get::<Dict<'_>>("Parent")?;
    }
    None
}

/// The names of a box's looks but that of one not ticked.
fn on_of(dict: &Dict<'_>) -> Option<String> {
    let looks = dict.get::<Dict<'_>>("AP")?.get::<Dict<'_>>("N")?;
    let on = looks.keys().map(|k| k.as_str().to_string()).find(|k| k != "Off");
    on
}

fn value(v: Object<'_>) -> Option<String> {
    match v {
        Object::String(s) => Some(said(s.as_bytes())),
        Object::Name(n) => Some(n.as_str().to_string()),
        Object::Array(a) => a.iter::<PdfString<'_>>().next().map(|s| said(s.as_bytes())),
        Object::Stream(s) => Some(said(&s.decoded().ok()?)),
        _ => None,
    }
}

impl Base {
    fn acro(&self) -> Option<Dict<'_>> {
        self.dict(self.root())?.get::<Dict<'_>>("AcroForm")
    }

    /// The fields of a page a person fills in. Off the main thread.
    pub fn fields(&self, page: usize) -> Vec<Field> {
        let read = || {
            let all = self.pdf.pages().get(page)?.raw().get::<Array<'_>>("Annots")?;
            let own = self.acro().and_then(|a| text(&a, "DA")).unwrap_or_default();
            let turn = self.paper(page).map_or(0, |p| p.1);
            Some(all.raw_iter().take(5000).enumerate().filter_map(|(at, a)| self.field(&self.annot(&a)?, at, turn, &own)).collect::<Vec<_>>())
        };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok().flatten().unwrap_or_default()
    }

    fn field(&self, a: &Dict<'_>, at: usize, turn: u8, own: &str) -> Option<Field> {
        if a.get::<Name<'_>>("Subtype")?.as_str() != "Widget" || a.get::<i64>("F").unwrap_or(0) & 2 != 0 {
            return None;
        }
        let flags = up(a, |d| d.get::<i64>("Ff")).unwrap_or(0);
        let has = |bit: u32| flags >> (bit - 1) & 1 == 1;
        if has(1) {
            return None;
        }
        // The one with a name holds the value; a box without one is one of several of it.
        let of = up(a, |d| if d.contains_key("T") { d.obj_id() } else { None }).or_else(|| a.obj_id())?;
        let v = up(a, |d| d.get::<Object<'_>>("V")).and_then(value);
        let kind = match up(a, |d| d.get::<Name<'_>>("FT").map(|n| n.as_str().to_string()))?.as_str() {
            "Tx" => {
                let most = up(a, |d| d.get::<i32>("MaxLen")).and_then(|n| usize::try_from(n).ok()).filter(|n| *n > 0);
                FieldKind::Words { lines: has(13), most, secret: has(14), comb: has(25) && !has(13) && most.is_some_and(|n| n <= 200) }
            }
            // One that is only pressed runs something of the file's, which nothing here does.
            "Btn" if has(17) => return None,
            "Btn" => {
                let on = on_of(a).unwrap_or_else(|| "Yes".into());
                if has(16) { FieldKind::Radio(on) } else { FieldKind::Check(on) }
            }
            "Ch" => {
                let all = up(a, |d| d.get::<Array<'_>>("Opt")).unwrap_or_default();
                let one = |o: Object<'_>| match o {
                    Object::Array(a) => {
                        let two: Vec<String> = a.iter::<PdfString<'_>>().take(2).map(|s| said(s.as_bytes())).collect();
                        Some((two.first()?.clone(), two.last()?.clone()))
                    }
                    o => value(o).map(|v| (v.clone(), v)),
                };
                FieldKind::Choice { all: all.iter::<Object<'_>>().take(5000).filter_map(one).collect(), typed: has(18) && has(19), listed: !has(18) }
            }
            _ => return None,
        };
        let value = match kind {
            FieldKind::Check(_) | FieldKind::Radio(_) => Filled::On(a.get::<Name<'_>>("AS").map(|n| n.as_str().to_string()).or(v).filter(|v| v != "Off")),
            _ => Filled::Words(v.unwrap_or_default()),
        };
        let r = a.get::<Rect>("Rect")?;
        let mut face = type_of(&up(a, |d| text(d, "DA")).unwrap_or_else(|| own.to_string()));
        face.align = up(a, |d| d.get::<u8>("Q")).unwrap_or(0).min(2);
        let own_turn = a.get::<Dict<'_>>("MK").and_then(|m| m.get::<i32>("R")).map_or(turn, |r| (r.rem_euclid(360) / 90) as u8);
        Some(Field { at, of: (of.obj_number, of.gen_number), rect: [r.x0, r.y0, r.x1, r.y1], turn: own_turn, kind, value, face, name: up(a, |d| text(d, "TU")).or_else(|| up(a, |d| text(d, "T"))).unwrap_or_default() })
    }

    /// The boxes of a field, itself where it is its own.
    fn boxes(&self, of: Id) -> Vec<Id> {
        let Some(dict) = self.dict(of) else { return Vec::new() };
        let Some(kids) = dict.get::<Array<'_>>("Kids") else { return vec![of] };
        let mut out = Vec::new();
        for kid in kids.raw_iter().take(2000) {
            if let hayro_syntax::object::MaybeRef::Ref(r) = kid {
                let id = (r.obj_number, r.gen_number);
                if self.dict(id).is_some_and(|d| !d.contains_key("T")) {
                    out.push(id);
                }
            }
        }
        out
    }

    /// A field filled in: the objects that says it, by their numbers.
    pub(super) fn fill(&self, of: Id, with: &Filled, faces: &dyn Faces, make: &mut dyn FnMut(Val) -> Id) -> Vec<(Id, Dic)> {
        let Some(holder) = self.dict(of) else { return Vec::new() };
        let own = self.acro().and_then(|a| text(&a, "DA")).unwrap_or_default();
        let mut out = Vec::new();
        for id in self.boxes(of) {
            let Some(dict) = self.dict(id) else { continue };
            let mut dic = Dic::of(&dict);
            match with {
                Filled::On(on) => {
                    let mine = on_of(&dict);
                    let state = on.as_ref().filter(|on| mine.as_ref().is_none_or(|m| m == *on));
                    if mine.is_none() {
                        if let Some(r) = dict.get::<Rect>("Rect") {
                            dic.put("AP", Val::Dict(Dic::new([("N", Val::Dict(ticks([0., 0., r.width(), r.height()], make)))])));
                        }
                    }
                    dic.put("AS", name(state.map_or("Off", |s| s.as_str())));
                }
                Filled::Words(said) => {
                    let Some(field) = self.field(&dict, 0, 0, &own) else { continue };
                    let shown = match &field.kind {
                        FieldKind::Choice { all, .. } => all.iter().find(|(v, _)| v == said).map_or(said.as_str(), |(_, s)| s.as_str()),
                        _ => said,
                    };
                    let look = drawn(&dict, &field, shown, faces, make);
                    let look = make(look);
                    dic.put("AP", Val::Dict(Dic::new([("N", Val::Ref(look))])));
                }
            }
            out.push((id, dic));
        }
        let v = match with {
            Filled::On(on) => name(on.as_deref().unwrap_or("Off")),
            Filled::Words(said) => words(said),
        };
        let at = match out.iter().position(|(id, _)| *id == of) {
            Some(at) => at,
            None => {
                out.push((of, Dic::of(&holder)));
                out.len() - 1
            }
        };
        out[at].1.put("V", v);
        for old in ["I", "RV"] {
            out[at].1.cut(old);
        }
        out
    }
}

/// A box ticked and one not, for one whose file draws neither.
fn ticks(b: [f64; 4], make: &mut dyn FnMut(Val) -> Id) -> Dic {
    let (w, h) = (b[2], b[3]);
    let s = w.min(h);
    let at = |x: f64, y: f64| format!("{} {}", num(w / 2. + (x - 0.5) * s), num(h / 2. + (y - 0.5) * s));
    let on = format!("{} w 1 J 1 j {} m {} l {} l S", num(s * 0.1), at(0.22, 0.5), at(0.42, 0.28), at(0.78, 0.74));
    Dic::new([("Yes", Val::Ref(make(form(b, Dic::default(), on.as_bytes())))), ("Off", Val::Ref(make(form(b, Dic::default(), b""))))])
}

/// What is seen of a field of words: its ground and its edge as the file has them, and the words.
fn drawn(dict: &Dict<'_>, field: &Field, shown: &str, faces: &dyn Faces, make: &mut dyn FnMut(Val) -> Id) -> Val {
    let [x0, y0, x1, y1] = field.rect;
    let bounds = [0., 0., x1 - x0, y1 - y0];
    let (to, (w, h)) = upright(bounds, field.turn);
    let mk = dict.get::<Dict<'_>>("MK").unwrap_or_default();
    let color = |key: &str| -> Option<Rgb> { super::mark::ink_of(&mk.get::<Array<'_>>(key)?.iter::<f32>().take(5).map(|v| v.clamp(0., 1.)).collect::<Vec<_>>()) };
    let edge = dict.get::<Dict<'_>>("BS").and_then(|b| b.get::<f32>("W")).unwrap_or(1.).clamp(0., 20.) as f64;
    let mut out = String::new();
    let ink = |c: Rgb| c.map(|v| num(v as f64)).join(" ");
    if let Some(ground) = color("BG") {
        out += &format!("{} rg 0 0 {} {} re f\n", ink(ground), num(bounds[2]), num(bounds[3]));
    }
    if let Some(line) = color("BC").filter(|_| edge > 0.) {
        out += &format!("{} RG {} w {e} {e} {} {} re S\n", ink(line), num(edge), num(bounds[2] - edge), num(bounds[3] - edge), e = num(edge / 2.));
    }
    let (lines, comb, secret) = match field.kind {
        FieldKind::Words { lines, most, secret, comb } => (lines, most.filter(|_| comb), secret),
        _ => (false, None, false),
    };
    if let FieldKind::Choice { all, listed: true, .. } = &field.kind {
        // As much of the list as has room, the one chosen in it.
        let mut face = field.face.clone();
        if face.size < 1. {
            face.size = 12.;
        }
        let line = face.size as f64 * typeset::LINE;
        let room = (((h - 2. * typeset::PAD) / line).floor() as usize).max(1);
        let on = all.iter().position(|(_, said)| said == shown);
        let from = on.map_or(0, |on| (on + 1).saturating_sub(room));
        let some: Vec<&str> = all.iter().skip(from).take(room).map(|(_, said)| said.as_str()).collect();
        let mut res = Dic::default();
        let words = typeset::set(&some.join("\n"), &face, None, faces).draw(&face, (w, h), false, None, &mut res, make);
        out += &format!("/Tx BMC q {} cm 0 0 {} {} re W n\n", to.map(num).join(" "), num(w), num(h));
        if let Some(on) = on {
            out += &format!("0.6 0.756 0.855 rg {} {} {} {} re f\n", num(edge), num(h - typeset::PAD - line * (on - from + 1) as f64), num(w - 2. * edge), num(line));
        }
        let mut out = out.into_bytes();
        out.extend(words);
        out.extend(b"Q EMC\n");
        return form(bounds, res, &out);
    }
    let shown = if secret { "*".repeat(shown.chars().count()) } else { shown.to_string() };
    let shown = if lines { shown } else { shown.replace('\n', " ") };
    let mut face = field.face.clone();
    let room = w - 2. * typeset::PAD;
    if face.size < 1. {
        // As large as its box lets it be.
        face.size = if lines { 12. } else { ((h - 2. * edge) / typeset::LINE).clamp(4., 144.) as f32 };
        if !lines && comb.is_none() {
            let wide = typeset::set(&shown, &face, None, faces).wide() * face.size as f64;
            if wide > room {
                face.size = (face.size as f64 * room / wide).max(4.) as f32;
            }
        }
    }
    let set = typeset::set(&shown, &face, lines.then_some(room), faces);
    let mut res = Dic::default();
    let words = set.draw(&face, (w, h), !lines, comb, &mut res, make);
    out += &format!("/Tx BMC q {} {} {} {} re W n {} cm\n", num(edge), num(edge), num((bounds[2] - 2. * edge).max(0.)), num((bounds[3] - 2. * edge).max(0.)), to.map(num).join(" "));
    let mut out = out.into_bytes();
    out.extend(words);
    out.extend(b"Q EMC\n");
    form(bounds, res, &out)
}
