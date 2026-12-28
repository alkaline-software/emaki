//! Filesystem layout for emaki.
//!
//! Everything Emaki owns lives under `~/.alkaline/emaki` (mode 0700),
//! deliberately outside every repository, in the folder each of the studio's
//! apps keeps its own in. The layout is the one the Python Emaki used, so an
//! existing archive, log tree and project registry are picked up as-is:
//!
//! ```text
//! ~/.alkaline/emaki/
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

/// The studio's folder in the home folder, where each of its apps keeps
/// a folder of its own.
pub fn studio() -> PathBuf {
    home().join(".alkaline")
}

/// The Emaki data directory, `~/.alkaline/emaki`. `EMAKI_HOME` overrides
/// (tests use it).
///
/// The first time this runs, a folder from before the move is moved here
/// whole (`settle`): `~/.emaki`, or `~/.scribe` from before the rename. The
/// archive, logs, state and uploads come along and nothing is copied.
///
/// The move waits for a launch with no other Emaki running. One running
/// now (the installed app beside a build) works in the folder from before
/// and opens its files there by name: moved under it, it would make an
/// empty folder there and write half the data to that. Until then this
/// one works in the folder from before too.
///
/// The move is looked for once a run, not at every call: every path the
/// app names starts here, many times a frame. Another Emaki is asked
/// after (`pgrep`) only when there is a folder to move: a first launch
/// has none, and the question was most of its first call.
pub fn root() -> PathBuf {
    if let Some(p) = env_path("EMAKI_HOME") {
        return p;
    }
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let (new, old) = (studio().join("emaki"), legacy_roots());
        if !new.exists() {
            if let Some(from) = old.iter().find(|p| p.is_dir()).filter(|_| other_emaki_running()) {
                return from.clone();
            }
        }
        settle(&new, &old)
    })
    .clone()
}

/// Whether an Emaki other than this process is running on this machine
/// now. Its ancestors count: the CLI run in a terminal of an Emaki is
/// that Emaki's child, and a Mac's `pgrep` leaves ancestors out unless
/// asked (`-a`, which on Linux means something else). Off Unix none is
/// known.
fn other_emaki_running() -> bool {
    if !cfg!(unix) {
        return false;
    }
    let args: &[&str] = if cfg!(target_os = "macos") { &["-a", "-x", "Emaki"] } else { &["-x", "Emaki"] };
    let Ok(out) = crate::process::command("pgrep").args(args).output() else { return false };
    let own = std::process::id();
    String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.trim().parse::<u32>().ok()).any(|pid| pid != own)
}

/// Where the data is: `new`, moved there from the first of `old` that is
/// a folder when `new` is not there yet. The move is a rename, whole, so
/// the data is never half in each; nothing is copied. A move that fails
/// leaves the data where it was and that folder is used, so nothing goes
/// missing; another copy of the app that moved it first is no failure.
pub fn settle(new: &Path, old: &[PathBuf]) -> PathBuf {
    if new.exists() {
        return new.to_path_buf();
    }
    let Some(from) = old.iter().find(|p| p.is_dir()) else {
        return new.to_path_buf();
    };
    if let Some(parent) = new.parent() {
        let _ = fs::create_dir_all(parent);
    }
    match fs::rename(from, new) {
        Ok(()) => new.to_path_buf(),
        Err(_) if new.exists() => new.to_path_buf(),
        Err(_) => from.clone(),
    }
}

/// Where the data lived before, newest first: `~/.emaki`, and `~/.scribe`
/// before the rename. Only for the move, for recognizing sessions that ran
/// under them (the explainer's) and for paths written then, never for
/// reading or writing.
pub fn legacy_roots() -> Vec<PathBuf> {
    vec![home().join(".emaki"), home().join(".scribe")]
}

/// Whether `path` is `dir` or inside it, by the names alone: `dir` at its
/// start, ending at a separator (`~/.emaki-old` is not in `~/.emaki`).
/// Asked of sessions as the home page is drawn and as the index is made,
/// so it is a comparison of two strings, `dir` made once by the caller:
/// `Path::starts_with` takes both apart into components first, at a
/// hundred times the cost.
pub fn is_within(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir).is_some_and(|rest| rest.is_empty() || rest.starts_with(std::path::is_separator))
}

/// A path recorded under a data directory from before the move, pointed at
/// where the file is now. Anything else comes back unchanged.
pub fn relocate_legacy(path: &str) -> String {
    for old in legacy_roots() {
        if let Ok(rest) = Path::new(path).strip_prefix(&old) {
            let moved = root().join(rest);
            if !Path::new(path).exists() && moved.exists() {
                return moved.to_string_lossy().to_string();
            }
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

/// The Antigravity CLI's own folder, `~/.gemini/antigravity-cli`. The CLI
/// reads no variable that moves it, so `ANTIGRAVITY_CLI_HOME` is ours, for
/// tests and probes.
pub fn antigravity_home() -> PathBuf {
    env_path("ANTIGRAVITY_CLI_HOME").unwrap_or_else(|| home().join(".gemini").join("antigravity-cli"))
}

/// Pi's own folder, `~/.pi/agent`, moved by the variable Pi itself reads.
/// `auth.json` in it is the person's and is never opened.
pub fn pi_agent_dir() -> PathBuf {
    env_path("PI_CODING_AGENT_DIR").unwrap_or_else(|| home().join(".pi").join("agent"))
}

/// Where Pi keeps its sessions: where its variable or its settings
/// (`sessionDir`) say, else in its own folder.
pub fn pi_sessions() -> PathBuf {
    if let Some(dir) = env_path("PI_CODING_AGENT_SESSION_DIR") {
        return dir;
    }
    let home = pi_agent_dir();
    let set = read_json(&home.join("settings.json")).and_then(|v| v.get("sessionDir").and_then(|d| d.as_str()).map(str::to_string)).filter(|d| !d.is_empty());
    match set.map(|d| expand_tilde(&d)) {
        Some(dir) if dir.is_absolute() => dir,
        _ => home.join("sessions"),
    }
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
    // Asked of every session at every draw of a list of them: the system's
    // own place is asked for once, and nothing is copied.
    static SYSTEM: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let system = SYSTEM.get_or_init(|| std::env::temp_dir().to_string_lossy().replace('\\', "/"));
    let p = if path.contains('\\') { std::borrow::Cow::Owned(path.replace('\\', "/")) } else { path.into() };
    let under = |root: &str| {
        let root = root.trim_end_matches('/');
        !root.is_empty() && p.strip_prefix(root).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    under(system) || ["/tmp", "/private/tmp", "/var/tmp", "/var/folders", "/private/var/folders"].iter().any(|root| under(root))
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

/// A project's key: the name of its directory in the archive and the logs,
/// and what `ui.json` knows it by. Never shown to a person, who sees the
/// folder's own name (`project_name`): a key is plain letters, so a folder
/// named in Chinese has "untitled" for one.
///
/// Two folders of one name would collide, so the first to claim a key keeps
/// it and a later one takes the folders it is in before its name (`free_slug`).
/// Until v0.8.0 it took six digits of a hash after it, and those claimed then
/// stand. The claim is recorded in `state/projects.json` so the answer never
/// changes underneath an existing log directory.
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

/// A project's name: its folder's own, as the person wrote it. Two folders
/// may share one, and `distinct_names` tells them apart.
pub fn project_name(cwd: &str) -> String {
    absolute(crate::remote::path_of(cwd)).file_name().map(|s| s.to_string_lossy().nfc().collect::<String>()).filter(|s| !s.is_empty()).unwrap_or_else(|| "/".into())
}

/// The name of the project with this key, by the folder that claimed it:
/// for one known by its key alone, whose sessions are no longer listed.
/// None where no folder has it.
pub fn name_of_slug(slug: &str) -> Option<String> {
    static NAMES: Mutex<BTreeMap<(PathBuf, String), Option<String>>> = Mutex::new(BTreeMap::new());
    let key = (state_dir().join("projects.json"), slug.to_string());
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    names
        .entry(key)
        .or_insert_with_key(|(path, slug)| {
            let claims: BTreeMap<String, String> = read_json(path).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
            claims.iter().find(|(_, s)| *s == slug).map(|(cwd, _)| project_name(cwd))
        })
        .clone()
}

/// The names that tell apart projects whose folders have one name
/// (`project_name`, read without regard to case), as a person would: each takes as many of the folders
/// it is in as it needs, `fruit/apple` beside `fav/apple`, and
/// `fruit/today/apple` beside `fav/today/apple`. A folder that holds
/// another of them keeps the shorter name, since the other's names it:
/// `surveydown` and, inside it, `surveydown/surveydown`. A remote's
/// folder is named by its path there. In the order given.
pub fn distinct_names(folders: &[&str]) -> Vec<String> {
    let paths: Vec<PathBuf> = folders.iter().map(|f| absolute(crate::remote::path_of(f))).collect();
    let parts: Vec<Vec<String>> = paths
        .iter()
        .map(|p| p.components().filter_map(|c| if let std::path::Component::Normal(n) = c { Some(n.to_string_lossy().nfc().collect::<String>()) } else { None }).collect())
        .collect();
    let mut take: Vec<usize> = parts.iter().map(|p| p.len().min(1)).collect();
    let name = |i: usize, take: &[usize]| {
        let p = &parts[i];
        if p.is_empty() { "/".to_string() } else { p[p.len() - take[i]..].join("/") }
    };
    loop {
        let names: Vec<String> = (0..parts.len()).map(|i| name(i, &take).to_lowercase()).collect();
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
            return (0..parts.len()).map(|i| name(i, &take)).collect();
        }
        for i in grow {
            take[i] += 1;
        }
    }
}

fn claim_project_slug(cwd: &str) -> String {
    let key = absolute(cwd).to_string_lossy().to_string();

    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let registry_path = state_dir().join("projects.json");
    let mut registry: BTreeMap<String, String> = read_json(&registry_path)
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    if let Some(found) = registry.get(&key) {
        return found.clone();
    }
    let slug = free_slug(&key, &registry.values().map(String::as_str).collect());
    registry.insert(key, slug.clone());
    let _ = ensure_dirs();
    let _ = write_json(&registry_path, &serde_json::to_value(&registry).unwrap_or(Value::Null));
    slug
}

/// A key nobody has for the folder at `path`: its name as a slug, then as
/// many of the folders it is in before it as make one of its own, and a
/// count after it once those run out.
fn free_slug(path: &str, taken: &std::collections::HashSet<&str>) -> String {
    let parts: Vec<String> = Path::new(path).components().filter_map(|c| if let std::path::Component::Normal(n) = c { Some(slugify(&n.to_string_lossy(), 48)) } else { None }).collect();
    let base = parts.last().cloned().unwrap_or_else(|| "root".into());
    (1..=parts.len().max(1))
        .map(|n| if parts.is_empty() { base.clone() } else { parts[parts.len() - n..].join("-") })
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(|slug| slug.len() <= 120 && !taken.contains(slug.as_str()))
        .unwrap_or(base)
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

/// What a file of settings or of state holds, written by this version or
/// another. A value this one cannot take is left at its default by itself:
/// with the whole file dropped for one, an update that changes the shape of
/// a value would put back everything else a person has chosen.
pub fn read_as<T: serde::Serialize + serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    read_json(path).map(taken).unwrap_or_default()
}

fn taken<T: serde::Serialize + serde::de::DeserializeOwned + Default>(v: Value) -> T {
    if let Ok(whole) = serde_json::from_value(v.clone()) {
        return whole;
    }
    // Each value of `from` put into `all` at `at`, whole where it can be
    // read, else what is in it one by one.
    fn lay(all: &mut Value, at: &str, from: &Value, reads: &dyn Fn(&Value) -> bool) {
        let Value::Object(from) = from else { return };
        for (key, value) in from {
            let Some(Value::Object(here)) = all.pointer_mut(at) else { return };
            let was = here.insert(key.clone(), value.clone());
            if reads(all) {
                continue;
            }
            let Some(Value::Object(here)) = all.pointer_mut(at) else { return };
            match was {
                Some(was) => here.insert(key.clone(), was),
                None => here.remove(key),
            };
            lay(all, &format!("{at}/{}", key.replace('~', "~0").replace('/', "~1")), value, reads);
        }
    }
    let Ok(mut all) = serde_json::to_value(T::default()) else { return T::default() };
    lay(&mut all, "", &v, &|v| serde_json::from_value::<T>(v.clone()).is_ok());
    serde_json::from_value(all).unwrap_or_default()
}

/// Write `data`, unless the file says that already: a file written goes to
/// the disk and waits for it, and the window's state is saved at every scan
/// that finds something new, which while an agent works is every few seconds.
pub fn write_json(path: &Path, data: &Value) -> std::io::Result<()> {
    let mut text = serde_json::to_string_pretty(data)?;
    text.push('\n');
    if fs::read(path).is_ok_and(|now| now == text.as_bytes()) {
        return Ok(());
    }
    write_atomic(path, text.as_bytes())
}

/// Whether a folder's entry is a folder (`dir`) or a file, as the listing
/// says it: the disk is asked again only of a link, for what it leads to.
pub fn entry_is(e: &fs::DirEntry, dir: bool) -> bool {
    match e.file_type() {
        Ok(t) if !t.is_symlink() => if dir { t.is_dir() } else { t.is_file() },
        _ => if dir { e.path().is_dir() } else { e.path().is_file() },
    }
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
    /// What a person chose stays, whatever became of another value.
    #[test]
    fn one_value_that_cannot_be_read_takes_no_other_with_it() {
        #[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(default)]
        struct In {
            size: f32,
            name: String,
        }
        #[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(default)]
        struct All {
            out: Option<bool>,
            place: Option<[f32; 2]>,
            app: In,
        }
        let read: All = super::taken(serde_json::json!({ "out": true, "place": "left", "app": { "size": "large", "name": "a" }, "gone": 1 }));
        assert_eq!(read, All { out: Some(true), place: None, app: In { size: 0., name: "a".into() } });
        assert_eq!(super::taken::<All>(serde_json::to_value(&read).unwrap()), read);
        assert_eq!(super::taken::<All>(serde_json::json!([1])), All::default());
    }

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
    fn a_project_is_named_for_its_folder_and_keyed_without_a_hash() {
        assert_eq!(project_name("/Users/me/iCloud/日常"), "日常");
        assert_eq!(project_name("/Users/me/My Project/"), "My Project");
        assert_eq!(project_name("ssh://mini/Users/me/Onyx"), "Onyx");
        assert_eq!(project_name("/"), "/");
        // One name written two ways is one name.
        assert_eq!(project_name("/x/cafe\u{301}"), "café");
        let taken = |t: &[&'static str]| t.iter().copied().collect::<std::collections::HashSet<&str>>();
        assert_eq!(free_slug("/a/b/onyx", &taken(&[])), "onyx");
        assert_eq!(free_slug("/a/b/onyx", &taken(&["onyx"])), "b-onyx");
        assert_eq!(free_slug("/a/b/onyx", &taken(&["onyx", "b-onyx"])), "a-b-onyx");
        assert_eq!(free_slug("/b/onyx", &taken(&["onyx", "b-onyx"])), "onyx-2");
        assert_eq!(free_slug("/me/日常", &taken(&["untitled"])), "me-untitled");
        assert_eq!(free_slug("/", &taken(&["root"])), "root-2");
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("emaki-settle-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn is_within_goes_by_whole_names() {
        let dir = "/Users/jp/.emaki";
        assert!(is_within("/Users/jp/.emaki", dir));
        assert!(is_within("/Users/jp/.emaki/run/explain", dir));
        assert!(!is_within("/Users/jp/.emaki-removed", dir));
        assert!(!is_within("/Users/jp/.emak", dir));
        assert!(!is_within("/Users/jp/Documents/x", dir));
    }

    #[test]
    fn settle_moves_the_first_old_folder_whole() {
        let dir = scratch("move");
        let (new, older, oldest) = (dir.join("studio/emaki"), dir.join(".emaki"), dir.join(".scribe"));
        fs::create_dir_all(older.join("state")).unwrap();
        fs::write(older.join("state/ui.json"), "{}").unwrap();
        fs::create_dir_all(&oldest).unwrap();
        assert_eq!(settle(&new, &[older.clone(), oldest.clone()]), new);
        assert_eq!(fs::read_to_string(new.join("state/ui.json")).unwrap(), "{}");
        assert!(!older.exists());
        assert!(oldest.exists(), "only the first old folder moves");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settle_keeps_a_new_folder_and_leaves_the_old() {
        let dir = scratch("keep");
        let (new, old) = (dir.join("studio/emaki"), dir.join(".emaki"));
        fs::create_dir_all(&new).unwrap();
        fs::create_dir_all(&old).unwrap();
        assert_eq!(settle(&new, &[old.clone()]), new);
        assert!(old.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settle_with_nothing_to_move_is_the_new_folder() {
        let dir = scratch("none");
        let new = dir.join("studio/emaki");
        assert_eq!(settle(&new, &[dir.join(".emaki")]), new);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settle_uses_the_old_folder_when_the_move_fails() {
        let dir = scratch("fail");
        // The studio's folder is a file, so nothing can be made in it.
        fs::write(dir.join("studio"), "").unwrap();
        let (new, old) = (dir.join("studio/emaki"), dir.join(".emaki"));
        fs::create_dir_all(&old).unwrap();
        assert_eq!(settle(&new, &[old.clone()]), old);
        assert!(old.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalize_drops_dot_and_dotdot_on_any_separator() {
        let p = normalize(Path::new("/a/b/../c/./d"));
        assert_eq!(p, PathBuf::from("/a/c/d"));
    }
}
