//! For a script: the file showing taken to a state by its name, and the
//! pointer's events (`docs/probing.md` of the product).

use super::*;

impl Viewer {
    /// Every tool of the Office file showing, page by page, by id and name.
    pub fn tools_there_are(&self, cx: &App) -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
        use crate::ribbon::Ribbon as _;
        let Some(p) = self.pane.as_ref().map(|p| p.read(cx)) else { return Vec::new() };
        if let Some(word) = p.word_here() {
            return word.read(cx).there_are();
        }
        if let Some(deck) = p.deck() {
            return deck.read(cx).there_are();
        }
        p.grid().map(|g| g.read(cx).there_are()).unwrap_or_default()
    }

    /// A tool of the Office file showing pressed by its id.
    fn probe_tool(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ribbon::Ribbon as _;
        let Some(pane) = self.pane.clone() else { return };
        if let Some(word) = pane.read(cx).word_here() {
            word.update(cx, |w, cx| w.press_folded("tools", id, window, cx));
        } else if let Some(deck) = pane.read(cx).deck().cloned() {
            deck.update(cx, |d, cx| d.press_folded("tools", id, window, cx));
        } else if let Some(grid) = pane.read(cx).grid().cloned() {
            grid.update(cx, |g, cx| g.press_folded("tools", id, window, cx));
        }
    }

    /// One step of a script's: whether it is one of a file's.
    pub fn step(&mut self, what: &str, with: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match what {
            "contents" => self.toggle_contents(cx),
            "raw" => self.toggle_raw(cx),
            "save" => self.save(window, cx),
            "export" => self.export_step(with, window, cx),
            // What the engine refuses of all the tools here run.
            "tools" if with == "try" => {
                if let Some(word) = self.pane.as_ref().and_then(|p| p.read(cx).word_here()) {
                    word.read(cx).refused().iter().for_each(|line| eprintln!("refused: {line}"));
                }
            }
            "rows" => {
                let Some(p) = self.pane.as_ref().map(|p| p.read(cx)) else { return true };
                let told = match (p.word_here(), p.deck(), p.grid()) {
                    (Some(word), ..) => crate::ribbon::told(word.read(cx), cx),
                    (_, Some(deck), _) => crate::ribbon::told(deck.read(cx), cx),
                    (.., Some(grid)) => crate::ribbon::told(grid.read(cx), cx),
                    _ => crate::ribbon::told(p, cx),
                };
                told.iter().for_each(|line| println!("{line}"));
            }
            "tools" => {
                for (page, tools) in self.tools_there_are(cx) {
                    println!("{page}: {}", tools.iter().map(|(id, name)| format!("{id} ({name})")).collect::<Vec<_>>().join(", "));
                }
            }
            // A tool pressed by its id, a page of tools by its place
            // (`tool=page:2`, `tool=word-toc`), and a command of the
            // engine's with what it is given (`does=insert.table {"rows":3,"cols":3}`).
            "tool" => self.probe_tool(with, window, cx),
            "does" => {
                let (cmd, given) = with.split_once(' ').unwrap_or((with, "{}"));
                use crate::ribbon::Ribbon as _;
                let given = serde_json::from_str(given).unwrap_or_default();
                let Some(pane) = self.pane.clone() else { return true };
                if let Some(word) = pane.read(cx).word_here() {
                    word.update(cx, |w, cx| w.command(cmd, given, cx));
                } else if let Some(deck) = pane.read(cx).deck().cloned() {
                    deck.update(cx, |d, cx| d.command(cmd, given, cx));
                } else if let Some(grid) = pane.read(cx).grid().cloned() {
                    grid.update(cx, |g, cx| g.command(cmd, given, cx));
                }
            }
            "find" => self.find(with == "replace", window, cx),
            "type" | "scroll" | "saveas" | "compose" | "pageright" | "peek" => {
                let Some(pane) = self.pane.clone() else { return true };
                match what {
                    "type" => pane.update(cx, |p, cx| p.type_in(&with.replace("\\n", "\n"), window, cx)),
                    "scroll" => {
                        if let Ok(y) = with.parse::<f32>() {
                            pane.read(cx).scroller().set_offset(point(px(0.), px(-y)));
                        }
                    }
                    // To a path, with no panel asked for it.
                    "saveas" => drop(pane.update(cx, |p, cx| p.save_as(Path::new(with), cx))),
                    // Letters an input method has not decided on yet.
                    "compose" => {
                        if let Some(word) = pane.read(cx).word_here() {
                            word.update(cx, |w, cx| EntityInputHandler::replace_and_mark_text_in_range(w, None, with, None, window, cx));
                        } else if let Some(page) = pane.read(cx).rendered() {
                            page.update(cx, |e, cx| EntityInputHandler::replace_and_mark_text_in_range(e, None, with, None, window, cx));
                        } else if let Some(deck) = pane.read(cx).deck().cloned() {
                            deck.update(cx, |d, cx| EntityInputHandler::replace_and_mark_text_in_range(d, None, with, None, window, cx));
                        } else if let Some(grid) = pane.read(cx).grid().cloned() {
                            let field = grid.read(cx).written_in();
                            field.update(cx, |s, cx| {
                                s.focus(window, cx);
                                EntityInputHandler::replace_and_mark_text_in_range(s, None, with, None, window, cx)
                            });
                        } else if let Some(state) = pane.read(cx).editor.as_ref().map(|ed| ed.state.clone()) {
                            state.update(cx, |s, cx| EntityInputHandler::replace_and_mark_text_in_range(s, None, with, None, window, cx));
                        }
                    }
                    // A right click in the web page showing, at a place in it.
                    "pageright" => {
                        if let Some((x, y)) = with.split_once(',') {
                            pane.update(cx, |p, _| p.page_right(x.parse().unwrap_or(0.), y.parse().unwrap_or(0.)));
                        }
                    }
                    _ => pane.update(cx, |p, cx| p.open_peek(with.parse().unwrap_or(0), point(px(120.), px(200.)), cx)),
                }
            }
            // How long a letter typed in the middle of the text takes to be
            // drawn, and a flick of the page: the middle of so many, and the
            // longest (`bench=40`).
            "bench" => {
                let times: usize = with.parse().unwrap_or(40);
                let Some(pane) = self.pane.clone() else { return true };
                cx.defer_in(window, move |_, window, cx| bench(pane, times, window, cx));
            }
            // The words the clipboard is given, and what it holds.
            "clip" => cx.write_to_clipboard(gpui::ClipboardItem::new_string(with.replace("\\n", "\n").replace("\\t", "\t"))),
            "clipboard" => eprintln!("clipboard: {:?} {:?}", cx.read_from_clipboard().map(|i| (i.text(), i.entries().len())), crate::looks::said()),
            // The caret stands lit though the window is behind another app's,
            // so every picture has it.
            "lit" => LIT.set(true),
            // What is held down through the presses and drags after it
            // (`held=alt+shift`), till `held=`.
            "held" => HELD.set(Modifiers {
                alt: with.contains("alt"),
                shift: with.contains("shift"),
                control: with.contains("ctrl"),
                platform: with.contains("cmd"),
                function: false,
            }),
            _ => return self.pane.clone().is_some_and(|p| p.update(cx, |p, cx| p.step(what, with, window, cx))),
        }
        cx.notify();
        true
    }
}

fn bench(pane: Entity<Pane>, times: usize, window: &mut Window, cx: &mut Context<Viewer>) {
    let (handle, viewer) = (window.window_handle(), cx.weak_entity());
    cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, cx| {
            let Some(editor) = pane.read(cx).rendered() else { return eprintln!("bench: nothing written in as it reads") };
            editor.update(cx, |e, cx| {
                window.focus(&e.keyboard(), cx);
                let (text, mid) = (e.text(), e.text().len() / 2);
                let at = text[mid..].find(". ").map_or(mid, |n| mid + n);
                e.set_selection_bytes(at..at, cx);
            });
            window.draw(cx).clear(cx);
            let said = |what: &str, mut took: Vec<f64>| {
                took.sort_by(f64::total_cmp);
                eprintln!("bench {what}: {:.1} ms, {:.1} at most", took[took.len() / 2], took[took.len() - 1]);
            };
            let mut typed = Vec::new();
            for _ in 0..times {
                let at = std::time::Instant::now();
                editor.update(cx, |e, cx| EntityInputHandler::replace_text_in_range(e, None, "x", window, cx));
                window.draw(cx).clear(cx);
                typed.push(at.elapsed().as_secs_f64() * 1000.);
            }
            said("a letter", typed);
            let scroll = pane.read(cx).scroller();
            let mut moved = Vec::new();
            for _ in 0..times {
                let at = std::time::Instant::now();
                scroll.set_offset(scroll.offset() - point(px(0.), px(400.)));
                pane.update(cx, |_, cx| cx.notify());
                window.draw(cx).clear(cx);
                moved.push(at.elapsed().as_secs_f64() * 1000.);
            }
            said("a flick", moved);
            // The file opened anew, to its first drawing with words in it.
            let path = pane.read(cx).path.clone();
            let mut opened = Vec::new();
            for _ in 0..5 {
                let at = std::time::Instant::now();
                let scrollers = pane.read(cx).scrollers.clone();
                let again = cx.new(|cx| Pane::open(&path, scrollers, None, window, cx));
                let _ = viewer.update(cx, |v, cx| v.show(Some(again.clone()), window, cx));
                window.draw(cx).clear(cx);
                let drawn = again.read(cx).rendered().is_some_and(|e| e.read(cx).tall() > 1.);
                if drawn {
                    opened.push(at.elapsed().as_secs_f64() * 1000.);
                }
            }
            match opened.is_empty() {
                true => eprintln!("bench opened: not in one draw"),
                false => said("opened", opened),
            }
            let _ = viewer.update(cx, |v, cx| v.show(Some(pane.clone()), window, cx));
        });
    });
}

/// Whether a script asked for the caret to stand lit.
pub fn lit() -> bool {
    LIT.get()
}

thread_local! {
    static LIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static HELD: std::cell::Cell<Modifiers> = const { std::cell::Cell::new(Modifiers { control: false, alt: false, shift: false, platform: false, function: false }) };
}

/// ⌘ alone, which is Ctrl off a Mac.
fn command() -> Modifiers {
    Modifiers { platform: cfg!(target_os = "macos"), control: !cfg!(target_os = "macos"), ..Default::default() }
}

/// The pointer's events at a point, as the system gives them: a press, two,
/// one of the right button, or the wheel (`wheel=x,y,by`, or `x,y,by,across`),
/// with ⌘ held for `zoomwheel`.
pub fn press(what: &str, n: &[f32], window: &mut Window, cx: &mut App) {
    // ⌘ alone held down, till a key is pressed or it is let go (`hold=0`).
    if what == "hold" {
        let modifiers = if n.first() == Some(&0.) { Modifiers::default() } else { command() };
        window.dispatch_event(PlatformInput::ModifiersChanged(ModifiersChangedEvent { modifiers, ..Default::default() }), cx);
        return;
    }
    let &[x, y, ..] = n else { return };
    let position = point(px(x), px(y));
    if !["move", "release"].contains(&what) {
        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, modifiers: HELD.get(), ..Default::default() }), cx);
    }
    if what == "wheel" || what == "zoomwheel" {
        let modifiers = if what == "wheel" { Modifiers::default() } else { command() };
        let delta = ScrollDelta::Pixels(point(px(-n.get(3).copied().unwrap_or(0.)), px(-n.get(2).copied().unwrap_or(120.))));
        window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position, delta, modifiers, ..Default::default() }), cx);
        return;
    }
    if what == "drag" {
        // From one point to another by steps, with the button held.
        let to = point(px(n.get(2).copied().unwrap_or(x)), px(n.get(3).copied().unwrap_or(y)));
        window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { position, button: MouseButton::Left, click_count: 1, modifiers: HELD.get(), ..Default::default() }), cx);
        // What follows a drag hears of it once a frame has been drawn with
        // the press in it.
        for step in 1..=8 {
            window.draw(cx).clear(cx);
            let at = position + (to - position) * (step as f32 / 8.);
            window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: Some(MouseButton::Left), modifiers: HELD.get(), ..Default::default() }), cx);
        }
        window.draw(cx).clear(cx);
        if n.get(4).is_none() {
            window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { position: to, button: MouseButton::Left, click_count: 1, modifiers: HELD.get(), ..Default::default() }), cx);
        }
        return;
    }
    if what == "pinch" {
        window.dispatch_event(PlatformInput::Pinch(PinchEvent { position, delta: n.get(2).copied().unwrap_or(0.2), ..Default::default() }), cx);
        return;
    }
    // A drag a step at a time, so the window draws between (`press=x,y` or
    // `press=x,y,2` for a second click, `move=x,y`, `release=x,y`).
    let click_count = n.get(2).map_or(1, |n| *n as usize);
    match what {
        "hover" => return,
        "press" => return drop(window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { position, button: MouseButton::Left, click_count, modifiers: HELD.get(), ..Default::default() }), cx)),
        "move" => return drop(window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: Some(MouseButton::Left), modifiers: HELD.get(), ..Default::default() }), cx)),
        "release" => return drop(window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { position, button: MouseButton::Left, click_count, modifiers: HELD.get(), ..Default::default() }), cx)),
        _ => {}
    }
    let button = if what == "right" { MouseButton::Right } else { MouseButton::Left };
    for click_count in 1..=if what == "double" { 2 } else { 1 } {
        window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { position, button, click_count, modifiers: HELD.get(), ..Default::default() }), cx);
        window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { position, button, click_count, modifiers: HELD.get(), ..Default::default() }), cx);
    }
}
