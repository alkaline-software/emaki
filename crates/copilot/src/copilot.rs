//! What comes next in a text: one question at a time, the newest, its answers kept.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::agent::{Agent, Offer};
use crate::place::{Place, SYSTEM};
use crate::pool::Pool;
use crate::talk::{held, Ask, Failure, Stop, Used};

/// The most questions in a minute.
pub const A_MINUTE: usize = 30;
/// How many answers are kept.
const KEPT: usize = 200;
/// How long an answer is waited for: later than this, the person has written on.
const WAIT: Duration = Duration::from_secs(12);
/// How long nothing is asked after an agent could not answer, and after it said a limit is reached.
const PAUSE: Duration = Duration::from_secs(60);
const LIMITED: Duration = Duration::from_secs(300);

/// Whose model is asked, and which: none is the agent's fast one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Choice {
    pub agent: Agent,
    pub model: Option<String>,
}

type Done = Box<dyn FnOnce(Option<String>) + Send>;

#[derive(Default)]
struct State {
    choice: Option<Choice>,
    /// The newest question, not asked yet.
    want: Option<(Place, Done)>,
    /// The one being asked.
    now: Option<Stop>,
    /// A thread is at it.
    works: bool,
    kept: VecDeque<(Place, Option<String>)>,
    asked: VecDeque<Instant>,
    trouble: Option<(Failure, Instant)>,
    used: Used,
}

/// A hand on it, to clone and call from any thread.
#[derive(Clone)]
pub struct Copilot {
    pool: Arc<Pool>,
    state: Arc<Mutex<State>>,
}

impl Copilot {
    /// Off till it is given a choice.
    pub fn new(pool: Arc<Pool>) -> Copilot {
        Copilot { pool, state: Arc::default() }
    }

    /// Whose model answers from now on; none turns it off and lets the processes go.
    pub fn set(&self, choice: Option<Choice>) {
        let off = choice.is_none();
        {
            let mut s = held(&self.state);
            if s.choice == choice {
                return;
            }
            s.choice = choice;
            s.kept.clear();
            s.trouble = None;
        }
        self.cancel();
        if off {
            self.pool.let_go();
        }
    }

    pub fn is_on(&self) -> bool {
        held(&self.state).choice.is_some()
    }

    /// Why the last question had no answer, while that stands.
    pub fn trouble(&self) -> Option<Failure> {
        held(&self.state).trouble.as_ref().map(|(why, _)| why.clone())
    }

    /// Whether an agent is ready, asked of it anew, with the models it has: what a product's settings show. No model is called, but where the agent has last refused a question for its sign-in and says it has one: a sign-in that has run out looks like one until it is tried, so a word is asked. Found ready, what stood in the way is forgotten and suggestions go on at once. It waits for the agent: call it off the window's thread.
    pub fn look(&self, agent: Agent) -> Result<Offer, Failure> {
        let mut offer = self.pool.offer(agent, true)?;
        let Some((choice, why)) = ({
            let s = held(&self.state);
            s.choice.clone().filter(|c| c.agent == agent).zip(s.trouble.as_ref().map(|(why, _)| why.clone()))
        }) else {
            return Ok(offer);
        };
        if !offer.signed_in || !matches!(why, Failure::Missing | Failure::SignedOut | Failure::Old) {
            return Ok(offer);
        }
        if why == Failure::SignedOut && self.pool.ask(&ask_of(&choice, "Yes?".into()), &Stop::default(), WAIT, &mut |_| true) == Err(Failure::SignedOut) {
            offer.signed_in = false;
            return Ok(offer);
        }
        let mut s = held(&self.state);
        if s.choice.as_ref() == Some(&choice) {
            s.trouble = None;
        }
        Ok(offer)
    }

    /// What every question so far has cost.
    pub fn used(&self) -> Used {
        held(&self.state).used
    }

    /// A process started, ahead of the first question.
    pub fn warm(&self) {
        let choice = {
            let s = held(&self.state);
            s.choice.clone().filter(|_| s.trouble.is_none())
        };
        if let Some(choice) = choice {
            self.pool.warm(&ask_of(&choice, String::new()));
        }
    }

    /// What was asked last is wanted no more.
    pub fn cancel(&self) {
        let (want, now) = {
            let mut s = held(&self.state);
            (s.want.take(), s.now.take())
        };
        if let Some(stop) = now {
            stop.now();
        }
        if let Some((_, done)) = want {
            done(None);
        }
    }

    /// What comes next at that place, told to `done` on whatever thread has it: at once where it is known, none where there is nothing to show or a newer question came. The question before it is asked no more.
    pub fn next(&self, place: Place, done: impl FnOnce(Option<String>) + Send + 'static) {
        self.cancel();
        let place = place.cut();
        let mut s = held(&self.state);
        if s.choice.is_none() || !place.asks() {
            drop(s);
            return done(None);
        }
        if let Some(known) = known(&s.kept, &place) {
            drop(s);
            return done(known);
        }
        let waits = |why: &Failure| if matches!(why, Failure::Refused(_)) { LIMITED } else { PAUSE };
        let paused = s.trouble.as_ref().is_some_and(|(why, at)| at.elapsed() < waits(why));
        while s.asked.front().is_some_and(|at| at.elapsed() > Duration::from_secs(60)) {
            s.asked.pop_front();
        }
        if paused || s.asked.len() >= A_MINUTE {
            drop(s);
            return done(None);
        }
        s.want = Some((place, Box::new(done)));
        if !s.works {
            s.works = true;
            let me = self.clone();
            if std::thread::Builder::new().name("copilot".into()).spawn(move || me.work()).is_err() {
                s.works = false;
            }
        }
    }

    /// The questions asked one after another, till there is none.
    fn work(&self) {
        loop {
            let stop = Stop::default();
            let (place, done, choice) = {
                let mut s = held(&self.state);
                let (Some((place, done)), Some(choice)) = (s.want.take(), s.choice.clone()) else {
                    s.works = false;
                    return;
                };
                s.now = Some(stop.clone());
                s.asked.push_back(Instant::now());
                (place, done, choice)
            };
            let said = self.pool.ask(&ask_of(&choice, place.words()), &stop, WAIT, &mut |heard| !Place::enough(heard));
            let found = {
                let mut s = held(&self.state);
                let theirs = s.choice.as_ref() == Some(&choice);
                match said {
                    Ok(answer) => {
                        s.used.input += answer.used.input;
                        s.used.cached += answer.used.cached;
                        s.used.output += answer.used.output;
                        let found = place.read(&answer.words);
                        if theirs {
                            s.trouble = None;
                            s.kept.push_back((place, found.clone()));
                            if s.kept.len() > KEPT {
                                s.kept.pop_front();
                            }
                        }
                        found.filter(|_| theirs && !stop.is_on())
                    }
                    Err(Failure::Stopped | Failure::Slow) => None,
                    Err(why) => {
                        if theirs {
                            s.trouble = Some((why, Instant::now()));
                        }
                        None
                    }
                }
            };
            done(found);
        }
    }
}

fn ask_of(choice: &Choice, words: String) -> Ask {
    Ask { agent: choice.agent, model: choice.model.clone(), system: SYSTEM.to_string(), words, think: false }
}

/// What is known of a place: what was answered there, or the rest of what was answered a few letters back, which the person has typed the start of.
fn known(kept: &VecDeque<(Place, Option<String>)>, place: &Place) -> Option<Option<String>> {
    if let Some((_, found)) = kept.iter().rev().find(|(p, _)| p == place) {
        return Some(found.clone());
    }
    kept.iter().rev().take(20).find_map(|(p, found)| {
        let found = found.as_ref().filter(|_| p.name == place.name && p.lang == place.lang && p.after == place.after)?;
        found.char_indices().skip(1).map(|(i, _)| i).find_map(|i| {
            let stem = place.before.strip_suffix(&found[..i])?;
            // Each was cut where it stood, so one begins a little further on.
            (p.before == stem || !stem.is_empty() && p.before.ends_with(stem) || !p.before.is_empty() && stem.ends_with(p.before.as_str())).then(|| Some(found[i..].to_string()))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rest_of_an_answer_is_known_as_it_is_typed() {
        let at = |before: &str| Place { before: before.into(), ..Default::default() };
        let kept = VecDeque::from([(at("let x = "), Some("总和 + 1;".to_string())), (at("b"), None)]);
        assert_eq!(known(&kept, &at("let x = ")), Some(Some("总和 + 1;".into())));
        assert_eq!(known(&kept, &at("let x = 总")), Some(Some("和 + 1;".into())));
        assert_eq!(known(&kept, &at("let x = 总和 +")), Some(Some(" 1;".into())));
        assert_eq!(known(&kept, &at("b")), Some(None));
        assert_eq!(known(&kept, &at("let y = 总")), None);
    }
}
