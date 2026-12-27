//! A page of HTML: the system's web view set over the pane's room, or where
//! there is none a picture of the page.

use super::*;

/// The smallest and the largest a page is drawn, 1 as it is.
const PAGE_SIZES: (f32, f32) = (0.25, 5.);

impl Pane {
    /// An HTML file as it reads is the system's web view, set over the
    /// pane's room: made when one shows, told of another file or of this
    /// one changed on the disk, moved with the pane, put out of sight
    /// while the window draws over its pages or its tab is behind another
    /// or it is turned to its markup, and let go with the file. Let go
    /// whenever its tab was left, it was read anew at each return: at its
    /// top, with what was typed in it gone. It shows the file as saved, not as its editor has it. Called at
    /// every draw. Where the system has no web view to give, the page
    /// is `html_fit`'s to draw.
    pub(crate) fn html_web_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown_as = |v: &FileView, raw: bool| (matches!(v.body, FileBody::Html(_)) && !raw).then_some(crate::html_web::Page::File);
        // Behind another tab, or turned to its words, the page waits out of
        // sight with its place and what was typed in it.
        let turned = self.raw && self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Html(_)) && self.html_web.as_ref().is_some_and(|web| web.file == v.path));
        if !self.showing() || turned {
            let Some(web) = self.html_web.as_mut().filter(|web| web.is_shown() || web.still().is_some()) else { return };
            web.show(false);
            if let Some(still) = web.let_go() {
                window.defer(cx, move |window, _| drop(window.drop_image(still)));
            }
            crate::sys::keys_to_window(window);
            return;
        }
        let Some((path, page, mtime)) = self.view.as_ref().and_then(|v| shown_as(v, self.raw).map(|page| (v.path.clone(), page, v.mtime))) else {
            // Let go, and the keyboard with it back to the window: a
            // click in the page had given it to the page.
            if let Some(mut web) = self.html_web.take() {
                if let Some(still) = web.let_go() {
                    window.defer(cx, move |window, _| drop(window.drop_image(still)));
                }
                crate::sys::keys_to_window(window);
            }
            return;
        };
        if self.html_web.is_none() && !self.html_web_none {
            let root = self.root();
            let me = cx.entity().downgrade();
            let to = window.to_async(cx);
            // Told from the web view's own callback, which may come while
            // the app is at something: answered once it is not.
            let told = move |said: crate::html_web::Said| {
                let me = me.clone();
                to.spawn(async move |cx| {
                    let _ = me.update(cx, |this, cx| this.page_said(said, cx));
                })
                .detach();
            };
            self.html_web = crate::html_web::Web::open(window, cx, &path, page.clone(), mtime, &root, told);
            self.html_web_none = self.html_web.is_none();
            if let Some(web) = self.html_web.as_ref().filter(|_| self.page_size != 1.) {
                web.zoom(self.page_size);
            }
        }
        let over = self.covered;
        let ground = cx.theme().background;
        let Some(web) = self.html_web.as_mut() else { return };
        web.look(cx.theme().mode.is_dark());
        if web.file != path || web.page != page || web.mtime != mtime {
            web.load(&path, page, mtime);
        }
        // Under what the window draws it is as anything else the pane draws.
        if let Some(under) = web.under() {
            web.show(true);
            under.set_background(ground, cx);
            return;
        }
        // Where it stands is the pane's to say as it is laid out
        // (`Web::placer`, in `file_pane`). Out of sight, the keyboard is
        // not left with it. While the window draws over it, a picture of
        // the page as it was on the screen stands in its place
        // (`Web::shoot`, drawn under it in `file_pane`): put out of sight
        // with nothing there, it left the pane blank under a menu. The
        // picture is drawn a frame before the page goes and kept a frame
        // after it comes back, so no frame has neither.
        let placed = web.is_placed();
        let mut let_go = None;
        let shown = if !over || !placed {
            if web.is_shown() || !placed {
                let_go = web.let_go();
            } else if web.still().is_some() {
                window.request_animation_frame();
            }
            placed && !over
        } else if !web.shot() {
            web.shoot(window);
            if web.still().is_some() {
                window.request_animation_frame();
            }
            web.still().is_some() && web.is_shown()
        } else {
            false
        };
        web.show(shown);
        if let Some(still) = let_go {
            window.defer(cx, move |window, _| drop(window.drop_image(still)));
        }
        if !shown {
            crate::sys::keys_to_window(window);
        }
    }

    /// What the page told the app.
    fn page_said(&mut self, said: crate::html_web::Said, cx: &mut Context<Self>) {
        use crate::html_web::Said;
        match said {
            Said::Press(press) => self.page_pressed(press, cx),
            Said::Found { total, at } => {
                self.page_found = Some((total, at));
                cx.notify();
            }
            // Through every size, held at 100% (`magnet.rs`).
            Said::Zoom(by) => {
                let to = match self.magnet.turn(self.page_size, by, &[1.], PAGE_SIZES) {
                    crate::magnet::To::Notch(_) => 1.,
                    crate::magnet::To::Size(to) => to,
                };
                self.page_zoom(to);
            }
            // Read anew, it has none of the marks a find put in it.
            Said::Ready => {
                if self.finder.open {
                    self.find_run(cx);
                }
            }
        }
    }

    /// The page drawn this many times as large.
    pub(crate) fn page_zoom(&mut self, to: f32) {
        self.page_size = to.clamp(PAGE_SIZES.0, PAGE_SIZES.1);
        if let Some(web) = &self.html_web {
            web.zoom(self.page_size);
        }
    }

    /// A step of it, or with none as it was.
    pub(crate) fn page_zoom_step(&mut self, closer: Option<bool>) {
        let to = closer.map_or(1., |closer| crate::reader::size_step(self.page_size, closer));
        self.page_zoom(to);
    }

    /// Whether a web page shows, as it reads.
    pub(crate) fn page_here(&self) -> bool {
        self.showing() && !self.raw && self.html_web.is_some() && self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Html(_)))
    }

    /// A right click in the page the web view shows: the app's menu there.
    fn page_pressed(&mut self, press: crate::html_web::Pressed, cx: &mut Context<Self>) {
        use crate::i18n::phrase;
        let Some(web) = self.html_web.as_ref().filter(|w| w.page == crate::html_web::Page::File) else { return };
        let at = web.spot(press.x, press.y, self.page_size);
        let mut items: Vec<(&'static str, MenuDo)> = Vec::new();
        let some = !press.words.trim().is_empty();
        if press.writes {
            if some {
                items.push((phrase("Cut"), MenuDo::Page("cut")));
                items.push((phrase("Copy"), MenuDo::Copy(press.words.clone())));
            }
            if cx.read_from_clipboard().is_some_and(|c| c.text().is_some()) {
                items.push((phrase("Paste"), MenuDo::Page("paste")));
            }
        } else if !press.link.is_empty() {
            items.extend(crate::links::items(&press.link, &press.name, ""));
        } else if some {
            items.push((phrase("Copy"), MenuDo::Copy(press.words.clone())));
        }
        if let Some(picture) = press.picture() {
            items.push((phrase("Copy Image"), MenuDo::CopyImage(picture)));
        }
        if !items.is_empty() {
            items.push(("", MenuDo::Rule));
        }
        items.push((phrase("Select All"), MenuDo::Page("all")));
        self.open_menu(at, items, cx);
    }

    /// The page's own right click, for a script (`pageright`).
    pub(crate) fn page_right(&self, x: f32, y: f32) {
        if let Some(web) = &self.html_web {
            web.press_right(x, y);
        }
    }

    /// A choice of that menu that is the page's own to do.
    pub(crate) fn page_edit(&mut self, what: &str, cx: &mut Context<Self>) {
        let Some(web) = self.html_web.as_ref() else { return };
        match what {
            "cut" => web.edit("cut", None),
            "paste" => {
                if let Some(words) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    web.edit("insertText", Some(&words));
                }
            }
            _ => web.edit("selectAll", None),
        }
    }

    /// An HTML file is drawn as a page off the main thread
    /// (`html_shot::shoot`) and shown as pictures, so it is drawn again
    /// when what it was drawn for is no longer so: the words (the file
    /// changed, or its editor's text came back), the pane's width, the
    /// screen's pixels. New words are drawn at once; a width waits until
    /// it has stood still a moment. The last pictures show until the new
    /// are in, and before the first the page reads as plain words.
    /// Called at every draw.
    pub(crate) fn html_fit(&mut self, cx: &mut Context<Self>) {
        let Some((path, text)) = self.view.as_ref().filter(|_| !self.raw).and_then(|v| match &v.body {
            FileBody::Html(text) => Some((v.path.clone(), text.clone())),
            _ => None,
        }) else {
            self.html_fit_at = None;
            return;
        };
        // The web view shows it, where there is one.
        if self.html_web.is_some() || !self.html_web_none {
            return;
        }
        let want = self.html_want.get().round();
        if want <= 0. || self.html_busy {
            return;
        }
        let key: HtmlKey = (path.clone(), html_hash(&text), want as u32, (self.ui_scale * 100.) as u32);
        let have = self.html_shot.as_ref().map(|(k, _)| k);
        if have == Some(&key) {
            self.html_fit_at = None;
            return;
        }
        const STILL: Duration = Duration::from_millis(280);
        // Other words are drawn at once; a width, once it stands still.
        let fresh = have.is_none_or(|k| (&k.0, k.1) != (&key.0, key.1));
        let waited = matches!(&self.html_fit_at, Some((k, at)) if *k == key && at.elapsed() >= STILL);
        if fresh || waited {
            self.html_fit_at = None;
            self.html_busy = true;
            let scale = self.ui_scale;
            cx.spawn(async move |this, cx| {
                let from = path.clone();
                let got = cx.background_executor().spawn(async move { crate::html_shot::shoot(&text, &from, want, scale) }).await;
                let _ = this.update(cx, |this, cx| {
                    this.html_busy = false;
                    if let Ok(shot) = got {
                        this.html_shot = Some((key, std::sync::Arc::new(shot)));
                    }
                    cx.notify();
                });
            })
            .detach();
        } else if !matches!(&self.html_fit_at, Some((k, _)) if *k == key) {
            self.html_fit_at = Some((key, std::time::Instant::now()));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(STILL + Duration::from_millis(20)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
    }
}
