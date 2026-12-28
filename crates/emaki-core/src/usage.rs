//! The tokens every session used, by day and by model, and what the same
//! work costs at the makers' API prices.
//!
//! Counted from the agents' own transcripts on the search index's thread
//! and kept in its database (`tok_*`), a session's file at a time: only the
//! new end of one that grew is read. No model is called and nothing is
//! sent. `docs/core.md`, Tokens, has what counts as one.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use chrono::{Datelike, Local, NaiveDate};
use memchr::memmem;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::*;
use crate::model::AgentId;
use crate::transcript::SessionRef;

// ------------------------------------------------------------------ counts

/// Tokens by what they are priced as. Nothing is in two of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub read: u64,
    /// Written to the cache for minutes, and for hours.
    pub write: u64,
    pub write_long: u64,
}

impl Tokens {
    /// The one number a session, a project or a day is said by: what was
    /// sent for the first time and what was written back. What the cache
    /// gave again is apart (`model::Usage::total` has why).
    pub fn total(&self) -> u64 {
        self.input + self.output + self.written()
    }

    pub fn written(&self) -> u64 {
        self.write + self.write_long
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0 && self.read == 0
    }

    pub fn add(&mut self, o: &Tokens) {
        self.input += o.input;
        self.output += o.output;
        self.read += o.read;
        self.write += o.write;
        self.write_long += o.write_long;
    }

    fn most(&self, o: &Tokens) -> Tokens {
        Tokens { input: self.input.max(o.input), output: self.output.max(o.output), read: self.read.max(o.read), write: self.write.max(o.write), write_long: self.write_long.max(o.write_long) }
    }

    fn less(&self, o: &Tokens) -> Tokens {
        Tokens { input: self.input.saturating_sub(o.input), output: self.output.saturating_sub(o.output), read: self.read.saturating_sub(o.read), write: self.write.saturating_sub(o.write), write_long: self.write_long.saturating_sub(o.write_long) }
    }
}

/// What a session used of one model on one day, at one price.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Days from the common era, on the person's clock.
    pub day: i32,
    pub model: Arc<str>,
    pub flags: u8,
    pub tokens: Tokens,
}

/// Every session's lines, by its key (`claude-code:<id>`).
pub type Book = HashMap<String, Arc<Vec<Line>>>;

const FAST: u8 = 1;
const US: u8 = 2;
/// The prompt lengths past which some model costs more. A line's flags
/// hold how many of them its prompts were past.
const LENGTHS: [u64; 3] = [100_000, 200_000, 272_000];

fn length_flag(prompt: u64) -> u8 {
    (LENGTHS.iter().filter(|l| prompt > **l).count() as u8) << 2
}

pub fn today() -> i32 {
    Local::now().date_naive().num_days_from_ce()
}

pub fn date_of(day: i32) -> NaiveDate {
    NaiveDate::from_num_days_from_ce_opt(day).unwrap_or_default()
}

fn day_of(ts: &str) -> Option<i32> {
    chrono::DateTime::parse_from_rfc3339(ts).ok().map(|t| t.with_timezone(&Local).date_naive().num_days_from_ce())
}

// ------------------------------------------------------------------ prices

#[derive(Debug, Clone, Copy, Default, Deserialize)]
struct Rate {
    input: f64,
    output: f64,
    read: f64,
    write: Option<f64>,
    write_long: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
struct Over {
    prompt: u64,
    #[serde(flatten)]
    rate: Rate,
}

#[derive(Debug, Clone, Deserialize)]
struct Price {
    #[serde(flatten)]
    rate: Rate,
    /// What a longer prompt costs, all of it.
    over: Option<Over>,
    /// What the price is multiplied by in fast mode, and for a request
    /// kept in the United States.
    fast: Option<f64>,
    us: Option<f64>,
    /// Prices that begin on a day.
    #[serde(default)]
    from: BTreeMap<NaiveDate, Rate>,
}

#[derive(Debug, Clone, Deserialize)]
struct Prices {
    date: NaiveDate,
    models: HashMap<String, Price>,
}

/// The makers' list prices, looked up on `date`. Brought up to date at a
/// release (`docs/release.md`).
static PRICES: LazyLock<Prices> = LazyLock::new(|| serde_json::from_str(include_str!("../prices.json")).expect("prices.json"));

/// The day the prices were looked up.
pub fn priced_on() -> NaiveDate {
    PRICES.date
}

/// A model's name with what a provider, a date or a longer window adds to
/// it taken off, so one model is one line.
fn plain_model(name: &str) -> String {
    let name = name.trim().trim_end_matches("[1m]");
    match name.rsplit_once('-') {
        Some((base, date)) if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) => base.to_string(),
        _ => name.to_string(),
    }
}

fn price_of(model: &str) -> Option<&'static Price> {
    let mut name = model.rsplit('/').next().unwrap_or(model);
    loop {
        if let Some(p) = PRICES.models.get(name) {
            return Some(p);
        }
        // The Antigravity CLI names the effort with the model.
        let (base, last) = name.rsplit_once('-')?;
        if !matches!(last, "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "tiered" | "thinking") {
            return None;
        }
        name = base;
    }
}

/// What a line costs in dollars, or nothing for a model whose price is not
/// known.
pub fn cost(line: &Line) -> Option<f64> {
    let p = price_of(&line.model)?;
    let mut rate = p.rate;
    if let Some((_, later)) = p.from.range(..=date_of(line.day)).next_back() {
        rate = *later;
    }
    if let Some(over) = p.over.as_ref().filter(|o| LENGTHS.iter().position(|l| *l == o.prompt).is_some_and(|i| (line.flags >> 2) as usize > i)) {
        rate = over.rate;
    }
    let t = &line.tokens;
    let write = rate.write.unwrap_or(rate.input);
    let sum = t.input as f64 * rate.input + t.output as f64 * rate.output + t.read as f64 * rate.read + t.write as f64 * write + t.write_long as f64 * rate.write_long.unwrap_or(write);
    let times = if line.flags & FAST != 0 { p.fast.unwrap_or(1.) } else { 1. } * if line.flags & US != 0 { p.us.unwrap_or(1.) } else { 1. };
    Some(sum * times / 1e6)
}

// ------------------------------------------------------------------ sums

/// Some lines added up.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sum {
    pub tokens: Tokens,
    pub dollars: f64,
    /// The tokens no price is known for, which `dollars` leaves out.
    pub unpriced: u64,
}

impl Sum {
    pub fn of<'a>(lines: impl IntoIterator<Item = &'a Line>) -> Sum {
        let mut s = Sum::default();
        lines.into_iter().for_each(|l| s.line(l));
        s
    }

    fn line(&mut self, l: &Line) {
        self.tokens.add(&l.tokens);
        match cost(l) {
            Some(c) => self.dollars += c,
            None => self.unpriced += l.tokens.total() + l.tokens.read,
        }
    }

    /// Whether any of it has a price.
    pub fn priced(&self) -> bool {
        self.unpriced < self.tokens.total() + self.tokens.read
    }
}

/// The lines by model, the most used first.
pub fn by_model<'a>(lines: impl IntoIterator<Item = &'a Line>) -> Vec<(String, Sum)> {
    let mut all: BTreeMap<&str, Sum> = BTreeMap::new();
    for l in lines {
        all.entry(&l.model).or_default().line(l);
    }
    let mut all: Vec<_> = all.into_iter().map(|(m, s)| (m.to_string(), s)).collect();
    all.sort_by_key(|(_, s)| std::cmp::Reverse((s.tokens.total(), s.tokens.read)));
    all
}

/// The input, the output, what was written to the cache and what was read
/// from it, each with what it costs.
pub fn by_kind<'a>(lines: impl IntoIterator<Item = &'a Line>) -> [(u64, f64); 4] {
    let mut out = [(0, 0.); 4];
    for l in lines {
        let t = l.tokens;
        let kinds = [Tokens { input: t.input, ..Default::default() }, Tokens { output: t.output, ..Default::default() }, Tokens { write: t.write, write_long: t.write_long, ..Default::default() }, Tokens { read: t.read, ..Default::default() }];
        for (at, tokens) in out.iter_mut().zip(kinds) {
            at.0 += tokens.total() + tokens.read;
            at.1 += cost(&Line { tokens, ..l.clone() }).unwrap_or(0.);
        }
    }
    out
}

/// A folder's row in a report.
#[derive(Debug, Clone, PartialEq)]
pub struct FolderSum {
    pub folder: String,
    /// The sessions begun in the folder itself, without those in the
    /// folders under it.
    pub own: bool,
    pub sessions: usize,
    pub sum: Sum,
}

/// What a folder used, with all that is under it; or everything.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub sum: Sum,
    pub sessions: usize,
    /// Each day something was used on, in order.
    pub days: Vec<(i32, Sum)>,
    pub models: Vec<(String, Sum)>,
    /// `by_kind`, of all of it.
    pub kinds: [(u64, f64); 4],
    /// The folders right under this one that have sessions, each with all
    /// that is under it, and this one's own when there are others. Every
    /// session is in one of them.
    pub folders: Vec<FolderSum>,
    /// Every session that used any, the most first.
    pub heavy: Vec<(String, Sum)>,
}

/// Whether `path` is `folder` or under it.
fn under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder.trim_end_matches(['/', '\\'])).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '\\']))
}

/// The folders everything is in: the home, what holds it, and the
/// system's own folders in it. Among all projects one of these is its own
/// sessions alone, or it would be the only row.
pub fn is_shelf(folder: &str) -> bool {
    let folder = folder.trim_end_matches(['/', '\\']);
    let Some(home) = dirs::home_dir() else { return folder.is_empty() };
    let at = Path::new(folder);
    folder.is_empty() || home.starts_with(at) || at.parent() == Some(home.as_path()) && matches!(at.file_name().and_then(|n| n.to_str()), Some("Documents" | "Desktop" | "Downloads"))
}

/// The report on `scope`, or on every folder, from day `since` on.
/// `sessions` are the keys and the folders of the sessions there are.
pub fn report<'a>(book: &Book, sessions: impl IntoIterator<Item = (&'a str, &'a str)>, scope: Option<&str>, since: Option<i32>) -> Report {
    let mut out = Report::default();
    let mut lines: Vec<&Line> = Vec::new();
    let mut each: Vec<(&str, Sum)> = Vec::new();
    let mut seen = HashSet::new();
    for (key, folder) in sessions {
        if scope.is_some_and(|s| !under(folder, s)) || !seen.insert(key) {
            continue;
        }
        let Some(all) = book.get(key) else { continue };
        let from = lines.len();
        lines.extend(all.iter().filter(|l| since.is_none_or(|d| l.day >= d)));
        if lines.len() > from {
            let sum = Sum::of(lines[from..].iter().copied());
            each.push((folder, sum.clone()));
            out.heavy.push((key.to_string(), sum));
        }
    }
    out.sessions = each.len();
    out.sum = Sum::of(lines.iter().copied());
    let mut days: BTreeMap<i32, Sum> = BTreeMap::new();
    lines.iter().for_each(|l| days.entry(l.day).or_default().line(l));
    out.days = days.into_iter().collect();
    out.models = by_model(lines.iter().copied());
    out.kinds = by_kind(lines.iter().copied());
    out.heavy.sort_by_key(|(_, s)| std::cmp::Reverse((s.tokens.total(), s.tokens.read)));
    // A folder's row is the highest folder with sessions over it.
    let same = |a: &str, b: &str| a.trim_end_matches(['/', '\\']) == b.trim_end_matches(['/', '\\']);
    let mut tops: Vec<&str> = each.iter().map(|(f, _)| *f).filter(|f| match scope { Some(s) => !same(f, s), None => !is_shelf(f) }).collect();
    tops.sort_by_key(|f| f.len());
    let mut roots: Vec<&str> = Vec::new();
    for f in tops {
        if !roots.iter().any(|r| under(f, r)) {
            roots.push(f);
        }
    }
    let mut rows: BTreeMap<(&str, bool), (usize, Sum)> = BTreeMap::new();
    for (folder, sum) in &each {
        let at = roots.iter().find(|r| under(folder, r)).map_or((*folder, true), |r| (*r, false));
        let row = rows.entry(at).or_default();
        row.0 += 1;
        row.1.tokens.add(&sum.tokens);
        row.1.dollars += sum.dollars;
        row.1.unpriced += sum.unpriced;
    }
    if rows.keys().any(|(_, own)| !own) || scope.is_none() {
        out.folders = rows.into_iter().map(|((folder, own), (sessions, sum))| FolderSum { folder: folder.to_string(), own, sessions, sum }).collect();
        out.folders.sort_by_key(|f| std::cmp::Reverse((f.sum.tokens.total(), f.sum.tokens.read)));
    }
    out
}

// ------------------------------------------------------------------ reading

/// One request of a model, as a transcript has it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Call {
    /// What tells it from every other, a copy of it in another file
    /// excepted.
    id: i64,
    day: i32,
    model: String,
    flags: u8,
    tokens: Tokens,
}

fn id_of(parts: &[&str]) -> i64 {
    let mut h = sha1_smol::Sha1::new();
    for p in parts {
        h.update(p.as_bytes());
        h.update(&[0]);
    }
    i64::from_be_bytes(h.digest().bytes()[..8].try_into().unwrap_or_default())
}

/// What a read of a file finds: a request, or what one just read has grown
/// by.
#[derive(Debug, Clone, PartialEq)]
enum New {
    Call(Call),
    More(Call),
}

/// What is kept of a file between two reads of it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// The last requests counted: an agent writes one as several rows, and
    /// the next read may begin between two of them.
    last: Vec<Call>,
    /// Codex: the totals so far, the model in use, and the thread its rows
    /// are told by, the first it was forked from where there is one.
    totals: Option<Tokens>,
    model: String,
    thread: String,
    forked: bool,
}

const LAST: usize = 8;

impl State {
    /// Takes in a request; the row said again gives what it has grown by.
    fn take(&mut self, call: Call, out: &mut Vec<New>) {
        if let Some(was) = self.last.iter_mut().find(|c| c.id == call.id) {
            let now = was.tokens.most(&call.tokens);
            let more = now.less(&was.tokens);
            if !more.is_empty() {
                was.tokens = now;
                out.push(New::More(Call { tokens: more, ..was.clone() }));
            }
            return;
        }
        if self.last.len() == LAST {
            self.last.remove(0);
        }
        self.last.push(call.clone());
        out.push(New::Call(call));
    }
}

/// A Claude Code row, the fields that count alone.
#[derive(Deserialize)]
struct ClaudeRow {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    timestamp: String,
    #[serde(default, rename = "requestId")]
    request: Option<String>,
    message: ClaudeMessage,
}

#[derive(Deserialize)]
struct ClaudeMessage {
    #[serde(default)]
    id: String,
    #[serde(default)]
    model: String,
    usage: Option<ClaudeUsage>,
}

#[derive(Deserialize)]
struct ClaudeUsage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_creation: Option<ClaudeWrites>,
    speed: Option<String>,
    inference_geo: Option<String>,
    model: Option<String>,
    iterations: Option<Vec<ClaudeUsage>>,
}

#[derive(Deserialize)]
struct ClaudeWrites {
    ephemeral_1h_input_tokens: Option<u64>,
}

impl ClaudeUsage {
    fn tokens(&self) -> Tokens {
        let all = self.cache_creation_input_tokens.unwrap_or(0);
        let long = self.cache_creation.as_ref().and_then(|c| c.ephemeral_1h_input_tokens).unwrap_or(0).min(all);
        Tokens { input: self.input_tokens.unwrap_or(0), output: self.output_tokens.unwrap_or(0), read: self.cache_read_input_tokens.unwrap_or(0), write: all - long, write_long: long }
    }
}

/// Reads one row of `agent`'s transcript.
fn read_row(agent: AgentId, line: &[u8], state: &mut State, out: &mut Vec<New>) {
    let has = |what: &[u8]| memmem::find(line, what).is_some();
    let call = |id: i64, ts: &str, model: &str, flags: u8, tokens: Tokens| {
        let prompt = tokens.input + tokens.read + tokens.written();
        day_of(ts).filter(|_| !tokens.is_empty()).map(|day| Call { id, day, model: plain_model(model), flags: flags | length_flag(prompt), tokens })
    };
    match agent {
        AgentId::ClaudeCode => {
            if line.starts_with(b"{\"type\":\"api-request") || !has(b"\"usage\"") || !has(b"\"assistant\"") {
                return;
            }
            let Ok(row) = serde_json::from_slice::<ClaudeRow>(line) else { return };
            let Some(usage) = row.message.usage.filter(|_| row.kind == "assistant" && row.message.model != "<synthetic>") else { return };
            let mut flags = if usage.speed.as_deref() == Some("fast") { FAST } else { 0 };
            if usage.inference_geo.as_deref() == Some("us") {
                flags |= US;
            }
            let request = row.request.unwrap_or_default();
            let whole = vec![&usage];
            // A request the API ran in several passes (a compaction, an
            // adviser, a second model) has each here, and its own numbers
            // are the last pass's alone.
            let passes = usage.iterations.as_ref().filter(|p| p.len() > 1).map(|p| p.iter().collect()).unwrap_or(whole);
            for (n, pass) in passes.into_iter().enumerate() {
                let id = id_of(&["claude", &row.message.id, &request, &n.to_string()]);
                let model = pass.model.as_deref().unwrap_or(&row.message.model);
                if let Some(c) = call(id, &row.timestamp, model, flags, pass.tokens()) {
                    state.take(c, out);
                }
            }
        }
        AgentId::Codex => {
            if !has(b"\"token_count\"") && !has(b"\"turn_context\"") {
                return;
            }
            let Ok(row) = serde_json::from_slice::<Value>(line) else { return };
            let Some(payload) = row.get("payload") else { return };
            match (str_of(&row, "type"), str_of(payload, "type")) {
                ("turn_context", _) if !str_of(payload, "model").is_empty() => state.model = str_of(payload, "model").to_string(),
                (_, "token_count") => {
                    let Some(info) = payload.get("info").filter(|i| !i.is_null()) else { return };
                    // What the cache gave and took is inside `input_tokens`.
                    let of = |k: &str| {
                        info.get(k).filter(|u| !u.is_null()).map(|u| {
                            let (read, write) = (u64_of(u, "cached_input_tokens"), u64_of(u, "cache_write_input_tokens"));
                            Tokens { input: u64_of(u, "input_tokens").saturating_sub(read + write), output: u64_of(u, "output_tokens"), read, write, write_long: 0 }
                        })
                    };
                    let Some(now) = of("total_token_usage") else { return };
                    let last = of("last_token_usage");
                    let sum = |t: &Tokens| t.total() + t.read;
                    // The totals run on. Where they fall they began again,
                    // and a fork's first are its parent's and its own.
                    let used = match state.totals {
                        Some(was) if sum(&now) >= sum(&was) => now.less(&was),
                        Some(_) => last.unwrap_or(now),
                        None if state.forked => last.unwrap_or(now),
                        None => now,
                    };
                    state.totals = Some(now);
                    let id = id_of(&["codex", &state.thread, &format!("{now:?}")]);
                    let prompt = last.map_or(0, |l| l.input + l.read + l.write);
                    if let Some(mut c) = call(id, str_of(&row, "timestamp"), &state.model, 0, used) {
                        c.flags = length_flag(prompt);
                        out.push(New::Call(c));
                    }
                }
                _ => {}
            }
        }
        AgentId::Antigravity => {
            if !has(b"\"PLANNER_RESPONSE\"") {
                return;
            }
            let Ok(row) = serde_json::from_slice::<Value>(line) else { return };
            if str_of(&row, "type") != "PLANNER_RESPONSE" {
                return;
            }
            let tokens = Tokens { input: u64_of(&row, "input_tokens"), output: u64_of(&row, "output_tokens"), read: u64_of(&row, "cache_read_tokens"), ..Default::default() };
            let id = id_of(&["antigravity", &state.thread, &u64_of(&row, "step_index").to_string(), str_of(&row, "created_at")]);
            if let Some(c) = call(id, str_of(&row, "created_at"), str_of(&row, "model"), 0, tokens) {
                state.take(c, out);
            }
        }
        AgentId::Pi(_) => {
            if !has(b"\"usage\"") {
                return;
            }
            let Ok(row) = serde_json::from_slice::<Value>(line) else { return };
            let Some((m, u)) = row.get("message").and_then(|m| Some((m, m.get("usage")?))) else { return };
            let tokens = Tokens { input: u64_of(u, "input"), output: u64_of(u, "output"), read: u64_of(u, "cacheRead"), write: u64_of(u, "cacheWrite"), write_long: 0 };
            let ts = str_of(&row, "timestamp");
            if let Some(c) = call(id_of(&["pi", str_of(&row, "id"), ts]), ts, &crate::pi::model_key(str_of(m, "provider"), str_of(m, "model")), 0, tokens) {
                state.take(c, out);
            }
        }
    }
}

/// What a file has past `from`, by whole rows: the requests, and where the
/// next read begins with the bytes before it.
fn read_new(agent: AgentId, path: &Path, from: u64, state: &mut State) -> std::io::Result<(Vec<New>, u64)> {
    let mut f = std::fs::File::open(path)?;
    f.seek(SeekFrom::Start(from))?;
    let mut f = BufReader::with_capacity(1 << 20, f);
    let (mut calls, mut at, mut line) = (Vec::new(), from, Vec::new());
    loop {
        line.clear();
        let n = f.read_until(b'\n', &mut line)?;
        if n == 0 || line.last() != Some(&b'\n') {
            return Ok((calls, at));
        }
        at += n as u64;
        read_row(agent, &line, state, &mut calls);
    }
}

/// What the bytes just before `at` come to, by which a file that grew is
/// told from one written anew. Enough of them for a row's own id and time:
/// the end of every row is the same few fields.
fn mark(path: &Path, at: u64) -> std::io::Result<Vec<u8>> {
    let from = at.saturating_sub(4096);
    let mut f = std::fs::File::open(path)?;
    f.seek(SeekFrom::Start(from))?;
    let mut buf = Vec::new();
    f.take(at - from).read_to_end(&mut buf)?;
    Ok(sha1_smol::Sha1::from(&buf).digest().bytes().to_vec())
}

// ------------------------------------------------------------------ files

/// A transcript that counts for a session: its own, or a subagent's.
struct Source {
    key: String,
    path: PathBuf,
}

fn key_of(r: &SessionRef) -> String {
    format!("{}:{}", r.agent.as_str(), r.session_id)
}

/// Every transcript under a session's own folder, by its path in it.
fn beside(dir: &Path, into: &str, out: &mut Vec<Source>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut all: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    all.sort();
    for p in all {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if p.is_dir() {
            beside(&p, &format!("{into}/{name}"), out);
        } else if name.ends_with(".jsonl") {
            out.push(Source { key: format!("{into}/{name}"), path: p });
        }
    }
}

/// A Codex rollout's thread, the one that started it as a subagent, and
/// the one its first rows are a copy of.
#[derive(Clone, Default)]
struct Head {
    id: String,
    parent: String,
    from: String,
}

fn head_of(path: &Path) -> Option<Head> {
    let mut line = Vec::new();
    BufReader::new(std::fs::File::open(path).ok()?).read_until(b'\n', &mut line).ok()?;
    let row: Value = serde_json::from_slice(&line).ok()?;
    let p = row.get("payload").filter(|_| str_of(&row, "type") == "session_meta")?;
    let (id, parent, forked) = (str_of(p, "id"), str_of(p, "parent_thread_id"), str_of(p, "forked_from_id"));
    Some(Head { id: id.into(), parent: parent.into(), from: if forked.is_empty() { parent } else { forked }.into() })
}

// ------------------------------------------------------------------ the index

pub struct Usage {
    conn: Connection,
    book: Book,
    /// Each session's transcript as it was last read in this run.
    read: HashMap<String, (PathBuf, u64, f64)>,
    /// Codex's rollouts, by their paths: a rollout's first row never
    /// changes.
    heads: HashMap<PathBuf, Head>,
    /// How many times the counts were written, by whichever Emaki.
    rev: i64,
}

/// What of a file the database has.
struct Known {
    id: i64,
    owner: String,
    at: u64,
    mark: Vec<u8>,
    state: State,
}

impl Usage {
    /// In the search index's database. The tables are this file's own, so
    /// an older Emaki on the same database leaves them alone.
    pub fn open() -> rusqlite::Result<Self> {
        Self::open_at(&crate::search::db_path())
    }

    pub fn open_at(path: &Path) -> rusqlite::Result<Self> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(30))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS tok_files (id INTEGER PRIMARY KEY, key TEXT UNIQUE, owner TEXT, at INTEGER, mark BLOB, state TEXT);
            CREATE TABLE IF NOT EXISTS tok_lines (file INTEGER, day INTEGER, model TEXT, flags INTEGER, input INTEGER, output INTEGER, read INTEGER, write INTEGER, write_long INTEGER, PRIMARY KEY (file, day, model, flags)) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS tok_calls (id INTEGER PRIMARY KEY, file INTEGER);
            CREATE INDEX IF NOT EXISTS tok_calls_file ON tok_calls (file);
            CREATE TABLE IF NOT EXISTS tok_rev (one INTEGER PRIMARY KEY, n INTEGER);
            INSERT OR IGNORE INTO tok_rev(one, n) VALUES (1, 0);
            CREATE TABLE IF NOT EXISTS tok_copies (file INTEGER, of INTEGER, PRIMARY KEY (file, of)) WITHOUT ROWID;
            "#,
        )?;
        let mut me = Self { conn, book: Book::new(), read: HashMap::new(), heads: HashMap::new(), rev: 0 };
        me.rev = me.revision()?;
        me.book = me.load(None)?;
        Ok(me)
    }

    pub fn book(&self) -> &Book {
        &self.book
    }

    fn revision(&self) -> rusqlite::Result<i64> {
        self.conn.prepare_cached("SELECT n FROM tok_rev")?.query_row([], |r| r.get(0))
    }

    /// The lines of every session, or of one.
    fn load(&self, owner: Option<&str>) -> rusqlite::Result<Book> {
        let mut read = self.conn.prepare_cached(
            "SELECT f.owner, l.day, l.model, l.flags, SUM(l.input), SUM(l.output), SUM(l.read), SUM(l.write), SUM(l.write_long)
             FROM tok_lines l JOIN tok_files f ON f.id=l.file WHERE ?1 IS NULL OR f.owner=?1 GROUP BY 1, 2, 3, 4",
        )?;
        let mut models: HashMap<String, Arc<str>> = HashMap::new();
        let mut book: HashMap<String, Vec<Line>> = HashMap::new();
        let mut rows = read.query(params![owner])?;
        while let Some(r) = rows.next()? {
            let model: String = r.get(2)?;
            let model = models.entry(model.clone()).or_insert_with(|| model.into()).clone();
            let n = |i: usize| r.get::<_, i64>(i).map(|v| v as u64);
            let tokens = Tokens { input: n(4)?, output: n(5)?, read: n(6)?, write: n(7)?, write_long: n(8)? };
            book.entry(r.get(0)?).or_default().push(Line { day: r.get(1)?, model, flags: r.get(3)?, tokens });
        }
        Ok(book.into_iter().map(|(k, v)| (k, Arc::new(v))).collect())
    }

    /// Brings the counts up to date with the sessions there are. True when
    /// any changed.
    pub fn sync(&mut self, refs: &[SessionRef]) -> bool {
        let fresh = |r: &&SessionRef| !r.path.as_os_str().is_empty() && self.read.get(&key_of(r)) != Some(&(r.path.clone(), r.size, r.mtime));
        if refs.iter().filter(|r| r.agent == AgentId::Codex).any(|r| fresh(&r)) {
            self.look_at_rollouts(refs);
        }
        let keys: HashSet<String> = refs.iter().map(key_of).collect();
        // One that went on under another id is that one's
        // (`continued_in`), and a subagent's is its parent's.
        let went = refs.iter().filter(|r| !r.continued_in.is_empty()).map(|r| (key_of(r), format!("{}:{}", r.agent.as_str(), r.continued_in)));
        let started = self.heads.values().filter(|h| !h.parent.is_empty()).map(|h| (format!("codex:{}", h.id), format!("codex:{}", h.parent)));
        let next: HashMap<String, String> = went.chain(started).filter(|(_, to)| keys.contains(to)).collect();
        let owner = |key: &str| {
            let mut at = key;
            for _ in 0..next.len() {
                match next.get(at) {
                    Some(to) => at = to,
                    None => break,
                }
            }
            at.to_string()
        };
        let owners: HashSet<String> = keys.iter().map(|k| owner(k)).collect();
        let mut touched = self.prune(&owners).unwrap_or_default();
        // The older first: a request copied into a fork is the session's
        // it was made in.
        let mut order: Vec<&SessionRef> = refs.iter().collect();
        order.sort_by(|a, b| a.started.cmp(&b.started).then_with(|| a.session_id.cmp(&b.session_id)));
        for r in order {
            let key = key_of(r);
            let now = (r.path.clone(), r.size, r.mtime);
            if r.path.as_os_str().is_empty() || self.read.get(&key) == Some(&now) {
                continue;
            }
            let mut all_read = true;
            let to = owner(&key);
            for source in self.sources(r) {
                match self.read_source(r.agent, &source, &to) {
                    Ok(changed) => touched.extend(changed),
                    Err(_) => all_read = false,
                }
            }
            if all_read {
                self.read.insert(key, now);
            }
        }
        // Another Emaki counted meanwhile: what it found is read whole.
        let ours = self.revision().is_ok_and(|n| n == self.rev);
        if !ours {
            let (rev, book) = (self.revision(), self.load(None));
            if let (Ok(rev), Ok(book)) = (rev, book) {
                self.rev = rev;
                let changed = book != self.book;
                self.book = book;
                return changed;
            }
        }
        for key in &touched {
            match self.load(Some(key)).ok().and_then(|mut b| b.remove(key)) {
                Some(lines) => drop(self.book.insert(key.clone(), lines)),
                None => drop(self.book.remove(key)),
            }
        }
        !touched.is_empty()
    }

    /// The first row of each rollout beside the sessions listed.
    fn look_at_rollouts(&mut self, refs: &[SessionRef]) {
        let homes: HashSet<PathBuf> = refs
            .iter()
            .filter(|r| r.agent == AgentId::Codex)
            .filter_map(|r| r.path.ancestors().find(|a| a.file_name().is_some_and(|n| n == "sessions" || n == "archived_sessions")).and_then(Path::parent).map(Path::to_path_buf))
            .collect();
        let all: Vec<PathBuf> = homes.iter().flat_map(|h| crate::adapters::codex::rollouts(h)).collect();
        self.heads.retain(|p, _| all.contains(p));
        for path in all {
            if let std::collections::hash_map::Entry::Vacant(e) = self.heads.entry(path) {
                if let Some(h) = head_of(e.key()) {
                    e.insert(h);
                }
            }
        }
    }

    fn sources(&self, r: &SessionRef) -> Vec<Source> {
        let key = key_of(r);
        let mut out = vec![Source { key: key.clone(), path: r.path.clone() }];
        match r.agent {
            AgentId::ClaudeCode => beside(&crate::transcript::subagent_dir(&r.path), &key, &mut out),
            AgentId::Codex => {
                let mut from = vec![r.session_id.clone()];
                while let Some(parent) = from.pop() {
                    for (path, head) in self.heads.iter().filter(|(_, h)| h.parent == parent) {
                        let key = format!("codex:{}", head.id);
                        if !out.iter().any(|s| s.key == key) {
                            out.push(Source { key, path: path.clone() });
                            from.push(head.id.clone());
                        }
                    }
                }
            }
            AgentId::Antigravity => {
                let mut at = 0;
                while at < out.len() {
                    for (id, live) in crate::adapters::antigravity::subagents_of(&out[at].path) {
                        let key = format!("antigravity:{id}");
                        let path = if live.is_file() { live } else { crate::adapters::antigravity::subagent_copy(&r.path, &id) };
                        if path.is_file() && !out.iter().any(|s| s.key == key) {
                            out.push(Source { key, path });
                        }
                    }
                    at += 1;
                }
            }
            AgentId::Pi(_) => {}
        }
        out
    }

    fn known(conn: &Connection, key: &str) -> rusqlite::Result<Option<Known>> {
        conn.prepare_cached("SELECT id, owner, at, mark, state FROM tok_files WHERE key=?1")?
            .query_row(params![key], |r| {
                let state: String = r.get(4)?;
                Ok(Known { id: r.get(0)?, owner: r.get(1)?, at: r.get::<_, i64>(2)? as u64, mark: r.get(3)?, state: serde_json::from_str(&state).unwrap_or_default() })
            })
            .optional()
    }

    /// Reads what is new in one file and adds it. The file is read with the
    /// database free; another Emaki that read it meanwhile is seen, and it
    /// is left for the next pass. Whose counts changed.
    fn read_source(&mut self, agent: AgentId, source: &Source, owner: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let size = std::fs::metadata(&source.path)?.len();
        let known = Self::known(&self.conn, &source.key)?;
        let grown = match &known {
            Some(k) => size >= k.at && mark(&source.path, k.at)? == k.mark,
            None => false,
        };
        let (from, mut state) = known.as_ref().filter(|_| grown).map_or((0, State::default()), |k| (k.at, k.state.clone()));
        if grown && size == from && known.as_ref().is_some_and(|k| k.owner == owner) {
            return Ok(Vec::new());
        }
        if state.thread.is_empty() {
            (state.thread, state.forked) = match agent {
                AgentId::Codex => self.forked_from(&source.path),
                _ => (source.key.clone(), false),
            };
        }
        let (calls, at) = read_new(agent, &source.path, from, &mut state)?;
        let mark = mark(&source.path, at)?;
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let now = Self::known(&tx, &source.key)?;
        if now.as_ref().map(|k| (k.id, k.at)) != known.as_ref().map(|k| (k.id, k.at)) {
            return Err("read by another".into());
        }
        let id = match &known {
            Some(k) => {
                if !grown {
                    forget(&tx, k.id)?;
                }
                k.id
            }
            None => {
                tx.execute("INSERT INTO tok_files(key, owner, at, mark, state) VALUES (?1,'',0,x'','')", params![source.key])?;
                tx.last_insert_rowid()
            }
        };
        {
            let mut whose = tx.prepare_cached("SELECT file FROM tok_calls WHERE id=?1")?;
            let mut claim = tx.prepare_cached("INSERT INTO tok_calls(id, file) VALUES (?1,?2)")?;
            let mut copy = tx.prepare_cached("INSERT OR IGNORE INTO tok_copies(file, of) VALUES (?1,?2)")?;
            let mut add = tx.prepare_cached(
                "INSERT INTO tok_lines(file, day, model, flags, input, output, read, write, write_long) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
                 ON CONFLICT(file, day, model, flags) DO UPDATE SET input=input+excluded.input, output=output+excluded.output, read=read+excluded.read, write=write+excluded.write, write_long=write_long+excluded.write_long",
            )?;
            for new in &calls {
                let (New::Call(c) | New::More(c)) = new;
                match whose.query_row(params![c.id], |r| r.get::<_, i64>(0)).optional()? {
                    None => drop(claim.execute(params![c.id, id])?),
                    // A copy of what another file has.
                    Some(file) if file != id => {
                        copy.execute(params![id, file])?;
                        continue;
                    }
                    // Counted already, further back in this one.
                    Some(_) if matches!(new, New::Call(_)) => continue,
                    Some(_) => {}
                }
                let t = &c.tokens;
                add.execute(params![id, c.day, c.model, c.flags, t.input as i64, t.output as i64, t.read as i64, t.write as i64, t.write_long as i64])?;
            }
        }
        tx.execute("UPDATE tok_files SET owner=?2, at=?3, mark=?4, state=?5 WHERE id=?1", params![id, owner, at as i64, mark, serde_json::to_string(&state)?])?;
        written(&tx)?;
        tx.commit()?;
        self.rev += 1;
        let was = known.map(|k| k.owner).filter(|o| !o.is_empty() && o != owner);
        Ok(if calls.is_empty() && grown && was.is_none() { Vec::new() } else { was.into_iter().chain([owner.to_string()]).collect() })
    }

    /// The thread a rollout's rows are told by, the first of those it is a
    /// fork of, and whether it is one.
    fn forked_from(&self, path: &Path) -> (String, bool) {
        let Some(head) = self.heads.get(path) else { return (path.to_string_lossy().into_owned(), false) };
        let mut at = head;
        for _ in 0..self.heads.len() {
            if at.from.is_empty() {
                break;
            }
            match self.heads.values().find(|h| h.id == at.from) {
                Some(h) => at = h,
                None => return (at.from.clone(), true),
            }
        }
        (at.id.clone(), !head.from.is_empty())
    }

    /// Lets go of the sessions that are no longer there. A file that has
    /// copies of what one of them made is read again whole: they are its
    /// own from then on.
    fn prune(&mut self, owners: &HashSet<String>) -> rusqlite::Result<HashSet<String>> {
        let gone: Vec<(i64, String)> = {
            let mut all = self.conn.prepare_cached("SELECT id, owner FROM tok_files")?;
            let rows = all.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.filter_map(Result::ok).filter(|(_, o): &(i64, String)| !owners.contains(o)).collect()
        };
        let mut touched = HashSet::new();
        if gone.is_empty() {
            return Ok(touched);
        }
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut again: HashSet<i64> = HashSet::new();
        for (id, owner) in &gone {
            again.extend(tx.prepare_cached("SELECT file FROM tok_copies WHERE of=?1")?.query_map(params![id], |r| r.get::<_, i64>(0))?.filter_map(Result::ok));
            forget(&tx, *id)?;
            tx.execute("DELETE FROM tok_files WHERE id=?1", params![id])?;
            touched.insert(owner.clone());
        }
        for id in again.iter().filter(|id| !gone.iter().any(|(g, _)| g == *id)) {
            forget(&tx, *id)?;
            tx.execute("UPDATE tok_files SET at=0, mark=x'', state='' WHERE id=?1", params![id])?;
        }
        written(&tx)?;
        tx.commit()?;
        self.rev += 1;
        // Whatever is to be read again is looked at anew.
        self.read.clear();
        Ok(touched)
    }
}

fn written(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute("UPDATE tok_rev SET n=n+1", [])
}

/// Takes out all that was counted of a file.
fn forget(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM tok_lines WHERE file=?1", params![id])?;
    conn.execute("DELETE FROM tok_calls WHERE file=?1", params![id])?;
    conn.execute("DELETE FROM tok_copies WHERE file=?1 OR of=?1", params![id])?;
    Ok(())
}

#[cfg(test)]
#[path = "usage_tests.rs"]
mod tests;
