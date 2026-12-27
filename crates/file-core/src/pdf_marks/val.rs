//! A PDF's objects as they are written: taken whole from what the parser reads, changed, and put down as bytes. A stranger's file is behind each of them, so every walk has an end.

use hayro_syntax::object::{Array, Dict, MaybeRef, Object, Stream};

/// An object's number and its generation.
pub(super) type Id = (i32, i32);

/// How deep one object is followed into itself.
const DEEP: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Val {
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    Name(Vec<u8>),
    Str(Vec<u8>),
    Arr(Vec<Val>),
    Dict(Dic),
    Ref(Id),
    Stream(Dic, Vec<u8>),
}

/// A dictionary in the order it is written.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Dic(pub(super) Vec<(Vec<u8>, Val)>);

impl Dic {
    pub(super) fn new<const N: usize>(all: [(&str, Val); N]) -> Self {
        Dic(all.into_iter().map(|(k, v)| (k.as_bytes().to_vec(), v)).collect())
    }

    pub(super) fn get(&self, key: &str) -> Option<&Val> {
        self.0.iter().find(|(k, _)| k == key.as_bytes()).map(|(_, v)| v)
    }

    pub(super) fn put(&mut self, key: &str, val: Val) {
        match self.0.iter_mut().find(|(k, _)| k == key.as_bytes()) {
            Some((_, v)) => *v = val,
            None => self.0.push((key.as_bytes().to_vec(), val)),
        }
    }

    /// Put there, or taken out where there is none.
    pub(super) fn set(&mut self, key: &str, val: Option<Val>) {
        match val {
            Some(val) => self.put(key, val),
            None => self.cut(key),
        }
    }

    pub(super) fn cut(&mut self, key: &str) {
        self.0.retain(|(k, _)| k != key.as_bytes());
    }

    /// What a dictionary has by one key, the rest of it not read.
    pub(super) fn one(dict: &Dict<'_>, key: &str) -> Option<Val> {
        dict.get_raw::<Object<'_>>(key.as_bytes()).map(|v| Val::raw(v, 1))
    }

    pub(super) fn of(dict: &Dict<'_>) -> Self {
        Self::deep(dict, 0)
    }

    fn deep(dict: &Dict<'_>, deep: usize) -> Self {
        let mut keys: Vec<Vec<u8>> = dict.keys().map(|k| k.as_ref().to_vec()).collect();
        keys.sort();
        Dic(keys.into_iter().filter_map(|k| dict.get_raw::<Object<'_>>(&k).map(|v| (k, Val::raw(v, deep + 1)))).collect())
    }
}

pub(super) fn name(name: &str) -> Val {
    Val::Name(name.as_bytes().to_vec())
}

pub(super) fn nums(all: impl IntoIterator<Item = f64>) -> Val {
    Val::Arr(all.into_iter().map(Val::Real).collect())
}

/// Words as a string of the file: plain where every letter is, else in UTF-16 with its mark.
pub(super) fn words(text: &str) -> Val {
    if text.is_ascii() {
        return Val::Str(text.replace('\n', "\r").into_bytes());
    }
    let text = text.replace('\n', "\r");
    Val::Str([0xfe, 0xff].into_iter().chain(text.encode_utf16().flat_map(u16::to_be_bytes)).collect())
}

/// The words of a string of the file: UTF-16 or UTF-8 by its mark, else the file's own plain letters, close enough to Windows-1252.
pub(super) fn said(bytes: &[u8]) -> String {
    let wide = |of: fn([u8; 2]) -> u16| String::from_utf16_lossy(&bytes[2..].chunks_exact(2).map(|c| of([c[0], c[1]])).collect::<Vec<u16>>());
    let text = if bytes.starts_with(&[0xfe, 0xff]) {
        wide(u16::from_be_bytes)
    } else if bytes.starts_with(&[0xff, 0xfe]) {
        wide(u16::from_le_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        String::from_utf8_lossy(rest).into_owned()
    } else {
        encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned()
    };
    text.replace("\r\n", "\n").replace('\r', "\n")
}

impl Val {
    fn raw(val: MaybeRef<Object<'_>>, deep: usize) -> Self {
        match val {
            MaybeRef::Ref(r) => Val::Ref((r.obj_number, r.gen_number)),
            MaybeRef::NotRef(o) => Self::deep(&o, deep),
        }
    }

    pub(super) fn of(object: &Object<'_>) -> Self {
        Self::deep(object, 0)
    }

    fn deep(object: &Object<'_>, deep: usize) -> Self {
        if deep > DEEP {
            return Val::Null;
        }
        match object {
            Object::Null(_) => Val::Null,
            Object::Boolean(b) => Val::Bool(*b),
            Object::Number(n) => {
                let v = n.as_f64();
                if v.fract() == 0. && v.abs() < 1e15 { Val::Int(v as i64) } else { Val::Real(v) }
            }
            Object::Name(n) => Val::Name(n.as_ref().to_vec()),
            Object::String(s) => Val::Str(s.as_bytes().to_vec()),
            Object::Array(a) => Val::Arr(Self::each(a, deep)),
            Object::Dict(d) => Val::Dict(Dic::deep(d, deep)),
            Object::Stream(s) => Self::stream(s, deep),
        }
    }

    fn each(array: &Array<'_>, deep: usize) -> Vec<Val> {
        array.raw_iter().map(|v| Self::raw(v, deep + 1)).collect()
    }

    fn stream(stream: &Stream<'_>, deep: usize) -> Self {
        let mut dic = Dic::deep(stream.dict(), deep);
        dic.cut("Length");
        Val::Stream(dic, stream.raw_data().into_owned())
    }

    /// Each reference in it given to `f`, which may change it.
    pub(super) fn refs(&mut self, f: &mut dyn FnMut(&mut Val)) {
        match self {
            Val::Ref(_) => f(self),
            Val::Arr(all) => all.iter_mut().for_each(|v| v.refs(f)),
            Val::Dict(d) | Val::Stream(d, _) => d.0.iter_mut().for_each(|(_, v)| v.refs(f)),
            _ => {}
        }
    }

    /// As bytes of the file, what is said in it and streamed locked by `lock` where the file is.
    pub(super) fn write(&self, out: &mut Vec<u8>, lock: Option<&dyn Fn(&[u8], bool) -> Vec<u8>>) {
        match self {
            Val::Null => out.extend(b"null"),
            Val::Bool(b) => out.extend(if *b { &b"true"[..] } else { b"false" }),
            Val::Int(n) => out.extend(n.to_string().bytes()),
            Val::Real(v) => out.extend(num(*v).bytes()),
            Val::Name(n) => write_name(n, out),
            Val::Str(s) => write_str(&lock.map_or_else(|| s.clone(), |lock| lock(s, false)), out),
            Val::Arr(all) => {
                out.push(b'[');
                for (ix, v) in all.iter().enumerate() {
                    if ix > 0 {
                        out.push(b' ');
                    }
                    v.write(out, lock);
                }
                out.push(b']');
            }
            Val::Dict(d) => d.write(out, lock),
            Val::Ref((n, g)) => out.extend(format!("{n} {g} R").bytes()),
            Val::Stream(d, data) => {
                // The table of the file's objects is the one stream never locked.
                let lock = lock.filter(|_| d.get("Type") != Some(&name("XRef")));
                let data = lock.map_or_else(|| data.clone(), |lock| lock(data, true));
                let mut d = d.clone();
                d.put("Length", Val::Int(data.len() as i64));
                d.write(out, lock);
                out.extend(b"stream\r\n");
                out.extend(data);
                out.extend(b"\r\nendstream");
            }
        }
    }
}

impl Dic {
    pub(super) fn write(&self, out: &mut Vec<u8>, lock: Option<&dyn Fn(&[u8], bool) -> Vec<u8>>) {
        out.extend(b"<<");
        for (k, v) in &self.0 {
            write_name(k, out);
            out.push(b' ');
            v.write(out, lock);
        }
        out.extend(b">>");
    }
}

/// A number with no more of it than shows, and never one a reader stops on.
pub(super) fn num(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let said = format!("{:.4}", v.clamp(-1e9, 1e9));
    let said = said.trim_end_matches('0').trim_end_matches('.');
    if said == "-0" { "0".into() } else { said.into() }
}

fn write_name(name: &[u8], out: &mut Vec<u8>) {
    out.push(b'/');
    for b in name {
        if (b'!'..=b'~').contains(b) && !b"#()<>[]{}/%".contains(b) {
            out.push(*b);
        } else {
            out.extend(format!("#{b:02X}").bytes());
        }
    }
}

fn write_str(text: &[u8], out: &mut Vec<u8>) {
    if text.iter().all(|b| (b' '..=b'~').contains(b) || matches!(b, b'\r' | b'\n' | b'\t')) {
        out.push(b'(');
        for b in text {
            match b {
                b'(' | b')' | b'\\' => out.extend([b'\\', *b]),
                b'\r' => out.extend(b"\\r"),
                b'\n' => out.extend(b"\\n"),
                b => out.push(*b),
            }
        }
        out.push(b')');
        return;
    }
    out.push(b'<');
    text.iter().for_each(|b| out.extend(format!("{b:02X}").bytes()));
    out.push(b'>');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_plain() {
        let mut out = Vec::new();
        let val = Val::Dict(Dic::new([("A b", nums([1., 0.5, -0.00001, f64::NAN])), ("S", words("a(b)\\\n")), ("U", words("\u{4f60}")), ("R", Val::Ref((3, 1)))]));
        val.write(&mut out, None);
        assert_eq!(String::from_utf8(out).unwrap(), r"<</A#20b [1 0.5 0 0]/S (a\(b\)\\\r)/U <FEFF4F60>/R 3 1 R>>");
        assert_eq!((said(b"\xfe\xff\x4f\x60"), said(b"a\r\nb\rc\x80")), ("\u{4f60}".into(), "a\nb\nc\u{20ac}".into()));
    }
}
