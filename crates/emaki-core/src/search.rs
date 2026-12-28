//! Full-text search across every conversation, live and archived alike.
//!
//! SQLite FTS5, one document per *item*: a prompt, a reply paragraph, a
//! thought, a tool call. Sync is incremental on (size, mtime), and in
//! the app a session still being written waits its turn (`sync_paced`). The database is
//! `~/.alkaline/emaki/search.db`, separate from the Python daemon's `index.db` so the
//! two never fight over a schema version.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::adapters;
use crate::model::{AgentId, Item, Round, Session};
use crate::paths;
use crate::transcript::SessionRef;

pub const SCHEMA_VERSION: i32 = 3;
pub const MAX_DOC_CHARS: usize = 4000;

pub fn db_path() -> PathBuf {
    paths::root().join("search.db")
}

static TERM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""([^"]+)"|(\S+)"#).unwrap());
static WORDY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\w*]+").unwrap());

/// Turn what someone typed into a valid FTS5 MATCH expression. Every term is
/// quoted (a literal phrase); a trailing `*` survives as a prefix match.
pub fn fts_query(text: &str) -> String {
    let mut parts = Vec::new();
    for cap in TERM.captures_iter(text) {
        let token = cap.get(1).or(cap.get(2)).map(|m| m.as_str().trim()).unwrap_or("");
        if token.is_empty() {
            continue;
        }
        let prefix = token.ends_with('*');
        let cleaned = WORDY.replace_all(token, " ").trim().trim_end_matches('*').trim().to_string();
        if cleaned.is_empty() {
            continue;
        }
        let escaped = cleaned.replace('"', "\"\"");
        parts.push(if prefix { format!("\"{escaped}\"*") } else { format!("\"{escaped}\"") });
    }
    parts.join(" ")
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Match {
    pub round: i64,
    pub ts: String,
    pub kind: String,
    /// Highlight delimited with `\x02` / `\x03`, never markup.
    pub snippet: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionHits {
    pub agent: String,
    pub id: String,
    pub title: String,
    pub project: String,
    pub updated: String,
    pub archived: bool,
    pub path: String,
    pub hits: usize,
    pub matches: Vec<Match>,
    pub rank: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Results {
    pub query: String,
    pub sessions: Vec<SessionHits>,
    pub total: usize,
    pub truncated: bool,
    pub error: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncReport {
    pub indexed: usize,
    pub skipped: usize,
    pub failed: usize,
    pub documents: usize,
    pub seconds: f64,
    /// Changed sessions left for later (`sync_paced`).
    #[serde(default)]
    pub deferred: usize,
}

/// A session whose file is still being written is indexed again at most
/// once in this long, in seconds (`sync_paced`)...
pub const BUSY_EVERY: f64 = 60.;
/// ...and as soon as the file has been still this long.
pub const QUIET_AFTER: f64 = 10.;

pub struct SearchIndex {
    conn: Connection,
    /// The sessions found indexed as they are, by agent and id: their path,
    /// size and time. Every session is looked at at each row an agent writes,
    /// and asked of the database each time some thousands took it longer than
    /// the row. Good for as long as no one else writes the database.
    seen: HashMap<AgentId, HashMap<String, (PathBuf, u64, f64)>>,
    written: i64,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

impl SearchIndex {
    pub fn open() -> rusqlite::Result<Self> {
        Self::open_at(&db_path())
    }

    pub fn open_at(path: &Path) -> rusqlite::Result<Self> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(30))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        // The log beside the database goes back to this once it is written
        // in, or it stays as large as the first index made it.
        conn.pragma_update(None, "journal_size_limit", 16 << 20)?;
        let me = Self { conn, seen: HashMap::new(), written: 0 };
        me.ensure_schema()?;
        Ok(me)
    }

    fn ensure_schema(&self) -> rusqlite::Result<()> {
        let version: i32 = self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version != 0 && version != SCHEMA_VERSION {
            self.conn.execute_batch("DROP TABLE IF EXISTS docs; DROP TABLE IF EXISTS sources; DROP TABLE IF EXISTS places; DROP TABLE IF EXISTS placed;")?;
        }
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS sources (
                key        TEXT PRIMARY KEY,
                agent      TEXT,
                session_id TEXT,
                path       TEXT,
                size       INTEGER,
                mtime      REAL,
                project    TEXT,
                title      TEXT,
                cwd        TEXT,
                updated    TEXT,
                archived   INTEGER DEFAULT 0,
                rounds     INTEGER DEFAULT 0,
                indexed_at REAL
            );
            CREATE VIRTUAL TABLE IF NOT EXISTS docs USING fts5(
                key UNINDEXED,
                round_index UNINDEXED,
                ts UNINDEXED,
                kind UNINDEXED,
                body,
                tokenize = "unicode61 remove_diacritics 2"
            );
            CREATE TABLE IF NOT EXISTS places (key TEXT, doc INTEGER, PRIMARY KEY (key, doc)) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS placed (key TEXT PRIMARY KEY, at REAL);
            "#,
        )?;
        self.conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok(())
    }

    fn key(r: &SessionRef) -> String {
        format!("{}:{}", r.agent.as_str(), r.session_id)
    }

    /// A session whose file moved is read again too: a move keeps its size
    /// and time, and the row would name where it was.
    ///
    /// Asked of every session at each sync, so the statement is kept
    /// (`prepare_cached`) and the path compared where it stands.
    pub fn needs_reindex(&self, r: &SessionRef) -> bool {
        let path = r.path.to_string_lossy();
        self.conn
            .prepare_cached("SELECT size, mtime, path FROM sources WHERE key=?1")
            .and_then(|mut stmt| {
                stmt.query_row(params![Self::key(r)], |row| {
                    let (size, mtime): (i64, f64) = (row.get(0)?, row.get(1)?);
                    let moved = match row.get_ref(2)? {
                        rusqlite::types::ValueRef::Text(was) => was != path.as_bytes(),
                        _ => !path.is_empty(),
                    };
                    Ok(size as u64 != r.size || (mtime - r.mtime).abs() > 0.001 || moved)
                })
                .optional()
            })
            .ok()
            .flatten()
            .unwrap_or(true)
    }

    /// When the session was last indexed, in seconds since the epoch.
    fn indexed_at(&self, r: &SessionRef) -> Option<f64> {
        self.conn.query_row("SELECT indexed_at FROM sources WHERE key=?1", params![Self::key(r)], |row| row.get(0)).optional().unwrap_or(None)
    }

    /// Which rows of `docs` are the session's, in their order. `docs` is
    /// found by its words alone, so a session's rows would be looked for in
    /// the whole of it: `places` has them. An Emaki from before `places`
    /// may write the same database, which `placed` tells: it has the time
    /// of the last write that kept them.
    fn rows_of(conn: &Connection, key: &str) -> rusqlite::Result<Vec<i64>> {
        let ids = |sql: &str| -> rusqlite::Result<Vec<i64>> { conn.prepare_cached(sql)?.query_map(params![key], |r| r.get(0))?.collect() };
        let time = |sql: &str| conn.query_row(sql, params![key], |r| r.get::<_, Option<f64>>(0)).optional().map(Option::flatten);
        let Some(written) = time("SELECT indexed_at FROM sources WHERE key=?1")? else { return Ok(Vec::new()) };
        if time("SELECT at FROM placed WHERE key=?1")? == Some(written) {
            return ids("SELECT doc FROM places WHERE key=?1 ORDER BY doc");
        }
        let found = ids("SELECT rowid FROM docs WHERE key=?1 ORDER BY rowid")?;
        conn.execute("DELETE FROM places WHERE key=?1", params![key])?;
        for id in &found {
            conn.prepare_cached("INSERT INTO places(key, doc) VALUES (?1,?2)")?.execute(params![key, id])?;
        }
        Ok(found)
    }

    /// (Re)index one session. Returns the number of documents it has. One
    /// that grew has only what is new or changed written: a long session
    /// is indexed once a minute while its agent works, and written whole
    /// each time it was thousands of rows taken out and put back.
    pub fn index_ref(&mut self, r: &SessionRef, session: Option<&Session>) -> rusqlite::Result<usize> {
        let built;
        let session = match session {
            Some(s) => s,
            None => {
                built = adapters::for_agent(r.agent).load(r);
                &built
            }
        };
        let docs = documents(session);
        let key = Self::key(r);
        let tx = self.conn.transaction()?;
        let had = Self::rows_of(&tx, &key)?;
        {
            let mut read = tx.prepare_cached("SELECT round_index, ts, kind, body FROM docs WHERE rowid=?1")?;
            let mut write = tx.prepare_cached("UPDATE docs SET round_index=?2, ts=?3, kind=?4, body=?5 WHERE rowid=?1")?;
            for (id, d) in had.iter().zip(&docs) {
                let same = read.query_row(params![id], |r| {
                    let is = |i: usize, s: &str| r.get_ref(i).map(|v| v.as_bytes().is_ok_and(|b| b == s.as_bytes()));
                    Ok(r.get::<_, i64>(0)? == d.0 as i64 && is(1, &d.1)? && is(2, &d.2)? && is(3, &d.3)?)
                })?;
                if !same {
                    write.execute(params![id, d.0 as i64, d.1, d.2, d.3])?;
                }
            }
            let mut add = tx.prepare_cached("INSERT INTO docs(key, round_index, ts, kind, body) VALUES (?1,?2,?3,?4,?5)")?;
            let mut place = tx.prepare_cached("INSERT INTO places(key, doc) VALUES (?1,?2)")?;
            for d in docs.iter().skip(had.len()) {
                add.execute(params![key, d.0 as i64, d.1, d.2, d.3])?;
                place.execute(params![key, tx.last_insert_rowid()])?;
            }
            for id in had.iter().skip(docs.len()) {
                tx.prepare_cached("DELETE FROM docs WHERE rowid=?1")?.execute(params![id])?;
                tx.prepare_cached("DELETE FROM places WHERE key=?1 AND doc=?2")?.execute(params![key, id])?;
            }
        }
        let at = now();
        tx.execute("INSERT INTO placed(key, at) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET at=excluded.at", params![key, at])?;
        tx.execute(
            r#"INSERT INTO sources(key, agent, session_id, path, size, mtime, project, title, cwd, updated, archived, rounds, indexed_at)
               VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
               ON CONFLICT(key) DO UPDATE SET
                 agent=excluded.agent, session_id=excluded.session_id, path=excluded.path, size=excluded.size, mtime=excluded.mtime,
                 project=excluded.project, title=excluded.title, cwd=excluded.cwd,
                 updated=excluded.updated, archived=excluded.archived,
                 rounds=excluded.rounds, indexed_at=excluded.indexed_at"#,
            params![
                key,
                r.agent.as_str(),
                r.session_id,
                r.path.to_string_lossy(),
                r.size as i64,
                r.mtime,
                r.project(),
                if session.title.is_empty() { r.title.clone() } else { session.title.clone() },
                r.cwd,
                if r.updated.is_empty() { session.updated.clone() } else { r.updated.clone() },
                r.archived as i64,
                session.rounds.len() as i64,
                at,
            ],
        )?;
        tx.commit()?;
        Ok(docs.len())
    }

    /// Bring the index up to date. Only changed sessions are re-read.
    pub fn sync(&mut self, refs: &[SessionRef], force: bool) -> SyncReport {
        self.sync_with(refs, force, None)
    }

    /// `sync` for an app that is open while sessions are written, at time
    /// `at` (seconds since the epoch): a session that changed and is still
    /// being written is left for later (`SyncReport::deferred`) when it was
    /// indexed in the last `BUSY_EVERY`, and taken as soon as its file has
    /// been still for `QUIET_AFTER`. A session is read whole to be indexed
    /// (`index_ref`), and an agent at work writes its transcript every few
    /// seconds: a session of 250 MB was parsed whole that often, as long as
    /// the agent worked.
    pub fn sync_paced(&mut self, refs: &[SessionRef], at: f64) -> SyncReport {
        self.sync_with(refs, false, Some(at))
    }

    fn sync_with(&mut self, refs: &[SessionRef], force: bool, paced: Option<f64>) -> SyncReport {
        let started = now();
        let mut report = SyncReport::default();
        let written = self.conn.pragma_query_value(None, "data_version", |r| r.get(0)).unwrap_or(-1);
        if std::mem::replace(&mut self.written, written) != written || written < 0 {
            self.seen.clear();
        }
        // None gone and none new, there is nothing to let go of.
        let mut same = refs.len() == self.seen.values().map(HashMap::len).sum::<usize>();
        for r in refs {
            let seen = self.seen.get(&r.agent).and_then(|all| all.get(r.session_id.as_str()));
            same &= seen.is_some();
            if !force && seen.is_some_and(|(path, size, mtime)| *size == r.size && *mtime == r.mtime && *path == r.path) {
                report.skipped += 1;
                continue;
            }
            if !force && !self.needs_reindex(r) {
                self.saw(r);
                report.skipped += 1;
                continue;
            }
            if let Some(at) = paced {
                let written = std::fs::metadata(&r.path).map(|st| crate::transcript::mtime_secs(&st)).unwrap_or(r.mtime);
                if at - written < QUIET_AFTER && self.indexed_at(r).is_some_and(|was| at - was < BUSY_EVERY) {
                    report.deferred += 1;
                    continue;
                }
            }
            match self.index_ref(r, None) {
                Ok(n) => {
                    self.saw(r);
                    report.indexed += 1;
                    report.documents += n;
                }
                Err(_) => report.failed += 1,
            }
        }
        if !same {
            self.prune(refs);
        }
        report.seconds = now() - started;
        report
    }

    fn saw(&mut self, r: &SessionRef) {
        self.seen.entry(r.agent).or_default().insert(r.session_id.clone(), (r.path.clone(), r.size, r.mtime));
    }

    fn prune(&mut self, refs: &[SessionRef]) {
        let alive: std::collections::HashSet<String> = refs.iter().map(Self::key).collect();
        for (agent, all) in &mut self.seen {
            all.retain(|id, _| alive.contains(&format!("{}:{id}", agent.as_str())));
        }
        let known: Vec<String> = self
            .conn
            .prepare("SELECT key FROM sources")
            .and_then(|mut s| s.query_map([], |r| r.get::<_, String>(0)).map(|it| it.filter_map(Result::ok).collect()))
            .unwrap_or_default();
        let stale: Vec<&String> = known.iter().filter(|k| !alive.contains(*k)).collect();
        if stale.is_empty() {
            return;
        }
        if let Ok(tx) = self.conn.transaction() {
            for k in stale {
                for id in Self::rows_of(&tx, k).unwrap_or_default() {
                    let _ = tx.prepare_cached("DELETE FROM docs WHERE rowid=?1").and_then(|mut s| s.execute(params![id]));
                }
                for table in ["places", "placed", "sources"] {
                    let _ = tx.execute(&format!("DELETE FROM {table} WHERE key=?1"), params![k]);
                }
            }
            let _ = tx.commit();
        }
    }

    /// Ranked matches, grouped by conversation.
    pub fn search(&self, text: &str, limit: usize, per_session: usize) -> Results {
        let query = fts_query(text);
        let mut out = Results { query: text.into(), ..Default::default() };
        if query.is_empty() {
            return out;
        }
        let rows: Vec<(String, i64, String, String, String, f64)> = match self.conn.prepare(
            r#"SELECT d.key, d.round_index, d.ts, d.kind,
                      snippet(docs, 4, char(2), char(3), '…', 14) AS snip,
                      bm25(docs) AS rank
               FROM docs d WHERE docs MATCH ?1 ORDER BY rank LIMIT ?2"#,
        ) {
            Ok(mut stmt) => match stmt.query_map(params![query, limit as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
            }) {
                Ok(it) => it.filter_map(Result::ok).collect(),
                Err(_) => {
                    out.error = "could not parse that query".into();
                    return out;
                }
            },
            Err(_) => {
                out.error = "could not parse that query".into();
                return out;
            }
        };
        let mut grouped: Vec<SessionHits> = Vec::new();
        for (key, round, ts, kind, snip, rank) in rows {
            let entry = match grouped.iter_mut().position(|g| format!("{}:{}", g.agent, g.id) == key) {
                Some(i) => &mut grouped[i],
                None => {
                    let meta: Option<(String, String, String, String, String, i64, String)> = self
                        .conn
                        .query_row(
                            "SELECT agent, session_id, title, project, updated, archived, path FROM sources WHERE key=?1",
                            params![key],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
                        )
                        .optional()
                        .unwrap_or(None);
                    let Some((agent, id, title, project, updated, archived, path)) = meta else { continue };
                    grouped.push(SessionHits {
                        agent,
                        title: if title.is_empty() { id.chars().take(8).collect() } else { title },
                        id,
                        project,
                        updated,
                        archived: archived != 0,
                        path,
                        rank,
                        ..Default::default()
                    });
                    grouped.last_mut().unwrap()
                }
            };
            entry.hits += 1;
            entry.rank = entry.rank.min(rank);
            if entry.matches.len() < per_session {
                entry.matches.push(Match { round, ts, kind, snippet: snip });
            }
        }
        grouped.sort_by(|a, b| a.rank.partial_cmp(&b.rank).unwrap_or(std::cmp::Ordering::Equal).then(b.hits.cmp(&a.hits)));
        out.truncated = grouped.iter().map(|g| g.hits).sum::<usize>() >= limit;
        out.total = grouped.iter().map(|g| g.hits).sum();
        out.sessions = grouped;
        out
    }

    pub fn counts(&self) -> (i64, i64) {
        let sources = self.conn.query_row("SELECT COUNT(*) FROM sources", [], |r| r.get(0)).unwrap_or(0);
        let docs = self.conn.query_row("SELECT COUNT(*) FROM docs", [], |r| r.get(0)).unwrap_or(0);
        (sources, docs)
    }
}

fn clip_chars(s: &str, n: usize) -> String {
    if s.len() <= n {
        return s.to_string();
    }
    s.chars().take(n).collect()
}

/// (round_index, ts, kind, body) for everything worth searching.
fn documents(session: &Session) -> Vec<(usize, String, String, String)> {
    let mut out = Vec::new();
    fn emit(rounds: &[Arc<Round>], prefix: &str, out: &mut Vec<(usize, String, String, String)>) {
        for rnd in rounds {
            if !rnd.prompt.is_empty() {
                out.push((rnd.index, rnd.ts.clone(), format!("{prefix}prompt"), clip_chars(&rnd.prompt, MAX_DOC_CHARS)));
            }
            for item in &rnd.items {
                match item {
                    Item::Text { ts, md, .. } if !md.trim().is_empty() => {
                        out.push((rnd.index, ts.clone(), format!("{prefix}reply"), clip_chars(md, MAX_DOC_CHARS)))
                    }
                    Item::Thinking { ts, md, .. } if !md.trim().is_empty() => {
                        out.push((rnd.index, ts.clone(), format!("{prefix}thinking"), clip_chars(md, MAX_DOC_CHARS)))
                    }
                    Item::Notice { ts, text, variant } if !text.trim().is_empty() => {
                        out.push((rnd.index, ts.clone(), format!("{prefix}notice"), clip_chars(&variant.said(text), 500)))
                    }
                    Item::Tool(call) => {
                        let body = tool_text(call);
                        if !body.trim().is_empty() {
                            out.push((rnd.index, call.ts.clone(), format!("{prefix}tool"), clip_chars(&body, MAX_DOC_CHARS)));
                        }
                        if !call.subagent.is_empty() {
                            emit(&call.subagent, "subagent:", out);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    emit(&session.rounds, "", &mut out);
    out
}

fn tool_text(call: &crate::model::ToolCall) -> String {
    let mut parts = vec![call.name.clone(), call.subject.clone()];
    for key in ["command", "pattern", "query", "url", "description", "prompt", "file_path"] {
        if let Some(v) = call.input.get(key).and_then(serde_json::Value::as_str) {
            if !v.trim().is_empty() {
                parts.push(v.to_string());
            }
        }
    }
    if !call.explanation.is_empty() {
        parts.push(call.explanation.clone());
    }
    for chunk in [&call.stdout, &call.stderr, &call.result_text] {
        if !chunk.trim().is_empty() {
            parts.push(clip_chars(chunk, MAX_DOC_CHARS));
            break;
        }
    }
    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Round;

    /// A session's rows as `docs` has them, in its order.
    fn held(ix: &SearchIndex, key: &str) -> Vec<(i64, String, String)> {
        let mut read = ix.conn.prepare("SELECT round_index, kind, body FROM docs WHERE key=?1 ORDER BY rowid").unwrap();
        let rows = read.query_map(params![key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        rows.map(Result::unwrap).collect()
    }

    #[test]
    fn a_session_indexed_as_it_grows_is_as_one_indexed_whole() {
        let dir = tempfile::tempdir().unwrap();
        let mut ix = SearchIndex::open_at(&dir.path().join("s.db")).unwrap();
        let said = |words: &[&str]| Session { rounds: words.iter().enumerate().map(|(i, w)| Round { index: i + 1, prompt: w.to_string(), ..Default::default() }.into()).collect(), ..Default::default() };
        let of = |id: &str| SessionRef { session_id: id.into(), ..Default::default() };
        let (a, b) = (of("a"), of("b"));
        let (ka, kb) = (SearchIndex::key(&a), SearchIndex::key(&b));
        let check = |ix: &SearchIndex, key: &str, words: &[&str]| {
            let want: Vec<_> = words.iter().enumerate().map(|(i, w)| (i as i64 + 1, "prompt".to_string(), w.to_string())).collect();
            assert_eq!(held(ix, key), want);
            let placed: i64 = ix.conn.query_row("SELECT COUNT(*) FROM places WHERE key=?1", params![key], |r| r.get(0)).unwrap();
            assert_eq!(placed as usize, words.len());
            for w in words {
                assert!(ix.search(w, 50, 4).sessions.iter().any(|s| format!("{}:{}", s.agent, s.id) == key), "{w} is not found in {key}");
            }
        };
        ix.index_ref(&a, Some(&said(&["one", "two"]))).unwrap();
        ix.index_ref(&b, Some(&said(&["uno", "dos"]))).unwrap();
        for words in [vec!["one", "two", "three"], vec!["one", "second", "three", "four"], vec!["one"], vec!["one", "again"]] {
            ix.index_ref(&a, Some(&said(&words))).unwrap();
            check(&ix, &ka, &words);
            check(&ix, &kb, &["uno", "dos"]);
        }
        assert!(ix.search("second", 50, 4).sessions.is_empty() && ix.search("four", 50, 4).sessions.is_empty());

        // An Emaki that knows of no `places` writes the session whole.
        ix.conn.execute("DELETE FROM docs WHERE key=?1", params![ka]).unwrap();
        for (i, w) in ["one", "older", "words"].iter().enumerate() {
            ix.conn.execute("INSERT INTO docs(key, round_index, ts, kind, body) VALUES (?1,?2,'','prompt',?3)", params![ka, i as i64 + 1, w]).unwrap();
        }
        ix.conn.execute("UPDATE sources SET indexed_at=indexed_at+1 WHERE key=?1", params![ka]).unwrap();
        ix.index_ref(&a, Some(&said(&["one", "older", "new"]))).unwrap();
        check(&ix, &ka, &["one", "older", "new"]);
        assert!(ix.search("words", 50, 4).sessions.is_empty());

        ix.prune(&[b.clone()]);
        assert!(held(&ix, &ka).is_empty());
        check(&ix, &kb, &["uno", "dos"]);
        ix.index_ref(&a, Some(&said(&["back"]))).unwrap();
        check(&ix, &ka, &["back"]);
    }

    /// What was found indexed is not asked of the database again, until
    /// another has written it.
    #[test]
    fn a_session_is_looked_for_again_once_another_wrote_the_index() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        std::fs::write(&path, "{\"type\":\"user\",\"uuid\":\"u\",\"timestamp\":\"2026-12-01T12:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"lantern\"}}\n").unwrap();
        let of = |id: &str| SessionRef { session_id: id.into(), path: path.clone(), size: std::fs::metadata(&path).unwrap().len(), mtime: 1., ..Default::default() };
        let db = dir.path().join("s.db");
        let (mut one, all) = (SearchIndex::open_at(&db).unwrap(), [of("a"), of("b")]);
        let sync = |ix: &mut SearchIndex, refs: &[SessionRef]| { let r = ix.sync(refs, false); (r.indexed, r.skipped) };
        let found = |ix: &SearchIndex| ix.search("lantern", 50, 4).sessions.len();
        assert_eq!((sync(&mut one, &all), sync(&mut one, &all), found(&one)), ((2, 0), (0, 2), 2));
        // Another lets one go, and it is indexed again here.
        let mut two = SearchIndex::open_at(&db).unwrap();
        assert_eq!((sync(&mut two, &all[..1]), found(&two)), ((0, 1), 1));
        assert_eq!((sync(&mut one, &all), found(&one)), ((1, 1), 2));
        // One gone from the list goes, and one that moved is read again.
        assert_eq!((sync(&mut one, &all[..1]), found(&one)), ((0, 1), 1));
        std::fs::copy(&path, dir.path().join("b.jsonl")).unwrap();
        let moved = SessionRef { path: dir.path().join("b.jsonl"), ..of("a") };
        assert_eq!((sync(&mut one, &[moved.clone()]), sync(&mut one, &[moved])), ((1, 0), (0, 1)));
    }
}
