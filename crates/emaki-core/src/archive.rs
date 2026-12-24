//! The archive: a permanent, byte-for-byte copy of every transcript.
//!
//! This is the reason Emaki exists. Claude Code deletes transcripts older
//! than `cleanupPeriodDays` (30 by default) and does so silently. Every other
//! tool in this space reads `~/.claude/projects` and stops there, so they all
//! inherit that expiry. The archive is not a backup you hope never to need: it
//! is a peer source, and a session that has aged out of the agent's own
//! directory stays listed, searchable, renderable and exportable.
//!
//! A Claude Code session is four things on disk, not one:
//!
//! ```text
//! <project>/<session>.jsonl                        the conversation
//! <project>/<session>/subagents/agent-*.jsonl      subagent conversations
//! <project>/<session>/subagents/agent-*.meta.json  which Task spawned each
//! <project>/<session>/tool-results/<id>.txt        outputs too large to inline
//! ```
//!
//! While the agent still has a file, the archived copy costs next to no
//! room: where the filesystem can, it is a clone, a second name for the same
//! blocks, made again whenever the source has grown. A clone is a picture of
//! the source as it was, not a link to it: nothing done to the source later
//! reaches it, and when the agent deletes the source the clone is what
//! holds the blocks. Elsewhere the copy is bytes, and what is new is
//! appended. A source that was rewritten or truncated underneath us never
//! overwrites an archived copy; the existing archive is rotated to a
//! generation file first.
//!
//! Once the agent has deleted its file the archived copy is the only one,
//! takes its full size and never changes again, so it is packed, once, by
//! the filesystem's own compression (`pack_stale`). The file keeps its name
//! and reads back the same bytes with any program.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::model::AgentId;
use crate::paths;
use crate::transcript::{file_id, mtime_secs, SessionRef};

pub const SIDECAR_DIRS: &[&str] = &["subagents", "tool-results"];
pub const MAX_COPY_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Stats {
    pub sessions: u64,
    pub files: u64,
    pub bytes: u64,
    pub rotated: u64,
    pub errors: u64,
    /// Copies made before there were clones, looked at again: each is
    /// a clone now where the filesystem can.
    pub shared: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    size: u64,
    inode: u64,
    mtime: f64,
    dst: String,
    seen: f64,
    /// The copy has been made a clone, or tried: one made as bytes by an
    /// earlier Emaki is tried once.
    shared: bool,
}

pub type State = BTreeMap<String, Entry>;

pub fn archive_dir() -> PathBuf {
    paths::archive_dir()
}

fn state_file() -> PathBuf {
    archive_dir().join("state.json")
}

fn load_state() -> State {
    paths::read_json(&state_file())
        .and_then(|v| serde_json::from_value::<State>(v).ok())
        .unwrap_or_default()
}

fn save_state(state: &State) {
    let _ = fs::create_dir_all(archive_dir());
    if let Ok(v) = serde_json::to_value(state) {
        let _ = paths::write_json(&state_file(), &v);
    }
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// Move an archived file aside so a rewritten source cannot destroy it.
fn rotate(dst: &Path) -> Option<PathBuf> {
    let stem = dst.file_stem()?.to_string_lossy().to_string();
    let ext = dst.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for n in 1..1000 {
        let candidate = dst.with_file_name(format!("{stem}.gen{n}{ext}"));
        if !candidate.exists() {
            return fs::rename(dst, &candidate).ok().map(|_| candidate);
        }
    }
    None
}

pub fn is_inside_archive(path: &Path) -> bool {
    match (path.canonicalize(), archive_dir().canonicalize()) {
        (Ok(p), Ok(a)) => p.starts_with(a),
        _ => false,
    }
}

/// Put a clone of `src` where `dst` is: a second name for the same blocks,
/// which takes no room of its own while the source is there and is not
/// touched by anything done to the source afterwards. Made beside `dst`
/// and moved over it, so a reader never sees half of one. `false` where
/// the filesystem cannot (not APFS, another volume) and on every other
/// system, where the caller copies the bytes.
#[cfg(target_os = "macos")]
fn clone_over(src: &Path, dst: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Some(name) = dst.file_name() else { return false };
    let tmp = dst.with_file_name(format!(".{}.cloning", name.to_string_lossy()));
    let _ = fs::remove_file(&tmp);
    let (Ok(from), Ok(to)) = (std::ffi::CString::new(src.as_os_str().as_bytes()), std::ffi::CString::new(tmp.as_os_str().as_bytes())) else { return false };
    // SAFETY: both are NUL-terminated paths that live past the call.
    if unsafe { libc::clonefile(from.as_ptr(), to.as_ptr(), 0) } != 0 {
        return false;
    }
    if fs::rename(&tmp, dst).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    true
}
#[cfg(not(target_os = "macos"))]
fn clone_over(_src: &Path, _dst: &Path) -> bool {
    false
}

/// Whether what the archive holds is still how the source begins: its
/// last stretch, read from both. A source that grew is taken whole again
/// only then; one whose earlier rows were changed in place is a rewrite,
/// and the archived copy is set aside first.
fn still_begins_with(src: &Path, dst: &Path) -> bool {
    use std::io::Read;
    const SAMPLE: u64 = 64 * 1024;
    let (Ok(have), Ok(now)) = (fs::metadata(dst).map(|m| m.len()), fs::metadata(src).map(|m| m.len())) else { return false };
    if have > now {
        return false;
    }
    let from = have.saturating_sub(SAMPLE);
    let read = |path: &Path| -> Option<Vec<u8>> {
        let mut f = fs::File::open(path).ok()?;
        f.seek(SeekFrom::Start(from)).ok()?;
        let mut buf = Vec::new();
        f.take(have - from).read_to_end(&mut buf).ok()?;
        Some(buf)
    };
    matches!((read(src), read(dst)), (Some(a), Some(b)) if a == b)
}

/// Whether `whole` begins with every byte of `part`.
fn begins_with(whole: &Path, part: &Path) -> bool {
    use std::io::Read;
    let (Ok(fw), Ok(fp)) = (fs::File::open(whole), fs::File::open(part)) else { return false };
    let Ok(n) = fp.metadata().map(|m| m.len()) else { return false };
    let (mut a, mut b) = (Vec::new(), Vec::new());
    fp.take(n).read_to_end(&mut b).is_ok() && fw.take(n).read_to_end(&mut a).is_ok() && a == b
}

/// Whether two files hold the same bytes, all of them read.
fn same_bytes(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(fa), Ok(fb)) = (fs::File::open(a), fs::File::open(b)) else { return false };
    if !matches!((fa.metadata(), fb.metadata()), (Ok(x), Ok(y)) if x.len() == y.len()) {
        return false;
    }
    let (mut ra, mut rb) = (std::io::BufReader::with_capacity(1 << 20, fa), std::io::BufReader::with_capacity(1 << 20, fb));
    let (mut ba, mut bb) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    loop {
        let Ok(n) = ra.read(&mut ba) else { return false };
        if n == 0 {
            return true;
        }
        if rb.read_exact(&mut bb[..n]).is_err() || ba[..n] != bb[..n] {
            return false;
        }
    }
}

/// Whether every row the archived copy holds is in the source too, so
/// that putting the source in its place loses nothing. A last row cut
/// short is not counted: half a row is no row. This is what tells a copy
/// that is merely behind, or was put together wrongly, from one that holds
/// history the source no longer has, which is kept as a generation file.
fn nothing_lost(src: &Path, dst: &Path) -> bool {
    use std::collections::HashSet;
    use std::hash::{Hash, Hasher};
    use std::io::BufRead;
    let key = |line: &[u8]| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        line.hash(&mut h);
        (h.finish(), line.len())
    };
    let lines = |path: &Path, each: &mut dyn FnMut(&[u8], bool) -> bool| -> bool {
        let Ok(f) = fs::File::open(path) else { return false };
        let mut reader = std::io::BufReader::with_capacity(1 << 20, f);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) => return true,
                Ok(_) => {
                    let whole = buf.ends_with(b"\n");
                    if !each(buf.strip_suffix(b"\n").unwrap_or(&buf), whole) {
                        return false;
                    }
                }
                Err(_) => return false,
            }
        }
    };
    let mut have: HashSet<(u64, usize)> = HashSet::new();
    if !lines(src, &mut |line, _| {
        have.insert(key(line));
        true
    }) {
        return false;
    }
    lines(dst, &mut |line, whole| !whole || line.is_empty() || have.contains(&key(line)))
}

/// Take whatever of `src` we do not already have in `dst`. Keyed on
/// (inode, size) so an unchanged file costs a single `stat`.
pub fn mirror_file(src: &Path, dst: &Path, state: &mut State, stats: &mut Stats) {
    // Never mirror the archive onto itself. Once a session outlives its
    // original it re-enters the index pointing at the archived copy, and
    // without this the rotate-then-copy path renames the destination away and
    // then fails to read the source it just moved.
    match (src.canonicalize(), dst.canonicalize()) {
        (Ok(a), Ok(b)) if a == b => return,
        (Err(_), _) => return,
        _ => {}
    }
    let Ok(st) = fs::metadata(src) else { return };
    if st.len() > MAX_COPY_BYTES {
        return;
    }
    let key = src.to_string_lossy().to_string();
    let prev = state.get(&key).cloned().unwrap_or_default();
    let have = dst.exists();
    let ino = file_id(src, &st);
    let same_file = have && prev.inode == ino && state.contains_key(&key);

    let result: std::io::Result<u64> = (|| {
        if same_file && st.len() == prev.size {
            // A copy an earlier Emaki made as bytes takes its full room
            // beside the source. Once, it is made a clone of the source it
            // still matches.
            // It is also where a copy an earlier Emaki put together
            // wrongly is found: a source rewritten in place and longer
            // was taken as one that had grown, and its new end was put
            // after the old copy, which then had rows twice or lacked
            // some. Such a copy is not the source and is taken again.
            if !prev.shared {
                stats.shared += 1;
                if let Some(e) = state.get_mut(&key) {
                    e.shared = true;
                }
                if same_bytes(src, dst) {
                    let _ = clone_over(src, dst);
                    return Ok(0);
                }
                if !nothing_lost(src, dst) && rotate(dst).is_some() {
                    stats.rotated += 1;
                }
                if !clone_over(src, dst) {
                    fs::copy(src, dst)?;
                }
                return Ok(st.len());
            }
            return Ok(0);
        }
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        if same_file && st.len() > prev.size && still_begins_with(src, dst) {
            let grown = st.len() - prev.size;
            // The source as it is now, in the place of the source as it was.
            if clone_over(src, dst) {
                return Ok(grown);
            }
            let at = fs::metadata(dst)?.len();
            let mut fin = fs::File::open(src)?;
            fin.seek(SeekFrom::Start(at))?;
            let mut fout = fs::OpenOptions::new().append(true).open(dst)?;
            let copied = std::io::copy(&mut fin, &mut fout)?;
            fout.flush()?;
            return Ok(copied);
        }
        // What is there is set aside when it holds a row the source does
        // not. One that is only behind the source is not history.
        if have && !nothing_lost(src, dst) && rotate(dst).is_some() {
            stats.rotated += 1;
        }
        if !clone_over(src, dst) {
            fs::copy(src, dst)?;
        }
        Ok(st.len())
    })();

    match result {
        Ok(0) if same_file => {}
        Ok(copied) => {
            stats.files += 1;
            stats.bytes += copied;
            state.insert(key, Entry { size: st.len(), inode: ino, mtime: mtime_secs(&st), dst: dst.to_string_lossy().to_string(), seen: now(), shared: true });
        }
        Err(_) => stats.errors += 1,
    }
}

pub fn mirror_tree(src_dir: &Path, dst_dir: &Path, state: &mut State, stats: &mut Stats) {
    let Ok(entries) = fs::read_dir(src_dir) else { return };
    let mut items: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    items.sort();
    for entry in items {
        let Some(name) = entry.file_name() else { continue };
        if entry.is_dir() {
            mirror_tree(&entry, &dst_dir.join(name), state, stats);
        } else if entry.is_file() {
            mirror_file(&entry, &dst_dir.join(name), state, stats);
        }
    }
}

/// Where one session's main file lives in the archive.
pub fn session_archive_path(agent: AgentId, project_slug: &str, file_name: &str) -> PathBuf {
    archive_dir().join(agent.archive_subdir()).join(paths::safe_component(project_slug)).join(paths::safe_component(file_name))
}

/// The file that says the archive is a folder an agent.
const LAYOUT_FILE: &str = ".layout";

/// One mover at a time: the scan and the watcher both come here.
static SETTLING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Put an archive from before v0.2.0 in today's shape, by renames alone.
/// It had Claude Code's projects at its top and every other agent under
/// an underscore (`_codex`); now each agent has a folder (`claude`,
/// `codex`). Whether it is in shape: nothing is read from or copied into
/// an archive that is not, since a project's folder would be taken for
/// an agent's.
///
/// In two steps, so that stopping anywhere leaves something the next
/// call finishes. Until the mark is written no folder has an agent's
/// plain name, so everything without an underscore is a project of
/// Claude Code's, one named `codex` too, and goes into `_claude`. With
/// the mark written the underscores come off.
pub fn settle_layout() -> bool {
    let root = archive_dir();
    let _one = SETTLING.lock();
    let folders = || -> Vec<(String, PathBuf)> {
        let Ok(rd) = fs::read_dir(&root) else { return Vec::new() };
        let mut v: Vec<(String, PathBuf)> = rd.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()).map(|p| (p.file_name().unwrap_or_default().to_string_lossy().to_string(), p)).collect();
        v.sort();
        v
    };
    let mark = root.join(LAYOUT_FILE);
    let claude = AgentId::ClaudeCode.archive_subdir();
    if !mark.exists() {
        let stage = root.join(format!("_{claude}"));
        let mut done = true;
        for (name, dir) in folders().into_iter().filter(|(n, _)| !n.starts_with('_')) {
            done &= move_into(&dir, &stage.join(name));
        }
        if !done || fs::create_dir_all(&root).is_err() || fs::write(&mark, "2\n").is_err() {
            return false;
        }
    }
    let mut done = true;
    for home in AgentId::all().into_iter().map(AgentId::archive_subdir) {
        let old = root.join(format!("_{home}"));
        if old.is_dir() {
            done &= move_into(&old, &root.join(home));
        }
    }
    // A project left at the top since: an Emaki from before the change
    // was run on this archive again.
    for (name, dir) in folders() {
        // One of a harness since taken off the list is its own still.
        if !name.starts_with('_') && AgentId::all().iter().all(|a| a.archive_subdir() != name) && crate::harness::Harness::of(&name).is_none() {
            done &= move_into(&dir, &root.join(claude).join(name));
        }
    }
    if done {
        static SETTLED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
        let mut settled = SETTLED.lock().unwrap_or_else(|e| e.into_inner());
        if !settled.contains(&root) {
            settled.push(root.clone());
            one_copy_each(&root.join(claude));
        }
    }
    done
}

/// A session of Claude Code's is one file, by its id, in one project's
/// folder. A copy made before its first rows named a folder went under
/// its agent's folder name instead, and the session was then copied again
/// where it belongs: the index took whichever folder sorted first, and a
/// session deleted from the Trash came back from the copy left over. Each
/// such copy is folded into the fullest one, once a launch: dropped when
/// that holds every row of it, else kept beside it as a generation, and
/// its sidecars merged in (`move_into`).
fn one_copy_each(root: &Path) {
    let Ok(projects) = fs::read_dir(root) else { return };
    let mut by_name: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for project in projects.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()) {
        let Ok(files) = fs::read_dir(&project) else { continue };
        for f in files.filter_map(Result::ok).map(|e| e.path()) {
            let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if f.is_file() && name.ends_with(".jsonl") && !name.contains(".gen") {
                by_name.entry(name).or_default().push(f);
            }
        }
    }
    for (_, mut copies) in by_name.into_iter().filter(|(_, c)| c.len() > 1) {
        copies.sort_by_key(|p| std::cmp::Reverse(fs::metadata(p).map(|m| m.len()).unwrap_or(0)));
        let keep = copies.remove(0);
        for other in copies {
            if begins_with(&keep, &other) || nothing_lost(&keep, &other) {
                let _ = fs::remove_file(&other);
            } else {
                let _ = move_into(&other, &keep);
            }
            let side = other.with_extension("");
            if side.is_dir() {
                let _ = move_into(&side, &keep.with_extension(""));
            }
            if let Some(dir) = other.parent() {
                let _ = fs::remove_dir(dir);
            }
        }
    }
}

/// Move `src` to `dst`, into what is already there when something is.
/// Nothing is lost for a name both have: a file with the same bytes is
/// one file, and any other comes in beside it as a generation.
fn move_into(src: &Path, dst: &Path) -> bool {
    if !dst.exists() {
        if let Some(parent) = dst.parent() {
            let _ = fs::create_dir_all(parent);
        }
        return fs::rename(src, dst).is_ok();
    }
    if src.is_dir() && dst.is_dir() {
        let Ok(rd) = fs::read_dir(src) else { return false };
        let mut done = true;
        for entry in rd.filter_map(Result::ok) {
            done &= move_into(&entry.path(), &dst.join(entry.file_name()));
        }
        return done && fs::remove_dir(src).is_ok();
    }
    if src.is_file() && dst.is_file() && same_bytes(src, dst) {
        return fs::remove_file(src).is_ok();
    }
    let stem = dst.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let ext = dst.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..1000).map(|n| dst.with_file_name(format!("{stem}.gen{n}{ext}"))).find(|free| !free.exists()).is_some_and(|free| fs::rename(src, free).is_ok())
}

/// Mirror one session: its main file and every sidecar it owns.
pub fn archive_ref(r: &SessionRef, state: &mut State, stats: &mut Stats) {
    // An agent that deletes nothing by age, and archives sessions in a
    // folder of its own (Codex), has nothing to rescue: its files are the
    // only copy.
    if crate::adapters::for_agent(r.agent).archives_itself() {
        return;
    }
    // A remote's session: its copy here keeps what its agent deletes
    // there (`remote`), and is never copied again into the archive.
    if r.is_remote() {
        return;
    }
    let own = paths::root().to_string_lossy().to_string();
    if !r.cwd.is_empty() && paths::is_explainer_cwd(&r.cwd, &own) {
        return;
    }
    if r.kept || is_inside_archive(&r.path) {
        return;
    }
    // Claude Code's first rows, written before anything is said, name no
    // folder: copied then, the session had a second copy under its agent's
    // folder name once the first message named its own. Nothing said is
    // nothing to rescue.
    if r.agent == AgentId::ClaudeCode && r.cwd.is_empty() && r.blank {
        return;
    }
    let target = archived_main(r);
    mirror_file(&r.path, &target, state, stats);

    // The Antigravity CLI's subagents are conversations of their own,
    // each in its own folder: their transcripts go beside the parent's.
    if r.agent == AgentId::Antigravity {
        for (child, src) in crate::adapters::antigravity::subagents_of(&r.path) {
            if src.is_file() {
                mirror_file(&src, &crate::adapters::antigravity::subagent_copy(&target, &child), state, stats);
            }
        }
    }
    if r.agent == AgentId::ClaudeCode {
        let sidecar_src = r.path.with_extension("");
        if sidecar_src.is_dir() {
            let sidecar_dst = target.with_extension("");
            for name in SIDECAR_DIRS {
                mirror_tree(&sidecar_src.join(name), &sidecar_dst.join(name), state, stats);
            }
        }
    }
    stats.sessions += 1;
}

/// Archive every session given. Cheap when nothing has changed.
pub fn sweep(refs: &[SessionRef]) -> Stats {
    let _ = paths::ensure_dirs();
    let mut stats = Stats::default();
    if !settle_layout() {
        stats.errors += 1;
        return stats;
    }
    let mut state = load_state();
    for r in refs {
        archive_ref(r, &mut state, &mut stats);
    }
    if stats.files > 0 || stats.rotated > 0 || stats.shared > 0 {
        save_state(&state);
    }
    stats
}

pub fn archive_one(r: &SessionRef) -> Stats {
    sweep(std::slice::from_ref(r))
}

/// Where the archive keeps a session's main file.
fn archived_main(r: &SessionRef) -> PathBuf {
    if r.kept || is_inside_archive(&r.path) {
        return r.path.clone();
    }
    let slug = if r.cwd.is_empty() { paths::safe_component(&r.project_dir) } else { paths::project_slug(&r.cwd) };
    let file_name = match r.agent {
        // Every conversation of the Antigravity CLI's has a transcript of
        // the same name, in a folder named for it.
        AgentId::ClaudeCode | AgentId::Antigravity => format!("{}.jsonl", r.session_id),
        AgentId::Codex | AgentId::Pi(_) => r.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| format!("{}.jsonl", r.session_id)),
    };
    session_archive_path(r.agent, &slug, &file_name)
}

/// Every file under `dir`, folders gone into.
fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.filter_map(Result::ok).map(|e| e.path()) {
        if entry.is_dir() {
            files_under(&entry, out);
        } else {
            out.push(entry);
        }
    }
}

/// Archive a session now: the agent's own files are let go, as the agent
/// lets them go itself when they are old enough, and the archive's copy
/// is from then on the session. It is asked for by the person, of a
/// session nothing is running in.
///
/// Nothing is removed until every file to be removed has been read
/// against its copy and found the same, byte for byte. A file the archive
/// does not keep (anything in the session's folder but its sidecars, or
/// one too large to copy) stays where it is.
pub fn release(r: &SessionRef) -> Result<(), String> {
    if r.kept || is_inside_archive(&r.path) {
        return Ok(());
    }
    if !r.path.is_file() {
        return Err("its file is not there".into());
    }
    if archive_one(r).errors > 0 {
        return Err("it could not be copied into the archive".into());
    }
    let target = archived_main(r);
    let mut pairs = vec![(r.path.clone(), target.clone())];
    let (side_src, side_dst) = (r.path.with_extension(""), target.with_extension(""));
    if r.agent == AgentId::ClaudeCode && side_src.is_dir() {
        for name in SIDECAR_DIRS {
            let mut files = Vec::new();
            files_under(&side_src.join(name), &mut files);
            for f in files {
                let Ok(rel) = f.strip_prefix(&side_src) else { continue };
                pairs.push((f.clone(), side_dst.join(rel)));
            }
        }
    }
    if let Some((src, _)) = pairs.iter().find(|(src, dst)| !same_bytes(src, dst)) {
        let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        return Err(format!("the archive's copy of {name} is not the same as the agent's"));
    }
    for (src, _) in &pairs {
        fs::remove_file(src).map_err(|e| format!("{}: {e}", src.display()))?;
    }
    // The folders left empty go too; one that still holds something stays.
    if side_src.is_dir() {
        for name in SIDECAR_DIRS {
            let mut dirs = vec![side_src.join(name)];
            let mut at = 0;
            while at < dirs.len() {
                if let Ok(entries) = fs::read_dir(&dirs[at]) {
                    dirs.extend(entries.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()));
                }
                at += 1;
            }
            for d in dirs.iter().rev() {
                let _ = fs::remove_dir(d);
            }
        }
        let _ = fs::remove_dir(&side_src);
    }
    Ok(())
}

/// The folder Claude Code keeps a project's transcripts in: the folder's
/// path with every character but a letter or a digit made a dash, as
/// Claude Code names it. None for a path long enough that Claude Code
/// shortens it its own way, which is not guessed at.
pub fn claude_project_dir(cwd: &str) -> Option<PathBuf> {
    let name: String = cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    (!cwd.is_empty() && name.len() <= 200).then(|| paths::projects_dir().join(name))
}

/// Where the agent kept a session the archive alone has now: Claude
/// Code's project folder for its folder, or Codex's folder for the day
/// in the rollout's name (`rollout-2026-10-10T21-42-00-<id>.jsonl`).
pub fn restore_target(r: &SessionRef) -> Result<PathBuf, String> {
    let name = r.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if name.contains(".gen") {
        return Err("it is an older copy kept beside the session, not the session".into());
    }
    match r.agent {
        AgentId::ClaudeCode => claude_project_dir(&r.cwd).map(|d| d.join(format!("{}.jsonl", r.session_id))).ok_or_else(|| "its folder is not known".into()),
        AgentId::Codex => {
            let day = name.strip_prefix("rollout-").and_then(|rest| rest.get(..10)).filter(|d| d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-').ok_or("its file's name has no day in it")?;
            Ok(paths::codex_home().join("sessions").join(&day[..4]).join(&day[5..7]).join(&day[8..10]).join(&name))
        }
        AgentId::Antigravity => Err("the Antigravity CLI keeps its conversations in its own database, which Emaki does not write".into()),
        AgentId::Pi(h) => crate::adapters::pi::file_for(h, &r.cwd, &name).ok_or_else(|| "its folder is not known".into()),
    }
}

/// Put a session the archive alone has back where its agent keeps it,
/// so the agent lists it and it can be continued: the transcript and,
/// for Claude Code, its subagents and tool results. Each file is copied
/// beside where it goes and moved into place, and given the time now:
/// a copy with its old time would be over the agent's thirty days and
/// deleted the next time the agent starts. Nothing the agent has is
/// replaced, and the archive keeps its copy.
pub fn restore(r: &SessionRef) -> Result<PathBuf, String> {
    if !r.kept {
        return Err("its agent still has it".into());
    }
    let target = restore_target(r)?;
    if target.exists() {
        return Err("its agent already has a file of that name".into());
    }
    let mut pairs = vec![(r.path.clone(), target.clone())];
    if r.agent == AgentId::ClaudeCode {
        let (side_src, side_dst) = (r.path.with_extension(""), target.with_extension(""));
        for name in SIDECAR_DIRS {
            let mut files = Vec::new();
            files_under(&side_src.join(name), &mut files);
            for f in files {
                let Ok(rel) = f.strip_prefix(&side_src) else { continue };
                pairs.push((f.clone(), side_dst.join(rel)));
            }
        }
    }
    // The sidecars first and the transcript last, so the agent never
    // finds the session without what it refers to.
    for (src, dst) in pairs.iter().skip(1).chain(pairs.iter().take(1)) {
        if dst.exists() {
            continue;
        }
        let dir = dst.parent().ok_or("no folder to put it in")?;
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let tmp = dir.join(format!(".{}.emaki-restore", dst.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
        fs::copy(src, &tmp).map_err(|e| format!("{}: {e}", src.display()))?;
        if !same_bytes(src, &tmp) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("the copy of {} did not come out the same", src.display()));
        }
        if let Ok(f) = fs::File::options().write(true).open(&tmp) {
            let _ = f.set_modified(SystemTime::now());
        }
        fs::rename(&tmp, dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    }
    Ok(target)
}

/// Everything a session is on disk, for deleting it: the agent's own
/// files first, then the archive's with the generations set aside from
/// it, then what Emaki made from them. The agent's come first so that a
/// sweep running meanwhile has no source to copy into the archive again.
/// A folder is named whole.
pub fn everything_of(r: &SessionRef) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !(r.kept || is_inside_archive(&r.path)) {
        match r.agent {
            AgentId::ClaudeCode => {
                out.push(r.path.clone());
                out.push(r.path.with_extension(""));
            }
            AgentId::Codex | AgentId::Pi(_) => out.push(r.path.clone()),
            // The Antigravity CLI's conversation whole: its folder, the
            // transcript in it, and its database with the database's
            // log, so that putting it back gives the CLI all of it.
            AgentId::Antigravity => match r.path.ancestors().nth(3).filter(|d| d.parent().is_some_and(|b| b.ends_with("brain"))) {
                Some(dir) => {
                    out.push(dir.to_path_buf());
                    if let Some(home) = dir.parent().and_then(Path::parent) {
                        let db = ["db", "db-wal", "db-shm"].map(|ext| home.join("conversations").join(format!("{}.{ext}", r.session_id)));
                        out.extend(db.into_iter().filter(|p| p.exists()));
                    }
                }
                None => out.push(r.path.clone()),
            },
        }
    }
    // Its copy in the archive, and any other a project's folder has of
    // it (`one_copy_each`), each with the generations set aside beside it
    // and each one's sidecars.
    let mut mains = vec![archived_main(r)];
    if r.agent == AgentId::ClaudeCode && !r.session_id.is_empty() {
        let name = paths::safe_component(&format!("{}.jsonl", r.session_id));
        if let Ok(projects) = fs::read_dir(archive_dir().join(r.agent.archive_subdir())) {
            let mut more: Vec<PathBuf> = projects.filter_map(Result::ok).map(|e| e.path().join(&name)).filter(|p| p.is_file() && !mains.contains(p)).collect();
            more.sort();
            mains.extend(more);
        }
    }
    for target in &mains {
        out.push(target.clone());
        out.push(target.with_extension(""));
        let stem = target.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let gen_of = stem.split(".gen").next().unwrap_or(&stem).to_string();
        if stem != gen_of {
            continue;
        }
        if let Some(entries) = target.parent().and_then(|p| fs::read_dir(p).ok()) {
            let mut gens: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    p != target && name.strip_prefix(gen_of.as_str()).and_then(|rest| rest.strip_prefix(".gen")).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
                })
                .collect();
            gens.sort();
            out.extend(gens);
        }
    }
    // The markdown rendered from it, under any title it has had, in the
    // folder of its project and of each copy's.
    let sid8: String = paths::safe_component(&r.session_id).chars().take(8).collect();
    if !sid8.is_empty() {
        let mut slugs = vec![if r.cwd.is_empty() { paths::safe_component(&r.project_dir) } else { paths::project_slug(&r.cwd) }];
        slugs.extend(mains.iter().filter_map(|m| m.parent()?.file_name()).map(|n| n.to_string_lossy().to_string()));
        slugs.sort();
        slugs.dedup();
        let suffix = format!("-{sid8}.md");
        for slug in slugs {
            if let Ok(entries) = fs::read_dir(paths::logs_dir().join(slug)) {
                out.extend(entries.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(&suffix))));
            }
        }
    }
    // With no id the uploads folder is everybody's.
    if !r.session_id.is_empty() {
        out.push(paths::uploads_dir(&r.session_id));
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| p.exists() && seen.insert(p.clone()));
    out
}

/// How long a copy the agent no longer has is left as it is before it is
/// packed: a source that is only away for a moment comes back to a file
/// nothing was done to.
const PACK_AFTER_SECS: f64 = 24.0 * 3600.0;
/// Under this a file is not worth packing: it fits a block or two.
const PACK_MIN_BYTES: u64 = 16 * 1024;

/// Pack the sessions only the archive has: each one's transcript and the
/// files beside it, once, by the filesystem's own compression, so the
/// file keeps its name and any program reads the same bytes out of it.
/// How many files were packed. Nothing is done on a filesystem without
/// such compression, and a file is never left half done: on a Mac the
/// packed copy is made beside it, read back, compared byte for byte, and
/// only then moved over it.
pub fn pack_stale(refs: &[SessionRef]) -> u64 {
    let mut packed = 0;
    for r in refs.iter().filter(|r| r.kept && now() - r.mtime > PACK_AFTER_SECS && is_inside_archive(&r.path)) {
        packed += u64::from(pack_file(&r.path));
        let beside = r.path.with_extension("");
        for name in SIDECAR_DIRS {
            pack_tree(&beside.join(name), &mut packed);
        }
    }
    packed
}

fn pack_tree(dir: &Path, packed: &mut u64) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.filter_map(Result::ok).map(|e| e.path()) {
        if entry.is_dir() {
            pack_tree(&entry, packed);
        } else if entry.is_file() {
            *packed += u64::from(pack_file(&entry));
        }
    }
}

/// Whether the filesystem already keeps the file packed.
#[cfg(target_os = "macos")]
fn is_packed(st: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    const UF_COMPRESSED: u32 = 0x20;
    st.st_flags() & UF_COMPRESSED != 0
}
#[cfg(windows)]
fn is_packed(st: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_COMPRESSED: u32 = 0x800;
    st.file_attributes() & FILE_ATTRIBUTE_COMPRESSED != 0
}
#[cfg(not(any(target_os = "macos", windows)))]
fn is_packed(_st: &fs::Metadata) -> bool {
    true
}

/// Pack one file where it is. On a Mac `ditto` writes a copy the
/// filesystem keeps compressed (the same thing the system does to its own
/// files); on Windows `compact` asks NTFS to. Linux has no one way to ask,
/// so a file there stays as it is.
fn pack_file(path: &Path) -> bool {
    let Ok(st) = fs::metadata(path) else { return false };
    if st.len() < PACK_MIN_BYTES || is_packed(&st) {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        let Some(name) = path.file_name() else { return false };
        let tmp = path.with_file_name(format!(".{}.packing", name.to_string_lossy()));
        let _ = fs::remove_file(&tmp);
        // Without `--noclone` the copy is a clone and nothing is packed.
        let made = crate::process::command("/usr/bin/ditto").arg("--hfsCompression").arg("--noclone").arg(path).arg(&tmp).output().is_ok_and(|o| o.status.success());
        let good = made && fs::metadata(&tmp).is_ok_and(|t| is_packed(&t)) && same_bytes(path, &tmp);
        if !good || fs::rename(&tmp, path).is_err() {
            let _ = fs::remove_file(&tmp);
            return false;
        }
        true
    }
    #[cfg(windows)]
    {
        crate::process::command("compact").arg("/c").arg("/q").arg(path).output().is_ok_and(|o| o.status.success())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        false
    }
}

/// Every archived main file for `agent`, as `(project_slug, path)`. Generation
/// files (`*.gen1.jsonl`) are surfaced too: they are earlier incarnations of a
/// rewritten session and still real history.
pub fn iter_archived(agent: AgentId) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if !settle_layout() {
        return out;
    }
    let root = archive_dir().join(agent.archive_subdir());
    let Ok(projects) = fs::read_dir(&root) else { return out };
    let mut dirs: Vec<PathBuf> = projects.filter_map(Result::ok).filter(|e| paths::entry_is(e, true)).map(|e| e.path()).collect();
    dirs.sort();
    for project in dirs {
        let name = project.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let Ok(files) = fs::read_dir(&project) else { continue };
        let mut jsonls: Vec<PathBuf> = files
            .filter_map(Result::ok)
            .filter(|e| Path::new(&e.file_name()).extension().is_some_and(|x| x == "jsonl") && paths::entry_is(e, false))
            .map(|e| e.path())
            .collect();
        jsonls.sort();
        for j in jsonls {
            out.push((name.clone(), j));
        }
    }
    out
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Summary {
    pub sessions: u64,
    pub files: u64,
    pub bytes: u64,
    pub path: String,
}

pub fn summary() -> Summary {
    let root = archive_dir();
    let mut s = Summary { path: root.to_string_lossy().to_string(), ..Default::default() };
    fn walk(dir: &Path, s: &mut Summary) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                walk(&p, s);
            } else if p.is_file() && p.file_name().map(|n| n != "state.json" && n != LAYOUT_FILE).unwrap_or(true) {
                s.files += 1;
                s.bytes += fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    walk(&root, &mut s);
    for agent in AgentId::all() {
        s.sessions += iter_archived(agent).len() as u64;
    }
    s
}

pub fn human_bytes(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if v < 1024.0 || unit == "GB" {
            return if unit == "B" { format!("{v:.0}{unit}") } else { format!("{v:.1}{unit}") };
        }
        v /= 1024.0;
    }
    format!("{v:.1}GB")
}
