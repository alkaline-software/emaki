//! Devices made up, each with a folder of its own on this disk and a window
//! that writes as Onyx's does, and a cloud between them that keeps one file as
//! iCloud does: a write from an older text than the server has is a conflict,
//! one of the two is the file and the other is put aside for every device.

use super::*;
use std::cell::RefCell;
use std::collections::BTreeMap;

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
}

#[derive(Default)]
struct Server {
    rev: u64,
    text: String,
    aside: BTreeMap<String, String>,
    given: u64,
}

struct Device {
    file: PathBuf,
    /// The server's version the file here grew from.
    rev: u64,
    /// What the daemon last sent or brought.
    sent: String,
    aside: RefCell<BTreeMap<String, String>>,
    let_go: RefCell<Vec<String>>,
    online: bool,
    // The window: what it holds, and what it knows the disk to have.
    text: String,
    saved: String,
    open: bool,
    waiting: bool,
}

impl Cloud for Device {
    fn aside(&self, _: &Path) -> Vec<Aside> {
        self.aside.borrow().iter().map(|(id, text)| Aside { id: id.clone(), bytes: Some(text.clone().into_bytes()) }).collect()
    }
    fn joined(&self, _: &Path, ids: &[String]) {
        for id in ids {
            self.aside.borrow_mut().remove(id);
            self.let_go.borrow_mut().push(id.clone());
        }
    }
}

impl Device {
    fn disk(&self) -> String {
        std::fs::read_to_string(&self.file).unwrap()
    }

    /// The window hears that the file has another text.
    fn hears(&mut self) {
        let disk = self.disk();
        if !self.open || disk == self.saved {
            return;
        }
        let base = began(&self.file, &self.saved, &disk, self);
        self.text = merge::merge(base.as_deref().unwrap_or(&self.saved), &self.text, &disk).0;
        self.saved = disk;
    }

    /// The window writes what it holds, having looked at the disk first.
    fn writes(&mut self) {
        self.hears();
        if self.text != self.saved {
            let when = std::fs::metadata(&self.file).unwrap().modified().ok();
            crate::paths::write_atomic(&self.file, self.text.as_bytes()).unwrap();
            wrote(&self.file, &self.saved, when, &self.text);
            self.saved = self.text.clone();
        }
    }

    /// The daemon and the server, one turn: what is let go of, then what is
    /// written here, then what is new there.
    fn syncs(&mut self, server: &mut Server, dice: &mut Dice) {
        if !self.online {
            return;
        }
        for id in self.let_go.borrow_mut().drain(..) {
            server.aside.remove(&id);
        }
        let disk = self.disk();
        if disk != self.sent {
            if self.rev == server.rev {
                (server.rev, server.text) = (server.rev + 1, disk.clone());
            } else {
                server.given += 1;
                let id = format!("v{}", server.given);
                if dice.roll(2) == 0 {
                    let was = std::mem::replace(&mut server.text, disk.clone());
                    server.aside.insert(id, was);
                    server.rev += 1;
                } else {
                    server.aside.insert(id, disk.clone());
                }
            }
            (self.rev, self.sent) = (server.rev, disk);
        }
        self.rev = server.rev;
        if server.text != self.sent {
            crate::paths::write_atomic(&self.file, server.text.as_bytes()).unwrap();
            self.sent = server.text.clone();
        }
        *self.aside.borrow_mut() = server.aside.clone();
    }

    fn settles(&mut self, waited: bool) {
        self.waiting = settle(&self.file.clone(), self, waited) == Settled::Wait;
        self.hears();
    }
}

/// The file as it has been for a day, on every device.
fn long_there(d: &Device) {
    std::fs::File::options().write(true).open(&d.file).unwrap().set_modified(SystemTime::now() - Duration::from_secs(24 * 3600)).unwrap();
}

fn devices(dir: &Path, n: usize, text: &str) -> (Server, Vec<Device>) {
    let server = Server { rev: 1, text: text.into(), ..Server::default() };
    let all = (0..n)
        .map(|i| {
            let file = dir.join(format!("device{i}/Note.md"));
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, text).unwrap();
            Device { file, rev: 1, sent: text.into(), aside: RefCell::default(), let_go: RefCell::default(), online: true, text: text.into(), saved: text.into(), open: true, waiting: false }
        })
        .collect();
    (server, all)
}

/// Every word is somewhere: in a window, on a disk, at the server.
fn nothing_went(server: &Server, all: &[Device], words: &[String], when: &str) {
    let has = |w: &String| server.text.contains(w) || server.aside.values().any(|t| t.contains(w)) || all.iter().any(|d| d.text.contains(w) || d.disk().contains(w) || d.aside.borrow().values().any(|t| t.contains(w)));
    if let Some(w) = words.iter().find(|w| !has(w)) {
        panic!("{w} went at {when}");
    }
}

/// Everyone online and nobody typing: turns until nothing changes. Panics
/// where they go on.
fn rest(server: &mut Server, all: &mut [Device], dice: &mut Dice, words: &[String]) -> usize {
    all.iter_mut().for_each(|d| d.online = true);
    let mut still = 0;
    for turn in 0..400 {
        let before = (server.rev, server.aside.clone(), all.iter().map(|d| (d.disk(), d.text.clone())).collect::<Vec<_>>());
        for d in 0..all.len() {
            for step in 0..4 {
                let was = (all[d].text.clone(), all[d].disk(), all[d].saved.clone(), all[d].aside.borrow().clone(), server.text.clone());
                match step {
                    0 => all[d].syncs(server, dice),
                    1 => all[d].hears(),
                    2 => all[d].writes(),
                    // Its patience is at an end only where all has been quiet.
                    _ => all[d].settles(still > 2),
                }
                nothing_went(server, all, words, &format!("turn {turn}, step {step} of device {d}, which had {was:#?}"));
            }
        }
        let after = (server.rev, server.aside.clone(), all.iter().map(|d| (d.disk(), d.text.clone())).collect::<Vec<_>>());
        still = if before == after { still + 1 } else { 0 };
        if still > 5 {
            return turn;
        }
    }
    panic!("they write to one another without an end:\n{}", all.iter().map(|d| d.text.clone()).collect::<Vec<_>>().join("\n--\n"));
}

#[test]
fn two_devices_at_once_have_both_ones_words() {
    let dir = tempfile::tempdir().unwrap();
    let mut dice = Dice(7);
    for order in 0..8u64 {
        dice.0 = 7 + order * 7919;
        let base = "# Trip\n\nPack the bags.\n\nBuy a ticket.\n\nOld line.\n";
        let (mut server, mut all) = devices(&dir.path().join(order.to_string()), 2, base);
        all.iter().for_each(long_there);
        // One writes in a paragraph and takes a line out, the other adds a word to the same paragraph and one of its own.
        all[0].text = "# Trip\n\nPack the big bags.\n\nBuy a ticket.\n".into();
        all[1].text = "# Trip\n\nPack the bags tonight.\n\nBuy a ticket.\n\nOld line.\n\nCall Ann.\n".into();
        all.iter_mut().for_each(Device::writes);
        rest(&mut server, &mut all, &mut dice, &[]);
        let want = "# Trip\n\nPack the big bags tonight.\n\nBuy a ticket.\n\nCall Ann.\n";
        for d in &all {
            assert_eq!((d.disk().as_str(), d.text.as_str()), (want, want), "order {order}");
        }
        assert!(server.aside.is_empty());
    }
}

#[test]
fn a_version_from_a_device_that_does_not_come_back_is_joined_after_a_while() {
    let dir = tempfile::tempdir().unwrap();
    let (_, mut all) = devices(dir.path(), 1, "a\nb\n");
    all[0].aside.borrow_mut().insert("v".into(), "a\nb\ntheirs\n".into());
    all[0].text = "a\nb\nmine\n".into();
    all[0].writes();
    all[0].settles(false);
    assert!(all[0].waiting && all[0].disk() == "a\nb\nmine\n" && all[0].aside.borrow().len() == 1);
    all[0].settles(true);
    assert_eq!(all[0].disk(), "a\nb\nmine\ntheirs\n");
    assert!(all[0].aside.borrow().is_empty());
}

#[test]
fn a_version_with_nothing_of_its_own_is_let_go_of_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (_, mut all) = devices(dir.path(), 1, "a\nb\nc\n");
    all[0].aside.borrow_mut().insert("v".into(), "a\nb\n".into());
    let when = std::fs::metadata(&all[0].file).unwrap().modified().unwrap();
    all[0].settles(false);
    assert!(all[0].aside.borrow().is_empty() && std::fs::metadata(&all[0].file).unwrap().modified().unwrap() == when);
}

#[test]
fn a_picture_set_aside_is_beside_the_one_it_is_of() {
    let dir = tempfile::tempdir().unwrap();
    let (_, all) = devices(dir.path(), 1, "x");
    let file = dir.path().join("a.png");
    std::fs::write(&file, [1u8, 2]).unwrap();
    std::fs::write(dir.path().join("a 1.png"), [9u8]).unwrap();
    all[0].aside.borrow_mut().insert("v".into(), "\u{3}\u{4}".into());
    assert_eq!(settle(&file, &all[0], false), Settled::Beside(vec![dir.path().join("a 2.png")]));
    assert_eq!((std::fs::read(&file).unwrap(), std::fs::read(dir.path().join("a 2.png")).unwrap()), (vec![1, 2], vec![3, 4]));
}

#[test]
fn a_file_that_cannot_be_had_is_left_with_its_versions() {
    struct Busy;
    impl Cloud for Busy {
        fn aside(&self, _: &Path) -> Vec<Aside> {
            vec![Aside { id: "v".into(), bytes: Some(b"x".to_vec()) }]
        }
        fn joined(&self, _: &Path, _: &[String]) {
            panic!("nothing was joined");
        }
        fn alone(&self, _: &Path, _: &mut dyn FnMut()) -> bool {
            false
        }
    }
    assert_eq!(settle(Path::new("/nowhere/a.md"), &Busy, true), Settled::Later);
}

#[test]
fn a_text_written_offline_is_joined_at_a_later_launch_where_the_file_now_is() {
    let dir = tempfile::tempdir().unwrap();
    let mut past = Past { file: dir.path().join("Old.md"), ..Past::default() };
    past.push("a\nb\n", false, 0);
    past.push("a\nb\nmine\n", true, 0);
    crate::paths::write_atomic(&kept_at(dir.path(), &past.file), &serde_json::to_vec(&past).unwrap()).unwrap();
    let back = read_kept(&kept_at(dir.path(), &past.file)).unwrap();
    assert_eq!(back.base("a\nb\nmine\n", "a\nb\ntheirs\n", false).as_deref(), Some("a\nb\n"));
    assert!(back.base("another's", "a\nb\n", false).is_none());
    let (from, to) = (dir.path().join("here"), dir.path().join("there"));
    wrote(&from.join("N.md"), "x\n", None, "x\ny\n");
    moved(&[(from.clone(), to.clone())]);
    with(|p| assert!(p.of.contains_key(&to.join("N.md")) && !p.of.contains_key(&from.join("N.md"))));
}

#[test]
fn many_texts_are_thinned_and_what_they_began_from_stays() {
    let mut past = Past::default();
    past.push("start\n", false, 0);
    for i in 0..500 {
        past.push(&format!("start\n{i}\n"), true, 0);
    }
    assert!(past.texts.len() <= KNOWN && past.texts.iter().filter(|w| w.text.is_some()).count() <= WHOLE + 1);
    assert!(past.base("start\n499\n", "start\nother\n", false).as_deref() == Some("start\n"));
    for i in 0..100 {
        past.push(&format!("theirs {i}\n"), false, 0);
        past.push(&format!("ours {i}\n"), true, 0);
    }
    assert!(past.texts.iter().filter(|w| !w.ours).count() <= TURNS + 1);
    // A long note's are fewer, and the last few are there.
    let long = "a word and another\n".repeat(20_000);
    for i in 0..60 {
        past.push(&format!("{long}{i}\n"), true, 0);
    }
    let held: Vec<&Was> = past.texts.iter().filter(|w| w.text.is_some()).collect();
    assert!(held.iter().map(|w| w.text.as_ref().unwrap().len()).sum::<usize>() <= MOST + long.len() && held.len() >= FEW);
    // What is kept of a file goes with it, and with the folder it is in.
    let kept = tempfile::tempdir().unwrap();
    // Joined, as each system writes a path: a kept text is named by it.
    let (was, now) = (Path::new("/v/a").join("n.md"), Path::new("/v/b").join("n.md"));
    past.file = was;
    crate::paths::write_atomic(&kept_at(kept.path(), &past.file), &serde_json::to_vec(&past).unwrap()).unwrap();
    moved_kept(kept.path(), &[("/v/a".into(), "/v/b".into())]);
    assert!(read_kept(&kept_at(kept.path(), &now)).is_some_and(|p| p.file == now));
    assert_eq!(std::fs::read_dir(kept.path()).unwrap().count(), 1);
}

/// Two and three devices, typing, offline a while, the cloud's turns in any
/// order: every word is on every device in the end, and it ends. `SEEDS`
/// for more of them than a run of all tests has time for.
#[test]
fn whatever_the_order_nothing_is_lost_and_they_come_to_one_text() {
    let (mut twice, mut all_words) = (0, 0);
    let seeds = std::env::var("SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(40u64);
    for seed in 1..=seeds {
        let dir = tempfile::tempdir().unwrap();
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let base = "# Note\n\nfirst line here to be written in\n\nsecond line of it\n\n- one\n- two\n";
        let n = 2 + dice.roll(2);
        let (mut server, mut all) = devices(dir.path(), n, base);
        let (mut mark, mut words) = (0, Vec::new());
        for _ in 0..60 {
            let d = dice.roll(n);
            match dice.roll(10) {
                0..=3 => {
                    // A word typed: in a line, at its end, or a line of its own.
                    mark += 1;
                    let word = format!("w{mark}q");
                    let mut lines: Vec<String> = all[d].text.split('\n').map(str::to_string).collect();
                    let at = dice.roll(lines.len());
                    match dice.roll(3) {
                        0 => lines.insert(at, word.clone()),
                        1 => lines[at] = format!("{} {word}", lines[at]),
                        _ => {
                            let mut parts: Vec<&str> = lines[at].split(' ').collect();
                            let to = dice.roll(parts.len() + 1);
                            parts.insert(to, &word);
                            lines[at] = parts.join(" ");
                        }
                    }
                    all[d].text = lines.join("\n");
                    words.push(word);
                }
                4 | 5 => all[d].writes(),
                6 | 7 => {
                    all[d].syncs(&mut server, &mut dice);
                    if dice.roll(3) > 0 {
                        all[d].hears();
                    }
                }
                8 => all[d].settles(dice.roll(12) == 0),
                _ => all[d].online = dice.roll(3) > 0,
            }
            nothing_went(&server, &all, &words, &format!("seed {seed}, a turn of device {d}"));
        }
        rest(&mut server, &mut all, &mut dice, &words);
        for d in &all {
            assert_eq!(d.disk(), all[0].disk(), "seed {seed}");
            assert_eq!(d.text, d.disk(), "seed {seed}");
        }
        all_words += words.len();
        for w in &words {
            let n = all[0].text.matches(w.as_str()).count();
            assert!(n >= 1, "seed {seed}: {w} is lost:\n{}", all[0].text);
            twice += n - 1;
        }
        assert!(server.aside.is_empty(), "seed {seed}");
    }
    // A line two devices began and went on with apart may be there in two
    // forms; seldom, in the worst of it.
    assert!(twice * 25 < all_words, "{twice} words of {all_words} are there twice");
}
