//! The lock on a file with a password: its key found again from the password it opened with, so that what is added to the file is locked as the rest of it is, and what its owner lets others do. Adobe's standard handler, revisions 2 to 6 (ISO 32000-2, 7.6).

use std::hash::{BuildHasher as _, Hasher as _};

use aes::cipher::{BlockCipherDecrypt as _, BlockCipherEncrypt as _, KeyInit as _};
use hayro_syntax::object::{Dict, Name, String as PdfString};
use sha2::Digest as _;

use super::val::{name, Dic, Id, Val};

/// What a file made here is locked with. With no password to open it anyone does, and what they may do is what is said here; its owner may do anything by theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Protect {
    pub open: String,
    /// The owner's. With none the password it opens with is the owner's too, and nothing is forbidden.
    pub owner: String,
    pub print: bool,
    pub copy: bool,
    pub change: bool,
}

impl Default for Protect {
    fn default() -> Self {
        Protect { open: String::new(), owner: String::new(), print: true, copy: true, change: true }
    }
}

impl Protect {
    /// Whether there is anything to lock with.
    pub fn locks(&self) -> bool {
        !self.open.is_empty() || !self.owner.is_empty()
    }

    /// What the rest may do, a bit each (ISO 32000-2, table 22). Reading aloud is never forbidden, and the bits nobody has named are on.
    fn bits(&self) -> u32 {
        let none = !0u32 & !(3 | 4 | 8 | 16 | 32 | 256 | 1024 | 2048);
        none | if self.print { 4 | 2048 } else { 0 } | if self.copy { 16 } else { 0 } | if self.change { 8 | 32 | 256 | 1024 } else { 0 }
    }
}

/// A password as it is written: one letter one way, whichever way it was typed, and no longer than the format takes.
pub fn password(typed: &str) -> String {
    use unicode_normalization::UnicodeNormalization as _;
    let mut out: String = typed.nfkc().collect();
    while out.len() > 127 {
        out.pop();
    }
    out
}

const PADDING: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08, 0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    Plain,
    Rc4,
    Aes128,
    Aes256,
}

#[derive(Clone, Debug)]
pub(super) struct Lock {
    key: Vec<u8>,
    strings: How,
    streams: How,
    /// It was opened with its owner's password, who may do anything.
    pub(super) owner: bool,
    /// What the rest may do, a bit each.
    pub(super) may: u32,
    /// Whether the words about the file are locked with the rest.
    pub(super) meta: bool,
}

/// What the parts of a lock's dictionary are.
struct Said {
    v: u8,
    r: u8,
    n: usize,
    o: Vec<u8>,
    u: Vec<u8>,
    may: u32,
    meta: bool,
}

impl Said {
    fn of(dict: &Dict<'_>) -> Option<Self> {
        let text = |key: &str| dict.get::<PdfString<'_>>(key).map(|s| s.as_bytes().to_vec());
        let v = dict.get::<u8>("V")?;
        let bits = match v {
            1 => 40,
            2 => dict.get::<u16>("Length").unwrap_or(40),
            4 => dict.get::<u16>("Length").unwrap_or(128),
            5 => 256,
            _ => return None,
        };
        let n = (bits / 8) as usize;
        let may = dict.get::<i64>("P")? as u32;
        (n > 0 && (v == 5 || n <= 16)).then_some(())?;
        Some(Said { v, r: dict.get::<u8>("R")?, n, o: text("O")?, u: text("U")?, may, meta: dict.get::<bool>("EncryptMetadata").unwrap_or(true) })
    }
}

fn padded(password: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    let n = password.len().min(32);
    out[..n].copy_from_slice(&password[..n]);
    out[n..].copy_from_slice(&PADDING[..32 - n]);
    out
}

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s: [u8; 256] = std::array::from_fn(|n| n as u8);
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    data.iter()
        .map(|b| {
            i = i.wrapping_add(1);
            j = j.wrapping_add(s[i as usize]);
            s.swap(i as usize, j as usize);
            b ^ s[s[i as usize].wrapping_add(s[j as usize]) as usize]
        })
        .collect()
}

/// AES in chains of blocks, `data` a whole number of them.
fn aes_shut(key: &[u8], iv: [u8; 16], data: &[u8]) -> Vec<u8> {
    let mut last = iv;
    let mut out = Vec::with_capacity(data.len());
    let small = aes::Aes128::new_from_slice(key).ok();
    let large = aes::Aes256::new_from_slice(key).ok();
    for block in data.chunks_exact(16) {
        let mut b: [u8; 16] = std::array::from_fn(|n| block[n] ^ last[n]);
        match (&small, &large) {
            (Some(a), _) => a.encrypt_block((&mut b).into()),
            (_, Some(a)) => a.encrypt_block((&mut b).into()),
            _ => {}
        }
        out.extend(b);
        last = b;
    }
    out
}

fn aes_open(key: &[u8], data: &[u8]) -> Vec<u8> {
    let Ok(aes) = aes::Aes256::new_from_slice(key) else { return Vec::new() };
    let mut last = [0; 16];
    let mut out = Vec::with_capacity(data.len());
    for block in data.chunks_exact(16) {
        let was: [u8; 16] = std::array::from_fn(|n| block[n]);
        let mut b = was;
        aes.decrypt_block((&mut b).into());
        out.extend(b.iter().zip(last).map(|(a, b)| a ^ b));
        last = was;
    }
    out
}

/// The hash of revisions 5 and 6 (algorithm 2.B).
fn hash(password: &[u8], salt: &[u8], user: &[u8], r: u8) -> Vec<u8> {
    let mut k = sha2::Sha256::digest([password, salt, user].concat()).to_vec();
    if r == 5 {
        return k;
    }
    for round in 1.. {
        let e = aes_shut(&k[..16], std::array::from_fn(|n| k[16 + n]), &[password, &k, user].concat().repeat(64));
        k = match e[..16].iter().map(|b| *b as u32).sum::<u32>() % 3 {
            0 => sha2::Sha256::digest(&e).to_vec(),
            1 => sha2::Sha384::digest(&e).to_vec(),
            _ => sha2::Sha512::digest(&e).to_vec(),
        };
        if round >= 64 && e.last().is_some_and(|b| *b as u32 <= round - 32) {
            break;
        }
    }
    k.truncate(32);
    k
}

/// The password others open the file with, which its owner's gives back in the revisions up to 4: the parser knows that one alone.
pub(super) fn users(dict: &Dict<'_>, owner: &[u8]) -> Option<Vec<u8>> {
    let said = Said::of(dict)?;
    if said.r > 4 {
        return None;
    }
    let mut key = md5::compute(padded(owner)).0;
    if said.r >= 3 {
        (0..50).for_each(|_| key = md5::compute(key).0);
    }
    let mut out = said.o.get(..32)?.to_vec();
    let turns = if said.r >= 3 { 20 } else { 1 };
    for turn in (0..turns).rev() {
        out = rc4(&key[..said.n].iter().map(|b| b ^ turn as u8).collect::<Vec<_>>(), &out);
    }
    let end = (0..=32).find(|n| out[*n..] == PADDING[..32 - n]).unwrap_or(32);
    out.truncate(end);
    Some(out)
}

impl Lock {
    /// A new lock, with the dictionary a file has of it: AES of 256 bits, revision 6, which every reader of these ten years opens. None where the system gives no chance to make a key of.
    pub(super) fn new(with: &Protect) -> Option<(Dic, Self)> {
        let (open, owner) = (password(&with.open), password(&with.owner));
        let owner = if owner.is_empty() { open.clone() } else { owner };
        let mut all = [0u8; 32 + 16 + 16 + 4];
        getrandom::fill(&mut all).ok()?;
        let (key, rest) = all.split_at(32);
        let may = if with.owner.is_empty() { Protect::default().bits() } else { with.bits() };
        // Its own salt to know a password by, and one to lock the key by it with.
        let shut = |password: &str, salt: &[u8], user: &[u8]| {
            let own = hash(password.as_bytes(), &salt[..8], user, 6);
            let by = hash(password.as_bytes(), &salt[8..], user, 6);
            ([&own[..], salt].concat(), aes_shut(&by, [0; 16], key))
        };
        let (u, ue) = shut(&open, &rest[..16], &[]);
        let (o, oe) = shut(&owner, &rest[16..32], &u);
        let mut said = [0xff; 16];
        said[..4].copy_from_slice(&may.to_le_bytes());
        said[8..12].copy_from_slice(b"Tadb");
        said[12..].copy_from_slice(&rest[32..36]);
        let filter = Dic::new([("StdCF", Val::Dict(Dic::new([("AuthEvent", name("DocOpen")), ("CFM", name("AESV3")), ("Length", Val::Int(32))])))]);
        let dic = Dic::new([
            ("Filter", name("Standard")),
            ("V", Val::Int(5)),
            ("R", Val::Int(6)),
            ("Length", Val::Int(256)),
            ("P", Val::Int(may as i32 as i64)),
            ("O", Val::Str(o)),
            ("U", Val::Str(u)),
            ("OE", Val::Str(oe)),
            ("UE", Val::Str(ue)),
            ("Perms", Val::Str(aes_shut(key, [0; 16], &said))),
            ("EncryptMetadata", Val::Bool(true)),
            ("CF", Val::Dict(filter)),
            ("StmF", name("StdCF")),
            ("StrF", name("StdCF")),
        ]);
        Some((dic, Lock { key: key.to_vec(), strings: How::Aes256, streams: How::Aes256, owner: true, may, meta: true }))
    }

    /// The lock of a file that `password` opens; none where it is of a kind not known, or the password another.
    pub(super) fn open(dict: &Dict<'_>, id: &[u8], password: &[u8]) -> Option<Self> {
        let said = Said::of(dict)?;
        let (key, owner) = if said.v == 5 {
            let password = &password[..password.len().min(127)];
            let (o, u) = (said.o.get(..48)?, said.u.get(..48)?);
            let text = |key: &str| dict.get::<PdfString<'_>>(key).map(|s| s.as_bytes().to_vec()).filter(|k| k.len() == 32);
            if hash(password, &o[32..40], u, said.r) == o[..32] {
                (aes_open(&hash(password, &o[40..48], u, said.r), &text("OE")?), true)
            } else if hash(password, &u[32..40], &[], said.r) == u[..32] {
                (aes_open(&hash(password, &u[40..48], &[], said.r), &text("UE")?), false)
            } else {
                return None;
            }
        } else {
            let key = said.key(id, password);
            if !said.opens(&key, id) {
                return None;
            }
            (key, false)
        };
        let filter = |of: &str| {
            let name = dict.get::<Name<'_>>(of)?;
            let how = dict.get::<Dict<'_>>("CF")?.get::<Dict<'_>>(name.as_ref())?.get::<Name<'_>>("CFM")?;
            Some(match how.as_str() {
                "V2" => How::Rc4,
                "AESV2" => How::Aes128,
                "AESV3" => How::Aes256,
                _ => How::Plain,
            })
        };
        let (strings, streams) = if said.v < 4 { (How::Rc4, How::Rc4) } else { (filter("StrF").unwrap_or(How::Plain), filter("StmF").unwrap_or(How::Plain)) };
        Some(Lock { key, strings, streams, owner, may: said.may, meta: said.meta })
    }

    /// What is written in object `id`, locked.
    pub(super) fn shut(&self, id: Id, data: &[u8], stream: bool) -> Vec<u8> {
        let how = if stream { self.streams } else { self.strings };
        let own = |salt: &[u8]| {
            let key = md5::compute([&self.key[..], &id.0.to_le_bytes()[..3], &id.1.to_le_bytes()[..2], salt].concat()).0;
            key[..(self.key.len() + 5).min(16)].to_vec()
        };
        let aes = |key: &[u8]| {
            let iv = chance();
            let pad = 16 - data.len() % 16;
            let mut whole = data.to_vec();
            whole.extend(std::iter::repeat_n(pad as u8, pad));
            [&iv[..], &aes_shut(key, iv, &whole)].concat()
        };
        match how {
            How::Plain => data.to_vec(),
            How::Rc4 => rc4(&own(b""), data),
            How::Aes128 => aes(&own(b"sAlT")),
            How::Aes256 => aes(&self.key),
        }
    }
}

impl Said {
    fn key(&self, id: &[u8], password: &[u8]) -> Vec<u8> {
        let no_meta: &[u8] = if !self.meta && self.r >= 4 { &[0xff; 4] } else { &[] };
        let mut key = md5::compute([&padded(password)[..], &self.o, &self.may.to_le_bytes(), id, no_meta].concat()).0;
        if self.r >= 3 {
            (0..50).for_each(|_| key = md5::compute(&key[..self.n]).0);
        }
        key[..self.n].to_vec()
    }

    fn opens(&self, key: &[u8], id: &[u8]) -> bool {
        if self.r == 2 {
            return rc4(key, &PADDING) == self.u;
        }
        let mut out = md5::compute([&PADDING[..], id].concat()).0.to_vec();
        for turn in 0..20u8 {
            out = rc4(&key.iter().map(|b| b ^ turn).collect::<Vec<_>>(), &out);
        }
        self.u.get(..16) == Some(&out[..])
    }
}

/// Sixteen bytes nobody could have said before.
fn chance() -> [u8; 16] {
    let mut out = [0; 16];
    if getrandom::fill(&mut out).is_ok() {
        return out;
    }
    let one = || std::collections::hash_map::RandomState::new().build_hasher().finish().to_le_bytes();
    let (a, b) = (one(), one());
    std::array::from_fn(|n| if n < 8 { a[n] } else { b[n - 8] })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A lock of each kind there is, with the dictionary a file has of it.
    pub(in super::super) fn kinds(password: &str) -> Vec<(&'static str, (Dic, Lock))> {
        let id = b"0123456789abcdef";
        let mut out = Vec::new();
        for (what, v, r, n, how) in [("RC4 40", 1, 2, 5, How::Rc4), ("RC4 128", 2, 3, 16, How::Rc4), ("AES 128", 4, 4, 16, How::Aes128)] {
            let mut said = Said { v, r, n, o: vec![7; 32], u: Vec::new(), may: 0xffff_fffc, meta: true };
            let key = said.key(id, password.as_bytes());
            said.u = if r == 2 {
                rc4(&key, &PADDING)
            } else {
                let mut u = md5::compute([&PADDING[..], id].concat()).0.to_vec();
                (0..20u8).for_each(|turn| u = rc4(&key.iter().map(|b| b ^ turn).collect::<Vec<_>>(), &u));
                u.resize(32, 0);
                u
            };
            let mut dic = Dic::new([("Filter", name("Standard")), ("V", Val::Int(v as i64)), ("R", Val::Int(r as i64)), ("Length", Val::Int(n as i64 * 8)), ("P", Val::Int(-4)), ("O", Val::Str(said.o.clone())), ("U", Val::Str(said.u.clone()))]);
            if v == 4 {
                dic.put("CF", Val::Dict(Dic::new([("StdCF", Val::Dict(Dic::new([("CFM", name("AESV2")), ("Length", Val::Int(16))])))])));
                dic.put("StmF", name("StdCF"));
                dic.put("StrF", name("StdCF"));
            }
            out.push((what, (dic, Lock { key, strings: how, streams: how, owner: false, may: said.may, meta: true })));
        }
        for r in [5, 6] {
            let key: Vec<u8> = (0..32).map(|n| n * 5 + 1).collect();
            let shut = |salt: &[u8], user: &[u8]| {
                let own = hash(password.as_bytes(), &salt[..8], user, r);
                let by = hash(password.as_bytes(), &salt[8..], user, r);
                ([&own[..], salt].concat(), aes_shut(&by, [0; 16], &key))
            };
            let (u, ue) = shut(b"saltsaltkeysalts", &[]);
            let (o, oe) = shut(b"SALTsaltKEYsalts", &u);
            let filter = Dic::new([("StdCF", Val::Dict(Dic::new([("CFM", name("AESV3")), ("Length", Val::Int(32))])))]);
            let dic = Dic::new([
                ("Filter", name("Standard")),
                ("V", Val::Int(5)),
                ("R", Val::Int(r as i64)),
                ("Length", Val::Int(256)),
                ("P", Val::Int(-4)),
                ("O", Val::Str(o)),
                ("U", Val::Str(u)),
                ("OE", Val::Str(oe)),
                ("UE", Val::Str(ue)),
                ("CF", Val::Dict(filter)),
                ("StmF", name("StdCF")),
                ("StrF", name("StdCF")),
            ]);
            out.push((if r == 5 { "AES 256, 5" } else { "AES 256, 6" }, (dic, Lock { key, strings: How::Aes256, streams: How::Aes256, owner: true, may: !3, meta: true })));
        }
        out
    }

    #[test]
    fn the_ciphers_are_the_ones_every_reader_has() {
        assert_eq!(rc4(b"Key", b"Plaintext"), [0xBB, 0xF3, 0x16, 0xE8, 0xD9, 0x40, 0xAF, 0x0A, 0xD3]);
        // FIPS 197's own.
        let key: Vec<u8> = (0..16).collect();
        let block: Vec<u8> = (0..16).map(|n| n * 0x11).collect();
        assert_eq!(aes_shut(&key, [0; 16], &block)[..4], [0x69, 0xc4, 0xe0, 0xd8]);
        let key: Vec<u8> = (0..32).collect();
        let shut = aes_shut(&key, [0; 16], &block);
        assert_eq!(shut[..4], [0x8e, 0xa2, 0xb7, 0xca]);
        assert_eq!(aes_open(&key, &shut), block);
        assert_ne!(chance(), chance());
    }
}
