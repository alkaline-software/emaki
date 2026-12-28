//! Read Aloud: the document read a sentence at a time from the caret, or what is chosen of it, by
//! a voice of the system that speaks the words' own language. The sentence is lit as it is read,
//! and the word in it; a small bar over the pages goes back, on, faster and slower.

use wordcraft_engine::speech::{sentences, Utterance};

use super::*;
use crate::menu::Entry;
use crate::office_ui::{strip_button, Lit};
use crate::widgets::{anchor, float_shadow, swallow_click};

/// What the voice says of itself.
#[derive(Debug)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(super) enum Heard {
    /// On the word at a place, in the system's units.
    Word(std::ops::Range<usize>),
    /// Through with what it was given.
    Done,
}

pub(super) struct Aloud {
    queue: Vec<Utterance>,
    at: usize,
    /// The word being said, in the document.
    word: Option<(Pos, Pos)>,
    playing: bool,
    voice: voice::Voice,
    /// Which sentence was last given to the voice: what is heard of one before it is nothing.
    turn: usize,
    rev: u64,
    _heard: Task<()>,
}

/// How fast it reads, of its own pace: the one last chosen, for every document.
const PACES: [f32; 6] = [0.5, 0.75, 1., 1.25, 1.5, 2.];

thread_local! {
    static PACE: Cell<f32> = const { Cell::new(1.) };
}

/// The language words are in, by their letters where those say it, else by what the document says.
fn language(text: &str, said: Option<&str>) -> String {
    let of = |from: u32, to: u32| text.chars().filter(|c| (from..=to).contains(&(*c as u32))).count();
    let (han, kana, hangul) = (of(0x4E00, 0x9FFF), of(0x3040, 0x30FF), of(0xAC00, 0xD7AF));
    let all = text.chars().filter(|c| c.is_alphabetic()).count().max(1);
    let ours = |lang: &'static str| said.filter(|s| s.starts_with(lang)).unwrap_or(match lang { "zh" => "zh-CN", "ja" => "ja-JP", _ => "ko-KR" }).to_string();
    if kana * 8 > all {
        ours("ja")
    } else if hangul * 3 > all {
        ours("ko")
    } else if han * 3 > all {
        ours("zh")
    } else {
        said.filter(|s| !["zh", "ja", "ko"].iter().any(|l| s.starts_with(l))).unwrap_or("en-US").into()
    }
}

impl WordPane {
    pub(super) fn reads_aloud(&self) -> bool {
        self.aloud.is_some()
    }

    /// Read from the caret on, or what is chosen; a second press stops it.
    pub(super) fn turn_aloud(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.aloud.take().is_some() {
            return cx.notify();
        }
        let (from, to) = self.session.sel.ordered();
        let some = from != to;
        // From the start of the sentence the caret is in.
        let from = if some { from } else {
            let off = self.session.doc.para_at(&from).map_or(from.off, |p| p.sentence_at(from.off).0);
            Pos { off, ..from }
        };
        let queue: Vec<Utterance> = sentences(&self.session.doc, &from, some.then_some(&to), false).into_iter().filter(|u| u.text.chars().any(char::is_alphanumeric)).collect();
        if queue.is_empty() {
            return;
        }
        let (tell, mut told) = futures::channel::mpsc::unbounded();
        let Some(voice) = voice::Voice::new(move |heard| drop(tell.unbounded_send(heard))) else {
            cx.emit(WordEvent::Said(t("There is no voice on this machine to read with.").into()));
            return;
        };
        let heard = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(heard) = told.next().await {
                if this.update(cx, |this, cx| this.heard(heard, cx)).is_err() {
                    break;
                }
            }
        });
        self.aloud = Some(Aloud { queue, at: 0, word: None, playing: true, voice, turn: 0, rev: self.session.rev(), _heard: heard });
        self.say(cx);
    }

    /// The sentence it is at given to the voice.
    fn say(&mut self, cx: &mut Context<Self>) {
        let Some(on) = self.aloud.as_mut() else { return };
        let Some(now) = on.queue.get(on.at).cloned() else {
            self.aloud = None;
            return cx.notify();
        };
        on.word = None;
        on.turn += 1;
        let said = self.session.doc.para_at(&now.start).and_then(|p| self.session.doc.styles.resolve_char(p.props.style.as_deref(), p.props_at(now.start.off)).lang.clone());
        if on.playing {
            on.voice.say(&now.text, &language(&now.text, said.as_deref()), PACE.get());
        }
        let layout = self.session.layout();
        let out = self.line_at(&layout, &now.start).is_none_or(|(top, foot)| {
            let at = -f32::from(self.scroll.offset().y) as f64;
            top < at || foot > at + f32::from(self.scroll.bounds().size.height) as f64
        });
        if out {
            self.bring(&now.start, Some(90.));
        }
        cx.notify();
    }

    fn heard(&mut self, heard: Heard, cx: &mut Context<Self>) {
        // Written in while it is read, the places it had are others: it stops.
        if self.aloud.as_ref().is_some_and(|on| on.rev != self.session.rev()) {
            self.aloud = None;
            return cx.notify();
        }
        let Some(on) = self.aloud.as_mut().filter(|on| on.playing) else { return };
        match heard {
            Heard::Word(units) => {
                let Some(now) = on.queue.get(on.at) else { return };
                // Its places are the document's where the sentence is written as it is said.
                let same = now.start.path == now.end.path && self.session.doc.para_at(&now.start).and_then(|p| p.text.get(now.start.off..now.end.off)).is_some_and(|t| t == now.text);
                on.word = same.then(|| {
                    let place = |unit: usize| Pos { off: now.start.off + byte_of(&now.text, unit), ..now.start.clone() };
                    (place(units.start), place(units.end))
                });
                cx.notify();
            }
            Heard::Done => {
                on.at += 1;
                self.say(cx);
            }
        }
    }

    fn step_aloud(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(a) = self.aloud.as_mut() {
            a.at = if on { (a.at + 1).min(a.queue.len() - 1) } else { a.at.saturating_sub(1) };
            self.say(cx);
        }
    }

    fn hold_aloud(&mut self, cx: &mut Context<Self>) {
        if let Some(a) = self.aloud.as_mut() {
            a.playing = !a.playing;
            if a.playing { a.voice.go_on() } else { a.voice.hold() }
        }
        cx.notify();
    }

    pub(super) fn pace_aloud(&mut self, to: f32, cx: &mut Context<Self>) {
        PACE.set(to);
        self.say(cx);
    }

    /// The sentence being read, and the word of it.
    pub(super) fn aloud_lit(&self, layout: &DocLayout) -> (Vec<(usize, wordcraft_geom::Rect)>, Vec<(usize, wordcraft_geom::Rect)>) {
        let Some(now) = self.aloud.as_ref().and_then(|a| Some((a.queue.get(a.at)?, a.word.clone()))) else { return Default::default() };
        let of = |a: &Pos, b: &Pos| layout.selection_rects(&self.session.doc, a, b, self.session.page_hint);
        (of(&now.0.start, &now.0.end), now.1.map(|(a, b)| of(&a, &b)).unwrap_or_default())
    }

    /// The bar it is worked with, over the pages at their upper right.
    pub(super) fn render_aloud(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let on = self.aloud.as_ref()?;
        let theme = cx.theme().clone();
        let tool = |id: &'static str, icon: &'static str, words: &'static str, act: fn(&mut Self, &mut Window, &mut Context<Self>), cx: &mut Context<Self>| {
            strip_button(id, icon, t(words), Lit::Off, true, &theme).on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                act(this, window, cx);
            }))
        };
        let pace = PACE.get();
        let speed = div().relative().child(anchor(&self.anchors, "word-aloud-pace")).child(tool("word-aloud-pace", "icons/gauge.svg", phrase("Speed"), |this, _, cx| {
            let Some(under) = this.anchors.borrow().get("word-aloud-pace").copied() else { return };
            let rows = PACES.iter().map(|p| Entry::Choice { id: format!("pace:{p}").into(), icon: "icons/gauge.svg", label: format!("{p}×").into(), picture: false, chosen: *p == PACE.get() }).collect();
            this.menus.show_under("word-aloud-pace", under, rows);
            cx.notify();
        }, cx));
        let _ = pace;
        Some(
            h_flex()
                .id("word-aloud")
                .absolute()
                .top(px(12.))
                .right(px(20.))
                .gap(px(2.))
                .p(px(4.))
                .rounded(px(10.))
                .bg(theme.popover)
                .border_1()
                .border_color(theme.border)
                .shadow(float_shadow(&theme))
                .occlude()
                .child(tool("word-aloud-back", "icons/rewind.svg", phrase("Previous Sentence"), |this, _, cx| this.step_aloud(false, cx), cx))
                .child(tool("word-aloud-hold", if on.playing { "icons/pause.svg" } else { "icons/play.svg" }, if on.playing { phrase("Pause") } else { phrase("Play") }, |this, _, cx| this.hold_aloud(cx), cx))
                .child(tool("word-aloud-on", "icons/player-skip-forward.svg", phrase("Next Sentence"), |this, _, cx| this.step_aloud(true, cx), cx))
                .child(speed)
                .child(tool("word-aloud-stop", "icons/close.svg", phrase("Stop"), |this, window, cx| this.turn_aloud(window, cx), cx))
                .into_any_element(),
        )
    }
}

/// The system's voice, one to a reading: it stops as it is let go of.
#[cfg(target_os = "macos")]
mod voice {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol};
    use objc2::{class, define_class, msg_send, DefinedClass as _, MainThreadMarker, MainThreadOnly};
    use objc2_foundation::{NSArray, NSRange, NSString};

    use super::Heard;

    pub(super) struct Told(Box<dyn Fn(Heard)>);

    define_class!(
        // SAFETY: NSObject has nothing asked of what is made of it, and this drops nothing itself.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "StudioReadsAloud"]
        #[ivars = Told]
        struct Ear;

        // SAFETY: the protocol asks nothing.
        unsafe impl NSObjectProtocol for Ear {}

        impl Ear {
            #[unsafe(method(speechSynthesizer:didFinishSpeaking:))]
            fn finished(&self, _voice: &AnyObject, whole: Bool) {
                // Stopped for another sentence, it is not through with this one.
                if whole.as_bool() {
                    (self.ivars().0)(Heard::Done);
                }
            }

            #[unsafe(method(speechSynthesizer:willSpeakWord:ofString:))]
            fn on_word(&self, _voice: &AnyObject, at: NSRange, _words: &NSString) {
                (self.ivars().0)(Heard::Word(at.location..at.location + at.length));
            }
        }
    );

    pub(super) struct Voice {
        speaks: Retained<AnyObject>,
        /// The synthesizer holds its delegate by no strong hand.
        _ear: Retained<Ear>,
    }

    impl Voice {
        pub(super) fn new(says: impl Fn(Heard) + 'static) -> Option<Self> {
            let main = MainThreadMarker::new()?;
            let ear = Ear::alloc(main).set_ivars(Told(Box::new(says)));
            // SAFETY: NSObject's own `init`, and AppKit's own class with a delegate that lives as long as it does.
            unsafe {
                let ear: Retained<Ear> = msg_send![super(ear), init];
                let speaks: Option<Retained<AnyObject>> = msg_send![class!(NSSpeechSynthesizer), new];
                let speaks = speaks?;
                let _: () = msg_send![&*speaks, setDelegate: &*ear];
                if crate::sys::silent() {
                    let _: () = msg_send![&*speaks, setVolume: 0f32];
                }
                Some(Voice { speaks, _ear: ear })
            }
        }

        /// The voice the person has the system speak with where it speaks this language, else the
        /// first there is that does.
        fn for_language(lang: &str) -> Option<Retained<NSString>> {
            let want = lang.split(['-', '_']).next().unwrap_or("en").to_lowercase();
            // SAFETY: AppKit's own class; a voice's attributes are a dictionary of strings.
            unsafe {
                let locale = |id: &NSString| -> String {
                    let of: Option<Retained<AnyObject>> = msg_send![class!(NSSpeechSynthesizer), attributesForVoice: id];
                    let key = NSString::from_str("VoiceLocaleIdentifier");
                    let said: Option<Retained<NSString>> = of.and_then(|of| msg_send![&*of, objectForKey: &*key]);
                    said.map(|s| s.to_string().replace('_', "-")).unwrap_or_default()
                };
                let own: Option<Retained<NSString>> = msg_send![class!(NSSpeechSynthesizer), defaultVoice];
                if own.as_ref().is_some_and(|v| locale(v).to_lowercase().starts_with(&want)) {
                    return own;
                }
                let all: Option<Retained<NSArray<NSString>>> = msg_send![class!(NSSpeechSynthesizer), availableVoices];
                let all: Vec<Retained<NSString>> = all?.iter().collect();
                let fits: Vec<(String, Retained<NSString>)> = all.into_iter().map(|v| (locale(&v), v)).filter(|(l, _)| l.to_lowercase().starts_with(&want)).collect();
                let place = lang.replace('_', "-");
                // Of one place, one of the plain voices before those made for fun.
                let plain = |v: &NSString| !v.to_string().contains("eloquence") && !v.to_string().contains("speech.synthesis.voice");
                fits.iter().find(|(l, v)| *l == place && plain(v)).or_else(|| fits.iter().find(|(l, _)| *l == place)).or(fits.first()).map(|(_, v)| v.clone())
            }
        }

        pub(super) fn say(&self, words: &str, lang: &str, pace: f32) {
            // SAFETY: the synthesizer made above, on the thread it was made on.
            unsafe {
                let _: () = msg_send![&*self.speaks, stopSpeaking];
                if let Some(voice) = Self::for_language(lang) {
                    let _: Bool = msg_send![&*self.speaks, setVoice: &*voice];
                }
                let _: () = msg_send![&*self.speaks, setRate: 180.0f32 * pace];
                if crate::sys::silent() {
                    // Another voice brings its own loudness.
                    let _: () = msg_send![&*self.speaks, setVolume: 0f32];
                }
                let _: Bool = msg_send![&*self.speaks, startSpeakingString: &*NSString::from_str(words)];
            }
        }

        pub(super) fn hold(&self) {
            // `NSSpeechImmediateBoundary`. SAFETY: as above.
            unsafe { msg_send![&*self.speaks, pauseSpeakingAtBoundary: 0usize] }
        }

        pub(super) fn go_on(&self) {
            // SAFETY: as above.
            unsafe { msg_send![&*self.speaks, continueSpeaking] }
        }
    }

    impl Drop for Voice {
        fn drop(&mut self) {
            // SAFETY: as above; what it says after is said to nobody.
            unsafe {
                let _: () = msg_send![&*self.speaks, setDelegate: std::ptr::null::<AnyObject>()];
                let _: () = msg_send![&*self.speaks, stopSpeaking];
            }
        }
    }
}

/// No other system has a voice that says which word it is on.
#[cfg(not(target_os = "macos"))]
mod voice {
    pub(super) struct Voice;

    impl Voice {
        pub(super) fn new(_: impl Fn(super::Heard) + 'static) -> Option<Self> {
            None
        }
        pub(super) fn say(&self, _: &str, _: &str, _: f32) {}
        pub(super) fn hold(&self) {}
        pub(super) fn go_on(&self) {}
    }
}

#[cfg(test)]
mod tests {
    use super::language;

    #[test]
    fn words_are_read_in_their_own_language() {
        assert_eq!(language("这个方法值得继续研究。", Some("en-US")), "zh-CN");
        assert_eq!(language("研究を続ける価値がある。", None), "ja-JP");
        assert_eq!(language("이 방법은 연구할 가치가 있다.", None), "ko-KR");
        assert_eq!(language("Diese Methode ist gut.", Some("de-DE")), "de-DE");
        // A Chinese document's English words.
        assert_eq!(language("This method is worth it.", Some("zh-CN")), "en-US");
        assert_eq!(language("繁體的文字", Some("zh-TW")), "zh-TW");
    }
}
