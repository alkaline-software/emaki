//! What is said, as words, while it is said, and in another language where one is asked for: the system's own transcriber and translator, on this machine alone (`hear.swift`). It knows no deck.
//!
//! Everything heard comes through one `Hearing`, whoever heard it: the microphone, a sound file, or words given by hand (`Hearing::by_hand`), which is how what is made of it is tested. The microphone is opened by `Hearing::begin` alone, and its permission is asked for before that by the one who has the person's press (`media::ask`). Transcribing on the machine asks for none of its own: the system's question about speech is for the recognizer that sends what it hears away, which this is not.

use std::path::PathBuf;

use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use futures::StreamExt as _;

/// What comes of listening.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Began,
    /// What it has so far of what is being said, which the next one takes the place of.
    Now(String),
    /// Words that stay.
    Done(String),
    Over,
    Failed(Why),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// The language spoken, or the one asked for, is not on this machine.
    Spoken,
    Into,
    Microphone,
    Other,
}

/// What to hear: a language's tag (`en-US`), one to put it into, a microphone by its number, and a sound file in its place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask {
    pub spoken: String,
    pub into: Option<String>,
    pub microphone: Option<String>,
    pub file: Option<PathBuf>,
}

/// A language, and whether the machine has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Language {
    pub id: String,
    pub here: bool,
}

/// Listening, till it is dropped.
pub struct Hearing {
    told: UnboundedReceiver<Heard>,
    _on: Option<sys::On>,
}

impl Hearing {
    pub fn begin(ask: &Ask) -> Option<Hearing> {
        let (tell, told) = unbounded();
        sys::On::begin(ask, tell).map(|on| Hearing { told, _on: Some(on) })
    }

    /// One that hears what it is given.
    pub fn by_hand() -> (UnboundedSender<Heard>, Hearing) {
        let (tell, told) = unbounded();
        (tell, Hearing { told, _on: None })
    }

    pub async fn next(&mut self) -> Option<Heard> {
        self.told.next().await
    }
}

/// Whether this machine can do it at all. Where it cannot, nothing says a word of it.
pub fn ready() -> bool {
    static READY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *READY.get_or_init(sys::ready)
}

/// The languages it can be spoken to in, those the machine has first, by their names.
pub async fn spoken() -> Vec<Language> {
    sorted(sys::spoken().await)
}

/// The languages one can be put into.
pub async fn into(spoken: &str) -> Vec<Language> {
    sorted(sys::into(spoken).await)
}

/// Whether this machine can put words into another language by itself.
pub fn turns() -> bool {
    static READY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *READY.get_or_init(sys::turns)
}

/// Texts put from one language into another, as many as were given.
pub async fn turned(texts: Vec<String>, from: &str, into: &str) -> Result<Vec<String>, Why> {
    let n = texts.len();
    let out = sys::turned(texts, from, into).await?;
    if out.len() == n { Ok(out) } else { Err(Why::Other) }
}

/// The languages the person has told the system they read, by their tags, the first of them first.
pub fn read_here() -> Vec<String> {
    sys::read_here()
}

/// The language words are in, by its tag, where it can be told.
pub fn language_of(words: &str) -> Option<String> {
    // Told from the beginning of a long text as well as from all of it.
    let some: String = words.chars().take(2000).collect();
    sys::language_of(&some).filter(|l| !l.is_empty() && l != "und")
}

/// Whether two tags are of one tongue: `en-US` and `en-GB` are, and Chinese in its two scripts is not.
pub fn same_tongue(a: &str, b: &str) -> bool {
    let parts = |s: &str| {
        let low = s.to_lowercase().replace('_', "-");
        let base = low.split('-').next().unwrap_or("").to_string();
        let old = base == "zh" && ["hant", "-tw", "-hk", "-mo"].iter().any(|w| low.contains(w));
        (base, old)
    };
    parts(a) == parts(b)
}

/// The microphones there are, each with its name.
pub fn microphones() -> Vec<(String, String)> {
    sys::microphones()
}

fn sorted(all: Vec<Language>) -> Vec<Language> {
    let mut named: Vec<(String, Language)> = all.into_iter().map(|l| (said(&l.id), l)).collect();
    named.sort_by(|a, b| b.1.here.cmp(&a.1.here).then_with(|| sys::order(&a.0, &b.0)));
    named.into_iter().map(|n| n.1).collect()
}

/// A language's name in the window's own.
pub fn said(id: &str) -> String {
    sys::said(id)
}

/// The language of the list nearest the one meant: the same, one of the same letters and place, one of the same tongue.
pub fn nearest<'a>(all: &'a [Language], id: &str) -> Option<&'a Language> {
    let tongue = |s: &str| s.split(['-', '_']).next().unwrap_or("").to_lowercase();
    let here = || all.iter().filter(|l| l.here);
    here().find(|l| l.id.eq_ignore_ascii_case(id)).or_else(|| here().find(|l| tongue(&l.id) == tongue(id)))
}

#[cfg(all(target_os = "macos", hears))]
mod sys {
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::sync::Mutex;

    use futures::channel::oneshot;
    use objc2::AnyThread as _;
    use objc2_foundation::{NSLocale, NSString};

    use super::*;

    type Say = extern "C" fn(*mut c_void, i32, *const c_char);

    extern "C" {
        fn fv_hear_ready() -> bool;
        fn fv_hear_spoken(say: Say, who: *mut c_void);
        fn fv_hear_into(from: *const c_char, say: Say, who: *mut c_void);
        fn fv_hear_microphones(say: Say, who: *mut c_void);
        fn fv_hear_begin(spoken: *const c_char, into: *const c_char, microphone: *const c_char, file: *const c_char, say: Say, who: *mut c_void) -> *mut c_void;
        fn fv_hear_end(hearing: *mut c_void);
        fn fv_turn_ready() -> bool;
        fn fv_turn(from: *const c_char, into: *const c_char, texts: *const c_char, say: Say, who: *mut c_void);
        fn fv_language_of(words: *const c_char, say: Say, who: *mut c_void);
    }

    pub fn turns() -> bool {
        // SAFETY: asks which system this is.
        unsafe { fv_turn_ready() }
    }

    pub async fn turned(texts: Vec<String>, from: &str, into: &str) -> Result<Vec<String>, Why> {
        let c = |s: &str| CString::new(s.replace('\0', "")).unwrap_or_default();
        let (from, into, texts) = (c(from), c(into), c(&serde_json::json!(texts).to_string()));
        // SAFETY: the strings are copied before the call is back, and `once` frees the box it is given.
        let out = asked(move |who| unsafe { fv_turn(from.as_ptr(), into.as_ptr(), texts.as_ptr(), once, who) }).await;
        match out {
            serde_json::Value::Array(all) => Ok(all.into_iter().map(|w| w.as_str().unwrap_or_default().to_string()).collect()),
            serde_json::Value::String(why) if why == "into" => Err(Why::Into),
            _ => Err(Why::Other),
        }
    }

    pub fn language_of(words: &str) -> Option<String> {
        let words = CString::new(words.replace('\0', "")).unwrap_or_default();
        // Told before the call is back.
        let out = futures::executor::block_on(asked(|who| unsafe { fv_language_of(words.as_ptr(), once, who) }));
        out.get(0)?.as_str().map(str::to_string)
    }

    pub fn ready() -> bool {
        // SAFETY: asks the framework a question that has no answer to free.
        unsafe { fv_hear_ready() }
    }

    fn words(of: *const c_char) -> String {
        // SAFETY: the other side gives a string that lives as long as the call.
        if of.is_null() { String::new() } else { unsafe { CStr::from_ptr(of) }.to_string_lossy().into_owned() }
    }

    /// An answer told once.
    type Once = Mutex<Option<oneshot::Sender<String>>>;

    extern "C" fn once(who: *mut c_void, _: i32, of: *const c_char) {
        // SAFETY: `who` is the box `asked` made, and an answer is told once.
        let tell = unsafe { Box::from_raw(who.cast::<Once>()) };
        if let Some(tell) = tell.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = tell.send(words(of));
        };
    }

    async fn asked(ask: impl FnOnce(*mut c_void)) -> serde_json::Value {
        let (tell, told) = oneshot::channel();
        let once: Once = Mutex::new(Some(tell));
        ask(Box::into_raw(Box::new(once)).cast());
        told.await.ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn languages(of: serde_json::Value) -> Vec<Language> {
        of.as_array().into_iter().flatten().filter_map(|l| Some(Language { id: l.get(0)?.as_str()?.into(), here: l.get(1)?.as_bool()? })).collect()
    }

    pub async fn spoken() -> Vec<Language> {
        // SAFETY: `once` frees the box it is given.
        languages(asked(|who| unsafe { fv_hear_spoken(once, who) }).await)
    }

    pub async fn into(spoken: &str) -> Vec<Language> {
        let from = CString::new(spoken).unwrap_or_default();
        // SAFETY: as above, and the string is copied before the call is back.
        languages(asked(move |who| unsafe { fv_hear_into(from.as_ptr(), once, who) }).await)
    }

    pub fn microphones() -> Vec<(String, String)> {
        // Told before the call is back.
        let all = futures::executor::block_on(asked(|who| unsafe { fv_hear_microphones(once, who) }));
        all.as_array().into_iter().flatten().filter_map(|m| Some((m.get(0)?.as_str()?.into(), m.get(1)?.as_str()?.into()))).collect()
    }

    extern "C" fn told(who: *mut c_void, kind: i32, of: *const c_char) {
        // SAFETY: `who` is the sender `On` keeps, which it frees after the other side was told to say no more.
        let tell = unsafe { &*who.cast::<UnboundedSender<Heard>>() };
        let of = words(of);
        let _ = tell.unbounded_send(match kind {
            0 => Heard::Now(of),
            1 => Heard::Done(of),
            2 => Heard::Began,
            3 => Heard::Over,
            _ => Heard::Failed(match of.as_str() {
                "spoken" => Why::Spoken,
                "into" | "translate" => Why::Into,
                "microphone" => Why::Microphone,
                _ => Why::Other,
            }),
        });
    }

    pub struct On {
        hearing: *mut c_void,
        tell: *mut UnboundedSender<Heard>,
    }

    // SAFETY: both ends lock what they share, and nothing is done to either pointer but by its owner.
    unsafe impl Send for On {}

    impl On {
        pub fn begin(ask: &Ask, tell: UnboundedSender<Heard>) -> Option<On> {
            let c = |s: &str| CString::new(s).unwrap_or_default();
            let (spoken, into, microphone) = (c(&ask.spoken), c(ask.into.as_deref().unwrap_or("")), c(ask.microphone.as_deref().unwrap_or("")));
            let file = c(&ask.file.as_ref().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default());
            let tell = Box::into_raw(Box::new(tell));
            // SAFETY: the strings are copied before the call is back, and `tell` lives till `drop`.
            let hearing = unsafe { fv_hear_begin(spoken.as_ptr(), into.as_ptr(), microphone.as_ptr(), file.as_ptr(), told, tell.cast()) };
            if hearing.is_null() {
                // SAFETY: nobody was given it.
                drop(unsafe { Box::from_raw(tell) });
                return None;
            }
            Some(On { hearing, tell })
        }
    }

    impl Drop for On {
        fn drop(&mut self) {
            // SAFETY: after `fv_hear_end` nothing is told any more, so the sender is this one's alone.
            unsafe {
                fv_hear_end(self.hearing);
                drop(Box::from_raw(self.tell));
            }
        }
    }

    pub fn read_here() -> Vec<String> {
        NSLocale::preferredLanguages().iter().map(|l| l.to_string()).collect()
    }

    /// As the system puts names in order: an ä beside an a, and Chinese by its sounds.
    pub fn order(a: &str, b: &str) -> std::cmp::Ordering {
        let of: isize = unsafe { objc2::msg_send![&*NSString::from_str(a), localizedStandardCompare: &*NSString::from_str(b)] };
        of.cmp(&0)
    }

    pub fn said(id: &str) -> String {
        let own = NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &NSString::from_str(crate::i18n::lang()));
        // SAFETY: the key is the framework's own, and its value is a string.
        let name = unsafe { own.displayNameForKey_value(objc2_foundation::NSLocaleIdentifier, &NSString::from_str(id)) };
        let name = name.map(|n| n.to_string()).unwrap_or_else(|| id.into());
        // As a name in a list: some languages write theirs small.
        let mut letters = name.chars();
        letters.next().map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
    }
}

#[cfg(not(all(target_os = "macos", hears)))]
mod sys {
    use super::*;

    pub fn ready() -> bool {
        false
    }
    pub async fn spoken() -> Vec<Language> {
        Vec::new()
    }
    pub async fn into(_: &str) -> Vec<Language> {
        Vec::new()
    }
    pub fn turns() -> bool {
        false
    }
    pub fn read_here() -> Vec<String> {
        Vec::new()
    }
    pub async fn turned(_: Vec<String>, _: &str, _: &str) -> Result<Vec<String>, Why> {
        Err(Why::Into)
    }
    pub fn language_of(_: &str) -> Option<String> {
        None
    }
    pub fn microphones() -> Vec<(String, String)> {
        Vec::new()
    }
    pub fn order(a: &str, b: &str) -> std::cmp::Ordering {
        a.cmp(b)
    }
    pub fn said(id: &str) -> String {
        id.into()
    }
    pub struct On;
    impl On {
        pub fn begin(_: &Ask, _: UnboundedSender<Heard>) -> Option<On> {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_language_is_one_the_machine_has() {
        let of = |id: &str, here| Language { id: id.into(), here };
        let all = [of("en-US", true), of("en-GB", true), of("fr-FR", false), of("zh-CN", true)];
        let is = |id: &str| nearest(&all, id).map(|l| l.id.as_str());
        assert_eq!((is("en-GB"), is("en-ZA"), is("zh-Hans"), is("fr-FR"), is("de-DE")), (Some("en-GB"), Some("en-US"), Some("zh-CN"), None, None));
    }

    #[test]
    fn the_language_of_words_is_told() {
        assert!(same_tongue("en-US", "en-GB") && !same_tongue("zh-Hans", "zh-Hant") && same_tongue("zh-CN", "zh") && same_tongue("zh-TW", "zh-Hant"));
        if turns() {
            assert_eq!(["This is a sentence in English, and a plain one.", "这是一句中文，写得很清楚。", "Das ist ein deutscher Satz."].map(|w| language_of(w).unwrap_or_default()), ["en", "zh-Hans", "de"]);
        }
    }

    /// The machine's own, on a sound file: `FILE_VIEW_HEAR=<a sound of English>`. It asks for no permission. The translator answers in an app alone, whose main thread runs: that is looked at in the window (`<NAME>_HEAR`).
    #[test]
    fn a_sound_is_written_down() {
        let Some(file) = std::env::var_os("FILE_VIEW_HEAR").filter(|_| ready()) else { return };
        futures::executor::block_on(async {
            let all = spoken().await;
            assert!(all.iter().any(|l| l.here), "{all:?}");
            let mut h = Hearing::begin(&Ask { spoken: "en-US".into(), file: Some(file.into()), ..Default::default() }).unwrap();
            let mut done = Vec::new();
            while let Some(e) = h.next().await {
                match e {
                    Heard::Done(words) => done.push(words),
                    Heard::Failed(why) => panic!("{why:?}"),
                    Heard::Over => break,
                    _ => {}
                }
            }
            eprintln!("{done:?}");
            assert!(!done.is_empty());
        });
    }
}
