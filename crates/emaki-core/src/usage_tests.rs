use super::*;
use serde_json::json;
use std::io::Write;

struct Dir(tempfile::TempDir);

impl Dir {
    fn new() -> Self {
        Dir(tempfile::tempdir().unwrap())
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn write(&self, name: &str, rows: &[Value]) -> PathBuf {
        let p = self.at(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
        p
    }

    fn append(&self, name: &str, text: &str) {
        std::fs::OpenOptions::new().append(true).open(self.at(name)).unwrap().write_all(text.as_bytes()).unwrap();
    }

    fn index(&self) -> Usage {
        Usage::open_at(&self.at("search.db")).unwrap()
    }
}

fn of(agent: AgentId, id: &str, path: &Path, started: &str) -> SessionRef {
    let st = std::fs::metadata(path).unwrap();
    SessionRef { agent, session_id: id.into(), path: path.into(), size: st.len(), mtime: crate::transcript::mtime_secs(&st), started: started.into(), cwd: "/w/app".into(), ..Default::default() }
}

fn claude(id: &str, path: &Path) -> SessionRef {
    of(AgentId::ClaudeCode, id, path, id)
}

/// A row of a reply: input 10, output `out`, 1,000 read, 100 written for
/// minutes and 300 for hours.
fn reply(id: &str, out: u64, day: u32) -> Value {
    json!({"type": "assistant", "timestamp": format!("2026-12-{day:02}T12:00:00.000Z"), "requestId": format!("req-{id}"), "message": {"id": id, "role": "assistant", "model": "claude-opus-5-6", "content": [],
        "usage": {"input_tokens": 10, "output_tokens": out, "cache_read_input_tokens": 1000, "cache_creation_input_tokens": 400, "cache_creation": {"ephemeral_5m_input_tokens": 100, "ephemeral_1h_input_tokens": 300}, "speed": "standard"}}})
}

fn sum(ix: &Usage, key: &str) -> Tokens {
    Sum::of(ix.book().get(key).map(|l| l.as_slice()).unwrap_or_default()).tokens
}

const A: &str = "claude-code:a";

#[test]
fn a_reply_written_as_several_rows_counts_once_with_its_last_numbers() {
    let d = Dir::new();
    let p = d.write("a.jsonl", &[reply("m1", 5, 1), reply("m1", 5, 1), reply("m1", 90, 1), reply("m2", 7, 2), json!({"type": "user", "message": {"content": "\"usage\" \"assistant\""}})]);
    let mut ix = d.index();
    assert!(ix.sync(&[claude("a", &p)]));
    assert_eq!(sum(&ix, A), Tokens { input: 20, output: 97, read: 2000, write: 200, write_long: 600 });
    assert_eq!(sum(&ix, A).total(), 20 + 97 + 800);
    assert_eq!(ix.book()[A].len(), 2, "a line a day");
    assert!(!ix.sync(&[claude("a", &p)]), "nothing new");
}

#[test]
fn only_the_new_end_of_a_file_is_read() {
    let d = Dir::new();
    let p = d.write("a.jsonl", &[reply("m0", 3, 1), json!({"type": "user", "message": {"content": "x".repeat(5000)}}), reply("m1", 5, 1)]);
    let mut ix = d.index();
    ix.sync(&[claude("a", &p)]);
    // The same reply goes on past the first read, a row is half written,
    // and what was read before is made unreadable: it is not looked at.
    let half = reply("m2", 7, 1).to_string();
    d.append("a.jsonl", &format!("{}\n{}", reply("m1", 25, 1), &half[..40]));
    let mut bytes = std::fs::read(&p).unwrap();
    bytes[..1].fill(b'x');
    std::fs::write(&p, bytes).unwrap();
    assert!(ix.sync(&[claude("a", &p)]));
    assert_eq!(sum(&ix, A).output, 28);
    d.append("a.jsonl", &format!("{}\n", &half[40..]));
    // Another launch takes it up from there.
    ix.save();
    let mut ix = d.index();
    assert_eq!(sum(&ix, A).output, 28);
    assert!(ix.sync(&[claude("a", &p)]));
    assert_eq!(sum(&ix, A), Tokens { input: 30, output: 35, read: 3000, write: 300, write_long: 900 });
}

#[test]
fn a_file_written_anew_is_counted_anew() {
    let d = Dir::new();
    let p = d.write("a.jsonl", &[reply("m1", 5, 1), reply("m2", 6, 1)]);
    let mut ix = d.index();
    ix.sync(&[claude("a", &p)]);
    d.write("a.jsonl", &[reply("m2", 6, 1), reply("m3", 1, 1), reply("m4", 1, 1), reply("m5", 1, 1)]);
    ix.sync(&[claude("a", &p)]);
    assert_eq!(sum(&ix, A).output, 9);
}

#[test]
fn a_copy_of_a_reply_is_the_sessions_it_was_made_in() {
    let d = Dir::new();
    let a = d.write("a.jsonl", &[reply("m1", 5, 1), reply("m2", 6, 1)]);
    let b = d.write("b.jsonl", &[reply("m1", 5, 1), reply("m2", 6, 1), reply("m3", 100, 2)]);
    let (a, b) = (claude("a", &a), claude("b", &b));
    let mut ix = d.index();
    // The fork is listed first, being the newer.
    ix.sync(&[b.clone(), a.clone()]);
    assert_eq!((sum(&ix, A).output, sum(&ix, "claude-code:b").output), (11, 100));
    // With the first gone, what the fork holds of it is the fork's.
    ix.sync(&[b.clone()]);
    assert_eq!((sum(&ix, A).output, sum(&ix, "claude-code:b").output), (0, 111));
    // Gone on in the other, the two are one.
    let went = SessionRef { continued_in: "b".into(), ..a };
    ix.sync(&[b, went]);
    assert_eq!((sum(&ix, A).output, sum(&ix, "claude-code:b").output), (0, 111));
}

#[test]
fn a_subagents_file_is_its_sessions() {
    let d = Dir::new();
    let p = d.write("a.jsonl", &[reply("m1", 5, 1)]);
    d.write("a/subagents/agent-x.jsonl", &[reply("s1", 50, 1), reply("m1", 5, 1)]);
    d.write("a/subagents/deep/agent-y.jsonl", &[reply("s2", 500, 1)]);
    d.write("a/tool-results/z.jsonl", &[reply("s3", 5000, 1)]);
    let mut ix = d.index();
    ix.sync(&[claude("a", &p)]);
    assert_eq!(sum(&ix, A).output, 555);
    // Moved with its session, it is not read again.
    std::fs::create_dir_all(d.at("kept")).unwrap();
    std::fs::rename(&p, d.at("kept/a.jsonl")).unwrap();
    std::fs::rename(d.at("a"), d.at("kept/a")).unwrap();
    assert!(!ix.sync(&[claude("a", &d.at("kept/a.jsonl"))]));
    assert_eq!(sum(&ix, A).output, 555);
}

#[test]
fn a_reply_made_in_several_passes_is_each_of_them() {
    let d = Dir::new();
    let mut row = reply("m1", 5, 1);
    let pass = |model: Option<&str>, out: u64| json!({"input_tokens": 1, "output_tokens": out, "model": model});
    row["message"]["usage"]["iterations"] = json!([pass(Some("claude-fable-5-2"), 40), pass(None, 5)]);
    let mut own = reply("m2", 9, 1);
    own["message"]["model"] = json!("<synthetic>");
    let p = d.write("a.jsonl", &[row.clone(), row, own]);
    let mut ix = d.index();
    ix.sync(&[claude("a", &p)]);
    let models: Vec<(String, u64)> = by_model(ix.book()[A].iter()).into_iter().map(|(m, s)| (m, s.tokens.output)).collect();
    assert_eq!(models, vec![("claude-fable-5-2".to_string(), 40), ("claude-opus-5-6".to_string(), 5)]);
}

fn meta(id: &str, more: Value) -> Value {
    let mut payload = json!({"id": id, "cwd": "/w/app"});
    payload.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    json!({"timestamp": "2026-12-01T12:00:00Z", "type": "session_meta", "payload": payload})
}

fn turn(model: &str) -> Value {
    json!({"timestamp": "2026-12-01T12:00:00Z", "type": "turn_context", "payload": {"model": model}})
}

/// Codex's totals so far and its last request, each input (what was cached
/// in it), cached and output.
fn count(total: [u64; 3], last: [u64; 3]) -> Value {
    let u = |v: [u64; 3]| json!({"input_tokens": v[0], "cached_input_tokens": v[1], "cache_write_input_tokens": 0, "output_tokens": v[2], "total_tokens": v[0] + v[2]});
    json!({"timestamp": "2026-12-01T12:00:00Z", "type": "event_msg", "payload": {"type": "token_count", "info": {"total_token_usage": u(total), "last_token_usage": u(last)}}})
}

#[test]
fn codexs_running_totals_are_not_added_up() {
    let d = Dir::new();
    let name = "sessions/2026/12/01/rollout-1-t1.jsonl";
    let none = json!({"timestamp": "2026-12-01T12:00:00Z", "type": "event_msg", "payload": {"type": "token_count", "info": null}});
    let p = d.write(name, &[meta("t1", json!({})), turn("gpt-6.2-sol"), none, count([100, 60, 10], [100, 60, 10]), count([300, 200, 30], [200, 140, 20]), count([300, 200, 30], [200, 140, 20])]);
    let codex = |p: &Path| of(AgentId::Codex, "t1", p, "1");
    let mut ix = d.index();
    ix.sync(&[codex(&p)]);
    assert_eq!(sum(&ix, "codex:t1"), Tokens { input: 100, output: 30, read: 200, ..Default::default() });
    // On another model, then begun again from nothing.
    d.append(name, &[turn("gpt-6-luna"), count([400, 200, 40], [100, 0, 10]), count([50, 0, 5], [50, 0, 5])].iter().map(|r| format!("{r}\n")).collect::<String>());
    let mut ix = d.index();
    ix.sync(&[codex(&p)]);
    let models = by_model(ix.book()["codex:t1"].iter());
    assert_eq!(models.iter().map(|(m, s)| (m.as_str(), s.tokens.input, s.tokens.output)).collect::<Vec<_>>(), vec![("gpt-6-luna", 150, 15), ("gpt-6.2-sol", 100, 30)]);
}

#[test]
fn codexs_subagents_and_forks_count_what_they_did() {
    let d = Dir::new();
    let dir = "sessions/2026/12/01";
    let first = [turn("gpt-6.2-sol"), count([100, 0, 10], [100, 0, 10])];
    let p = d.write(&format!("{dir}/rollout-1-t1.jsonl"), &[&[meta("t1", json!({}))], &first[..]].concat());
    d.write(&format!("{dir}/rollout-2-sub.jsonl"), &[meta("sub", json!({"parent_thread_id": "t1"})), turn("gpt-6-luna"), count([7, 0, 1], [7, 0, 1])]);
    // A fork begins with its parent's rows, or only with its totals.
    let f = d.write(&format!("{dir}/rollout-3-f.jsonl"), &[&[meta("f", json!({"forked_from_id": "t1"}))], &first[..], &[count([130, 0, 13], [30, 0, 3])]].concat());
    let g = d.write(&format!("{dir}/rollout-4-g.jsonl"), &[meta("g", json!({"forked_from_id": "f"})), turn("gpt-6.2-sol"), count([135, 0, 14], [5, 0, 1])]);
    let mut ix = d.index();
    ix.sync(&[of(AgentId::Codex, "g", &g, "4"), of(AgentId::Codex, "f", &f, "3"), of(AgentId::Codex, "t1", &p, "1")]);
    let input = |k: &str| sum(&ix, k).input;
    assert_eq!((input("codex:t1"), input("codex:sub"), input("codex:f"), input("codex:g")), (107, 0, 30, 5));
}

#[test]
fn what_an_agent_does_not_count_is_not_there() {
    let d = Dir::new();
    let p = d.write("a.jsonl", &[json!({"type": "user", "message": {"content": "hello"}}), json!({"type": "assistant", "timestamp": "2026-12-01T12:00:00Z", "message": {"id": "m", "model": "claude-opus-5-6", "content": []}})]);
    let mut ix = d.index();
    ix.sync(&[claude("a", &p)]);
    assert!(!ix.book().contains_key(A));
    assert_eq!(report(ix.book(), [(A, "/w/app")], None, None), Report::default());
}

#[test]
fn pi_and_the_antigravity_cli_are_read_too() {
    let d = Dir::new();
    let pi = d.write("pi.jsonl", &[json!({"type": "message", "id": "7ea23068", "timestamp": "2026-12-13T02:19:36.488Z", "message": {"role": "assistant", "provider": "openai", "model": "gpt-6.2-sol", "usage": {"input": 5, "output": 6, "cacheRead": 7, "cacheWrite": 8}}})]);
    let row = |n: u64, created: &str| json!({"step_index": n, "type": "PLANNER_RESPONSE", "created_at": created, "model": "gemini-4-neon-high", "input_tokens": 100, "cache_read_tokens": 10, "output_tokens": 20});
    let agy = d.write("agy/transcript_full.jsonl", &[row(1, "2026-12-23T10:26:43Z"), row(2, "2026-12-23T10:27:43Z")]);
    let mut ix = d.index();
    let pi_id = AgentId::parse("pi").unwrap();
    ix.sync(&[of(pi_id, "p", &pi, "1"), of(AgentId::Antigravity, "g", &agy, "2")]);
    assert_eq!(sum(&ix, "pi:p"), Tokens { input: 5, output: 6, read: 7, write: 8, write_long: 0 });
    assert_eq!(sum(&ix, "antigravity:g"), Tokens { input: 200, output: 40, read: 20, ..Default::default() });
    assert!(ix.book().values().all(|l| Sum::of(l.iter()).unpriced == 0), "both have a price");
}

#[test]
fn two_emakis_on_one_index_count_once() {
    let d = Dir::new();
    let p = d.write("a.jsonl", &[reply("m1", 5, 1)]);
    let (mut one, mut two) = (d.index(), d.index());
    one.sync(&[claude("a", &p)]);
    two.sync(&[claude("a", &p)]);
    d.append("a.jsonl", &format!("{}\n", reply("m2", 6, 1)));
    two.sync(&[claude("a", &p)]);
    assert!(one.sync(&[claude("a", &p)]), "what the other found is news to this one");
    assert_eq!((sum(&one, A).output, sum(&two, A).output), (11, 11));
}

#[test]
fn what_a_session_at_work_says_is_counted_at_once_and_written_later() {
    let d = Dir::new();
    let p = d.write("a.jsonl", &[reply("m1", 5, 1)]);
    let mut ix = d.index();
    ix.sync(&[claude("a", &p)]);
    let written = ix.revision().unwrap();
    for n in 2..6 {
        d.append("a.jsonl", &format!("{}\n", reply(&format!("m{n}"), 10, 1)));
        assert!(ix.sync(&[claude("a", &p)]));
    }
    // A fork of it begins with rows not written down yet.
    let b = d.write("b.jsonl", &[reply("m1", 5, 1), reply("m5", 10, 1), reply("n1", 100, 1)]);
    assert_eq!((sum(&ix, A).output, ix.revision().unwrap(), ix.settle()), (45, written, true));
    ix.sync(&[claude("a", &p), claude("b", &b)]);
    assert_eq!((sum(&ix, A).output, sum(&ix, "claude-code:b").output), (45, 100));
    let kept = d.index();
    assert_eq!(kept.book(), ix.book());
    assert!(!ix.settle(), "nothing waits");
    // One that never wrote what it had read is made up for by the next.
    d.append("a.jsonl", &format!("{}\n", reply("m6", 10, 1)));
    ix.sync(&[claude("a", &p), claude("b", &b)]);
    let mut next = d.index();
    assert_eq!(sum(&next, A).output, 45);
    next.sync(&[claude("a", &p), claude("b", &b)]);
    assert_eq!(sum(&next, A).output, 55);
}

#[test]
fn two_that_read_the_same_rows_write_them_once() {
    let d = Dir::new();
    let p = d.write("a.jsonl", &[reply("m1", 5, 1)]);
    let (mut one, mut two) = (d.index(), d.index());
    one.sync(&[claude("a", &p)]);
    two.sync(&[claude("a", &p)]);
    d.append("a.jsonl", &format!("{}\n{}\n", reply("m2", 6, 1), reply("m3", 1, 1)));
    one.sync(&[claude("a", &p)]);
    d.append("a.jsonl", &format!("{}\n{}\n", reply("m3", 4, 1), reply("m4", 7, 2)));
    two.sync(&[claude("a", &p)]);
    assert_eq!((sum(&one, A).output, sum(&two, A).output), (12, 22));
    one.save();
    two.save();
    assert_eq!(sum(&two, A).output, 22);
    two.save();
    one.sync(&[claude("a", &p)]);
    one.save();
    assert_eq!((sum(&one, A).output, sum(&d.index(), A).output), (22, 22));
}

#[test]
fn a_file_that_becomes_anothers_is_counted_for_it() {
    let d = Dir::new();
    let dir = "sessions/2026/12/01";
    let rows = |id: &str, more: Value, n: u64| [meta(id, more), turn("gpt-6.2-sol"), count([n, 0, 1], [n, 0, 1])];
    let child = d.write(&format!("{dir}/rollout-2-sub.jsonl"), &rows("sub", json!({"parent_thread_id": "t1"}), 7));
    let sub = of(AgentId::Codex, "sub", &child, "2");
    let mut ix = d.index();
    ix.sync(&[sub.clone()]);
    assert_eq!(sum(&ix, "codex:sub").input, 7);
    // The one that started it is listed later, in the same folder.
    let p = d.write(&format!("{dir}/rollout-1-t1.jsonl"), &rows("t1", json!({}), 100));
    let parent = of(AgentId::Codex, "t1", &p, "1");
    ix.sync(&[sub.clone(), parent.clone()]);
    assert_eq!((sum(&ix, "codex:sub").input, sum(&ix, "codex:t1").input), (0, 107));
    // Another it starts is found as its own file grows.
    d.write(&format!("{dir}/rollout-3-two.jsonl"), &rows("two", json!({"parent_thread_id": "t1"}), 30));
    d.append(&format!("{dir}/rollout-1-t1.jsonl"), &format!("{}\n", count([150, 0, 2], [50, 0, 1])));
    ix.sync(&[sub, of(AgentId::Codex, "t1", &p, "1")]);
    assert_eq!(sum(&ix, "codex:t1").input, 187);
    ix.save();
    assert_eq!(d.index().book(), ix.book());
}

#[test]
fn tables_of_another_shape_are_made_again() {
    let d = Dir::new();
    let p = d.write("a.jsonl", &[reply("m1", 5, 1)]);
    let old = Connection::open(d.at("search.db")).unwrap();
    old.execute_batch("CREATE TABLE tok_files (id INTEGER PRIMARY KEY, key TEXT UNIQUE, owner TEXT, at INTEGER, mark BLOB, state TEXT); CREATE TABLE tok_rev (one INTEGER PRIMARY KEY, n INTEGER); INSERT INTO tok_rev VALUES (1, 4); CREATE TABLE docs (x); INSERT INTO docs VALUES (1);").unwrap();
    let mut ix = d.index();
    ix.sync(&[claude("a", &p)]);
    assert_eq!(sum(&d.index(), A).output, 5);
    assert_eq!(old.query_row("SELECT COUNT(*) FROM docs", [], |r| r.get::<_, i64>(0)).unwrap(), 1, "the search's own are left");
}

fn line(model: &str, day: i32, flags: u8, tokens: Tokens) -> Line {
    Line { day, model: model.into(), flags, tokens }
}

fn near(a: Option<f64>, b: f64) {
    assert!(a.is_some_and(|a| (a - b).abs() < 1e-9), "{a:?} is not {b}");
}

#[test]
fn each_kind_of_token_has_its_own_price() {
    let m = 1_000_000;
    let all = Tokens { input: m, output: m, read: m, write: m, write_long: m };
    let day = today();
    near(cost(&line("claude-opus-5-6", day, 0, all)), 4. + 20. + 0.2 + 5. + 8.);
    near(cost(&line("claude-opus-5-6", day, FAST | US, all)), 37.2 * 2. * 1.1);
    // A longer prompt, at a model that charges more for one and at one that does not.
    let read = |n: u64| Tokens { read: n, ..Default::default() };
    near(cost(&line("claude-haiku-5-5", day, length_flag(100_000), read(m))), 0.01);
    near(cost(&line("claude-haiku-5-5", day, length_flag(100_001), read(m))), 0.05);
    near(cost(&line("claude-opus-5-6", day, length_flag(900_000), read(m))), 0.2);
    near(cost(&line("gpt-6.2-sol", day, length_flag(272_000), read(m))), 0.1);
    near(cost(&line("gpt-6.2-sol", day, length_flag(272_001), read(m))), 0.2);
    // The same model under a provider's name, with a date, an effort.
    near(cost(&line("openai/gpt-6.2-sol", day, 0, read(m))), 0.1);
    near(cost(&line(&plain_model("claude-haiku-4-5-20251001"), day, 0, read(m))), 0.1);
    near(cost(&line("gemini-4-hydrogen-tiered-high", day, 0, read(m))), 0.075);
    // A price that changes on a day.
    let on = |y, mo, d| NaiveDate::from_ymd_opt(y, mo, d).unwrap().num_days_from_ce();
    near(cost(&line("gemini-3.8-flash", on(2026, 12, 31), 0, read(m))), 0.075);
    near(cost(&line("gemini-3.8-flash", on(2027, 1, 1), 0, read(m))), 0.15);
}

#[test]
fn a_model_with_no_price_is_left_out_and_said() {
    let t = Tokens { input: 1_000_000, read: 5, ..Default::default() };
    assert_eq!(cost(&line("house-model-1", 1, 0, t)), None);
    assert_eq!(cost(&line("gpt-6.2-sol-of-ours", 1, 0, t)), None);
    let some = Sum::of(&[line("house-model-1", 1, 0, t), line("claude-opus-5-6", 1, 0, t)]);
    assert_eq!(some.unpriced, 1_000_005);
    assert!((some.dollars - 4.000001).abs() < 1e-9 && some.priced());
    assert!(!Sum::of(&[line("house-model-1", 1, 0, t)]).priced());
}

#[test]
fn every_price_can_be_used() {
    assert!(PRICES.models.len() > 40);
    for (name, p) in &PRICES.models {
        assert!(p.rate.input > 0. && p.rate.output > p.rate.input && p.rate.read < p.rate.input, "{name}");
        assert!(p.over.as_ref().is_none_or(|o| LENGTHS.contains(&o.prompt) && o.rate.input > p.rate.input), "{name}");
        assert_eq!(plain_model(name), *name);
    }
}

#[test]
fn a_parents_sum_is_all_that_is_under_it() {
    let t = |n: u64| Tokens { output: n, ..Default::default() };
    let day = today();
    let of = |n: u64, day: i32| Arc::new(vec![line("claude-opus-5-6", day, 0, t(n))]);
    let book: Book = [("s1", of(1, day)), ("s2", of(10, day)), ("s3", of(100, day - 1)), ("s4", of(1000, day - 40)), ("s5", of(10000, day))].into_iter().map(|(k, l)| (k.to_string(), l)).collect();
    // `studio-old` only begins as `studio` does.
    let all = [("s1", "/w/studio"), ("s2", "/w/studio/app"), ("s3", "/w/studio/app/deep"), ("s4", "/w/studio/a/b/c"), ("s5", "/w/studio-old"), ("s1", "/w/studio"), ("none", "/w/studio")];
    let r = report(&book, all, Some("/w/studio"), None);
    assert_eq!((r.sum.tokens.output, r.sessions), (1111, 4));
    let rows = |r: &Report| r.folders.iter().map(|f| (f.folder.clone(), f.own, f.sessions, f.sum.tokens.output)).collect::<Vec<_>>();
    assert_eq!(rows(&r), vec![("/w/studio/a/b/c".into(), false, 1, 1000), ("/w/studio/app".into(), false, 2, 110), ("/w/studio".into(), true, 1, 1)]);
    assert_eq!(r.days.iter().map(|(d, s)| (*d, s.tokens.output)).collect::<Vec<_>>(), vec![(day - 40, 1000), (day - 1, 100), (day, 11)]);
    assert_eq!(r.heavy[0].0, "s4");
    // A month of it, a folder with none under it, and everything.
    assert_eq!(report(&book, all, Some("/w/studio"), Some(day - 29)).sum.tokens.output, 111);
    let deep = report(&book, all, Some("/w/studio/app/deep"), None);
    assert_eq!((deep.sum.tokens.output, deep.folders.len()), (100, 0));
    let whole = report(&book, all, None, None);
    assert_eq!(rows(&whole), vec![("/w/studio-old".into(), false, 1, 10000), ("/w/studio".into(), false, 4, 1111)]);
}

#[test]
fn the_home_does_not_take_every_project_in() {
    let Some(home) = dirs::home_dir() else { return };
    let home = home.to_string_lossy().into_owned();
    let (docs, app) = (format!("{home}/Documents"), format!("{home}/Documents/app"));
    let of = |n: u64| Arc::new(vec![line("claude-opus-5-6", 1, 0, Tokens { output: n, ..Default::default() })]);
    let book: Book = [("a".to_string(), of(1)), ("b".to_string(), of(10)), ("c".to_string(), of(100))].into();
    let all = [("a", home.as_str()), ("b", docs.as_str()), ("c", app.as_str())];
    let rows: Vec<_> = report(&book, all, None, None).folders.into_iter().map(|f| (f.folder, f.own, f.sum.tokens.output)).collect();
    assert_eq!(rows, vec![(app.clone(), false, 100), (docs.clone(), true, 10), (home.clone(), true, 1)]);
    assert_eq!(report(&book, all, Some(&home), None).sum.tokens.output, 111);
    assert!(is_shelf("/") && is_shelf(&docs) && !is_shelf(&format!("{docs}/x")));
}
