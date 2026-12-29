//! The processes and what is asked of them, with a program that speaks the agents' wires and calls no model (`examples/fake_agent.rs`, which `cargo test` builds).

use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::{Duration, Instant};

use copilot::{Agent, Ask, Choice, Copilot, Failure, House, Place, Pool, Stop, A_MINUTE};
use serde_json::Value;

struct Bench {
    folder: PathBuf,
    pool: Arc<Pool>,
}

impl Bench {
    fn new(name: &str, vars: &[(&str, &str)]) -> Bench {
        Bench::resting(name, vars, Duration::from_secs(60))
    }

    fn resting(name: &str, vars: &[(&str, &str)], rest: Duration) -> Bench {
        let folder = std::env::temp_dir().join(format!("copilot-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("empty")).unwrap();
        // Under the same build as this test, among its examples.
        let here = std::env::current_exe().unwrap();
        let fake = here.ancestors().map(|d| d.join("examples").join(format!("fake_agent{}", std::env::consts::EXE_SUFFIX))).find(|p| p.is_file()).expect("cargo test builds the example");
        let mut env: Vec<(String, String)> = std::env::vars().filter(|(k, _)| !k.starts_with("CLAUDE")).collect();
        env.push(("FAKE_LOG".into(), folder.join("log").to_string_lossy().into()));
        env.extend(vars.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let house = House { name: "test", version: "0", program: Box::new(move |_| Some(fake.clone())), env: Box::new(move || env.clone()), folder: folder.join("empty") };
        Bench { pool: Pool::resting(house, rest), folder }
    }

    fn log(&self) -> Vec<Value> {
        std::fs::read_to_string(self.folder.join("log")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    /// How many programs were started.
    fn started(&self) -> usize {
        self.log().iter().filter(|v| v.get("args").is_some()).count()
    }

    /// The questions sent, `/clear` left out.
    fn asked(&self) -> usize {
        self.log().iter().filter(|v| v["said"]["method"] == "turn/start" || v["said"]["method"] == "session/prompt" || v["said"]["message"]["content"].as_str().is_some_and(|c| c != "/clear")).count()
    }

    fn ask(&self, agent: Agent, words: &str) -> Result<copilot::Answer, Failure> {
        self.pool.ask(&ask(agent, words), &Stop::default(), Duration::from_secs(10), &mut |_| true)
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // One still putting its last question behind it writes in the folder.
        let end = Instant::now() + Duration::from_secs(5);
        while self.pool.count() > 0 && Instant::now() < end {
            self.pool.let_go();
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn ask(agent: Agent, words: &str) -> Ask {
    Ask { agent, model: None, system: "s".into(), words: words.into(), think: false }
}

fn place(before: &str) -> Place {
    Place { name: "a.rs".into(), lang: "rust".into(), before: before.into(), after: String::new() }
}

/// What comes next there, waited for, and how long it took.
fn next(c: &Copilot, before: &str) -> Option<String> {
    let (to, said) = channel();
    c.next(place(before), move |found| to.send(found).unwrap());
    said.recv_timeout(Duration::from_secs(10)).unwrap()
}

fn until(what: &str, is: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !is() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn one_process_answers_question_after_question_with_nothing_of_the_last() {
    for agent in Agent::ALL {
        let b = Bench::new(&format!("one-{}", agent.key()), &[("FAKE_SAYS", "yes")]);
        let costs: Vec<u64> = (0..4).map(|_| b.ask(agent, "0123456789").unwrap()).map(|a| (assert_eq!(a.words, "yes"), a.used.input).1).collect();
        assert_eq!(costs, [10, 10, 10, 10], "{agent:?}: a question costs its own words");
        assert_eq!(b.started(), 1);
        let log = b.log();
        assert!(log[0]["cwd"].as_str().unwrap().ends_with("empty"));
        assert_eq!(log[0]["claude"], serde_json::json!([]));
    }
}

#[test]
fn one_that_cannot_forget_is_not_asked_twice() {
    let b = Bench::new("keeps", &[("FAKE_SAYS", "yes"), ("FAKE_KEEPS", "1")]);
    for _ in 0..3 {
        assert_eq!(b.ask(Agent::Claude, "0123456789").unwrap().used.input, 10);
    }
    assert_eq!(b.started(), 3);
    // Codex's says so before it is sent anything of the file.
    assert_eq!(b.ask(Agent::Codex, "0123456789"), Err(Failure::Old));
    assert_eq!(b.asked(), 3);
}

#[test]
fn questions_asked_at_once_have_a_process_each_and_one_is_kept() {
    let b = Bench::new("at-once", &[("FAKE_SAYS", "yes"), ("FAKE_DELAY", "300")]);
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| b.ask(Agent::Claude, "x").unwrap());
        }
    });
    assert_eq!(b.started(), 3);
    until("the spare ones go", || b.pool.count() == 1);
    b.ask(Agent::Claude, "x").unwrap();
    assert_eq!(b.started(), 3);
}

#[test]
fn a_question_stopped_ends_at_once_and_its_process_answers_the_next() {
    for agent in Agent::ALL {
        let b = Bench::new(&format!("stop-{}", agent.key()), &[("FAKE_SAYS", "yes"), ("FAKE_DELAY", "1500")]);
        let stop = Stop::default();
        let hand = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            hand.now();
        });
        let at = Instant::now();
        assert_eq!(b.pool.ask(&ask(agent, "one"), &stop, Duration::from_secs(10), &mut |_| true), Err(Failure::Stopped));
        // Before the answer could have come, with room for a busy machine.
        assert!(at.elapsed() < Duration::from_millis(1200), "{:?}", at.elapsed());
        assert_eq!(b.ask(agent, "0123456789").unwrap().used.input, 10);
        assert_eq!(b.started(), 1);
    }
}

#[test]
fn a_process_that_ends_is_started_again() {
    // Each of them ends at its second question, which a new one then answers.
    let b = Bench::new("dies", &[("FAKE_SAYS", "yes"), ("FAKE_DIES", "2")]);
    for _ in 0..3 {
        assert_eq!(b.ask(Agent::Claude, "x").unwrap().words, "yes");
    }
    assert_eq!(b.started(), 3);
    let b = Bench::new("dies-at-once", &[("FAKE_DIES", "1")]);
    assert_eq!(b.ask(Agent::Claude, "x"), Err(Failure::Ended));
    assert_eq!((b.started(), b.pool.count()), (2, 0));
}

#[test]
fn a_process_is_let_go_after_its_rest() {
    let b = Bench::resting("rests", &[("FAKE_SAYS", "yes")], Duration::from_millis(400));
    b.ask(Agent::Claude, "x").unwrap();
    assert_eq!(b.pool.count(), 1);
    until("it is let go", || b.pool.count() == 0);
    b.ask(Agent::Claude, "x").unwrap();
    assert_eq!(b.started(), 2);
}

#[test]
fn nobody_signed_in_is_known_before_anything_is_sent() {
    let b = Bench::new("out", &[("FAKE_OUT", "1")]);
    for agent in Agent::ALL {
        assert_eq!(b.ask(agent, "x"), Err(Failure::SignedOut));
        assert!(!b.pool.offer(agent, true).unwrap().signed_in);
    }
    assert_eq!(b.asked(), 0);
}

#[test]
fn an_agent_says_which_models_it_has() {
    let b = Bench::new("offer", &[]);
    let claude = b.pool.offer(Agent::Claude, true).unwrap();
    assert!(claude.signed_in);
    assert_eq!(claude.models.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), ["Opus", "Sonnet", "Haiku"]);
    assert_eq!(b.pool.offer(Agent::Codex, true).unwrap().models.len(), 2);
    assert_eq!(b.asked(), 0);
    let antigravity = b.pool.offer(Agent::Antigravity, true).unwrap();
    assert_eq!(antigravity.models.iter().map(|m| (m.key.as_str(), m.label.as_str())).collect::<Vec<_>>(), [("gemini-big", "Gemini Big"), ("gemini-flash", "Gemini Flash")]);
    b.pool.offer(Agent::Codex, false).unwrap();
    assert_eq!(b.started(), 3, "what was said is kept");
    assert_eq!(b.asked(), 0);
}

#[test]
fn an_agent_not_told_its_model_is_asked_of_its_fast_one() {
    let b = Bench::new("fast", &[("FAKE_SAYS", "yes")]);
    b.ask(Agent::Codex, "x").unwrap();
    assert!(b.log().iter().any(|v| v["said"]["method"] == "thread/start" && v["said"]["params"]["model"] == "gpt-small"));
    b.ask(Agent::Claude, "x").unwrap();
    assert!(b.log().iter().any(|v| v["args"].as_array().is_some_and(|a| a.iter().any(|w| w == copilot::FAST_CLAUDE))));
    // Its fast one, thinking the least it can.
    b.ask(Agent::Antigravity, "x").unwrap();
    let set = |what: &str| b.log().iter().find(|v| v["said"]["params"]["configId"] == what).map(|v| v["said"]["params"]["value"].clone()).unwrap_or_default();
    assert_eq!((set("model"), set("thought_level")), ("gemini-flash".into(), "low".into()));
}

/// Antigravity writes down every conversation it has where it can.
#[test]
fn antigravity_keeps_nothing_it_was_asked() {
    let b = Bench::new("leaves", &[("FAKE_SAYS", "yes")]);
    for _ in 0..2 {
        b.ask(Agent::Antigravity, "a word of the person's").unwrap();
    }
    fn files(at: &std::path::Path, all: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(at).into_iter().flatten().flatten() {
            if e.path().is_dir() { files(&e.path(), all) } else { all.push(e.path()) }
        }
    }
    let mut all = Vec::new();
    files(&b.folder, &mut all);
    let with: Vec<&PathBuf> = all.iter().filter(|p| !p.ends_with("log") || p.parent() != Some(b.folder.as_path())).filter(|p| std::fs::read(p).is_ok_and(|w| String::from_utf8_lossy(&w).contains("a word of"))).collect();
    assert!(with.is_empty(), "{with:?}");
    // And its home is the product's, told on its command line.
    let args = b.log()[0]["args"].clone();
    assert_eq!((args[0].as_str(), args[1].as_str()), (Some("acp"), Some("--gemini-dir")));
    assert!(args[2].as_str().unwrap().starts_with(b.folder.to_str().unwrap()));
}

#[test]
fn what_comes_next_is_asked_once_and_known_after() {
    let b = Bench::new("next", &[("FAKE_SAYS", "<insert>a + b;</insert>")]);
    let c = Copilot::new(b.pool.clone());
    assert_eq!(next(&c, "let x = "), None, "off, nothing is asked");
    assert_eq!(b.started(), 0);
    c.set(Some(Choice { agent: Agent::Claude, model: None }));
    assert_eq!(next(&c, "let x = ").as_deref(), Some("a + b;"));
    assert_eq!(next(&c, "let x = ").as_deref(), Some("a + b;"));
    assert_eq!(next(&c, "let x = a +").as_deref(), Some(" b;"));
    assert_eq!(b.asked(), 1);
    assert!(c.used().input > 0);
    c.set(None);
    assert_eq!(next(&c, "let x = "), None);
    until("turned off, the process goes", || {
        b.pool.let_go();
        b.pool.count() == 0
    });
}

#[test]
fn only_the_newest_place_is_answered() {
    let b = Bench::new("newest", &[("FAKE_SAYS", "<insert>1;</insert>"), ("FAKE_DELAY", "250")]);
    let c = Copilot::new(b.pool.clone());
    c.set(Some(Choice { agent: Agent::Claude, model: None }));
    let (to, said) = channel();
    for i in 0..5 {
        let to = to.clone();
        c.next(place(&format!("let x{i} = ")), move |found| to.send((i, found)).unwrap());
        std::thread::sleep(Duration::from_millis(60));
    }
    let mut got: Vec<(i32, Option<String>)> = (0..5).map(|_| said.recv_timeout(Duration::from_secs(10)).unwrap()).collect();
    got.sort();
    assert!(got[..4].iter().all(|(_, found)| found.is_none()), "{got:?}");
    assert_eq!(got[4].1.as_deref(), Some("1;"));
    assert_eq!(b.started(), 1);
}

#[test]
fn an_agent_that_cannot_answer_is_left_alone_for_a_while() {
    let b = Bench::new("limit", &[("FAKE_LIMIT", "1")]);
    let c = Copilot::new(b.pool.clone());
    c.set(Some(Choice { agent: Agent::Claude, model: None }));
    assert_eq!(next(&c, "one "), None);
    assert_eq!(c.trouble(), Some(Failure::Refused("You've hit your limit".into())));
    assert_eq!(next(&c, "two "), None);
    assert_eq!(b.asked(), 1);
}

#[test]
fn a_sign_in_that_ran_out_is_told_until_it_is_mended() {
    for agent in [Agent::Claude, Agent::Antigravity] {
        let lapsed = std::env::temp_dir().join(format!("copilot-lapsed-{}-{}", std::process::id(), agent.key()));
        std::fs::write(&lapsed, "").unwrap();
        let b = Bench::new(&format!("lapsed-{}", agent.key()), &[("FAKE_SAYS", "<insert>1</insert>"), ("FAKE_LAPSED", lapsed.to_str().unwrap())]);
        let c = Copilot::new(b.pool.clone());
        c.set(Some(Choice { agent, model: None }));
        assert!(c.look(agent).unwrap().signed_in);
        assert_eq!(b.asked(), 0, "nothing is asked while nothing is wrong");
        assert_eq!(next(&c, "one "), None);
        assert_eq!(c.trouble(), Some(Failure::SignedOut));
        // It says it is signed in still, and is not.
        assert!(!c.look(agent).unwrap().signed_in);
        assert_eq!(c.trouble(), Some(Failure::SignedOut));
        std::fs::remove_file(&lapsed).unwrap();
        assert!(c.look(agent).unwrap().signed_in);
        assert_eq!(c.trouble(), None);
        assert_eq!(next(&c, "two ").as_deref(), Some("1"), "{agent:?}: asked again at once");
    }
}

#[test]
fn no_more_is_asked_in_a_minute_than_is_said() {
    let b = Bench::new("ceiling", &[("FAKE_SAYS", "<insert>1</insert>"), ("FAKE_DELAY", "1")]);
    let c = Copilot::new(b.pool.clone());
    c.set(Some(Choice { agent: Agent::Codex, model: None }));
    let shown = (0..A_MINUTE + 5).filter(|i| next(&c, &format!("let x{i} = ")).is_some()).count();
    assert_eq!((shown, b.asked()), (A_MINUTE, A_MINUTE));
}

/// With the person's own sign-in and a real model, by hand alone: `COPILOT_REAL=claude cargo test -p copilot --test kept real -- --ignored --nocapture`. Prints what each kind of file gets, how long it took and what it cost.
#[test]
#[ignore = "calls a real model"]
fn real() {
    let Some(agent) = std::env::var("COPILOT_REAL").ok().and_then(|a| Agent::of(&a)) else { return };
    let folder = std::env::temp_dir().join("copilot-real");
    let pool = Pool::new(House::usual("copilot-test", "0", folder));
    let c = Copilot::new(pool.clone());
    c.set(Some(Choice { agent, model: std::env::var("COPILOT_MODEL").ok() }));
    let list = std::env::var("COPILOT_PLACES").ok().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    for one in serde_json::from_str::<Vec<[String; 3]>>(&list).unwrap_or_default() {
        let (before, after) = one[2].split_once('|').unwrap();
        let (to, said) = channel();
        let (at, was) = (Instant::now(), c.used());
        c.next(Place { name: one[0].clone(), lang: one[1].clone(), before: before.into(), after: after.into() }, move |found| to.send(found).unwrap());
        let found = said.recv_timeout(Duration::from_secs(30)).unwrap();
        let used = c.used();
        println!("{:<10} {:>5} ms  in {:>5} (cached {}) out {:>3}  {:?} {:?}", one[0], at.elapsed().as_millis(), used.input - was.input, used.cached - was.cached, used.output - was.output, found, c.trouble());
        std::thread::sleep(Duration::from_millis(500));
    }
}
