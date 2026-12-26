//! (Studio addition.) A picture as it came, kept under what was made of it, told from the same picture used plain. PowerPoint gives parts of the same bytes one part as it saves, and takes one that is both an original and a picture for broken: its own originals are JPEG XR and are never like another. Ours stay what they were, with a mark in the place their kind has for remarks, which nothing draws.

const WORDS: &[u8] = b"original";
const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
/// Where a PNG's first chunk ends: what goes before the pixels goes after it.
const HEAD: usize = 8 + 25;

/// The mark, and where it goes. None for a kind that has no place for one.
fn mark(bytes: &[u8]) -> Option<(usize, Vec<u8>)> {
    if bytes.starts_with(PNG) && bytes.get(12..16) == Some(b"IHDR") && bytes.len() > HEAD {
        let mut out = Vec::new();
        crate::png::chunk(&mut out, b"tEXt", &[b"Comment\0", WORDS].concat());
        return Some((HEAD, out));
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        // After the first segment, which says what the file is and is to stay first.
        let first = 4 + usize::from(u16::from_be_bytes([*bytes.get(4)?, *bytes.get(5)?]));
        let at = if bytes.get(3)? & 0xF0 == 0xE0 && first < bytes.len() { first } else { 2 };
        let size = u16::try_from(WORDS.len() + 2).ok()?.to_be_bytes();
        return Some((at, [&[0xFF, 0xFE][..], &size, WORDS].concat()));
    }
    None
}

/// The picture with its mark.
pub fn marked(bytes: &[u8]) -> Vec<u8> {
    match mark(bytes) {
        Some((at, mark)) if bytes.get(at..at + mark.len()) != Some(&mark[..]) => [&bytes[..at], &mark, &bytes[at..]].concat(),
        _ => bytes.to_vec(),
    }
}

/// The picture as it was before it was marked. None where it has no mark.
pub fn unmarked(bytes: &[u8]) -> Option<Vec<u8>> {
    let (at, mark) = mark(bytes)?;
    (bytes.get(at..at + mark.len()) == Some(&mark[..])).then(|| [&bytes[..at], &bytes[at + mark.len()..]].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_goes_on_once_and_comes_off_whole() {
        let png = crate::png::transparent_1x1();
        let jpeg = [&[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 1, 2, 0xFF, 0xDB, 0x00, 0x03, 7][..], &[0; 9]].concat();
        for picture in [png, jpeg] {
            let with = marked(&picture);
            assert_ne!(with, picture);
            assert_eq!(marked(&with), with);
            assert_eq!(unmarked(&with).unwrap(), picture);
            assert!(unmarked(&picture).is_none());
        }
        assert_eq!(marked(b"GIF89a"), b"GIF89a");
    }
}
