//! The compound file that Word, Excel and PowerPoint wrote until 2007
//! (.doc, .xls, .ppt): a small file system of streams, each a chain of
//! sectors. It is read here by what its chains say and no more, since the
//! engines' own reader turns a whole file down for a table that nothing in
//! it uses: a .doc that macOS wrote has one of zeros.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::Write as _;

const MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// Sector numbers from here on are marks: an end, a free one.
const LAST: u32 = 0xFFFF_FFFA;

pub fn is(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC)
}

/// Whether the file begins as one, without reading the rest.
pub fn is_file(path: &std::path::Path) -> bool {
    use std::io::Read as _;
    let mut head = [0; 8];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && head == MAGIC
}

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn numbers(b: &[u8]) -> impl Iterator<Item = u32> + '_ {
    b.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
}

/// The sectors a chain runs through, `most` of them at most, each once.
fn chain(first: u32, table: &[u32], most: usize) -> Vec<u32> {
    let (mut out, mut seen, mut at) = (Vec::new(), HashSet::new(), first);
    while at < LAST && out.len() < most && seen.insert(at) {
        out.push(at);
        at = table.get(at as usize).copied().unwrap_or(u32::MAX);
    }
    out
}

/// The streams at the top of a compound file, by their names.
pub fn streams(bytes: &[u8]) -> Option<HashMap<String, Vec<u8>>> {
    if !is(bytes) {
        return None;
    }
    let size = 1usize.checked_shl(u16_at(bytes, 30)? as u32).filter(|s| (128..=65536).contains(s))?;
    let small = 1usize.checked_shl(u16_at(bytes, 32)? as u32).filter(|s| (16..=size).contains(s))?;
    let (dir, cut, mini) = (u32_at(bytes, 48)?, u32_at(bytes, 56)?, u32_at(bytes, 60)?);
    let most = bytes.len() / size + 1;
    // One cut short at the file's end is what is there of it.
    let sector = |n: u32| -> &[u8] {
        let at = (n as usize + 1).saturating_mul(size);
        bytes.get(at.min(bytes.len())..at.saturating_add(size).min(bytes.len())).unwrap_or_default()
    };
    // The table of sectors is itself in sectors, listed in the header and
    // then in a chain of lists.
    let mut lists: Vec<u32> = numbers(bytes.get(76..512)?).collect();
    let (mut next, mut turns) = (u32_at(bytes, 68)?, 0);
    while next < LAST && turns < most {
        let list: Vec<u32> = numbers(sector(next)).collect();
        let Some((last, rest)) = list.split_last() else { break };
        lists.extend(rest);
        (next, turns) = (*last, turns + 1);
    }
    let table: Vec<u32> = lists.into_iter().filter(|n| *n < LAST).take(most).flat_map(|n| numbers(sector(n)).collect::<Vec<_>>()).collect();
    let read = |first: u32| chain(first, &table, most).into_iter().fold(Vec::new(), |mut out, n| {
        out.extend_from_slice(sector(n));
        out
    });
    let (dir, mini) = (read(dir), read(mini));
    let mini: Vec<u32> = numbers(&mini).collect();
    let entry = |n: u32| dir.get(n as usize * 128..n as usize * 128 + 128);
    let top = entry(0)?;
    let held = read(u32_at(top, 116)?);
    let mut out = HashMap::new();
    let (mut rest, mut seen) = (vec![u32_at(top, 76)?], HashSet::new());
    while let Some(n) = rest.pop() {
        let Some(e) = entry(n).filter(|_| n < LAST && seen.insert(n)) else { continue };
        rest.extend([u32_at(e, 68)?, u32_at(e, 72)?]);
        let long = u16_at(e, 64)?.clamp(2, 64) - 2;
        let name = String::from_utf16_lossy(&e[..long].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
        let (first, whole) = (u32_at(e, 116)?, u32_at(e, 120)?);
        if e[66] == 2 {
            let mut data = if whole >= cut {
                read(first)
            } else {
                chain(first, &mini, held.len() / small + 1).into_iter().fold(Vec::new(), |mut out, n| {
                    let at = (n as usize).saturating_mul(small);
                    out.extend_from_slice(held.get(at.min(held.len())..at.saturating_add(small).min(held.len())).unwrap_or_default());
                    out
                })
            };
            data.truncate(whole as usize);
            out.insert(name, data);
        }
    }
    Some(out)
}

/// The file as the engines' reader takes it: as it is where it does, and
/// made anew from its streams where it does not.
pub fn mended(bytes: &[u8]) -> Cow<'_, [u8]> {
    if !is(bytes) || cfb::CompoundFile::open(std::io::Cursor::new(bytes)).is_ok() {
        return Cow::Borrowed(bytes);
    }
    let again = || {
        let mut file = cfb::CompoundFile::create(std::io::Cursor::new(Vec::new())).ok()?;
        for (name, data) in streams(bytes)? {
            file.create_stream(format!("/{name}")).ok()?.write_all(&data).ok()?;
        }
        file.flush().ok()?;
        Some(file.into_inner().into_inner())
    };
    again().map_or(Cow::Borrowed(bytes), Cow::Owned)
}

#[cfg(test)]
mod tests {
    fn sample(name: &str) -> Vec<u8> {
        std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files").join(name)).unwrap()
    }

    /// What macOS writes as a .doc, with a table of zeros the engine's
    /// reader will not have, opens with its words.
    #[test]
    fn a_doc_from_the_mac_opens() {
        for (name, words) in [("annual-report-word97.doc", "Northwind"), ("memo-template-word97.dot", "Memo")] {
            let bytes = sample(name);
            let mended = super::mended(&bytes);
            let doc = wordcraft_engine::io::open_bytes(name, &mended).unwrap_or_else(|e| panic!("{name}: {e}"));
            let said = wordcraft_engine::io::save_bytes("a.txt", &doc).unwrap();
            assert!(String::from_utf8_lossy(&said).to_lowercase().contains(&words.to_lowercase()), "{name}");
        }
    }

    /// The streams are the ones the engines' reader finds, and a file cut
    /// short or turned about is no panic.
    #[test]
    fn a_broken_file_is_read_for_what_is_there() {
        let bytes = sample("legacy-inventory-report.xls");
        let mut file = cfb::CompoundFile::open(std::io::Cursor::new(&bytes)).unwrap();
        let mut book = Vec::new();
        std::io::Read::read_to_end(&mut file.open_stream("/Workbook").unwrap(), &mut book).unwrap();
        assert!(super::streams(&bytes).unwrap()["Workbook"] == book);
        for cut in (0..bytes.len()).step_by(997) {
            super::streams(&bytes[..cut]);
        }
        let mut turned = bytes.clone();
        for at in (30..bytes.len().min(6000)).step_by(3) {
            turned[at] = turned[at].wrapping_mul(31).wrapping_add(at as u8);
            super::streams(&turned);
        }
    }
}
