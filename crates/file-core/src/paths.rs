//! Where a product's data is, as it said (`crate::install`), and how a file
//! of it is written: a temp file and a rename, so a reader sees the old file
//! or the new one and never half of one.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::Value;

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

/// The studio's folder in the home folder, where each of its apps keeps a
/// folder of its own and all of them what they share.
pub fn studio() -> PathBuf {
    home().join(".alkaline")
}

/// The product's data folder.
pub fn root() -> PathBuf {
    (crate::product().root)()
}

/// What is remembered between launches.
pub fn state_dir() -> PathBuf {
    root().join("state")
}

/// What can be thrown away and made again.
pub fn cache_dir() -> PathBuf {
    root().join("cache")
}

pub fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

pub fn write_json(path: &Path, data: &Value) -> std::io::Result<()> {
    let mut text = serde_json::to_string_pretty(data)?;
    text.push('\n');
    write_atomic(path, text.as_bytes())
}

/// Write through a sibling temp file and a rename.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
    let tmp = path.with_file_name(format!("{name}.tmp{}", std::process::id()));
    let result = (|| {
        let mut fh = fs::File::create(&tmp)?;
        fh.write_all(bytes)?;
        fh.sync_all().ok();
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
