//! Open faces drawn to the widths of Office's, for a computer without them:
//! Open Metric Fonts (https://github.com/open-metric-fonts/open-metric-fonts,
//! OFL), one pack on the studio's own release, fetched at the person's press
//! and kept once for every app (`shelf.rs`). Which stands for which is
//! `wordcraft_fonts::word::STAND_INS`.

use std::path::PathBuf;

pub use crate::look_alike_pack::BYTES;
use crate::look_alike_pack::{SHA256, URL};
use crate::shelf;

const NAME: &str = "look-alikes";

/// The folder of the faces, where they are here.
pub fn folder() -> Option<PathBuf> {
    shelf::folder(NAME)
}

/// The faces fetched, checked and put in their folder, saying the bytes so far.
pub fn fetch(progress: &dyn Fn(u64)) -> Result<PathBuf, String> {
    let zip = shelf::shelf().join(".look-alikes.zip");
    let from = std::env::var("ALKALINE_LOOK_ALIKES").ok().filter(|u| !u.is_empty()).unwrap_or_else(|| URL.into());
    let done = shelf::take(&from, BYTES, SHA256, &zip, progress).and_then(|()| shelf::unpack(&shelf::shelf(), NAME, "txt", std::fs::File::open(&zip).map_err(|e| e.to_string())?));
    let _ = std::fs::remove_file(&zip);
    done
}
