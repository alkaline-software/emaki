//! The subtitles of a show: what the presenter says, written on the audience's screen as it is said, in the language it is said in or in another (`crate::hear`). Where they stand and which languages are PowerPoint's choices, kept for every deck; how they look is the system's own setting for captions, which a person who needs them has set once for everything.

use super::*;
use crate::hear::{self, Heard, Hearing, Why};
use crate::host::{Place, Subtitles};
use crate::media;

/// How long words stay after the last of them was heard.
const STAY: Duration = Duration::from_secs(7);
/// How far those over the slide stand from its edge, as a part of the window.
const EDGE: f32 = 0.035;
/// More than two lines of the widest screen has no place, so more is not kept.
const MOST: usize = 480;

/// What has been said lately: the words that are settled, and those that may still change.
#[derive(Default, Debug, PartialEq)]
pub(in super::super) struct Lines {
    done: String,
    now: String,
}

impl Lines {
    fn take(&mut self, heard: &Heard) {
        match heard {
            Heard::Now(words) => self.now = words.trim().into(),
            Heard::Done(words) => {
                self.now.clear();
                self.done = joined(&self.done, words.trim());
                if let Some((at, _)) = self.done.char_indices().rev().nth(MOST) {
                    // From the start of a word.
                    let at = self.done[at..].find(char::is_whitespace).map_or(at, |n| at + n);
                    self.done = self.done[at..].trim_start().into();
                }
            }
            _ => {}
        }
    }

    fn text(&self) -> String {
        joined(&self.done, &self.now)
    }
}

/// One sentence after another: with a space, but after Chinese and Japanese, which have none.
fn joined(a: &str, b: &str) -> String {
    let wide = |c: char| matches!(c as u32, 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFF65);
    let close = a.is_empty() || b.is_empty() || a.chars().last().is_some_and(wide) || b.chars().next().is_some_and(wide);
    format!("{a}{}{b}", if close { "" } else { " " })
}

/// The subtitles while they are on.
pub(in super::super) struct Captions {
    lines: Lines,
    /// Why there are none, said in their place.
    wrong: Option<SharedString>,
    heard: Instant,
    /// Whether what stands there has gone since.
    gone: bool,
    look: crate::sys::CaptionLook,
    _hears: Option<gpui::Task<()>>,
}

impl Captions {
    fn words(&self) -> Option<SharedString> {
        if self.gone {
            return None;
        }
        self.wrong.clone().or_else(|| Some(self.lines.text()).filter(|t| !t.is_empty()).map(Into::into))
    }
}

/// Why nothing is heard, in words.
fn why(what: Why, of: &Subtitles) -> SharedString {
    match what {
        Why::Spoken => tf("{language} is not on this Mac", &[("language", &hear::said(of.spoken.as_deref().unwrap_or("en-US")))]).into(),
        Why::Into => tf("{language} is not on this Mac", &[("language", &hear::said(of.into.as_deref().unwrap_or("en")))]).into(),
        Why::Microphone => tf("{app} may not use the microphone. Allow it in System Settings, Privacy & Security, Microphone.", &[("app", &crate::app())]).into(),
        Why::Other => t("Subtitles are not currently available. Please try restarting subtitles.").into(),
    }
}

/// How large their letters are in a window as tall as this, and how much room two lines have with what is round them.
fn letters(tall: f32, look: &crate::sys::CaptionLook) -> (f32, f32) {
    let size = (tall * 0.036 * look.size).clamp(11., tall * 0.09);
    (size, size * 1.32 * 2. + size * 1.1)
}

impl Show {
    pub(super) fn has_captions(&self) -> bool {
        self.captions.is_some()
    }

    /// On or off, by a key or a press in the show. The microphone is asked for here, at the person's own press, and nowhere else.
    pub(super) fn captions_turn(&mut self, cx: &mut Context<Self>) {
        if self.captions.take().is_some() {
            return cx.notify();
        }
        if !hear::ready() {
            return;
        }
        if media::hears() == media::Hears::Unasked && crate::env("GO").is_none() {
            let (tell, told) = futures::channel::oneshot::channel();
            let tell = Mutex::new(Some(tell));
            media::ask(move |yes| {
                if let Some(tell) = tell.lock().unwrap_or_else(|p| p.into_inner()).take() {
                    let _ = tell.send(yes);
                }
            });
            cx.spawn(async move |this, cx| {
                let _ = told.await;
                let _ = this.update(cx, |this, cx| this.captions_on(cx));
            })
            .detach();
            return;
        }
        self.captions_on(cx);
    }

    /// Heard from now on. Without the person's leave for the microphone it says so and asks nothing.
    pub(super) fn captions_on(&mut self, cx: &mut Context<Self>) {
        let of = crate::kept().subtitles.unwrap_or_default();
        let ask = hear::Ask { spoken: of.spoken.clone().unwrap_or_else(|| "en-US".into()), into: of.into.clone(), microphone: of.microphone.clone(), file: None };
        // A script never opens the microphone: it gives a sound file, or words by hand.
        if crate::env("GO").is_some() {
            if let Some(file) = crate::env("HEAR") {
                let hearing = Hearing::begin(&hear::Ask { file: Some(file.into()), ..ask });
                return self.captions_of(hearing, None, cx);
            }
            let (tell, hearing) = Hearing::by_hand();
            for words in crate::env("SAYS").map(|w| w.to_string_lossy().into_owned()).unwrap_or_default().split('|').filter(|w| !w.is_empty()) {
                let _ = tell.unbounded_send(words.strip_prefix('~').map_or_else(|| Heard::Done(words.into()), |w| Heard::Now(w.into())));
            }
            return self.captions_of(Some(hearing), None, cx);
        }
        if media::hears() != media::Hears::Yes {
            return self.captions_of(None, Some(why(Why::Microphone, &of)), cx);
        }
        let hearing = Hearing::begin(&ask);
        let wrong = hearing.is_none().then(|| why(Why::Other, &of));
        self.captions_of(hearing, wrong, cx);
    }

    /// What is heard put on the screen, whoever hears it.
    pub(super) fn captions_of(&mut self, hearing: Option<Hearing>, wrong: Option<SharedString>, cx: &mut Context<Self>) {
        let task = hearing.map(|mut hearing| {
            cx.spawn(async move |this, cx| {
                while let Some(heard) = hearing.next().await {
                    if this.update(cx, |this: &mut Show, cx| this.heard(&heard, cx)).is_err() {
                        break;
                    }
                }
            })
        });
        self.captions = Some(Captions { lines: Lines::default(), wrong, heard: Instant::now(), gone: false, look: crate::sys::caption_look(), _hears: task });
        cx.notify();
    }

    fn heard(&mut self, heard: &Heard, cx: &mut Context<Self>) {
        let of = crate::kept().subtitles.unwrap_or_default();
        let Some(c) = self.captions.as_mut() else { return };
        match heard {
            Heard::Failed(what) => c.wrong = Some(why(*what, &of)),
            Heard::Began | Heard::Over => return,
            words => {
                // After a silence it begins on a line of its own.
                if std::mem::take(&mut c.gone) {
                    c.lines = Lines::default();
                }
                c.wrong = None;
                c.lines.take(words);
            }
        }
        c.heard = Instant::now();
        cx.notify();
    }

    /// Words nobody added to for a while go.
    pub(super) fn captions_rest(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = self.captions.as_mut().filter(|c| !c.gone && c.heard.elapsed() > STAY) {
            c.gone = true;
            cx.notify();
        }
    }

    /// The room they take from the slide, over it and under it: that of two lines for as long as they are on, so the slide stands still.
    pub(super) fn captions_room(&self, tall: f32) -> (f32, f32) {
        let Some(c) = &self.captions else { return (0., 0.) };
        let room = letters(tall, &c.look).1;
        match crate::kept().subtitles.unwrap_or_default().place {
            Place::Above => (room, 0.),
            Place::Below => (0., room),
            _ => (0., 0.),
        }
    }

    /// How far up from the foot they reach, beside the slide or over it.
    pub(super) fn captions_foot(&self, tall: f32) -> f32 {
        let Some(c) = &self.captions else { return 0. };
        match crate::kept().subtitles.unwrap_or_default().place {
            Place::Below => letters(tall, &c.look).1,
            Place::Bottom => letters(tall, &c.look).1 + tall * EDGE,
            _ => 0.,
        }
    }

    /// Two lines at most, the last there are, in a box of their own.
    pub(super) fn captions_box(&self, (wide, tall): (f32, f32)) -> Option<Div> {
        let c = self.captions.as_ref()?;
        let words = c.words()?;
        let (size, room) = letters(tall, &c.look);
        let line = size * 1.32;
        let place = crate::kept().subtitles.unwrap_or_default().place;
        let edge = if matches!(place, Place::Below | Place::Above) { 0. } else { tall * EDGE };
        // At their head what is longer than two lines is let go, a line at a time.
        let lines = div().max_h(px(line * 2.)).overflow_hidden().flex().flex_col().justify_end().child(div().flex_shrink_0().text_center().line_height(px(line)).child(words));
        let own = div().max_w(px(wide * 0.86)).px(px(size * 0.75)).py(px(size * 0.3)).rounded(px(size * 0.35)).bg(c.look.ground).text_size(px(size)).text_color(c.look.ink).when_some(c.look.face.clone(), |d, f| d.font_family(f)).child(lines);
        let band = div().absolute().left_0().right_0().h(px(room)).flex().items_center().justify_center().child(own);
        Some(if matches!(place, Place::Below | Place::Bottom) { band.bottom(px(edge)) } else { band.top(px(edge)) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    fn after(all: &[Heard]) -> String {
        let mut lines = Lines::default();
        all.iter().for_each(|h| lines.take(h));
        lines.text()
    }

    #[test]
    fn words_that_change_take_the_place_of_what_they_were() {
        let (now, done) = (|s: &str| Heard::Now(s.into()), |s: &str| Heard::Done(s.into()));
        assert_eq!(after(&[now("Wel"), now("Welcome ever")]), "Welcome ever");
        assert_eq!(after(&[now("Welcome ever"), done("Welcome, everyone."), now(" This re")]), "Welcome, everyone. This re");
        assert_eq!(after(&[done("欢迎大家。"), now("本评论")]), "欢迎大家。本评论");
        assert_eq!(after(&[done("One."), Heard::Began, Heard::Over]), "One.");
    }

    #[test]
    fn what_was_said_long_ago_is_let_go_by_whole_words() {
        let all: Vec<Heard> = (0..200).map(|n| Heard::Done(format!("Sentence number {n}."))).collect();
        let text = after(&all);
        assert!(text.ends_with("Sentence number 199.") && text.chars().count() <= MOST + 1, "{text}");
        assert!(["Sentence", "number"].iter().any(|w| text.starts_with(w)) || text.starts_with(|c: char| c.is_ascii_digit()), "{text}");
    }
}
