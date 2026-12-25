//! Aptos, the face a new Office document is written in, from Microsoft to
//! the person's own computer.
//!
//! Microsoft offers it for apps without Office's font service, and its terms
//! let a person install and use any number of copies and pass none on. So
//! nothing of it is in the app or on a server of the studio's: it is fetched
//! from Microsoft at the person's press, its terms are shown as the file
//! brings them, and it is unpacked once they are agreed to. The file is held
//! to a checksum, so a changed one is not taken for it.
//!
//! It is kept once for every app of the studio, in
//! `~/.alkaline/office-fonts/aptos/`; a copy with a folder of its own (a
//! test, a probe) keeps it there.

use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::paths;

const URL: &str = "https://download.microsoft.com/download/8/6/0/860a94fa-7feb-44ef-ac79-c072d9113d69/Microsoft%20Aptos%20Fonts.zip";
pub const BYTES: u64 = 2_979_784;
const SHA256: &str = "6528fd120e719a9f985e94214eca6887d1653b88456916a792a630b02e95b025";
/// Microsoft's page of it, for when the file is no longer the one known.
pub const PAGE: &str = "https://www.microsoft.com/en-us/download/details.aspx?id=106087";

/// Where Office's faces the person fetched are kept, a folder each.
pub fn shelf() -> PathBuf {
    let root = paths::root();
    if root.starts_with(paths::studio()) { paths::studio().join("office-fonts") } else { root.join("office-fonts") }
}

/// The folder of its faces, where it is here.
pub fn folder() -> Option<PathBuf> {
    Some(shelf().join("aptos")).filter(|d| d.is_dir())
}

fn waiting() -> PathBuf {
    shelf().join(".aptos.zip")
}

/// The file fetched and checked, saying the bytes so far, and the terms it
/// brings. Nothing is installed by it.
pub fn fetch(progress: &dyn Fn(u64)) -> Result<String, String> {
    let to = waiting();
    let got = (|| {
        std::fs::create_dir_all(shelf()).map_err(|e| e.to_string())?;
        let from = std::env::var("ALKALINE_APTOS").ok().filter(|u| !u.is_empty()).unwrap_or_else(|| URL.into());
        let response = crate::update::agent(true).get(&from).call().map_err(crate::update::describe)?;
        let mut reader = response.into_reader().take(BYTES + 1);
        let mut file = std::fs::File::create(&to).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut came = 0u64;
        loop {
            let n = reader.read(&mut buf).map_err(|e| format!("the download stopped: {e}"))?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            std::io::Write::write_all(&mut file, &buf[..n]).map_err(|e| e.to_string())?;
            came += n as u64;
            progress(came);
        }
        let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if came != BYTES || sum != SHA256 {
            return Err("the file that came is not the one expected".to_string());
        }
        terms_in(std::fs::File::open(&to).map_err(|e| e.to_string())?)
    })();
    if got.is_err() {
        refuse();
    }
    got
}

fn terms_in(zip: impl Read + std::io::Seek) -> Result<String, String> {
    let mut archive = zip::ZipArchive::new(zip).map_err(|e| e.to_string())?;
    let name = archive.file_names().find(|n| n.to_ascii_lowercase().ends_with(".rtf")).map(String::from).ok_or("the file came without its terms")?;
    let mut rtf = Vec::new();
    archive.by_name(&name).map_err(|e| e.to_string())?.take(4 << 20).read_to_end(&mut rtf).map_err(|e| e.to_string())?;
    let words = plain(&String::from_utf8_lossy(&rtf));
    if words.trim().is_empty() { Err("the file came without its terms".into()) } else { Ok(words) }
}

/// The terms agreed to: the faces and the terms put in their folder.
pub fn agree() -> Result<PathBuf, String> {
    let done = unpack(&shelf(), std::fs::File::open(waiting()).map_err(|e| e.to_string())?);
    refuse();
    done
}

/// The terms refused, or the window gone with them unanswered: what was
/// fetched is thrown away.
pub fn refuse() {
    let _ = std::fs::remove_file(waiting());
}

fn unpack(shelf: &Path, zip: impl Read + std::io::Seek) -> Result<PathBuf, String> {
    let part = shelf.join(".aptos.part");
    let _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(zip).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        // Only a file's own name, never a path the zip names.
        let Some(name) = entry.enclosed_name().and_then(|p| p.file_name().map(PathBuf::from)) else { continue };
        let kept = name.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("rtf"));
        if !entry.is_file() || !kept {
            continue;
        }
        let mut out = std::fs::File::create(part.join(name)).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
    }
    let dest = shelf.join("aptos");
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

/// The words of an RTF text, a line a paragraph.
fn plain(rtf: &str) -> String {
    let mut out = String::new();
    // Whether the group read is one of words, and how many bytes stand in
    // for a `\u` letter after it.
    let mut groups: Vec<(bool, usize)> = vec![(true, 1)];
    let mut skip = 0usize;
    let mut at = rtf.char_indices().peekable();
    let push = |out: &mut String, c: char, groups: &[(bool, usize)], skip: &mut usize| {
        if *skip > 0 {
            *skip -= 1;
        } else if groups.last().is_some_and(|g| g.0) {
            out.push(c);
        }
    };
    while let Some((_, c)) = at.next() {
        match c {
            '{' => groups.push(*groups.last().unwrap_or(&(true, 1))),
            '}' => {
                if groups.len() > 1 {
                    groups.pop();
                }
                skip = 0;
            }
            '\r' | '\n' => {}
            '\\' => {
                let Some(&(_, next)) = at.peek() else { break };
                if !next.is_ascii_alphabetic() {
                    at.next();
                    match next {
                        '\'' => {
                            let code: String = (0..2).filter_map(|_| at.next().map(|(_, c)| c)).collect();
                            if let Ok(byte) = u8::from_str_radix(&code, 16) {
                                let (letter, ..) = encoding_rs::WINDOWS_1252.decode(std::slice::from_ref(&byte));
                                for c in letter.chars() {
                                    push(&mut out, c, &groups, &mut skip);
                                }
                            }
                        }
                        '*' => groups.last_mut().expect("the outermost stays").0 = false,
                        '~' => push(&mut out, ' ', &groups, &mut skip),
                        '_' => push(&mut out, '-', &groups, &mut skip),
                        '\\' | '{' | '}' => push(&mut out, next, &groups, &mut skip),
                        _ => {}
                    }
                    continue;
                }
                let mut word = String::new();
                while let Some((_, c)) = at.next_if(|(_, c)| c.is_ascii_alphabetic()) {
                    word.push(c);
                }
                let mut number = String::new();
                while let Some((_, c)) = at.next_if(|(_, c)| c.is_ascii_digit() || (*c == '-' && number.is_empty())) {
                    number.push(c);
                }
                at.next_if(|(_, c)| *c == ' ');
                let here = groups.last_mut().expect("the outermost stays");
                match word.as_str() {
                    "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "object" | "header" | "footer" | "headerl" | "headerr" | "headerf" | "footerl" | "footerr" | "footerf" | "listtext" | "pntext" | "fldinst" => here.0 = false,
                    "par" | "line" | "sect" | "page" => {
                        if here.0 {
                            out.push('\n');
                        }
                    }
                    "tab" => push(&mut out, ' ', &groups, &mut skip),
                    "uc" => here.1 = number.parse().unwrap_or(1),
                    "u" => {
                        let after = here.1;
                        if let Some(c) = number.parse::<i32>().ok().and_then(|n| char::from_u32(if n < 0 { n + 65536 } else { n } as u32)) {
                            push(&mut out, c, &groups, &mut skip);
                        }
                        skip = after;
                    }
                    "lquote" => push(&mut out, '‘', &groups, &mut skip),
                    "rquote" => push(&mut out, '’', &groups, &mut skip),
                    "ldblquote" => push(&mut out, '“', &groups, &mut skip),
                    "rdblquote" => push(&mut out, '”', &groups, &mut skip),
                    "endash" => push(&mut out, '–', &groups, &mut skip),
                    "emdash" => push(&mut out, '—', &groups, &mut skip),
                    "bullet" => push(&mut out, '•', &groups, &mut skip),
                    _ => {}
                }
            }
            c => push(&mut out, c, &groups, &mut skip),
        }
    }
    let lines: Vec<&str> = out.lines().map(str::trim).collect();
    lines.join("\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_read_as_words() {
        let rtf = r"{\rtf1\ansi{\fonttbl{\f0 Aptos;}}{\*\generator Word;}\pard\b TERMS\b0\par You may install \ldblquote any number\rdblquote  of copies.\par{\listtext 1.\tab}Microsoft\rquote s \u8212\'97 caf\'e9 \{a\}\par}";
        assert_eq!(plain(rtf), "TERMS\nYou may install “any number” of copies.\nMicrosoft’s — café {a}");
    }

    #[test]
    fn its_faces_and_terms_are_unpacked_and_nothing_else() {
        let shelf = tempfile::tempdir().unwrap();
        let mut bytes = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut bytes);
        for (name, words) in [("Aptos.ttf", "face"), ("Terms.rtf", r"{\rtf1 The terms\par}"), ("run.sh", "no")] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, words.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        assert_eq!(terms_in(std::io::Cursor::new(bytes.get_ref())).unwrap(), "The terms");
        let to = unpack(shelf.path(), std::io::Cursor::new(bytes.get_ref())).unwrap();
        assert!(to.join("Aptos.ttf").is_file() && to.join("Terms.rtf").is_file() && !to.join("run.sh").exists());
    }
}
