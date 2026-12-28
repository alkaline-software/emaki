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
use std::time::{Duration, Instant};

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
    kinds_cost(line).map(|k| k.iter().sum())
}

/// The same by kind: the input, the output, what was written to the cache
/// and what was read from it.
fn kinds_cost(line: &Line) -> Option<[f64; 4]> {
    let p = price_of(&line.model)?;
    let mut rate = p.rate;
    if !p.from.is_empty() {
        if let Some((_, later)) = p.from.range(..=date_of(line.day)).next_back() {
            rate = *later;
        }
    }
    if let Some(over) = p.over.as_ref().filter(|o| LENGTHS.iter().position(|l| *l == o.prompt).is_some_and(|i| (line.flags >> 2) as usize > i)) {
        rate = over.rate;
    }
    let t = &line.tokens;
    let write = rate.write.unwrap_or(rate.input);
    let times = if line.flags & FAST != 0 { p.fast.unwrap_or(1.) } else { 1. } * if line.flags & US != 0 { p.us.unwrap_or(1.) } else { 1. } / 1e6;
    Some([t.input as f64 * rate.input, t.output as f64 * rate.output, t.write as f64 * write + t.write_long as f64 * rate.write_long.unwrap_or(write), t.read as f64 * rate.read].map(|d| d * times))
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
        self.priced_line(l, cost(l));
    }

    fn priced_line(&mut self, l: &Line, cost: Option<f64>) {
        self.tokens.add(&l.tokens);
        match cost {
            Some(c) => self.dollars += c,
            None => self.unpriced += l.tokens.total() + l.tokens.read,
        }
    }

    pub fn add(&mut self, o: &Sum) {
        self.tokens.add(&o.tokens);
        self.dollars += o.dollars;
        self.unpriced += o.unpriced;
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
    most_first(all)
}

fn most_first(all: impl IntoIterator<Item = (impl ToString, Sum)>) -> Vec<(String, Sum)> {
    let mut all: Vec<_> = all.into_iter().map(|(m, s)| (m.to_string(), s)).collect();
    all.sort_by_key(|(_, s)| std::cmp::Reverse((s.tokens.total(), s.tokens.read)));
    all
}

/// The input, the output, what was written to the cache and what was read
/// from it, each with what it costs.
pub fn by_kind<'a>(lines: impl IntoIterator<Item = &'a Line>) -> [(u64, f64); 4] {
    let mut out = [(0, 0.); 4];
    lines.into_iter().for_each(|l| kinds_add(&mut out, l, kinds_cost(l)));
    out
}

fn kinds_add(out: &mut [(u64, f64); 4], l: &Line, cost: Option<[f64; 4]>) {
    let t = l.tokens;
    for (at, (n, c)) in out.iter_mut().zip([t.input, t.output, t.written(), t.read].into_iter().zip(cost.unwrap_or_default())) {
        at.0 += n;
        at.1 += c;
    }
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
    // Each line is priced once, and each folder looked at once: a session
    // that grows under the page has all of it added up again.
    let mut days: BTreeMap<i32, Sum> = BTreeMap::new();
    let mut models: HashMap<&str, Sum> = HashMap::new();
    let mut folders: HashMap<&str, (usize, Sum)> = HashMap::new();
    let mut seen = HashSet::new();
    for (key, folder) in sessions {
        if scope.is_some_and(|s| !under(folder, s)) || !seen.insert(key) {
            continue;
        }
        let mut own: Option<Sum> = None;
        for l in book.get(key).into_iter().flat_map(|all| all.iter()).filter(|l| since.is_none_or(|d| l.day >= d)) {
            let kinds = kinds_cost(l);
            let cost = kinds.map(|k| k.iter().sum());
            kinds_add(&mut out.kinds, l, kinds);
            own.get_or_insert_default().priced_line(l, cost);
            days.entry(l.day).or_default().priced_line(l, cost);
            models.entry(&l.model).or_default().priced_line(l, cost);
        }
        let Some(own) = own else { continue };
        out.sessions += 1;
        out.sum.add(&own);
        let of = folders.entry(folder).or_default();
        of.0 += 1;
        of.1.add(&own);
        out.heavy.push((key.to_string(), own));
    }
    out.days = days.into_iter().collect();
    out.models = most_first(models);
    out.heavy.sort_by(|(a, s), (b, t)| (t.tokens.total(), t.tokens.read).cmp(&(s.tokens.total(), s.tokens.read)).then_with(|| a.cmp(b)));
    // A folder's row is the highest folder with sessions over it.
    let same = |a: &str, b: &str| a.trim_end_matches(['/', '\\']) == b.trim_end_matches(['/', '\\']);
    let mut tops: Vec<&str> = folders.keys().copied().filter(|f| match scope { Some(s) => !same(f, s), None => !is_shelf(f) }).collect();
    tops.sort_by_key(|f| f.len());
    let mut roots: Vec<&str> = Vec::new();
    for f in tops {
        if !roots.iter().any(|r| under(f, r)) {
            roots.push(f);
        }
    }
    let mut rows: BTreeMap<(&str, bool), (usize, Sum)> = BTreeMap::new();
    for (folder, (sessions, sum)) in &folders {
        let at = roots.iter().find(|r| under(folder, r)).map_or((*folder, true), |r| (*r, false));
        let row = rows.entry(at).or_default();
        row.0 += sessions;
        row.1.add(sum);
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

const LAST: usize = 4;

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
fn read_new(agent: AgentId, f: &std::fs::File, from: u64, size: u64, state: &mut State) -> std::io::Result<(Vec<New>, u64)> {
    let mut f = f;
    f.seek(SeekFrom::Start(from))?;
    let mut f = BufReader::with_capacity((size.saturating_sub(from) as usize).clamp(1 << 12, 1 << 20), f);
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
fn mark(f: &std::fs::File, at: u64) -> std::io::Result<Vec<u8>> {
    let from = at.saturating_sub(4096);
    let mut f = f;
    f.seek(SeekFrom::Start(from))?;
    let mut buf = Vec::with_capacity((at - from) as usize);
    f.take(at - from).read_to_end(&mut buf)?;
    Ok(sha1_smol::Sha1::from(&buf).digest().bytes().to_vec())
}

// ------------------------------------------------------------------ files

/// A transcript that counts for a session: its own, or a subagent's.
struct Source {
    key: String,
    path: PathBuf,
    /// Its size and its time, by which one not written to is passed over.
    stamp: Stamp,
}

type Stamp = (u64, f64);

fn stamp_of(path: &Path) -> Stamp {
    std::fs::metadata(path).map_or((0, 0.), |st| (st.len(), crate::transcript::mtime_secs(&st)))
}

fn key_of(r: &SessionRef) -> String {
    format!("{}:{}", r.agent.as_str(), r.session_id)
}

/// Every transcript under a session's own folder, by its path in it.
fn beside(dir: &Path, into: &str, out: &mut Vec<Source>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut all: Vec<std::fs::DirEntry> = rd.filter_map(Result::ok).collect();
    all.sort_by_key(|e| e.file_name());
    for e in all {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.ends_with(".jsonl") {
            let path = e.path();
            out.push(Source { key: format!("{into}/{name}"), stamp: stamp_of(&path), path });
        } else if e.file_type().is_ok_and(|t| t.is_dir()) {
            beside(&e.path(), &format!("{into}/{name}"), out);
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

/// How long what was read of a session at work waits to be written. It is
/// counted at once: what a launch does not find written it reads again, from
/// where the last writing ended. Written at every row, an agent at work wrote
/// forty kilobytes for each.
const SAVE_EVERY: Duration = Duration::from_secs(30);

/// So many files are written together. Each by itself, the first count of
/// some thousands of sessions was a transaction for each.
const TOGETHER: usize = 256;

/// The tables, as this Emaki has them. Ones of another shape are made again
/// and counted anew.
const SHAPE: &str = r#"
    CREATE TABLE IF NOT EXISTS tok_files (id INTEGER PRIMARY KEY, key TEXT UNIQUE, owner TEXT, size INTEGER, mtime REAL, at INTEGER, mark BLOB, state TEXT);
    CREATE INDEX IF NOT EXISTS tok_owner ON tok_files (owner);
    CREATE TABLE IF NOT EXISTS tok_lines (file INTEGER, day INTEGER, model TEXT, flags INTEGER, input INTEGER, output INTEGER, read INTEGER, write INTEGER, write_long INTEGER, PRIMARY KEY (file, day, model, flags)) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS tok_calls (id INTEGER PRIMARY KEY, file INTEGER);
    CREATE TABLE IF NOT EXISTS tok_copies (file INTEGER, of INTEGER, PRIMARY KEY (file, of)) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS tok_rev (one INTEGER PRIMARY KEY, n INTEGER, shape INTEGER);
"#;

pub struct Usage {
    conn: Connection,
    book: Book,
    /// The sessions as they were last looked at, by agent and id.
    listed: HashMap<AgentId, HashMap<String, Listed>>,
    /// The sessions that are another's: the one it went on in, or the
    /// thread that started it.
    next: HashMap<String, String>,
    /// Every file counted, by its key: how it was when it was last read,
    /// and whose it is.
    files: HashMap<String, (Stamp, String)>,
    /// The files read in this run and written to since, or not yet written
    /// down, and the keys of the latter in the order they came.
    open: HashMap<String, Open>,
    waits: Vec<String>,
    since: Option<Instant>,
    /// The requests among what waits, and whose they are.
    claimed: HashMap<i64, String>,
    /// Codex's rollouts, by their paths, and the folders they are in: a
    /// rollout's first row never changes, nor a folder's names but with its
    /// time.
    heads: HashMap<PathBuf, Head>,
    folders: HashMap<PathBuf, (f64, Vec<PathBuf>, Vec<PathBuf>)>,
    /// How many times the counts were written, by whichever Emaki.
    rev: i64,
}

struct Listed {
    path: PathBuf,
    stamp: Stamp,
    next: String,
}

/// A file as far as it was read, and what of that is not written down.
struct Open {
    agent: AgentId,
    path: PathBuf,
    /// Its row in the database, none before its first writing, and how far
    /// it was read by what that says.
    id: Option<i64>,
    kept: u64,
    owner: String,
    stamp: Stamp,
    at: u64,
    mark: Vec<u8>,
    state: State,
    found: Vec<New>,
    /// What was counted of it goes first: it was written anew.
    anew: bool,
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
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(30))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let shape = id_of(&[SHAPE]);
        if conn.query_row("SELECT shape FROM tok_rev", [], |r| r.get::<_, i64>(0)).ok() != Some(shape) {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            // Another Emaki may have made them meanwhile.
            if tx.query_row("SELECT shape FROM tok_rev", [], |r| r.get::<_, i64>(0)).ok() != Some(shape) {
                tx.execute_batch("DROP TABLE IF EXISTS tok_files; DROP TABLE IF EXISTS tok_lines; DROP TABLE IF EXISTS tok_calls; DROP TABLE IF EXISTS tok_copies; DROP TABLE IF EXISTS tok_rev;")?;
                tx.execute_batch(SHAPE)?;
                tx.execute("INSERT INTO tok_rev(one, n, shape) VALUES (1, 0, ?1)", params![shape])?;
            }
            tx.commit()?;
        }
        let mut me = Self { conn, book: Book::new(), listed: HashMap::new(), next: HashMap::new(), files: HashMap::new(), open: HashMap::new(), waits: Vec::new(), since: None, claimed: HashMap::new(), heads: HashMap::new(), folders: HashMap::new(), rev: 0 };
        me.rev = me.revision()?;
        me.book = me.load(None)?;
        {
            let mut all = me.conn.prepare("SELECT key, size, mtime, owner FROM tok_files")?;
            let rows = all.query_map([], |r| Ok((r.get(0)?, ((r.get::<_, i64>(1)? as u64, r.get(2)?), r.get(3)?))))?;
            me.files = rows.collect::<rusqlite::Result<_>>()?;
        }
        Ok(me)
    }

    pub fn book(&self) -> &Book {
        &self.book
    }

    fn revision(&self) -> rusqlite::Result<i64> {
        self.conn.prepare_cached("SELECT n FROM tok_rev")?.query_row([], |r| r.get(0))
    }

    /// The lines of every session, or of one, as they are written down.
    fn load(&self, owner: Option<&str>) -> rusqlite::Result<Book> {
        const ALL: &str = "SELECT f.owner, l.day, l.model, l.flags, SUM(l.input), SUM(l.output), SUM(l.read), SUM(l.write), SUM(l.write_long) FROM tok_lines l JOIN tok_files f ON f.id=l.file GROUP BY 1, 2, 3, 4";
        const ONE: &str = "SELECT f.owner, l.day, l.model, l.flags, SUM(l.input), SUM(l.output), SUM(l.read), SUM(l.write), SUM(l.write_long) FROM tok_files f JOIN tok_lines l ON l.file=f.id WHERE f.owner=?1 GROUP BY 1, 2, 3, 4";
        let mut read = self.conn.prepare_cached(if owner.is_some() { ONE } else { ALL })?;
        let mut models: HashMap<String, Arc<str>> = HashMap::new();
        let mut book: HashMap<String, Vec<Line>> = HashMap::new();
        let mut rows = match owner {
            Some(o) => read.query(params![o])?,
            None => read.query([])?,
        };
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
    ///
    /// Asked at every row an agent writes, over every session there is: what
    /// is the same as the last time is told by a look at each, and only the
    /// session written to is gone into.
    pub fn sync(&mut self, refs: &[SessionRef]) -> bool {
        let mut changed = self.catch_up();
        let mut same = refs.len() == self.listed.values().map(HashMap::len).sum::<usize>();
        let mut fresh: Vec<&SessionRef> = Vec::new();
        for r in refs {
            match self.listed.get(&r.agent).and_then(|all| all.get(r.session_id.as_str())) {
                Some(l) => {
                    same &= l.next == r.continued_in;
                    if l.stamp != (r.size, r.mtime) || l.path != r.path {
                        fresh.push(r);
                    }
                }
                None => {
                    same = false;
                    fresh.push(r);
                }
            }
        }
        if same && fresh.is_empty() {
            return changed;
        }
        if fresh.iter().any(|r| r.agent == AgentId::Codex) {
            same &= !self.look_at_rollouts(refs);
        }
        if !same {
            // Everything in is written down first, for what goes to be found
            // whole.
            changed |= self.save();
            let keys: HashSet<String> = refs.iter().map(key_of).collect();
            // One that went on under another id is that one's
            // (`continued_in`), and a subagent's is its parent's.
            let went = refs.iter().filter(|r| !r.continued_in.is_empty()).map(|r| (key_of(r), format!("{}:{}", r.agent.as_str(), r.continued_in)));
            let started = self.heads.values().filter(|h| !h.parent.is_empty()).map(|h| (format!("codex:{}", h.id), format!("codex:{}", h.parent)));
            self.next = went.chain(started).filter(|(_, to)| keys.contains(to)).collect();
            let owners: HashSet<String> = keys.iter().map(|k| self.owner(k)).collect();
            if self.prune(&owners).unwrap_or(false) {
                // What is to be read again may be any session's.
                changed = true;
                self.listed.clear();
                fresh = refs.iter().collect();
            } else {
                let mut there: HashMap<AgentId, HashSet<&str>> = HashMap::new();
                for r in refs {
                    there.entry(r.agent).or_default().insert(&r.session_id);
                }
                self.listed.retain(|a, all| {
                    all.retain(|id, _| there.get(a).is_some_and(|t| t.contains(id.as_str())));
                    !all.is_empty()
                });
            }
        }
        // The older first: a request copied into a fork is the session's
        // it was made in.
        fresh.sort_by(|a, b| a.started.cmp(&b.started).then_with(|| a.session_id.cmp(&b.session_id)));
        for r in fresh {
            let to = self.owner(&key_of(r));
            let mut all_read = true;
            if !r.path.as_os_str().is_empty() {
                for source in self.sources(r) {
                    match self.read_source(r.agent, source, &to) {
                        Ok(more) => changed |= more,
                        Err(_) => all_read = false,
                    }
                }
            }
            if all_read {
                self.listed.entry(r.agent).or_default().insert(r.session_id.clone(), Listed { path: r.path.clone(), stamp: (r.size, r.mtime), next: r.continued_in.clone() });
            }
            if self.waits.len() >= TOGETHER {
                changed |= self.save();
            }
        }
        // A session seen for the first time is written down now; one that
        // goes on, in its time (`settle`).
        if self.waits.iter().any(|k| self.open.get(k).is_some_and(|o| o.id.is_none() || o.anew)) {
            changed |= self.save();
        }
        changed
    }

    /// Writes down what has waited long enough. True while something waits:
    /// it is to be asked again.
    pub fn settle(&mut self) -> bool {
        if self.since.is_some_and(|at| at.elapsed() >= SAVE_EVERY) {
            self.save();
        }
        self.since.is_some()
    }

    fn owner(&self, key: &str) -> String {
        let mut at = key;
        for _ in 0..self.next.len() {
            match self.next.get(at) {
                Some(to) => at = to,
                None => break,
            }
        }
        at.to_string()
    }

    /// The first row of each rollout beside the sessions listed. True when
    /// one is new or gone. A folder is read again once its time is another.
    fn look_at_rollouts(&mut self, refs: &[SessionRef]) -> bool {
        let homes: HashSet<&Path> = refs
            .iter()
            .filter(|r| r.agent == AgentId::Codex)
            .filter_map(|r| r.path.ancestors().find(|a| a.file_name().is_some_and(|n| n == "sessions" || n == "archived_sessions")).and_then(Path::parent))
            .collect();
        let mut at: Vec<PathBuf> = homes.iter().flat_map(|h| [h.join("sessions"), h.join("archived_sessions")]).collect();
        let (mut there, mut other): (HashSet<PathBuf>, bool) = (HashSet::new(), false);
        while let Some(dir) = at.pop() {
            let Ok(st) = std::fs::metadata(&dir) else { continue };
            let time = crate::transcript::mtime_secs(&st);
            // One written to this moment may be again in the same tick of the
            // disk's clock.
            let settled = st.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|gone| gone > Duration::from_secs(2));
            if !settled || self.folders.get(&dir).is_none_or(|(was, ..)| *was != time) {
                let (mut dirs, mut files) = (Vec::new(), Vec::new());
                for e in std::fs::read_dir(&dir).into_iter().flatten().filter_map(Result::ok) {
                    let path = e.path();
                    if e.file_type().is_ok_and(|t| t.is_dir()) {
                        dirs.push(path);
                    } else if crate::adapters::codex::is_rollout(&path) {
                        files.push(path);
                    } else if path.is_dir() {
                        dirs.push(path);
                    }
                }
                self.folders.insert(dir.clone(), (time, dirs, files));
                other = true;
            }
            if let Some((_, dirs, _)) = self.folders.get(&dir) {
                at.extend(dirs.iter().cloned());
            }
            there.insert(dir);
        }
        let folders = self.folders.len();
        self.folders.retain(|dir, _| there.contains(dir));
        if !other && folders == self.folders.len() {
            return false;
        }
        let all: HashSet<&PathBuf> = self.folders.values().flat_map(|(_, _, files)| files).collect();
        let was = self.heads.len();
        self.heads.retain(|p, _| all.contains(p));
        let mut other = was != self.heads.len();
        for path in all {
            if !self.heads.contains_key(path) {
                if let Some(h) = head_of(path) {
                    self.heads.insert(path.clone(), h);
                    other = true;
                }
            }
        }
        other
    }

    fn sources(&self, r: &SessionRef) -> Vec<Source> {
        let key = key_of(r);
        let mut out = vec![Source { key: key.clone(), path: r.path.clone(), stamp: (r.size, r.mtime) }];
        match r.agent {
            AgentId::ClaudeCode => beside(&crate::transcript::subagent_dir(&r.path), &key, &mut out),
            AgentId::Codex => {
                let mut from = vec![r.session_id.clone()];
                while let Some(parent) = from.pop() {
                    for (path, head) in self.heads.iter().filter(|(_, h)| h.parent == parent) {
                        let key = format!("codex:{}", head.id);
                        if !out.iter().any(|s| s.key == key) {
                            out.push(Source { key, path: path.clone(), stamp: stamp_of(path) });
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
                            out.push(Source { key, stamp: stamp_of(&path), path });
                        }
                    }
                    at += 1;
                }
            }
            AgentId::Pi(_) => {}
        }
        out
    }

    /// A file as the database has it.
    fn known(&self, agent: AgentId, source: &Source, owner: &str) -> rusqlite::Result<Option<Open>> {
        self.conn
            .prepare_cached("SELECT id, owner, at, mark, state FROM tok_files WHERE key=?1")?
            .query_row(params![source.key], |r| {
                let (state, at): (String, i64) = (r.get(4)?, r.get(2)?);
                let was: String = r.get(1)?;
                // Another session's until now, it is counted again as this one's.
                let anew = was != owner;
                Ok(Open { agent, path: source.path.clone(), id: Some(r.get(0)?), kept: at as u64, owner: was, stamp: source.stamp, at: at as u64, mark: r.get(3)?, state: serde_json::from_str(&state).unwrap_or_default(), found: Vec::new(), anew })
            })
            .optional()
    }

    /// Reads what is new in one file and counts it. True when any was found.
    fn read_source(&mut self, agent: AgentId, source: Source, owner: &str) -> Result<bool, Box<dyn std::error::Error>> {
        if self.files.get(&source.key).is_some_and(|(stamp, o)| *stamp == source.stamp && o == owner) {
            return Ok(false);
        }
        let f = std::fs::File::open(&source.path)?;
        let size = f.metadata()?.len();
        if self.open.get(&source.key).is_some_and(|o| o.owner != owner) {
            self.save();
        }
        let was = match self.open.remove(&source.key).filter(|o| o.owner == owner) {
            Some(o) => Some(o),
            None => self.known(agent, &source, owner)?,
        };
        let mut o = was.unwrap_or_else(|| Open { agent, path: source.path.clone(), id: None, kept: 0, owner: owner.into(), stamp: source.stamp, at: 0, mark: Vec::new(), state: State::default(), found: Vec::new(), anew: false });
        if o.at > 0 && (size < o.at || mark(&f, o.at)? != o.mark) || o.anew {
            (o.anew, o.at, o.state) = (o.id.is_some(), 0, State::default());
            self.let_go(&source.key, &mut o);
            o.owner = owner.into();
        }
        if o.state.thread.is_empty() {
            (o.state.thread, o.state.forked) = match agent {
                AgentId::Codex => self.forked_from(&source.path),
                _ => (source.key.clone(), false),
            };
        }
        let from = o.at;
        let (found, at) = read_new(agent, &f, from, size, &mut o.state)?;
        (o.at, o.path, o.stamp) = (at, source.path, source.stamp);
        if at != from || o.mark.is_empty() {
            o.mark = mark(&f, at)?;
        }
        self.files.insert(source.key.clone(), (source.stamp, owner.into()));
        let mut changed = o.anew;
        for new in &found {
            changed |= self.count(&source.key, &o, new);
        }
        o.found.extend(found);
        if o.id.is_none() || o.anew || o.at != o.kept {
            if !self.waits.contains(&source.key) {
                self.waits.push(source.key.clone());
            }
            self.since.get_or_insert_with(Instant::now);
        }
        self.open.insert(source.key, o);
        Ok(changed)
    }

    /// Takes a file written anew out of what is counted: what the database
    /// has of it, and what waits.
    fn let_go(&mut self, key: &str, o: &mut Open) {
        o.found.clear();
        self.claimed.retain(|_, whose| whose != key);
        let Some(id) = o.id else { return };
        let gone: Vec<Line> = self
            .conn
            .prepare_cached("SELECT day, model, flags, input, output, read, write, write_long FROM tok_lines WHERE file=?1")
            .and_then(|mut q| {
                let n = |r: &rusqlite::Row, i: usize| r.get::<_, i64>(i).map(|v| v as u64);
                let rows = q.query_map(params![id], |r| Ok(Line { day: r.get(0)?, model: r.get::<_, String>(1)?.into(), flags: r.get(2)?, tokens: Tokens { input: n(r, 3)?, output: n(r, 4)?, read: n(r, 5)?, write: n(r, 6)?, write_long: n(r, 7)? } }))?;
                rows.collect()
            })
            .unwrap_or_default();
        if let Some(lines) = self.book.get_mut(&o.owner).map(Arc::make_mut) {
            for g in &gone {
                if let Some(l) = lines.iter_mut().find(|l| (l.day, l.flags) == (g.day, g.flags) && l.model == g.model) {
                    l.tokens = l.tokens.less(&g.tokens);
                }
            }
            lines.retain(|l| !l.tokens.is_empty());
            if lines.is_empty() {
                self.book.remove(&o.owner);
            }
        }
    }

    /// Counts a request just read, unless another file has it, or this one
    /// further back. True when it was.
    fn count(&mut self, key: &str, o: &Open, new: &New) -> bool {
        let (New::Call(c) | New::More(c)) = new;
        let first = matches!(new, New::Call(_));
        match self.claimed.get(&c.id) {
            Some(whose) if whose != key || first => return false,
            Some(_) => {}
            None => {
                let file: Option<i64> = self.conn.prepare_cached("SELECT file FROM tok_calls WHERE id=?1").and_then(|mut q| q.query_row(params![c.id], |r| r.get(0)).optional()).ok().flatten();
                match file {
                    // What is written down of a file written anew is on its
                    // way out.
                    Some(file) if Some(file) != o.id || first && !o.anew => return false,
                    _ if first => drop(self.claimed.insert(c.id, key.to_string())),
                    _ => {}
                }
            }
        }
        if !self.book.contains_key(&o.owner) {
            self.book.insert(o.owner.clone(), Arc::default());
        }
        let Some(lines) = self.book.get_mut(&o.owner).map(Arc::make_mut) else { return false };
        match lines.iter_mut().find(|l| (l.day, l.flags) == (c.day, c.flags) && *l.model == *c.model) {
            Some(l) => l.tokens.add(&c.tokens),
            None => lines.push(Line { day: c.day, model: c.model.as_str().into(), flags: c.flags, tokens: c.tokens }),
        }
        true
    }

    /// Writes down all that waits, in the order it came. True when what is
    /// counted changed by it: another Emaki had written the same file, and
    /// its count is taken.
    fn save(&mut self) -> bool {
        if self.waits.is_empty() {
            self.since = None;
            return false;
        }
        match self.written() {
            Ok(clash) => {
                self.since = None;
                self.claimed.clear();
                clash && self.catch_up()
            }
            // Kept as it is, for the next time.
            Err(_) => {
                self.since = Some(Instant::now());
                false
            }
        }
    }

    fn written(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut done: Vec<(String, i64)> = Vec::new();
        let mut clash = false;
        {
            let mut row = tx.prepare_cached("SELECT id, at FROM tok_files WHERE key=?1")?;
            let mut begin = tx.prepare_cached("INSERT INTO tok_files(key, at) VALUES (?1, 0)")?;
            let mut keep = tx.prepare_cached("UPDATE tok_files SET owner=?2, size=?3, mtime=?4, at=?5, mark=?6, state=?7 WHERE id=?1")?;
            let mut whose = tx.prepare_cached("SELECT file FROM tok_calls WHERE id=?1")?;
            let mut claim = tx.prepare_cached("INSERT INTO tok_calls(id, file) VALUES (?1,?2)")?;
            let mut copy = tx.prepare_cached("INSERT OR IGNORE INTO tok_copies(file, of) VALUES (?1,?2)")?;
            let mut add = tx.prepare_cached(
                "INSERT INTO tok_lines(file, day, model, flags, input, output, read, write, write_long) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
                 ON CONFLICT(file, day, model, flags) DO UPDATE SET input=input+excluded.input, output=output+excluded.output, read=read+excluded.read, write=write+excluded.write, write_long=write_long+excluded.write_long",
            )?;
            for key in &self.waits {
                let Some(o) = self.open.get(key) else { continue };
                let now: Option<(i64, i64)> = row.query_row(params![key], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
                if now != o.id.map(|id| (id, o.kept as i64)) {
                    clash = true;
                    continue;
                }
                let id = match o.id {
                    Some(id) => id,
                    None => {
                        begin.execute(params![key])?;
                        tx.last_insert_rowid()
                    }
                };
                if o.anew {
                    forget(&tx, id)?;
                }
                // A line of its own a day and a model is one writing, however
                // many requests are in it.
                let mut lines: BTreeMap<(i32, &str, u8), Tokens> = BTreeMap::new();
                for new in &o.found {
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
                    lines.entry((c.day, &c.model, c.flags)).or_default().add(&c.tokens);
                }
                for ((day, model, flags), t) in lines {
                    add.execute(params![id, day, model, flags, t.input as i64, t.output as i64, t.read as i64, t.write as i64, t.write_long as i64])?;
                }
                keep.execute(params![id, o.owner, o.stamp.0 as i64, o.stamp.1, o.at as i64, o.mark, serde_json::to_string(&o.state)?])?;
                done.push((key.clone(), id));
            }
        }
        tx.execute("UPDATE tok_rev SET n=n+1", [])?;
        tx.commit()?;
        self.rev += 1;
        self.waits.clear();
        for (key, id) in done {
            let Some(o) = self.open.get_mut(&key) else { continue };
            // One read for the first time is let go of: it may never be
            // written to again.
            if o.id.is_none() || o.anew {
                self.open.remove(&key);
                continue;
            }
            (o.id, o.kept, o.anew) = (Some(id), o.at, false);
            o.found = Vec::new();
        }
        if clash {
            // What this one read of them is read again, from where the other
            // left off.
            self.rev -= 1;
        }
        Ok(clash)
    }

    /// What another Emaki has written since is taken: its counts, and the
    /// files both read. True when what is counted changed.
    fn catch_up(&mut self) -> bool {
        let Ok(now) = self.revision() else { return false };
        if now == self.rev {
            return false;
        }
        let was = std::mem::take(&mut self.book);
        let Ok(book) = self.load(None) else {
            self.book = was;
            return false;
        };
        (self.rev, self.book) = (now, book);
        self.claimed.clear();
        self.waits.clear();
        self.since = None;
        // A file at work here is taken up again from what is written down.
        let open: Vec<(String, Open)> = self.open.drain().collect();
        for (key, o) in open {
            self.files.remove(&key);
            let source = Source { key, path: o.path, stamp: o.stamp };
            let _ = self.read_source(o.agent, source, &o.owner);
        }
        self.book != was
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
    /// own from then on. True when any went.
    fn prune(&mut self, owners: &HashSet<String>) -> rusqlite::Result<bool> {
        let gone: Vec<String> = self.files.iter().filter(|(_, (_, o))| !owners.contains(o)).map(|(k, _)| k.clone()).collect();
        if gone.is_empty() {
            return Ok(false);
        }
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (mut out, mut again): (HashSet<i64>, HashSet<i64>) = Default::default();
        for key in &gone {
            let Some(id) = tx.prepare_cached("SELECT id FROM tok_files WHERE key=?1")?.query_row(params![key], |r| r.get::<_, i64>(0)).optional()? else { continue };
            again.extend(tx.prepare_cached("SELECT file FROM tok_copies WHERE of=?1")?.query_map(params![id], |r| r.get::<_, i64>(0))?.filter_map(Result::ok));
            out.insert(id);
        }
        let again: Vec<i64> = again.difference(&out).copied().collect();
        forget_all(&tx, out.iter().chain(&again).copied())?;
        for id in &out {
            tx.prepare_cached("DELETE FROM tok_files WHERE id=?1")?.execute(params![id])?;
        }
        for id in &again {
            tx.prepare_cached("UPDATE tok_files SET size=0, mtime=0, at=0, mark=x'', state='' WHERE id=?1")?.execute(params![id])?;
        }
        tx.execute("UPDATE tok_rev SET n=n+1", [])?;
        tx.commit()?;
        self.rev += 1;
        self.open.clear();
        self.files = {
            let mut all = self.conn.prepare_cached("SELECT key, size, mtime, owner FROM tok_files")?;
            let rows = all.query_map([], |r| Ok((r.get(0)?, ((r.get::<_, i64>(1)? as u64, r.get(2)?), r.get(3)?))))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        self.book = self.load(None)?;
        Ok(true)
    }
}

/// Takes out all that was counted of a file.
fn forget(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    forget_all(conn, [id])
}

/// The same of several, whose requests are found in one going over of them
/// all: which are a file's is asked only here, and kept in order it would be
/// written at every request.
fn forget_all(conn: &Connection, ids: impl IntoIterator<Item = i64>) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TEMP TABLE IF NOT EXISTS tok_gone (id INTEGER PRIMARY KEY); DELETE FROM tok_gone;")?;
    for id in ids {
        conn.prepare_cached("INSERT OR IGNORE INTO tok_gone(id) VALUES (?1)")?.execute(params![id])?;
    }
    conn.execute_batch(
        "DELETE FROM tok_lines WHERE file IN (SELECT id FROM tok_gone);
         DELETE FROM tok_calls WHERE file IN (SELECT id FROM tok_gone);
         DELETE FROM tok_copies WHERE file IN (SELECT id FROM tok_gone) OR of IN (SELECT id FROM tok_gone);",
    )
}

#[cfg(test)]
#[path = "usage_tests.rs"]
mod tests;
