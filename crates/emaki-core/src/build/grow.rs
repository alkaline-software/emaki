//! A transcript built as it grows. What a row adds to the conversation is
//! added once, as the row is read, and the row is let go: the conversation
//! is all that is held of a session, and a write to a long one costs what
//! was written.
//!
//! Some rows say something of rows before them: a rewind leaves a branch, a
//! prompt was taken back, a stopped turn is the last again. Then what was
//! built is not what these rows build, and the whole is built again from the
//! first row, with what is known by now (`Growing::again`). `build` and
//! `LiveRows` are both this, so a session read whole and one followed row by
//! row are one and the same.

use super::*;
use crate::transcript::{subagent_files, subagent_said, Stamp, Titles, TranscriptTail};

// ---------------------------------------------------------------- the links

/// A row's place in the conversation: its id, what it hangs under, and what
/// kind it is, each id a number (`Links::id`), nothing at 0.
struct Link {
    uuid: u32,
    parent: u32,
    logical: u32,
    /// The end of the messages a boundary kept (`preservedSegment`).
    kept: u32,
    is: u16,
}

const SIDE: u16 = 1;
const USER: u16 = 1 << 1;
const ATTACHMENT: u16 = 1 << 2;
/// Of the kinds that are linked into a chain.
const CHAIN: u16 = 1 << 3;
const BOUNDARY: u16 = 1 << 4;
const AUTO: u16 = 1 << 5;
const META: u16 = 1 << 6;
const RESULT: u16 = 1 << 7;
/// A prompt the person typed after another (`Links::taken_back`).
const TYPED: u16 = 1 << 8;
const TALK: u16 = 1 << 9;

#[derive(Default)]
struct Links {
    ids: HashMap<Box<str>, u32>,
    rows: Vec<Link>,
}

/// The rows out of the conversation, by id: `taken` with a prompt taken back,
/// `dead` on a branch it left.
#[derive(Default, Clone, PartialEq)]
struct Out {
    taken: HashSet<u32>,
    dead: HashSet<u32>,
}

/// For each id, what is listed under it.
struct Under {
    first: Vec<u32>,
    next: Vec<u32>,
}

impl Under {
    /// Rows by the id each hangs under; 0 is under nothing.
    fn new(ids: usize, above: impl ExactSizeIterator<Item = Option<u32>>) -> Self {
        let mut it = Self { first: vec![u32::MAX; ids + 1], next: vec![u32::MAX; above.len()] };
        for (row, above) in above.enumerate() {
            let Some(above) = above else { continue };
            it.next[row] = std::mem::replace(&mut it.first[above as usize], row as u32);
        }
        it
    }

    fn of(&self, id: u32) -> impl Iterator<Item = usize> + '_ {
        let mut at = self.first[id as usize];
        std::iter::from_fn(move || {
            let row = (at != u32::MAX).then_some(at as usize)?;
            at = self.next[row];
            Some(row)
        })
    }
}

impl Links {
    fn id(&mut self, uuid: &str) -> u32 {
        if uuid.is_empty() {
            return 0;
        }
        if let Some(id) = self.ids.get(uuid) {
            return *id;
        }
        let id = self.ids.len() as u32 + 1;
        self.ids.insert(uuid.into(), id);
        id
    }

    fn push(&mut self, row: &Value) {
        let kind = str_of(row, "type");
        let boundary = str_of(row, "subtype") == "compact_boundary";
        let compact = row.get("compactMetadata").filter(|_| boundary);
        let link = Link {
            uuid: self.id(str_of(row, "uuid")),
            parent: self.id(str_of(row, "parentUuid")),
            logical: self.id(str_of(row, "logicalParentUuid")),
            kept: self.id(compact.and_then(|m| m.get("preservedSegment")).map(|p| str_of(p, "tailUuid")).unwrap_or("")),
            is: 0,
        };
        let (side, meta) = (bool_of(row, "isSidechain"), bool_of(row, "isMeta"));
        let result = kind == "user" && blocks(row).iter().any(|x| block_type(x) == "tool_result");
        let talks = matches!(kind, "user" | "assistant" | "system");
        let typed = kind == "user" && !side && !meta && !result && !machine_authored(row) && !matches!(str_of(row, "promptSource"), "" | "queued");
        let is = [
            (side, SIDE),
            (kind == "user", USER),
            (kind == "attachment", ATTACHMENT),
            (!side && link.uuid != 0 && (talks || kind == "attachment"), CHAIN),
            (boundary, BOUNDARY),
            (compact.is_some_and(|m| str_of(m, "trigger") == "auto"), AUTO),
            (meta, META),
            (result, RESULT),
            (typed, TYPED),
            (talks && !side && (link.parent, link.logical) != (0, 0), TALK),
        ];
        let is = is.into_iter().filter(|(yes, _)| *yes).fold(0, |all, (_, bit)| all | bit);
        self.rows.push(Link { is, ..link });
    }

    fn out(&self, nested: bool) -> Out {
        Out { taken: self.taken_back(), dead: if nested { HashSet::new() } else { self.dead_branches() } }
    }

    /// The prompts taken back before the agent began on them, and the rows
    /// written with each. Escape pressed at once leaves no
    /// "[Request interrupted by user]" (2.1.293): the prompt's row stays,
    /// nothing of the agent's is ever written under it, and the conversation
    /// goes on without it. The terminal takes such a prompt off its screen
    /// and back into its input, so it is no round here either. What Claude
    /// Code writes with a prompt hangs under it all the same (where a picture
    /// came from, in an `isMeta` row, and its `attachment` rows), and goes
    /// with it. A prompt the agent had started on has a row of another kind
    /// under it and is not one of these.
    ///
    /// What tells it is any row of the conversation written after it that is
    /// not its own: the next prompt beside it under the same parent, or (from
    /// 2.1.341) under its own last attachment, the `isMeta` row a local
    /// command writes first with the next prompt under that, or a
    /// compaction's boundary, which starts a chain of its own. A prompt the
    /// person typed under it is the next one, never the agent beginning; one
    /// drained from the queue (`promptSource: "queued"`) hangs under the one
    /// before it in the same turn and is the agent going on, as are the rows
    /// a command or a compaction writes, which carry no `promptSource`.
    /// So is a compaction Claude Code begins itself (`trigger: "auto"`) whose
    /// boundary goes on from the prompt or a row of its own
    /// (`logicalParentUuid`): the context was full as the prompt was sent, and
    /// it is summarized before the answer. One the person asks for runs only
    /// between turns, so the prompt it follows was taken back. Taken for a row
    /// that is not the prompt's, that boundary took the prompt out of the
    /// conversation, with the answer left under the one before.
    /// Only the last prompt of the file, with nothing after it, cannot be
    /// told from one just sent; the window looks after that one.
    fn taken_back(&self) -> HashSet<u32> {
        let above = |l: &Link| if l.parent == 0 && l.is & AUTO != 0 { l.logical } else { l.parent };
        let under = Under::new(self.ids.len(), self.rows.iter().map(|l| Some(above(l)).filter(|a| *a != 0)));
        let mut taken = HashSet::new();
        for (ix, prompt) in self.rows.iter().enumerate().filter(|(_, l)| l.is & (USER | SIDE | META | RESULT) == USER && l.uuid != 0) {
            // Its own rows, walked until one is the agent's: for a prompt
            // that was answered, its first.
            let mut its: HashSet<u32> = HashSet::from([prompt.uuid]);
            let mut todo = vec![prompt.uuid];
            let mut begun = false;
            'walk: while let Some(id) = todo.pop() {
                for row in under.of(id).map(|row| &self.rows[row]) {
                    if row.is & TYPED != 0 {
                        continue;
                    }
                    if row.is & ATTACHMENT == 0 && row.is & (USER | META) != USER | META {
                        begun = true;
                        break 'walk;
                    }
                    if its.insert(row.uuid) {
                        todo.push(row.uuid);
                    }
                }
            }
            if !begun && self.rows[ix + 1..].iter().any(|l| l.is & TALK != 0 && !its.contains(&l.uuid)) {
                taken.extend(its);
            }
        }
        taken
    }

    /// The rows of the branches the conversation left. Claude
    /// Code's rewind (Escape twice, or `/rewind`) keeps every row; the next
    /// prompt is written beside the one rewound to, under the same parent,
    /// and "Summarize from here" writes its compaction's boundary there (its
    /// `logicalParentUuid`). Where a row has two such heads under it, the one
    /// the conversation's last row comes down from is the conversation, and
    /// the other is left with everything under it, answers too, as the
    /// terminal leaves it. A prompt taken back with Escape at once and sent
    /// again beside itself is the same shape, with nothing under it.
    ///
    /// "Summarize up to here" names a logical parent that is in no row; its
    /// boundary goes on from the end of the messages it kept
    /// (`preservedSegment.tailUuid`), which are written before it.
    fn dead_branches(&self) -> HashSet<u32> {
        let mut dead = HashSet::new();
        let chain = |l: &&Link| l.is & CHAIN != 0;
        let Some(leaf) = self.rows.iter().rev().find(chain) else { return dead };
        let mut known = vec![false; self.ids.len() + 1];
        self.rows.iter().filter(chain).for_each(|l| known[l.uuid as usize] = true);
        // What a row hangs under: its parent, or a boundary's logical one.
        let link = |l: &Link| if l.parent == 0 && l.is & BOUNDARY != 0 && !known[l.logical as usize] && l.kept != 0 { l.kept } else if l.parent == 0 && l.is & BOUNDARY != 0 { l.logical } else { l.parent };
        let head = |l: &Link| l.is & BOUNDARY != 0 || l.is & (USER | META | RESULT) == USER;
        let mut up = vec![0; self.ids.len() + 1];
        let mut heads = vec![0u32; self.ids.len() + 1];
        let (mut any, mut all) = (false, true);
        for l in self.rows.iter().filter(chain) {
            let above = link(l);
            up[l.uuid as usize] = above;
            any |= above != 0;
            all &= above != 0 || head(l);
            heads[above as usize] += u32::from(head(l));
        }
        // Prompts with no parent are a fork only where the rows are linked:
        // in Claude Code's own file only a first prompt has none (a rewind to
        // it writes the next beside it), while rows written with no links at
        // all would be one fork of every prompt.
        let linked = any && all;
        let fork = |id: usize| heads[id] > 1 && (linked || id != 0);
        if !(0..heads.len()).any(fork) {
            return dead;
        }
        let mut live = vec![false; self.ids.len() + 1];
        let mut at = leaf.uuid;
        while at != 0 && !std::mem::replace(&mut live[at as usize], true) {
            at = up[at as usize];
        }
        let under = Under::new(self.ids.len(), self.rows.iter().map(|l| Some(l).filter(chain).map(link)));
        let mut todo: Vec<u32> = Vec::new();
        for id in (0..heads.len()).filter(|id| fork(*id)) {
            let its: Vec<u32> = under.of(id as u32).map(|row| &self.rows[row]).filter(|l| head(l)).map(|l| l.uuid).collect();
            if its.iter().any(|h| live[*h as usize]) {
                todo.extend(its.into_iter().filter(|h| !live[*h as usize]));
            }
        }
        while let Some(id) = todo.pop() {
            if !live[id as usize] && dead.insert(id) {
                todo.extend(under.of(id).map(|row| self.rows[row].uuid));
            }
        }
        dead
    }
}

// ---------------------------------------------------------------- the rows

/// A conversation as far as its rows were read.
#[derive(Default)]
pub(super) struct Growing {
    nested: bool,
    path: String,
    /// The folder where no row names one.
    hint: String,
    links: Links,
    out: Out,
    /// How many of the rows in `links` were built from: fewer while the whole
    /// is read again (`again`).
    read: usize,
    /// Everything of the session but its rounds.
    head: Session,
    /// A row was drawn against the folder that `hint` gave.
    guessed: bool,
    titles: Titles,
    b: RoundBuilder,
    queue: Queue,
    shells: Shells,
    published: Published,
    /// Rows of a subagent's in the file itself, as Claude Code once wrote
    /// them, and whether they were put in their calls.
    side: Vec<Value>,
    sided: bool,
}

impl Growing {
    pub(super) fn new(path: &str, hint: &str, nested: bool) -> Self {
        Self { nested, path: path.into(), hint: hint.into(), head: Session { agent: AgentId::ClaudeCode, transcript_path: path.into(), ..Default::default() }, ..Default::default() }
    }

    /// The same from its first row, with what all of its rows say of each
    /// other: its links, and the folder.
    fn again(&mut self) {
        let mut next = Self::new(&self.path, &self.hint, self.nested);
        next.links = std::mem::take(&mut self.links);
        next.out = next.links.out(self.nested);
        next.head.cwd = std::mem::take(&mut self.head.cwd);
        *self = next;
    }

    /// The next rows. False where they say something else of the rows before
    /// them than these were built by: the whole is to be read again (`again`).
    fn extend(&mut self, rows: &[Value]) -> bool {
        // Read again, the rows are linked already.
        let known = (self.links.rows.len() - self.read).min(rows.len());
        let (told, new) = rows.split_at(known);
        told.iter().for_each(|row| self.row(row));
        if new.is_empty() {
            return true;
        }
        new.iter().for_each(|row| self.links.push(row));
        // Which call a subagent's rows in the file itself go to is told by
        // all of them together.
        if self.sided {
            return false;
        }
        let out = self.links.out(self.nested);
        // Of the rows built already, none left the conversation and none is
        // back in it.
        let before: HashSet<u32> = if out == self.out { HashSet::new() } else { self.links.rows[..self.read].iter().map(|l| l.uuid).collect() };
        let same = |was: &HashSet<u32>, now: &HashSet<u32>| was.is_subset(now) && now.difference(was).all(|id| !before.contains(id));
        let same = same(&self.out.taken, &out.taken) && same(&self.out.dead, &out.dead);
        self.out = out;
        if self.head.cwd.is_empty() {
            // The folder the session was started in: the first a row names.
            // A row's `cwd` is where the shell stood when it was written, and
            // a `cd` in a command moves it for every row after. The session
            // is still the first folder's: that is where Claude Code keeps
            // it, where it is resumed from, and what the index
            // (`transcript::peek`) and the sidebar file it under.
            if let Some(cwd) = new.iter().map(|row| str_of(row, "cwd")).find(|cwd| !cwd.is_empty()) {
                self.head.cwd = cwd.into();
                if self.guessed && cwd != self.hint {
                    return false;
                }
            }
        }
        if !same {
            return false;
        }
        new.iter().for_each(|row| self.row(row));
        !self.b.undone
    }

    fn row(&mut self, row: &Value) {
        let id = self.links.rows[self.read].uuid;
        self.read += 1;
        let head = &mut self.head;
        if !str_of(row, "sessionId").is_empty() {
            head.id = str_of(row, "sessionId").into();
        } else if !str_of(row, "session_id").is_empty() {
            head.id = str_of(row, "session_id").into();
        }
        for (key, held) in [("gitBranch", &mut head.git_branch), ("version", &mut head.version), ("slug", &mut head.slug)] {
            let said = str_of(row, key);
            if !said.is_empty() && said != held {
                *held = said.into();
            }
        }
        self.titles.row(row);
        if !self.nested {
            self.published.row(row);
            if bool_of(row, "isSidechain") {
                self.side.push(row.clone());
                return;
            }
            self.shells.row(row);
        }

        let rtype = str_of(row, "type");
        let ts = str_of(row, "timestamp");
        if !ts.is_empty() {
            self.b.last_ts = ts.into();
        }
        if rtype == "queue-operation" {
            self.queue.apply(row);
        }
        if rtype == "permission-mode" || rtype == "user" {
            self.b.saw_mode(str_of(row, "permissionMode"), ts);
        }
        if IGNORED_TYPES.contains(&rtype) || self.out.dead.contains(&id) {
            return;
        }
        let b = &mut self.b;
        match rtype {
            "system" => handle_system(b, row, ts, &mut self.head),
            "user" | "attachment" if self.out.taken.contains(&id) => {}
            "user" => handle_user(b, row, ts),
            "assistant" => {
                let cwd = std::mem::take(&mut self.head.cwd);
                self.guessed |= cwd.is_empty();
                handle_assistant(b, row, ts, if cwd.is_empty() { &self.hint } else { &cwd }, &mut self.head);
                self.head.cwd = cwd;
            }
            "attachment" => {
                if let Some(row) = queued_prompt(row) {
                    handle_user(b, &row, ts);
                }
            }
            _ => {}
        }
    }

    fn cwd(&self) -> &str {
        if self.head.cwd.is_empty() { &self.hint } else { &self.head.cwd }
    }

    /// The session as its rows have it now, each round through `dress` as it
    /// is new or has changed, and with `all` the others too.
    fn session(&mut self, all: bool, dress: &dyn Fn(&mut Arc<Round>)) -> Session {
        if !self.sided && !self.side.is_empty() {
            self.sided = true;
            let cwd = self.cwd().to_string();
            attach_sidechains(&mut self.b, &self.side, &cwd);
        }
        self.b.settle(all, dress);
        let mut session = self.head.clone();
        session.cwd = self.cwd().into();
        session.title = self.titles.pick();
        if session.id.is_empty() && !self.path.is_empty() {
            session.id = Path::new(&self.path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        }
        session.shells = self.shells.found.clone();
        session.artifacts = pages(self.published.found.clone());
        // What is still in the queue is a message the agent has not reached:
        // a round of its own at the end, until the row that records it lands
        // and it is where it was taken up.
        let waiting = self.queue.waiting();
        let queued = (!waiting.is_empty()).then(|| {
            let mut b = self.b.clone();
            for row in waiting {
                let before = b.rounds.len();
                handle_user(&mut b, &row, str_of(&row, "timestamp"));
                if b.rounds.len() > before {
                    let last = b.rounds.len() - 1;
                    b.round(last).queued = true;
                }
            }
            b.settle(false, dress);
            b
        });
        let b = queued.as_ref().unwrap_or(&self.b);
        session.mode = b.mode.clone();
        session.effort = b.effort.clone().unwrap_or_default();
        session.rounds = b.rounds.clone();
        session.withdrawn = b.withdrawn.clone();
        if let (Some(first), Some(last)) = (session.rounds.first(), session.rounds.last()) {
            session.started = first.ts.clone();
            session.updated = if last.end_ts.is_empty() { last.ts.clone() } else { last.end_ts.clone() };
        }
        if session.title.is_empty() {
            session.title = fallback_title(&session.rounds, 72);
        }
        session
    }

    /// All the rows there are, at once.
    pub(super) fn whole(mut self, rows: &[Value]) -> Session {
        if !self.extend(rows) {
            self.again();
            self.extend(rows);
        }
        self.session(false, &|_| {})
    }
}

// ---------------------------------------------------------------- subagents

/// A subagent's conversation, from its own file.
struct Nest {
    /// The file and its `meta.json`, by size and time.
    at: (Stamp, Stamp),
    /// The call that started it.
    call: String,
    name: String,
    /// Its rounds, until its call has them.
    rounds: Vec<Arc<Round>>,
    attached: bool,
    /// The pages it published.
    published: Vec<Artifact>,
    empty: bool,
}

impl Nest {
    fn read(file: &Path, at: (Stamp, Stamp), cwd: &str) -> Self {
        let (call, name) = subagent_said(file);
        let mut growing = Growing::new("", cwd, true);
        let mut published = Published::default();
        let mut tail = TranscriptTail::new(file.to_path_buf());
        let rows = tail.read_whole();
        rows.iter().for_each(|row| published.row(row));
        let empty = rows.is_empty();
        if !growing.extend(&rows) {
            growing.again();
            growing.extend(&rows);
        }
        Self { at, call, name, rounds: growing.session(false, &|_| {}).rounds, attached: false, published: published.found, empty }
    }
}

/// The files of a session's subagents, each read again only once written to.
#[derive(Default)]
struct Nests {
    /// The session's folder, which they were read with.
    cwd: String,
    files: std::collections::BTreeMap<PathBuf, Nest>,
}

impl Nests {
    /// What is there now. False where a call has rounds that are no longer
    /// its own: the whole is to be read again.
    fn look(&mut self, transcript: &Path, cwd: &str) -> bool {
        let stamp = |p: &Path| std::fs::metadata(p).ok().map(|st| (st.len(), crate::transcript::mtime_ns(&st)));
        let mut was = std::mem::take(&mut self.files);
        let mut same = true;
        if self.cwd != cwd {
            self.cwd = cwd.into();
            same = !was.values().any(|n| n.attached);
            was.clear();
        }
        let mut due: Vec<(PathBuf, (Stamp, Stamp))> = Vec::new();
        for file in subagent_files(transcript) {
            let at = (stamp(&file), stamp(&file.with_extension("meta.json")));
            match was.remove(&file) {
                Some(nest) if at.0.is_some() && nest.at == at => {
                    self.files.insert(file, nest);
                }
                Some(nest) => {
                    due.push((file.clone(), at));
                    // Kept by name until it is read, for the call it had.
                    self.files.insert(file, nest);
                }
                None => due.push((file, at)),
            }
        }
        same &= !was.values().any(|n| n.attached);
        let read: Vec<(PathBuf, Nest)> = crate::transcript::side_by_side(&due, |(file, at)| (file.clone(), Nest::read(file, *at, cwd)));
        for (file, nest) in read {
            let had = self.files.get(&file).filter(|n| n.attached).map(|n| n.call.clone());
            same &= had.is_none_or(|call| call == nest.call && !nest.empty);
            self.files.insert(file, nest);
        }
        // Of several files that name one call, the first is its.
        let mut first: HashSet<&str> = HashSet::new();
        for nest in self.files.values().filter(|n| !n.empty) {
            same &= first.insert(&nest.call) || !nest.attached;
        }
        same
    }

    /// Nest each conversation in the call that spawned it.
    fn attach(&mut self, b: &mut RoundBuilder) {
        let mut first: HashSet<String> = HashSet::new();
        for nest in self.files.values_mut().filter(|n| !n.empty && !n.call.is_empty()) {
            if !first.insert(nest.call.clone()) || nest.attached {
                continue;
            }
            let Some(call) = b.call_mut(&nest.call) else { continue };
            call.subagent = std::mem::take(&mut nest.rounds);
            if !nest.name.is_empty() {
                call.agent_name = nest.name.clone();
            }
            nest.attached = true;
        }
    }
}

// ---------------------------------------------------------------- the file

/// A session read as it grows: its conversation as far as its file was read
/// (`Growing`), and the file read on from where the last read stopped
/// (`TranscriptTail`). For the session the window shows, which its agent
/// writes to every few seconds while it works.
pub struct LiveRows {
    tail: TranscriptTail,
    growing: Growing,
    nests: Nests,
    /// What `dress` went by when every round was last dressed.
    dressed: Option<u64>,
}

impl LiveRows {
    pub fn new(path: &Path) -> Self {
        Self { tail: TranscriptTail::new(path.to_path_buf()), growing: Growing::default(), nests: Nests::default(), dressed: None }
    }

    pub fn path(&self) -> &Path {
        &self.tail.path
    }

    /// How many rows were read, for the memory report.
    pub fn len(&self) -> usize {
        self.growing.read
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The session as its file has it now.
    pub fn build(&mut self, cwd_hint: &str) -> Session {
        self.build_dressed(cwd_hint, 0, &|_| {})
    }

    /// The same, each round through `dress` as it is new or changes, and all
    /// of them once what `dress` goes by is another (`version`).
    pub fn build_dressed(&mut self, cwd_hint: &str, version: u64, dress: &dyn Fn(&mut Arc<Round>)) -> Session {
        let path = self.tail.path.clone();
        if self.growing.path.is_empty() || self.growing.head.cwd.is_empty() && self.growing.hint != cwd_hint {
            self.start(&path, cwd_hint);
            self.tail.reset();
        }
        // Read again once where the rows ask it. What asks it a second time
        // is a file written to meanwhile.
        for _ in 0..4 {
            if self.read_on(&path, cwd_hint) && self.nests.look(&path, self.growing.cwd()) {
                break;
            }
            self.growing.again();
            self.nests = Nests::default();
            self.tail.reset();
        }
        self.nests.attach(&mut self.growing.b);
        let all = self.dressed.replace(version) != Some(version);
        let mut session = self.growing.session(all, dress);
        let theirs = self.nests.files.values().flat_map(|n| n.published.iter().cloned());
        session.artifacts = pages(self.growing.published.found.iter().cloned().chain(theirs).collect());
        session
    }

    fn start(&mut self, path: &Path, cwd_hint: &str) {
        self.growing = Growing::new(&path.to_string_lossy(), cwd_hint, false);
        self.nests = Nests::default();
        self.dressed = None;
    }

    /// What was written since. False where it is to be read from its start.
    fn read_on(&mut self, path: &Path, cwd_hint: &str) -> bool {
        loop {
            let (rows, more) = self.tail.read_step();
            // A file put in the old one's place (`--resume`, compaction) is
            // read from its start.
            if self.tail.restarted {
                self.start(path, cwd_hint);
            }
            if !self.growing.extend(&rows) {
                return false;
            }
            if !more {
                return true;
            }
        }
    }
}

pub fn build_from_path(path: &Path, cwd_hint: &str) -> Session {
    LiveRows::new(path).build(cwd_hint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subagents_file_is_read_again_only_once_written_to() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("s.jsonl");
        let folder = crate::transcript::subagent_dir(&main);
        std::fs::create_dir_all(&folder).unwrap();
        let (one, two) = (folder.join("agent-1.jsonl"), folder.join("agent-2.jsonl"));
        let said = |n: usize| (0..n).map(|i| format!("{}\n", json!({"type": "user", "uuid": format!("u{i}"), "message": {"content": format!("part {i}")}}))).collect::<String>();
        std::fs::write(&one, said(1)).unwrap();
        std::fs::write(&two, said(1)).unwrap();
        std::fs::write(one.with_extension("meta.json"), r#"{"toolUseId":"t1","agentType":"Explore"}"#).unwrap();
        let mut nests = Nests::default();
        assert!(nests.look(&main, ""));
        let first = Arc::clone(&nests.files[&one].rounds[0]);
        assert_eq!((nests.files[&one].call.as_str(), nests.files[&two].call.as_str()), ("t1", ""));
        std::fs::write(&two, said(2)).unwrap();
        std::fs::write(two.with_extension("meta.json"), r#"{"toolUseId":"t2"}"#).unwrap();
        assert!(nests.look(&main, ""));
        assert!(Arc::ptr_eq(&first, &nests.files[&one].rounds[0]), "not written to, and read again");
        assert_eq!((nests.files[&two].rounds.len(), nests.files[&two].call.as_str()), (2, "t2"));
        // One whose rounds its call has is asked for again as it goes.
        std::fs::remove_file(&one).unwrap();
        assert!(nests.look(&main, ""));
        nests.files.get_mut(&two).unwrap().attached = true;
        std::fs::remove_file(&two).unwrap();
        assert!(!nests.look(&main, "") && nests.files.is_empty());
    }
}
