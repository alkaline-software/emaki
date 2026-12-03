//! Filesystem layout for emaki.
//!
//! Everything Emaki owns lives under `~/.emaki` (mode 0700), deliberately
//! outside every repository. The layout is the one the Python Emaki used, so
//! an existing archive, log tree and project registry are picked up as-is:
//!
//! ```text
//! ~/.emaki/
//!   config.json
//!   archive/<project-slug>/<session>.jsonl        (+ <session>/subagents, tool-results)
//!   archive/_codex/<project-slug>/<file>.jsonl    other agents, under a leading underscore
//!   logs/<project-slug>/<YYYY-MM-DD>-<title-slug>-<sid8>.md
//!   state/projects.json                           cwd -> project-slug registry
//!   index.db                                      full-text search
//!   uploads/<session-id>/<id>-<name>
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

fn env_path(name: &str) -> Option<PathBuf> {
    let raw = std::env::var_os(name)?;
    if raw.is_empty() {
        return None;
    }
    let s = raw.to_string_lossy();
    Some(expand_tilde(&s))
}

pub fn expand_tilde(s: &str) -> PathBuf {
    if let Some(rest) = s.strip_prefix("~/") {
        home().join(rest)
    } else if s == "~" {
        home()
    } else {
        PathBuf::from(s)
    }
}

/// The Emaki data directory. `EMAKI_HOME` overrides (tests use it).
///
/// The first time this runs after the rename, `~/.scribe` is moved to
/// `~/.emaki` whole: the archive, logs, state and uploads come along and
/// nothing is copied. A failed move leaves the old directory in place and
/// starts fresh, never half of each.
///
/// The move is looked for once a run, not at every call: every path the
/// app names starts here, many times a frame.
pub fn root() -> PathBuf {
    if let Some(p) = env_path("EMAKI_HOME") {
        return p;
    }
    let new = home().join(".emaki");
    static MOVED: std::sync::Once = std::sync::Once::new();
    MOVED.call_once(|| {
        if !new.exists() {
            let old = legacy_root();
            if old.is_dir() {
                let _ = fs::rename(&old, &new);
            }
        }
    });
    new
}

/// Where the data lived before the rename. Only for recognizing sessions
/// that ran under it (the explainer's) and paths written then, never for
/// reading or writing.
pub fn legacy_root() -> PathBuf {
    home().join(".scribe")
}

/// A path a transcript recorded under the old data directory, pointed at
/// where the file is now. Anything else comes back unchanged.
pub fn relocate_legacy(path: &str) -> String {
    let old = legacy_root();
    if let Ok(rest) = Path::new(path).strip_prefix(&old) {
        let moved = root().join(rest);
        if !Path::new(path).exists() && moved.exists() {
            return moved.to_string_lossy().to_string();
        }
    }
    path.to_string()
}

pub fn claude_home() -> PathBuf {
    env_path("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home().join(".claude"))
}

/// Where Claude Code keeps its JSONL transcripts.
pub fn projects_dir() -> PathBuf {
    claude_home().join("projects")
}

pub fn codex_home() -> PathBuf {
    env_path("CODEX_HOME").unwrap_or_else(|| home().join(".codex"))
}


pub fn config_file() -> PathBuf {
    root().join("config.json")
}
pub fn logs_dir() -> PathBuf {
    root().join("logs")
}
pub fn state_dir() -> PathBuf {
    root().join("state")
}
pub fn cache_dir() -> PathBuf {
    root().join("cache")
}
pub fn run_dir() -> PathBuf {
    root().join("run")
}
pub fn archive_dir() -> PathBuf {
    root().join("archive")
}
pub fn uploads_dir(session_id: &str) -> PathBuf {
    let base = root().join("uploads");
    if session_id.is_empty() {
        base
    } else {
        base.join(safe_component(session_id))
    }
}

/// Whether a folder is under one of the system's temporary places: a
/// scratch folder an agent or a script was run in, which the system
/// clears by itself and nobody goes back to.
pub fn is_temp_dir(path: &str) -> bool {
    // A remote computer's folder by its path there, against the roots
    // every Unix has: this computer's own temporary folder is not its.
    // Left as it came, `ssh://mac-mini/private/tmp/…` was no temporary
    // folder, and a remote's scratch runs stood among its projects.
    if let Some((_, there)) = crate::remote::split(path) {
        return ["/tmp", "/private/tmp", "/var/tmp", "/var/folders", "/private/var/folders"].iter().any(|root| there == *root || there.starts_with(&format!("{root}/")));
    }
    let p = path.replace('\\', "/");
    let under = |root: &str| {
        let root = root.trim_end_matches('/');
        !root.is_empty() && (p == root || p.starts_with(&format!("{root}/")))
    };
    let system = std::env::temp_dir().to_string_lossy().replace('\\', "/");
    under(&system) || ["/tmp", "/private/tmp", "/var/tmp", "/var/folders", "/private/var/folders"].iter().any(|root| under(root))
}

/// Create the whole tree with private permissions. Idempotent.
pub fn ensure_dirs() -> std::io::Result<()> {
    let r = root();
    fs::create_dir_all(&r)?;
    chmod700(&r);
    for d in [logs_dir(), state_dir(), state_dir().join("context"), cache_dir(), run_dir(), archive_dir(), uploads_dir(""), root().join("remote")] {
        fs::create_dir_all(&d)?;
        chmod700(&d);
    }
    Ok(())
}

#[cfg(unix)]
fn chmod700(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
}
#[cfg(not(unix))]
fn chmod700(_path: &Path) {}

// ---------------------------------------------------------------- slugs

/// Lowercase ASCII slug. Empty input yields `untitled`.
pub fn slugify(text: &str, max_len: usize) -> String {
    if text.is_empty() {
        return "untitled".into();
    }
    let ascii: String = text
        .nfkd()
        .filter(|c| c.is_ascii())
        .collect::<String>()
        .to_ascii_lowercase();
    let mut out = String::with_capacity(ascii.len());
    let mut dash = false;
    for c in ascii.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            dash = false;
        } else if !dash {
            out.push('-');
            dash = true;
        }
    }
    let mut slug = out.trim_matches('-').to_string();
    if slug.len() > max_len {
        slug.truncate(max_len);
        slug = slug.trim_end_matches('-').to_string();
    }
    if slug.is_empty() {
        "untitled".into()
    } else {
        slug
    }
}

/// A single path component that cannot escape its directory.
pub fn safe_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = false;
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
            out.push(c);
            run = false;
        } else if !run {
            out.push('_');
            run = true;
        }
    }
    let cleaned = out.trim_start_matches('.').to_string();
    let cleaned = if cleaned.is_empty() { "unnamed".to_string() } else { cleaned };
    cleaned.chars().take(120).collect()
}

/// Best-effort inverse of Claude Code's cwd mangling (lossy; display only).
///
/// Claude Code replaces every character outside `[A-Za-z0-9]` with `-`, so
/// `/Users/jp/proj` becomes `-Users-jp-proj` and `C:\Users\jp\proj`
/// becomes `C--Users-jp-proj`. A drive letter followed by two dashes is the
/// Windows shape.
pub fn decode_project_dir(name: &str) -> String {
    let b = name.as_bytes();
    if b.len() > 3 && b[0].is_ascii_alphabetic() && &b[1..3] == b"--" {
        return format!("{}:\\{}", &name[..1], name[3..].replace('-', "\\"));
    }
    if let Some(rest) = name.strip_prefix('-') {
        format!("/{}", rest.replace('-', "/"))
    } else {
        name.to_string()
    }
}

pub fn tilde(path: &str) -> String {
    let h = home().to_string_lossy().to_string();
    if let Some(rest) = path.strip_prefix(&h) {
        format!("~{rest}")
    } else {
        path.to_string()
    }
}

// ---------------------------------------------------------------- project registry

static REGISTRY_LOCK: Mutex<()> = Mutex::new(());

/// Stable, friendly directory name for a project.
///
/// The basename is what a human recognizes. Two checkouts sharing a basename
/// would collide, so the first cwd to claim a slug keeps it and later ones get
/// a short hash suffix. The claim is recorded in `state/projects.json` so the
/// answer never changes underneath an existing log directory.
///
/// A claim never changes, so each answer is kept for the life of the
/// process (per registry file, since tests and `EMAKI_HOME` move it). The
/// window asks for every session's project on every frame, and without
/// this each ask read the registry off disk: a third of a core while
/// anything on screen was moving.
pub fn project_slug(cwd: &str) -> String {
    static KNOWN: std::sync::Mutex<BTreeMap<(PathBuf, String), String>> = std::sync::Mutex::new(BTreeMap::new());
    let known_key = (state_dir().join("projects.json"), cwd.to_string());
    if let Some(found) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get(&known_key) {
        return found.clone();
    }
    let slug = claim_project_slug(cwd);
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(known_key, slug.clone());
    slug
}

/// A project's name before any claim: its folder's name as a slug. Two
/// folders of one name have this alike, and `project_slug` tells them
/// apart.
pub fn project_base(cwd: &str) -> String {
    let base_name = absolute(cwd)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "root".into());
    slugify(&base_name, 48)
}

/// The names that tell apart projects whose folders have one name
/// (`project_base`), as a person would: each takes as many of the folders
/// it is in as it needs, `fruit/apple` beside `fav/apple`, and
/// `fruit/today/apple` beside `fav/today/apple`. A folder that holds
/// another of them keeps the shorter name, since the other's names it:
/// `surveydown` and, inside it, `surveydown/surveydown`. A remote's
/// folder is named by its path there. In the order given.
pub fn distinct_names(folders: &[&str]) -> Vec<String> {
    let paths: Vec<PathBuf> = folders.iter().map(|f| absolute(crate::remote::path_of(f))).collect();
    let parts: Vec<Vec<String>> = paths
        .iter()
        .map(|p| p.components().filter_map(|c| if let std::path::Component::Normal(n) = c { Some(slugify(&n.to_string_lossy(), 48)) } else { None }).collect())
        .collect();
    let mut take: Vec<usize> = parts.iter().map(|p| p.len().min(1)).collect();
    let name = |i: usize, take: &[usize]| {
        let p = &parts[i];
        if p.is_empty() { "root".to_string() } else { p[p.len() - take[i]..].join("/") }
    };
    loop {
        let names: Vec<String> = (0..parts.len()).map(|i| name(i, &take)).collect();
        let mut grow = Vec::new();
        for i in 0..parts.len() {
            let same: Vec<usize> = (0..parts.len()).filter(|&j| j != i && names[j] == names[i]).collect();
            if same.is_empty() {
                continue;
            }
            let holds = same.iter().any(|&j| paths[j] != paths[i] && paths[j].starts_with(&paths[i]));
            if !holds && take[i] < parts[i].len() {
                grow.push(i);
            }
        }
        if grow.is_empty() {
            return names;
        }
        for i in grow {
            take[i] += 1;
        }
    }
}

fn claim_project_slug(cwd: &str) -> String {
    let base = project_base(cwd);
    let key = absolute(cwd).to_string_lossy().to_string();

    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let registry_path = state_dir().join("projects.json");
    let mut registry: BTreeMap<String, String> = read_json(&registry_path)
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    if let Some(found) = registry.get(&key) {
        return found.clone();
    }
    let taken: std::collections::HashSet<&String> = registry.values().collect();
    let slug = if taken.contains(&base) {
        let digest = sha1_smol::Sha1::from(key.as_bytes()).digest().to_string();
        format!("{base}-{}", &digest[..6])
    } else {
        base
    };
    registry.insert(key, slug.clone());
    let _ = ensure_dirs();
    let _ = write_json(&registry_path, &serde_json::to_value(&registry).unwrap_or(Value::Null));
    slug
}

pub fn absolute(p: &str) -> PathBuf {
    // A remote's folder (`remote::folder`) is whole as it is written.
    if p.starts_with(crate::remote::SCHEME) {
        return PathBuf::from(p);
    }
    let p = if p.is_empty() { "." } else { p };
    let path = expand_tilde(p);
    if path.is_absolute() {
        normalize(&path)
    } else {
        std::env::current_dir().map(|c| normalize(&c.join(&path))).unwrap_or(path)
    }
}

fn normalize(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Where a session's markdown lives:
/// `<logs>/<project-slug>/<YYYY-MM-DD>-<title-slug>-<sid8>.md`.
pub fn log_path(cwd: &str, session_id: &str, title: &str, started: &str) -> PathBuf {
    let day = started.get(..10).unwrap_or("0000-00-00");
    let sid = safe_component(session_id);
    let sid8: String = sid.chars().take(8).collect();
    let name = format!("{day}-{}-{sid8}.md", slugify(title, 48));
    logs_dir().join(project_slug(cwd)).join(name)
}

// ---------------------------------------------------------------- json helpers

pub fn read_json(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn write_json(path: &Path, data: &Value) -> std::io::Result<()> {
    let mut text = serde_json::to_string_pretty(data)?;
    text.push('\n');
    write_atomic(path, text.as_bytes())
}

/// Write via a sibling temp file and rename, so a reader sees either the old
/// file or the new one and never a half-written one.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into());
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

/// A process-wide "this is the explainer's scratch cwd" check. Sessions that
/// ran there are Emaki's own helper children and are dropped from the index.
pub fn is_explainer_cwd(cwd: &str, own_root: &str) -> bool {
    let path = absolute(cwd);
    let s = path.to_string_lossy();
    let s = s.trim_end_matches('/');
    if !own_root.is_empty() && s.starts_with(own_root) {
        return true;
    }
    s.ends_with("/run/explain")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_dirs_decode_on_both_path_shapes() {
        assert_eq!(decode_project_dir("-Users-jp-proj"), "/Users/jp/proj");
        assert_eq!(decode_project_dir("C--Users-jp-proj"), "C:\\Users\\jp\\proj");
        assert_eq!(decode_project_dir("D--"), "D--");
        assert_eq!(decode_project_dir("plain"), "plain");
    }

    #[test]
    fn slugs_and_components_are_portable() {
        assert_eq!(slugify("My Project (v2)", 48), "my-project-v2");
        assert_eq!(slugify("", 48), "untitled");
        assert_eq!(safe_component("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_component("C:\\Users\\jp"), "C_Users_jp");
    }

    #[test]
    fn normalize_drops_dot_and_dotdot_on_any_separator() {
        let p = normalize(Path::new("/a/b/../c/./d"));
        assert_eq!(p, PathBuf::from("/a/c/d"));
    }
}
