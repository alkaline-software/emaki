//! The least a product writes to show files: a window with one file in it,
//! its tools those of `BASIC`.
//!
//!     cargo run --locked -p file-view --example one_file -- <file> [all]
//!
//! For a script, `ONE_FILE_GO` has steps, one after another
//! (`wait=900;click=300,200;shot=/tmp/a.png;quit`), of `Viewer::step` and
//! `press`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use file_view::menu::MenuDo;
use file_view::pane::{Pane, PaneEvent};
use file_view::scroll::{router, Scrollers};
use file_view::{Host, Kept, Settings, Tools, Viewer, ViewerEvent};
use gpui::*;
use gpui_component::{ActiveTheme as _, Root};

/// What differs from one product to the next. Nothing is remembered here from
/// one run to another.
struct Here {
    kept: RefCell<Kept>,
    tools: Tools,
}

impl Host for Here {
    fn kept(&self) -> Kept {
        self.kept.borrow().clone()
    }

    fn keep(&self, kept: Kept) {
        *self.kept.borrow_mut() = kept;
    }

    fn tools(&self) -> Tools {
        self.tools
    }
}

/// The file browser's side, for a tool that asks for a picture.
impl file_browser::Host for Here {
    fn app(&self) -> &'static str {
        "One File"
    }

    fn language(&self) -> &'static str {
        file_view::i18n::lang()
    }

    fn hold(&self) -> PathBuf {
        home().join("held")
    }

    fn trash(&self, _: &std::path::Path) -> Result<(), String> {
        Err("nothing is thrown away here".into())
    }

    fn reveal(&self, path: &std::path::Path) {
        file_view::sys::reveal(path);
    }

    fn kept(&self) -> file_browser::Kept {
        Default::default()
    }

    fn keep(&self, _: file_browser::Kept, _: &mut App) {}
}

fn home() -> PathBuf {
    std::env::temp_dir().join("one-file")
}

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        Ok(file_view::load(path).or_else(|| icons::load(path)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(icons::list(path).into_iter().map(Into::into).collect())
    }
}

struct Window1 {
    viewer: Entity<Viewer>,
    scrollers: Rc<Scrollers>,
    focus: FocusHandle,
}

impl Window1 {
    fn new(file: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let scrollers = Rc::new(Scrollers::default());
        let viewer = cx.new(|cx| Viewer::new(scrollers.clone(), window, cx));
        cx.observe(&viewer, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&viewer, |_, _, ev: &ViewerEvent, _| match ev {
            ViewerEvent::Bad(words) => eprintln!("{words}"),
            // How large words are is a setting; there are none here.
            ViewerEvent::Made { words, .. } => eprintln!("{words}"),
            ViewerEvent::Size { .. } | ViewerEvent::Navigation => {}
        })
        .detach();
        let drafts = file_view::drafts::load().remove(&file);
        let pane = cx.new(|cx| Pane::open(&file, scrollers.clone(), drafts, window, cx));
        cx.observe(&pane, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&pane, |_, _, ev: &PaneEvent, _| match ev {
            PaneEvent::Bad(words) => eprintln!("{words}"),
            PaneEvent::Open(path) => eprintln!("asked for {}", path.display()),
            _ => {}
        })
        .detach();
        viewer.update(cx, |v, cx| v.show(Some(pane), window, cx));
        Self { viewer, scrollers, focus: cx.focus_handle() }
    }

    /// A script's steps.
    fn go(&self, steps: String, window: &Window, cx: &mut Context<Self>) {
        // A window under another is not drawn.
        file_view::sys::keep_on_top(window);
        let viewer = self.viewer.clone();
        cx.spawn_in(window, async move |_, cx| {
            for step in steps.split(';').map(str::to_string) {
                let (what, with) = step.split_once('=').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((step, String::new()));
                if what == "wait" {
                    cx.background_executor().timer(Duration::from_millis(with.parse().unwrap_or(200))).await;
                    continue;
                }
                let viewer = viewer.clone();
                let _ = cx.update(move |window, cx| {
                    let handle = window.window_handle();
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| match what.as_str() {
                            "quit" => cx.quit(),
                            "shot" => {
                                if let Err(e) = file_view::sys::shoot_window(window, with.as_ref()) {
                                    eprintln!("{e}");
                                }
                            }
                            "key" => {
                                let os = cx.platform_info().os;
                                for stroke in with.split(' ').filter_map(|k| Keystroke::parse_with_os(k, os).ok()) {
                                    window.dispatch_keystroke(stroke, cx);
                                }
                            }
                            _ if viewer.update(cx, |v, cx| v.step(&what, &with, window, cx)) => {}
                            _ => file_view::press(&what, &with.split(',').filter_map(|n| n.trim().parse().ok()).collect::<Vec<f32>>(), window, cx),
                        });
                    });
                });
            }
        })
        .detach();
    }
}

impl Render for Window1 {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        file_view::widgets::drawing(window, cx);
        self.scrollers.begin();
        let room = window.viewport_size();
        let file = self.viewer.update(cx, |v, cx| v.draw(f32::from(room.width), f32::from(room.height), false, window, cx));
        let over = self.viewer.update(cx, |v, cx| v.over(window, cx));
        Viewer::serve(&self.viewer, div().id("window"))
            .key_context("Window")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(router(&self.scrollers, cx.entity_id()))
            .child(file)
            .children(over)
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(file) = args.next().map(PathBuf::from).and_then(|p| std::path::absolute(p).ok()) else {
        eprintln!("usage: one_file <file> [all]");
        std::process::exit(2);
    };
    let tools = if args.next().as_deref() == Some("all") { Tools::All } else { file_view::BASIC };
    // Who this is, before anything is read; the cursors, before the app runs.
    file_core::install(file_core::Product { name: "One File", version: "0", root: home });
    cursors::install();
    gpui_platform::application().with_assets(Assets).run(move |cx| {
        gpui_component::init(cx);
        file_view::i18n::set(&std::env::var("ONE_FILE_LANG").unwrap_or_default());
        let here = Rc::new(Here { kept: Default::default(), tools });
        file_browser::install(here.clone(), cx);
        cx.bind_keys(file_browser::key_bindings());
        file_view::install(here, cx);
        file_view::pane::set(Settings::default(), cx);
        // Its keys: the commands', with those chosen in place of their own,
        // and the panes' others.
        let keys = file_view::shortcuts::bindings(cx);
        cx.bind_keys(keys);
        cx.bind_keys([KeyBinding::new("secondary-s", file_view::Save, None), KeyBinding::new("secondary-f", file_view::FindHere, None)]);
        cx.bind_keys(file_view::key_bindings());
        // A field's right click is answered by the product, in a menu of its
        // own (`menu::Menus`); here its choices are let be.
        let _ = |items: Vec<(&'static str, MenuDo)>| items;
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1000.), px(720.)), cx))), ..Default::default() };
        let opened = cx.open_window_sync(options, |window, cx| {
            let view = cx.new(|cx| Window1::new(file, window, cx));
            if let Ok(steps) = std::env::var("ONE_FILE_GO") {
                view.update(cx, |v, cx| v.go(steps, window, cx));
            }
            cx.new(|cx| Root::new(view, window, cx))
        });
        if let Err(e) = opened {
            eprintln!("the window did not open: {e}");
            cx.quit();
        }
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
