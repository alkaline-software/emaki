//! How a deck is shown: the show set up, shows of some of its slides, each slide's time taken by a rehearsal, and what is said over it recorded and kept in the file as PowerPoint keeps it: a sound of the slide's own that begins with it, and the slide's time.

use super::clips::{self, Brought};
use super::show::{For, Taken};
use super::tools::Asked;
use super::*;
use crate::hear;
use crate::host::{Place, Subtitles};
use crate::media;
use crate::menu::Entry;
use crate::ribbon::{call, does, menu, named, row, row_on, Do, Hue, Set};

impl DeckPane {
    pub(super) fn show_page(&self) -> Vec<Set<Self>> {
        let Some(slide) = self.slide_now() else { return Vec::new() };
        let Some(deck) = self.deck() else { return Vec::new() };
        let show = &deck.show;
        let mut shows: Vec<Entry> = deck.custom_shows.iter().enumerate().map(|(n, c)| Entry::choice(format!("play-show:{n}"), "icons/play.svg", c.name.clone())).collect();
        if !shows.is_empty() {
            shows.push(Entry::Rule);
        }
        shows.push(Entry::choice("ask:show", "icons/plus.svg", t("New Custom Show…")));
        for (n, c) in deck.custom_shows.iter().enumerate() {
            if n == 0 {
                shows.push(Entry::Rule);
            }
            shows.push(Entry::choice(format!("ask:show:{n}"), "icons/pencil.svg", tf("Edit {name}…", &[("name", &c.name)])));
            shows.push(row("show.customShow", json!({"name": c.name, "delete": true}), "icons/trash.svg", tf("Remove {name}", &[("name", &c.name)])));
        }
        let kind = |key: &str, icon: &'static str, words: &'static str| row_on("show.setup", json!({ "type": key }), icon, t(words), show.show_type == key || (key == "speaker" && show.show_type.is_empty()));
        let option = |key: &str, on: bool, icon: &'static str, words: &'static str| row_on("show.setup", json!({ key: !on }), icon, t(words), on);
        let mut set_up = vec![
            kind("speaker", "icons/presentation.svg", phrase("Presented by a speaker (full screen)")),
            kind("browsed", "icons/app-window.svg", phrase("Browsed by an individual (window)")),
            kind("kiosk", "icons/device-desktop.svg", phrase("Browsed at a kiosk (full screen)")),
            Entry::Rule,
            option("loop", show.loop_until_esc, "icons/repeat.svg", phrase("Loop continuously until 'Esc'")),
            option("noNarration", show.without_narration, "icons/volume-x.svg", phrase("Show without narration")),
            option("noAnimation", show.without_animation, "icons/sparkles.svg", phrase("Show without animation")),
            Entry::Rule,
            row_on("show.of", json!({}), "icons/slideshow.svg", t("All Slides"), show.range.is_none() && show.custom_show.is_none()),
        ];
        let range = show.range.filter(|_| show.custom_show.is_none());
        set_up.push(Entry::Choice { id: "ask:range".into(), icon: "icons/number-123.svg", label: range.map_or(t("From Slide…").to_string(), |(a, b)| tf("Slides {from} to {to}…", &[("from", &a), ("to", &b)])).into(), picture: false, chosen: range.is_some() });
        set_up.extend(deck.custom_shows.iter().map(|c| row_on("show.of", json!({ "show": c.name }), "icons/playlist.svg", c.name.clone(), show.custom_show.as_deref() == Some(c.name.as_str()))));
        let timed = deck.slides.iter().any(|s| s.transition.as_ref().is_some_and(|t| t.advance_after_ms.is_some()));
        let mut out = vec![
            named(Hue::Put, vec![
                call("deck-present", "icons/play.svg", phrase("From Beginning (F5)"), |this: &mut Self, w, cx| this.present(false, false, w, cx)).short(phrase("From Beginning")),
                call("deck-present-here", "icons/player-skip-forward.svg", phrase("From Current Slide"), |this: &mut Self, w, cx| this.present(true, false, w, cx)),
                call("deck-present-both", "icons/device-desktop.svg", phrase("Presenter View"), |this: &mut Self, w, cx| this.present(true, true, w, cx)),
                menu("deck-shows", "icons/playlist.svg", phrase("Custom Show"), shows),
            ]),
            named(Hue::Plain, vec![
                does("deck-hide", "icons/eye-off.svg", phrase("Hide Slide"), "slide.hide", json!({"hidden": !slide.hidden})).lit(slide.hidden),
                menu("deck-set-up", "icons/settings.svg", phrase("Set Up Slide Show"), set_up),
                call("deck-rehearse", "icons/timer.svg", phrase("Rehearse Timings"), |this: &mut Self, w, cx| this.present_as(false, false, false, For::Timing, None, w, cx)),
            ]),
            named(Hue::Data, vec![
                does("deck-play-voices", "icons/volume.svg", phrase("Play Narrations"), "show.setup", json!({"noNarration": !show.without_narration})).lit(!show.without_narration),
                does("deck-use-times", "icons/stopwatch.svg", phrase("Use Timings"), "show.setup", json!({"useTimings": !show.use_timings})).lit(show.use_timings).live(timed || !show.use_timings),
                does("deck-clip-bars", "icons/play-circle.svg", phrase("Show Media Controls"), "show.bars", json!({"on": !show.show_media_controls})).lit(show.show_media_controls),
            ]),
        ];
        // Where the machine cannot write down what is said, nothing is said of it.
        if hear::ready() {
            let of = crate::kept().subtitles.unwrap_or_default();
            let always = does("deck-subtitles", "icons/subtitles.svg", phrase("Always Use Subtitles"), "subtitles.always", json!({})).short(phrase("Subtitles")).lit(of.always);
            if let Some(last) = out.last_mut() {
                last.tools.push(always.kinds("deck-subtitle-settings", phrase("Subtitle Settings"), Do::Menu(Self::subtitle_rows(&of))));
            }
        }
        out
    }

    /// PowerPoint's Subtitle Settings: which language is spoken and which is written, by which microphone, and where the words stand.
    fn subtitle_rows(of: &Subtitles) -> Vec<Entry> {
        let spoken = of.spoken.clone().unwrap_or_else(|| "en-US".into());
        let written = of.into.clone().unwrap_or_else(|| spoken.clone());
        let named = |words: &'static str, id: &str| tf(words, &[("name", &hear::said(id))]);
        let place = |is: Place, key: &str, icon: &'static str, words: &'static str| row_on("subtitles.place", json!({ "at": key }), icon, t(words), of.place == is);
        vec![
            Entry::choice("go:sub-spoken", "icons/message.svg", named(phrase("Spoken Language: {name}"), &spoken)),
            Entry::choice("go:sub-into", "icons/language.svg", named(phrase("Subtitle Language: {name}"), &written)),
            Entry::choice("go:sub-microphone", "icons/microphone.svg", t("Microphone")),
            Entry::Rule,
            place(Place::Below, "below", "icons/panel-bottom.svg", phrase("Below Slide")),
            place(Place::Above, "above", "icons/app-window.svg", phrase("Above Slide")),
            place(Place::Bottom, "bottom", "icons/layout-align-bottom.svg", phrase("Bottom (Overlaid)")),
            place(Place::Top, "top", "icons/layout-align-top.svg", phrase("Top (Overlaid)")),
            Entry::Rule,
            // How they look is one setting for every caption on the Mac, which only the system changes.
            Entry::choice("subtitles:look", "icons/external-link.svg", t("More Settings…")),
        ]
    }

    /// One of those rows chosen. Whether it was one.
    pub(super) fn subtitle_act(&mut self, what: &'static str, id: &str, cx: &mut Context<Self>) -> bool {
        let of = crate::kept().subtitles.unwrap_or_default();
        let spoken = of.spoken.clone().unwrap_or_else(|| "en-US".into());
        // A language the machine has not is in the list, and says so.
        let rows = |cmd: &'static str, all: Vec<hear::Language>, now: Option<String>| -> Vec<Entry> {
            let mut out: Vec<Entry> = Vec::new();
            for l in all {
                if !l.here && !out.iter().any(|e| matches!(e, Entry::Note(_))) {
                    out.extend([Entry::Rule, Entry::Note(t("Not on This Mac").into())]);
                }
                out.push(row_on(cmd, json!({ "id": l.id, "here": l.here }), "icons/language.svg", hear::said(&l.id), now.as_deref() == Some(l.id.as_str())));
            }
            out
        };
        match id {
            "go:sub-spoken" => {
                cx.spawn(async move |this, cx| {
                    let all = hear::spoken().await;
                    let now = hear::nearest(&all, &spoken).map(|l| l.id.clone());
                    let _ = this.update(cx, |this, cx| this.drop_rows("deck-sub-spoken", what, rows("subtitles.spoken", all, now), cx));
                })
                .detach();
            }
            "go:sub-into" => {
                cx.spawn(async move |this, cx| {
                    let all = hear::into(&spoken).await;
                    let _ = this.update(cx, |this, cx| {
                        // As it is spoken first, which needs no translating.
                        let mut own = vec![row_on("subtitles.into", json!({ "id": null, "here": true }), "icons/message.svg", hear::said(&spoken), of.into.is_none()), Entry::Rule];
                        own.extend(rows("subtitles.into", all, of.into.clone()));
                        this.drop_rows("deck-sub-into", what, own, cx)
                    });
                })
                .detach();
            }
            "go:sub-microphone" => {
                let mut own = vec![row_on("subtitles.microphone", json!({ "id": null }), "icons/microphone.svg", t("System Default"), of.microphone.is_none())];
                let all = hear::microphones();
                if !all.is_empty() {
                    own.push(Entry::Rule);
                }
                own.extend(all.into_iter().map(|(id, name)| row_on("subtitles.microphone", json!({ "id": id }), "icons/microphone.svg", name, of.microphone.as_deref() == Some(id.as_str()))));
                self.drop_rows("deck-sub-microphone", what, own, cx);
            }
            "subtitles:look" => cx.open_url("x-apple.systempreferences:com.apple.Accessibility-Settings.extension?Captioning"),
            _ => return false,
        }
        true
    }

    /// One of the subtitles' commands. Whether it was one.
    pub(super) fn subtitle_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        let id = with["id"].as_str().map(str::to_string);
        if with["here"] == false {
            cx.emit(DeckEvent::Said(tf("{language} is not on this Mac", &[("language", &hear::said(id.as_deref().unwrap_or_default()))]).into()));
            return true;
        }
        let keep = |f: &dyn Fn(&mut Subtitles)| {
            crate::on(|k| f(k.subtitles.get_or_insert_with(Default::default)));
        };
        match cmd {
            "subtitles.always" => {
                let on = !crate::kept().subtitles.unwrap_or_default().always;
                keep(&|s| s.always = on);
                // The microphone is asked for at this press, before there is an audience.
                if on {
                    match media::hears() {
                        media::Hears::Unasked if crate::env("GO").is_none() => media::ask(|_| {}),
                        media::Hears::No => self.unheard(cx),
                        _ => {}
                    }
                }
            }
            "subtitles.spoken" => keep(&|s| {
                s.spoken = id.clone();
                // What it was put into may be what is spoken now.
                s.into = s.into.take().filter(|i| Some(i) != id.as_ref());
            }),
            "subtitles.into" => keep(&|s| s.into = id.clone()),
            "subtitles.microphone" => keep(&|s| s.microphone = id.clone()),
            "subtitles.place" => {
                let at = match with["at"].as_str() {
                    Some("above") => Place::Above,
                    Some("bottom") => Place::Bottom,
                    Some("top") => Place::Top,
                    _ => Place::Below,
                };
                keep(&|s| s.place = at);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// PowerPoint's page of its own for recording.
    pub(super) fn record_page(&self) -> Vec<Set<Self>> {
        let Some(slide) = self.slide_now() else { return Vec::new() };
        let Some(deck) = self.deck() else { return Vec::new() };
        let voiced = |s: &deckcraft_model::Slide| s.shapes.iter().any(|x| matches!(&x.kind, ShapeKind::Media(m) if m.narration));
        let timed = |s: &deckcraft_model::Slide| s.transition.as_ref().is_some_and(|t| t.advance_after_ms.is_some());
        let clear = |times: bool, all: bool, icon: &'static str, words: &'static str| row("record.clear", json!({"times": times, "all": all}), icon, t(words));
        let mut gone = Vec::new();
        if timed(slide) {
            gone.push(clear(true, false, "icons/timer.svg", phrase("Clear Timing on Current Slide")));
        }
        if deck.slides.iter().any(|s| timed(s)) {
            gone.push(clear(true, true, "icons/stopwatch.svg", phrase("Clear Timings on All Slides")));
        }
        if deck.slides.iter().any(|s| voiced(s)) {
            if !gone.is_empty() {
                gone.push(Entry::Rule);
            }
            if voiced(slide) {
                gone.push(clear(false, false, "icons/microphone.svg", phrase("Clear Narration on Current Slide")));
            }
            gone.push(clear(false, true, "icons/volume-x.svg", phrase("Clear Narrations on All Slides")));
        }
        vec![
            named(Hue::Put, vec![
                call("deck-record", "icons/record.svg", phrase("Record from Beginning"), |this: &mut Self, w, cx| this.record(false, w, cx)).short(phrase("From Beginning")),
                call("deck-record-here", "icons/player-skip-forward.svg", phrase("Record from Current Slide"), |this: &mut Self, w, cx| this.record(true, w, cx)).short(phrase("From Current Slide")),
            ]),
            named(Hue::Plain, vec![menu("deck-record-clear", "icons/eraser.svg", phrase("Clear Recording"), gone.clone()).live(!gone.is_empty())]),
        ]
    }

    /// The show with the microphone open. The system asks the person once, before it.
    fn record(&mut self, here: bool, window: &mut Window, cx: &mut Context<Self>) {
        match media::hears() {
            // A script asks nobody for anything.
            media::Hears::Unasked if crate::env("GO").is_none() => {
                let (tell, told) = futures::channel::oneshot::channel();
                let tell = Mutex::new(Some(tell));
                media::ask(move |yes| {
                    if let Some(tell) = tell.lock().unwrap_or_else(|p| p.into_inner()).take() {
                        let _ = tell.send(yes);
                    }
                });
                cx.spawn_in(window, async move |this, cx| {
                    let yes = told.await.unwrap_or(false);
                    let _ = this.update_in(cx, |this, window, cx| {
                        if yes {
                            this.present_as(here, false, false, For::Recording, None, window, cx);
                        } else {
                            this.unheard(cx);
                        }
                    });
                })
                .detach();
            }
            media::Hears::No => self.unheard(cx),
            _ => self.present_as(here, false, false, For::Recording, None, window, cx),
        }
    }

    fn unheard(&mut self, cx: &mut Context<Self>) {
        cx.emit(DeckEvent::Said(tf("{app} may not use the microphone. Allow it in System Settings, Privacy & Security, Microphone.", &[("app", &crate::app())])));
    }

    /// A show that took times is over: they are the slides' own now, with what was said over each.
    pub(super) fn shown(&mut self, what: For, taken: Vec<Taken>, cx: &mut Context<Self>) {
        if what == For::Seeing || taken.is_empty() {
            return;
        }
        let all: u64 = taken.iter().map(|t| t.ms as u64).sum();
        let svg = cx.svg_renderer();
        let made = cx.background_spawn(async move {
            taken
                .into_iter()
                .map(|t| {
                    let voice = t.voice.and_then(|file| {
                        let made = Brought::of(&file, &svg).map(|b| Brought { name: "narration.m4a".into(), ..b });
                        let _ = std::fs::remove_file(file);
                        made
                    });
                    (t.slide, t.ms, voice)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                let label = if what == For::Recording { "Record" } else { "Rehearse Timings" };
                this.as_one(label, |s| timed(s, made), cx);
                cx.emit(DeckEvent::Done(tf("The slides have their timings, {time} in all", &[("time", &media::said(all, false))])));
            });
        })
        .detach();
    }

    /// One of the show's commands that the engine has not. Whether it was one.
    pub(super) fn show_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        match cmd {
            "show.of" => {
                let name = with["show"].as_str().map(str::to_string);
                self.show_edit(move |s| (s.custom_show, s.range) = (name, None), cx);
            }
            "show.bars" => {
                let on = with["on"] == json!(true);
                self.show_edit(move |s| s.show_media_controls = on, cx);
            }
            "show.readonly" => {
                self.show_edit(|s| s.read_only = !s.read_only, cx);
            }
            "record.clear" => {
                let (times, all) = (with["times"] == json!(true), with["all"] == json!(true));
                self.as_one("Clear", |s| s.edit(|deck, sel| {
                    for (n, slide) in deck.slides.iter_mut().enumerate().filter(|(n, _)| all || *n == sel.slide) {
                        let _ = n;
                        clear(Arc::make_mut(slide), times);
                    }
                    Ok(())
                }).is_ok(), cx);
            }
            _ => return false,
        }
        true
    }

    fn show_edit(&mut self, f: impl FnOnce(&mut deckcraft_model::ShowSettings), cx: &mut Context<Self>) {
        self.as_one("Set Up Slide Show", |s| s.edit(|deck, _| {
            f(&mut deck.show);
            Ok(())
        }).is_ok(), cx);
    }

    /// What was typed in the cards of a show: its slides by their numbers (`1, 3-5`).
    pub(super) fn show_answered(&mut self, what: &Asked, typed: &[String], cx: &mut Context<Self>) {
        let n = self.deck().map_or(0, |d| d.slides.len());
        match what {
            Asked::Range => {
                let at = |i: usize| typed.get(i).and_then(|t| t.trim().parse::<u32>().ok()).filter(|v| (1..=n as u32).contains(v));
                if let (Some(a), Some(b)) = (at(0), at(1)) {
                    self.show_edit(move |s| (s.range, s.custom_show) = (Some((a.min(b), a.max(b))), None), cx);
                }
            }
            Asked::Show(which) => {
                let (name, slides) = (typed.first().map(|t| t.trim().to_string()).unwrap_or_default(), typed.get(1).map(|t| numbers(t, n)).unwrap_or_default());
                let was = which.and_then(|k| self.deck()?.custom_shows.get(k).map(|c| c.name.clone()));
                if name.is_empty() || slides.is_empty() {
                    return;
                }
                self.as_one("Custom Show", |s| s.edit(|deck, _| {
                    let ids = slides.iter().filter_map(|n| deck.slides.get(*n)).map(|s| s.id).collect();
                    let show = deckcraft_model::CustomShow { name: name.clone(), slides: ids };
                    // Another of the name is this one now.
                    let at = deck.custom_shows.iter().position(|c| Some(&c.name) == was.as_ref()).or(deck.custom_shows.iter().position(|c| c.name == name));
                    match at {
                        Some(at) => deck.custom_shows[at] = show,
                        None => deck.custom_shows.push(show),
                    }
                    if deck.show.custom_show == was && was.is_some() {
                        deck.show.custom_show = Some(name.clone());
                    }
                    Ok(())
                }).is_ok(), cx);
            }
            _ => {}
        }
    }

    pub(super) fn show_fields(&self, what: &Asked) -> Vec<(SharedString, String)> {
        let Some(deck) = self.deck() else { return Vec::new() };
        match what {
            Asked::Range => {
                let (a, b) = deck.show.range.unwrap_or((1, deck.slides.len() as u32));
                vec![(t("From").into(), a.to_string()), (t("To").into(), b.to_string())]
            }
            Asked::Show(which) => {
                let own = which.and_then(|n| deck.custom_shows.get(n));
                let name = own.map_or_else(|| tf("Custom Show {n}", &[("n", &(deck.custom_shows.len() + 1))]), |c| c.name.clone());
                let slides = own.map_or_else(|| self.chosen_slides(), |c| c.slides.iter().filter_map(|id| deck.slide_index(*id)).collect());
                vec![(t("Name").into(), name), (t("Slides").into(), said(&slides))]
            }
            _ => Vec::new(),
        }
    }

    fn chosen_slides(&self) -> Vec<usize> {
        let Some(st) = self.state() else { return Vec::new() };
        let all: Vec<usize> = st.doc.slides.iter().enumerate().filter(|(_, s)| st.selection.slides.contains(&s.id)).map(|(n, _)| n).collect();
        if all.is_empty() { vec![st.selection.slide] } else { all }
    }
}

/// Slides by their numbers, runs drawn together: `1, 3-5`.
fn said(slides: &[usize]) -> String {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for n in slides {
        match out.last_mut() {
            Some((_, to)) if *to + 1 == *n => *to = *n,
            _ => out.push((*n, *n)),
        }
    }
    out.into_iter().map(|(a, b)| if a == b { (a + 1).to_string() } else { format!("{}-{}", a + 1, b + 1) }).collect::<Vec<_>>().join(", ")
}

/// The slides a field names, in its order, of so many there are.
fn numbers(typed: &str, all: usize) -> Vec<usize> {
    let one = |t: &str| t.trim().parse::<usize>().ok().filter(|n| (1..=all).contains(n)).map(|n| n - 1);
    typed
        .split([',', '，', ';', '、', ' '])
        .filter(|t| !t.trim().is_empty())
        .flat_map(|t| match t.split_once(['-', '–']) {
            Some((a, b)) => match (one(a), one(b)) {
                (Some(a), Some(b)) if a <= b => (a..=b).collect(),
                (Some(a), Some(b)) => (b..=a).rev().collect(),
                _ => Vec::new(),
            },
            None => one(t).into_iter().collect(),
        })
        .collect()
}

/// What was taken of a slide goes: its time, or what was said over it.
fn clear(slide: &mut deckcraft_model::Slide, times: bool) {
    if times {
        if let Some(t) = slide.transition.as_mut() {
            (t.advance_after_ms, t.advance_on_click) = (None, true);
            if t.kind == "none" && t.sound.is_none() {
                slide.transition = None;
            }
        }
        return;
    }
    let gone: Vec<ShapeId> = slide.shapes.iter().filter(|s| matches!(&s.kind, ShapeKind::Media(m) if m.narration)).map(|s| s.id).collect();
    slide.shapes.retain(|s| !gone.contains(&s.id));
    slide.animations.retain(|a| !gone.contains(&a.shape));
}

/// Each slide given its time, and what was said over it in the stead of what was said before.
fn timed(s: &mut Session, taken: Vec<(usize, u32, Option<Brought>)>) -> bool {
    let at = s.active().map_or(0, |d| d.selection.slide);
    for (n, ms, voice) in taken {
        let _ = s.select(|_, sel| sel.slide = n);
        let _ = s.edit(|deck, _| {
            if let Some(slide) = deck.slides.get_mut(n).map(Arc::make_mut) {
                slide.transition.get_or_insert_with(Default::default).advance_after_ms = Some(ms);
                if voice.is_some() {
                    clear(slide, false);
                }
            }
            Ok(())
        });
        if let Some(voice) = voice {
            clips::put(s, voice, true);
        }
    }
    s.select(|_, sel| (sel.slide, sel.shapes) = (at, Vec::new())).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    /// A shape that goes to the next slide as the pointer comes over it, and at a press to a show of the deck's own.
    fn goes(s: &mut Session, over: bool, press: bool) {
        s.execute("show.customShow", &json!({"name": "Short", "slides": [0, 1]})).unwrap();
        let c = s.execute("shape.insert", &json!({"preset": "rect", "rect": [600, 150, 160, 60], "text": "Over"})).unwrap()["id"].as_u64().unwrap() as u32;
        s.edit(|d, sel| {
            use deckcraft_model::text::{Action, Hyperlink};
            let shape = Arc::make_mut(&mut d.slides[sel.slide]).shape_mut(ShapeId(c)).unwrap();
            shape.hover = over.then(|| Hyperlink { action: Action::NextSlide, tooltip: String::new(), highlight_click: true });
            shape.click = press.then(|| Hyperlink { action: Action::CustomShow { name: "Short".into() }, tooltip: String::new(), highlight_click: false });
            Ok(())
        })
        .unwrap();
    }

    fn chart_book() -> Vec<u8> {
        let mut s = Session::with_new();
        s.execute("insert.chart", &json!({"type": "column"})).unwrap();
        let text = String::from_utf8(deckcraft_pptx::write_chart(match &s.doc().unwrap().selected_shapes()[0].kind {
            ShapeKind::Chart(c) => c,
            _ => unreachable!(),
        }).into()).unwrap();
        super::super::chart::book(None, &text, None).unwrap()
    }

    /// A deck with one of everything the newer tools make, over the file named in `FILE_VIEW_FROM`, written to the one in `FILE_VIEW_DECK_ALL`, with the clips in `FILE_VIEW_CLIPS` (`:` between: a video, a sound, a `.wav`): to be opened in PowerPoint and looked at.
    #[test]
    fn a_deck_of_everything_to_look_at() {
        use super::super::{keep, masters, view};
        let (Some(from), Some(to), Some(clips)) = (std::env::var_os("FILE_VIEW_FROM"), std::env::var_os("FILE_VIEW_DECK_ALL"), std::env::var("FILE_VIEW_CLIPS").ok()) else { return };
        let bytes = std::fs::read(from).unwrap();
        let deck = deckcraft_pptx::import(&bytes).unwrap();
        let base = keep::Base::of(Arc::new(bytes), &deck).unwrap();
        let mut s = Session::new();
        s.add_document(DocState::new(deck, None, "x".into()));
        let clips: Vec<PathBuf> = clips.split(':').map(PathBuf::from).collect();
        let brought = |n: usize| {
            let probe = media::probe(&clips[n]).unwrap();
            let poster = if probe.video { media::still(&clips[n], 0).unwrap().0 } else { include_bytes!("../../tests/files/picture.png").to_vec() };
            Brought { name: clips[n].file_name().unwrap().to_string_lossy().to_string(), bytes: std::fs::read(&clips[n]).unwrap(), probe, poster: Some(poster) }
        };
        let run = |s: &mut Session, id: &str, p: Value| s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
        // A video, in turn, trimmed and faded.
        run(&mut s, "slide.new", json!({"layout": "titleOnly", "title": "Video"}));
        let id = clips::put(&mut s, brought(0), false).unwrap();
        s.edit(|d, sel| {
            if let Some(ShapeKind::Media(m)) = Arc::make_mut(&mut d.slides[sel.slide]).shape_mut(id).map(|x| &mut x.kind) {
                (m.trim_start_ms, m.trim_end_ms, m.fade_in_ms, m.fade_out_ms, m.loop_play, m.volume) = (1000, 2000, 500, 750, true, 0.5);
            }
            Ok(())
        })
        .unwrap();
        // A sound by itself, behind the slides after it; the slide with a sound of its own.
        run(&mut s, "slide.new", json!({"layout": "titleOnly", "title": "Sound"}));
        let id = clips::put(&mut s, brought(1), false).unwrap();
        let wav = std::fs::read(&clips[2]).unwrap();
        s.edit(|d, sel| {
            let sound = d.add_media("chime.wav", "audio/x-wav", wav);
            let slide = Arc::make_mut(&mut d.slides[sel.slide]);
            if let Some(ShapeKind::Media(m)) = slide.shape_mut(id).map(|x| &mut x.kind) {
                (m.play_across_slides, m.hide_while_not_playing, m.loop_play) = (true, true, true);
            }
            clips::begin_as(slide, id, clips::Begins::ByItself);
            slide.transition = Some(deckcraft_model::Transition { kind: "push".into(), option: "l".into(), sound: Some(sound), sound_loop: true, ..Default::default() });
            Ok(())
        })
        .unwrap();
        // What a shape does at a press on another, and one that goes round.
        run(&mut s, "slide.new", json!({"layout": "titleOnly", "title": "Motion"}));
        let a = run(&mut s, "shape.insert", json!({"preset": "ellipse", "rect": [120, 200, 120, 120]}))["id"].clone();
        let b = run(&mut s, "shape.insert", json!({"preset": "rect", "rect": [620, 200, 160, 90], "text": "Press"}))["id"].clone();
        run(&mut s, "animation.add", json!({"effect": "zoom", "class": "entrance", "ids": [a]}));
        run(&mut s, "animation.timing", json!({"index": 0, "trigger": b}));
        run(&mut s, "animation.add", json!({"effect": "shapes", "class": "path", "option": "circle", "ids": [b]}));
        run(&mut s, "animation.timing", json!({"index": 1, "repeat": 3}));
        run(&mut s, "animation.add", json!({"effect": "fillColor", "class": "emphasis", "ids": [b]}));
        // Said over a slide, with its time.
        let at = s.doc().unwrap().selection.slide;
        assert!(timed(&mut s, vec![(at, 4200, Some(brought(1)))]));
        let _ = s.select(|_, sel| sel.slide = at);
        // Shows, sections, guides.
        run(&mut s, "show.customShow", json!({"name": "Short", "slides": [0, 1]}));
        run(&mut s, "show.setup", json!({"loop": true}));
        run(&mut s, "section.add", json!({"name": "New things", "at": at - 2}));
        s.edit(|d, _| {
            view::put_guides(d, &[view::Guide { across: true, at: 270. }, view::Guide { across: false, at: 300. }]);
            Ok(())
        })
        .unwrap();
        masters::tests::with_a_layout(&mut s);
        // Each of the rest by itself, where a folder is named for them.
        if let Some(dir) = std::env::var_os("FILE_VIEW_PIECES") {
            let png = deckcraft_engine::cmd::base64_encode(include_bytes!("../../tests/files/picture.png"));
            type Piece = (&'static str, Box<dyn Fn(&mut Session)>);
            let photo = |with: Value| {
                let png = png.clone();
                Box::new(move |s: &mut Session| {
                    s.execute("insert.picture", &json!({"data": png, "rect": [60, 100, 110, 110]})).unwrap();
                    super::super::photo::tests::dressed(s, &with);
                }) as Box<dyn Fn(&mut Session)>
            };
            let all: Vec<Piece> = vec![
                ("sheet", Box::new(|s| assert!(super::super::puts::put_object(s, "book.xlsx", chart_book())))),
                ("text", Box::new(|s| assert!(super::super::puts::put_object(s, "notes.txt", b"A line of words.".to_vec())))),
                ("zoom", Box::new(|s| assert!(super::super::puts::put_zoom(s, 0)))),
                ("tone", photo(json!({"saturation": 0., "temperature": 8800., "brightness": 0.2}))),
                ("sketch", photo(json!({"artistic": "artisticPencilSketch"}))),
                ("recolor", photo(json!({"recolor": "dark:accent2"}))),
                ("charts", Box::new(|s| {
                    use super::super::ready;
                    for (n, kind) in ["column", "line", "pie", "bar", "scatter", "area"].iter().enumerate() {
                        s.execute("insert.chart", &json!({"type": kind, "rect": [20 + 310 * (n % 3), 10 + 260 * (n / 3), 300, 250]})).unwrap();
                        let (id, mut c) = match &s.doc().unwrap().selected_shapes()[0] {
                            Shape { id, kind: ShapeKind::Chart(c), .. } => (*id, (**c).clone()),
                            _ => unreachable!(),
                        };
                        ready::laid(&mut c, n as u64 + 1, ("Title".into(), "Axis".into()));
                        c.axis_titles.0 = c.axis_titles.0.map(|_| "Names".into());
                        ready::colored(&mut c, ["colorful", "accent1", "accent3", "accent2", "accent6", "accent5"][n]);
                        assert!(ready::put(s, id, c));
                    }
                })),
                ("things", Box::new(|s| super::super::things::tests::put_all(s))),
                (
                    "ink",
                    Box::new(|s| {
                        use super::super::inks::{step, tests::line};
                        use crate::ink::{Change, Drawing, Kind};
                        let place = u64::from(s.doc().unwrap().doc.slides[0].id.0);
                        let wave: Vec<(f64, f64)> = (0..60).map(|n| (120. + n as f64 * 8., 420. + (n as f64 / 5.).sin() * 30.)).collect();
                        // Each pen's is a drawing of its own, as the hand makes them.
                        for one in [line(Kind::Highlighter, 0xFFFF00, 6., &[(300., 232.), (640., 236.)]), line(Kind::Pen, 0xD0021B, 1.5, &wave)] {
                            step(s, place, vec![Change::Put(Drawing::new(place, vec![one]))], &|_| None);
                        }
                        step(s, place, vec![Change::Put(Drawing::new(place, vec![line(Kind::Pencil, 0x333333, 1., &[(100., 80.), (180., 140.), (240., 60.)])]))], &|_| None);
                    }),
                ),
                ("said", Box::new(|s| {
                    s.execute("comment.add", &json!({"text": "Why & how?\nTell."})).unwrap();
                    s.execute("comment.reply", &json!({"index": 0, "text": "So."})).unwrap();
                    s.execute("comment.add", &json!({"text": "Two"})).unwrap();
                    s.execute("comment.resolve", &json!({"index": 1, "resolved": true})).unwrap();
                })),
                ("table", Box::new(|s| {
                    use deckcraft_model::style::Dash;
                    s.execute("insert.table", &json!({"rows": 3, "cols": 3, "rect": [100, 80, 500, 240]})).unwrap();
                    s.execute("shape.effects", &json!({"shadow": "outer"})).unwrap();
                    s.edit(|deck, sel| {
                        let id = sel.shapes[0];
                        if let Some(ShapeKind::Table(t)) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)).map(|s| &mut s.kind) {
                            use deckcraft_engine::geom::Point;
                            let mut pen = super::super::pen::Pen::default().line;
                            (pen.width, pen.dash) = (Some(3.), Some(Dash::Preset { name: "dash".into() }));
                            let tall = |t: &deckcraft_model::Table| t.rows.iter().map(|r| r.height).collect::<Vec<_>>();
                            let h = tall(t);
                            assert!(super::super::pen::drawn(t, &h, Point::new(5., h[0] * 1.5), Point::new(160., h[0] * 1.5), &pen));
                            let h = tall(t);
                            assert!(super::super::pen::drawn(t, &h, Point::new(400., 2.), Point::new(400., 230.), &pen));
                            let (h, w) = (tall(t), t.width());
                            assert!(super::super::pen::drawn(t, &h, Point::new(w * 0.35, 1.), Point::new(w * 0.65, h[0]), &pen));
                            assert!(super::super::pen::erased(t, &h, Point::new(w / 3., h.iter().sum::<f64>() - 5.), Point::new(w / 3., h.iter().sum::<f64>() - 5.)));
                        }
                        Ok(())
                    })
                    .unwrap();
                })),
                ("over", Box::new(|s| goes(s, true, false))),
                ("press", Box::new(|s| goes(s, false, true))),
                ("sheets", Box::new(|s| {
                    assert!(super::super::puts::put_object(s, "book.xlsx", chart_book()));
                    assert!(super::super::puts::put_object(s, "notes.txt", b"A line of words.".to_vec()));
                    assert!(super::super::puts::put_zoom(s, 3));
                })),
            ];
            for (name, f) in all {
                let deck = deckcraft_pptx::import(&std::fs::read(std::env::var_os("FILE_VIEW_FROM").unwrap()).unwrap()).unwrap();
                let base = keep::Base::of(Arc::new(std::fs::read(std::env::var_os("FILE_VIEW_FROM").unwrap()).unwrap()), &deck).unwrap();
                let mut s = Session::new();
                s.add_document(DocState::new(deck, None, "x".into()));
                f(&mut s);
                let (out, _) = base.write(&s.doc().unwrap().doc, &Default::default(), "pptx").unwrap();
                std::fs::write(Path::new(&dir).join(format!("{name}.pptx")), out).unwrap();
            }
        }
        run(&mut s, "slide.new", json!({"layout": "titleOnly", "title": "Kept whole"}));
        let png = deckcraft_engine::cmd::base64_encode(include_bytes!("../../tests/files/picture.png"));
        for (n, with) in [json!({"saturation": 0., "temperature": 8800., "brightness": 0.2}), json!({"artistic": "artisticPencilSketch"}), json!({"recolor": "dark:accent2"}), json!({"sharpen": -0.5, "transparency": 0.3})].iter().enumerate() {
            run(&mut s, "insert.picture", json!({"data": png, "rect": [60 + 130 * n, 400, 110, 110]}));
            super::super::photo::tests::dressed(&mut s, with);
        }
        assert!(super::super::puts::put_object(&mut s, "表格 book.xlsx", chart_book()));
        assert!(super::super::puts::put_object(&mut s, "notes.txt", b"A line of words.".to_vec()));
        run(&mut s, "shape.setBounds", json!({"x": 60, "y": 150, "w": 144, "h": 108}));
        assert!(super::super::puts::put_zoom(&mut s, 0));
        run(&mut s, "shape.setBounds", json!({"x": 600, "y": 300, "w": 240, "h": 135}));
        goes(&mut s, true, true);
        let (out, _) = base.write(&s.doc().unwrap().doc, &Default::default(), "pptx").unwrap();
        std::fs::write(to, out).unwrap();
    }

    #[test]
    fn slides_are_named_by_their_numbers() {
        assert_eq!(said(&[0, 1, 2, 4, 3]), "1-3, 5, 4");
        assert_eq!(numbers("1-3, 5，4", 5), [0, 1, 2, 4, 3]);
        assert_eq!(numbers("3-1; 9 x 2", 5), [2, 1, 0, 1]);
        assert_eq!(numbers(&said(&[0, 1, 2, 4, 3]), 5), [0, 1, 2, 4, 3]);
    }

    #[test]
    fn what_is_recorded_is_the_slides_and_goes_again() {
        let mut s = Session::with_new();
        s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
        let voice = || Some(clips::tests::made(false));
        assert!(timed(&mut s, vec![(0, 4000, None), (1, 2500, voice())]));
        assert!(timed(&mut s, vec![(1, 3500, voice())]));
        let slide = |s: &Session, n: usize| s.doc().unwrap().doc.slides[n].clone();
        assert_eq!(slide(&s, 0).transition.as_ref().unwrap().advance_after_ms, Some(4000));
        let one = slide(&s, 1);
        assert_eq!((one.shapes.len(), one.animations.len(), one.transition.as_ref().unwrap().advance_after_ms), (1, 1, Some(3500)));
        assert!(matches!(&one.shapes[0].kind, ShapeKind::Media(m) if m.narration && m.hide_while_not_playing));
        let mut one = (*one).clone();
        clear(&mut one, false);
        clear(&mut one, true);
        assert!(one.shapes.is_empty() && one.animations.is_empty() && one.transition.is_none());
    }
}
