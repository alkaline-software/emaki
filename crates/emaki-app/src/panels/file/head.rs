//! The head over the file beside the conversation, one row for all that is
//! done to the file as a whole: its icon, its name, where it is and its size,
//! then Save, Undo and Redo, and at the right end the two ways it is seen, its
//! find, Export, Open, Reveal, Enlarge and Close. The tools under it are the words'
//! alone (`file_view::Acts::Apart`).
//!
//! The pane is dragged to any width, so what stands in the row is worked out
//! before it is drawn (`plan`): each thing gives way in its turn, and what has
//! no room is in the list of a More button.

use file_view::office_ui::{strip_button, Lit};
use file_view::ribbon::{measure, measure_in};
use file_view::widgets::chosen;
use file_view::ActsHere;

use super::*;

/// The room at the row's two ends, and the icon with the gap after it.
const LEAD: f32 = 12.;
const TRAIL: f32 = 6.;
const ICON: f32 = 16. + 7.;
/// A button and the gap after it.
const BUTTON: f32 = 24.;
const STEP: f32 = BUTTON + 2.;
/// Between two things said, and the line after them with its room.
const GAP: f32 = 7.;
const RULE: f32 = 17.;
/// What is always bare between the two ends of the row.
const BARE: f32 = 8.;
/// The widest a name is shown: past it, it is cut before its extension.
const NAME_MOST: f32 = 220.;
/// The least a cut name has while something else can still give way.
const NAME_LEAST: f32 = 96.;
/// The least of the folder worth saying.
const FOLDER_LEAST: f32 = 40.;
const FOLDER_MOST: f32 = 140.;

/// What the row would say and hold with all the room there is.
#[derive(Clone, Copy, Default)]
struct Wants {
    name: f32,
    folder: f32,
    size: f32,
    writes: bool,
    ways: bool,
    finds: bool,
    exports: bool,
}

/// What stands in the row, in so much room.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plan {
    folder: bool,
    size: bool,
    /// Export, Open and Reveal, Undo and Redo, the find, Enlarge: each in the row, or
    /// in More's list.
    apps: bool,
    history: bool,
    find: bool,
    enlarge: bool,
}

/// The order things give way in.
const GIVING: [Plan; 7] = {
    let all = Plan { folder: true, size: true, apps: true, history: true, find: true, enlarge: true };
    let folder = Plan { folder: false, ..all };
    let size = Plan { size: false, ..folder };
    let apps = Plan { apps: false, ..size };
    let history = Plan { history: false, ..apps };
    let find = Plan { find: false, ..history };
    [all, folder, size, apps, history, find, Plan { enlarge: false, ..find }]
};

/// How much of each thing is there, on its way and at rest.
#[derive(Clone, Copy)]
struct There {
    writes: f32,
    ways: f32,
    finds: f32,
    exports: f32,
    size: f32,
    apps: f32,
    history: f32,
    find: f32,
    enlarge: f32,
}

impl There {
    /// Export, Open and Reveal.
    fn apps_w(&self) -> f32 {
        (2. + self.exports) * STEP * self.apps
    }

    /// What everything but the name and the folder takes.
    fn taken(&self, wants: &Wants) -> f32 {
        ICON + BARE
            + self.size * wants.size
            + self.writes * (RULE + STEP + 2. * STEP * self.history)
            + self.ways * (file_view::ways_w() + 4.)
            + self.finds * self.find * STEP
            + self.apps_w()
            + STEP * (1. - self.apps)
            + STEP * self.enlarge
            + BUTTON
    }
}

impl Wants {
    fn name_whole(&self) -> f32 {
        self.name.min(NAME_MOST)
    }

    fn at_rest(&self, plan: &Plan) -> f32 {
        let is = |on: bool| if on { 1. } else { 0. };
        There { writes: is(self.writes), ways: is(self.ways), finds: is(self.finds), exports: is(self.exports), size: is(plan.size), apps: is(plan.apps), history: is(plan.history), find: is(plan.find), enlarge: is(plan.enlarge) }.taken(self)
    }
}

/// The first of `GIVING` with room for the name: whole while its folder or its
/// size could still go, and `NAME_LEAST` of it after that.
fn plan(wants: &Wants, room: f32) -> Plan {
    let fits = |p: &&Plan| {
        let left = room - wants.at_rest(p);
        let whole = wants.name_whole();
        match (p.folder, p.size) {
            (true, _) => left >= whole + if wants.folder > 0. { wants.folder.min(FOLDER_LEAST) + GAP } else { 0. },
            (_, true) => left >= whole,
            _ => left >= whole.min(NAME_LEAST),
        }
    };
    *GIVING.iter().find(fits).unwrap_or(&GIVING[GIVING.len() - 1])
}

/// A name in two: what may be cut, and the extension with its dot, which is
/// always said.
fn parts(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(at) if at > 0 && (2..=12).contains(&(name.len() - at)) && !name[at..].contains(' ') => name.split_at(at),
        _ => (name, ""),
    }
}

/// The name in so much room: whole, or cut before its extension with as much
/// of its beginning as fits.
fn cut(name: &str, room: f32, wide: impl Fn(&str) -> f32) -> String {
    if wide(name) <= room {
        return name.into();
    }
    let (stem, ext) = parts(name);
    let ends: Vec<usize> = stem.char_indices().map(|(at, c)| at + c.len_utf8()).collect();
    let short = |n: usize| format!("{}…{ext}", stem[..ends[n]].trim_end());
    // The most letters that fit, and never fewer than one.
    let (mut least, mut most) = (0, ends.len().saturating_sub(1));
    while least < most {
        let mid = (least + most).div_ceil(2);
        if wide(&short(mid)) <= room { least = mid } else { most = mid - 1 }
    }
    short(least)
}

/// What More's list asks for that the file's row in the tree has not.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum HeadDo {
    Undo,
    Redo,
    Find,
    Export,
    Print,
    Enlarge,
}

impl HeadDo {
    pub(crate) fn icon(self) -> &'static str {
        match self {
            HeadDo::Undo => "icons/arrow-back-up.svg",
            HeadDo::Redo => "icons/arrow-forward-up.svg",
            HeadDo::Find => "icons/search.svg",
            HeadDo::Export => "icons/file-export.svg",
            HeadDo::Print => "icons/printer.svg",
            HeadDo::Enlarge => "icons/maximize.svg",
        }
    }
}

/// So much of something in the row: as it goes it narrows and fades.
fn part(share: f32, wide: f32, d: impl FnOnce() -> AnyElement) -> Option<AnyElement> {
    match share {
        s if s <= 0.02 => None,
        s if s >= 1. => Some(div().flex_shrink_0().w(px(wide)).child(d()).into_any_element()),
        s => Some(div().flex_shrink_0().w(px(wide * s)).overflow_hidden().opacity(s).child(d()).child(file_view::widgets::next_frame()).into_any_element()),
    }
}

impl Workbench {
    pub(crate) fn file_head_do(&mut self, what: HeadDo, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            HeadDo::Undo | HeadDo::Redo => self.file_viewer.update(cx, |v, cx| v.undo(what == HeadDo::Redo, window, cx)),
            HeadDo::Find => self.file_viewer.update(cx, |v, cx| v.find(false, window, cx)),
            HeadDo::Export => self.file_viewer.update(cx, |v, cx| v.export(window, cx)),
            HeadDo::Print => self.file_viewer.update(cx, |v, cx| v.print(window, cx)),
            HeadDo::Enlarge => self.file_enlarge(window, cx),
        }
    }

    /// The head, `w` wide. Asked after the file is drawn, which is what says
    /// what can be done to it.
    pub(super) fn file_head(&self, v: &FileView, w: f32, leaving: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = file_view::look::on_chrome(cx.theme());
        let name = v.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let folder = v.rel.strip_suffix(&name).unwrap_or("").trim_end_matches(['/', '\\']).to_string();
        let viewer = self.file_viewer.clone();
        let shown = matches!(&v.shown, Shown::Pane(pane) if viewer.read(cx).pane() == Some(pane));
        let here = if shown { viewer.update(cx, |v, cx| v.acts(cx)) } else { ActsHere::default() };
        let dirty = !leaving && self.file_dirty(cx);
        // Deleted by another program, with its words kept here: its name is
        // struck where it stands.
        let gone = matches!(&v.shown, Shown::Pane(pane) if pane.read(cx).on_disk(cx) == file_view::pane::OnDisk::Gone);
        // An SVG is a picture and a text, which are two panes here.
        let raw = if is_svg(&v.path) { Some(self.file_svg_raw) } else { here.raw };

        let said = |words: &str, cx: &App| measure(words, 12., FontWeight::SEMIBOLD, cx);
        // The file's on disk, said with changes not saved too: gone while
        // there were some, it took Save from under the pointer at a letter
        // typed. A save makes it another number, in the room it had.
        let size = human_size(v.size);
        let small = |words: &str, family: SharedString, cx: &App| if words.is_empty() { 0. } else { measure_in(family, words, 10.5, FontWeight::NORMAL, cx) };
        let folder_w = small(&folder, theme.mono_font_family.clone(), cx).min(FOLDER_MOST);
        let size_w = {
            let (mut now, mut had) = (small(&size, theme.font_family.clone(), cx), self.file_size_w.borrow_mut());
            if had.0 == v.path {
                now = now.max(had.1);
            }
            *had = (v.path.clone(), now);
            now
        };
        let wants = Wants { name: said(&name, cx), folder: folder_w, size: size_w + GAP, writes: here.writes, ways: raw.is_some(), finds: here.finds, exports: here.exports };
        let room = w - 1. - LEAD - TRAIL;
        let plan = plan(&wants, room);

        // How much of each is there, on its way as the pane is dragged and as
        // another kind of file comes: the name has what they leave.
        let share = |what: &str, on: bool| chosen(&format!("file-head:{what}"), on);
        let there = There {
            writes: share("writes", wants.writes),
            ways: share("ways", wants.ways),
            finds: share("finds", wants.finds),
            exports: share("exports", wants.exports),
            size: share("size", plan.size),
            apps: share("apps", plan.apps),
            history: share("history", plan.history),
            find: share("find", plan.find),
            enlarge: share("enlarge", plan.enlarge),
        };
        let folders = share("folder", plan.folder && folder_w > 0.);
        let left = (room - there.taken(&wants)).max(0.);
        let whole = wants.name_whole();
        let name_w = whole.min(left);
        let folder_now = (left - name_w - GAP).min(folder_w).max(0.) * folders;
        let shows = cut(&name, name_w, |words| said(words, cx));
        // The path is said under the pointer where the row leaves some of it out.
        let hint = (gone || shows != name || (!folder.is_empty() && folder_now < folder_w)).then(|| if gone { format!("{}\n{}", t("No longer on disk"), v.rel) } else { v.rel.clone() });

        let act = |id: &'static str, icon: &'static str, words: &'static str| strip_button(id, icon, words, Lit::Off, true, &theme);
        let big = self.file_big;
        let (save, undos, finder, export) = viewer.update(cx, |v, cx| {
            let save = (there.writes > 0.).then(|| v.save_button(here.dirty, cx));
            let undos = if there.writes > 0. { v.undo_buttons(cx) } else { None };
            (save, undos, (there.finds > 0.).then(|| v.find_button(here.finding, cx)), (there.exports > 0.).then(|| v.export_button(cx)))
        });
        let me = cx.weak_entity();
        let switch = raw.map(|raw| {
            let key = v.path.to_string_lossy().to_string();
            file_view::ways(&key, raw, move |window, cx| drop(me.update(cx, |this, cx| this.toggle_file_raw(window, cx))), cx)
        });
        let (open, reveal, path) = (v.path.clone(), v.path.clone(), v.path.clone());
        let ends = (!leaving).then(|| {
            h_flex()
                .flex_shrink_0()
                .items_center()
                .children(switch.and_then(|d| part(there.ways, file_view::ways_w() + 4., || d)))
                .children(finder.and_then(|d| part(there.finds * there.find, STEP, || d)))
                .children(part(there.apps, (2. + there.exports) * STEP, || {
                    h_flex()
                        .gap(px(2.))
                        .children(export.and_then(|d| part(there.exports, BUTTON, || d)))
                        .child(act("file-open", "icons/external-link.svg", t("Open with default app")).on_click(move |_, _, _| crate::sys::open_path(&open)))
                        .child(act("file-reveal", "icons/folder-open.svg", t(crate::sys::REVEAL_LABEL)).on_click(move |_, _, _| crate::sys::reveal_path(&reveal)))
                        .into_any_element()
                }))
                .children(part(1. - there.apps, STEP, || {
                    // The menu hangs under the button and leaves all of it
                    // clear, so a second press on it shuts the menu.
                    act("file-more", "icons/ellipsis.svg", t("More"))
                        .child(anchor(&self.drops, "file-more"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            swallow_click(window, cx);
                            let mut rows = Vec::new();
                            if here.writes && !plan.history {
                                rows.extend(here.undo.then_some((t("Undo"), MenuDo::FileHead(HeadDo::Undo))));
                                rows.extend(here.redo.then_some((t("Redo"), MenuDo::FileHead(HeadDo::Redo))));
                            }
                            if here.finds && !plan.find {
                                rows.push((t("Find"), MenuDo::FileHead(HeadDo::Find)));
                            }
                            if here.exports {
                                rows.push((t("Export…"), MenuDo::FileHead(HeadDo::Export)));
                                rows.push((t("Print…"), MenuDo::FileHead(HeadDo::Print)));
                            }
                            if !rows.is_empty() {
                                rows.push(("", MenuDo::Rule));
                            }
                            rows.extend([(t("Open"), MenuDo::File(FileDo::Open, path.clone())), (t(crate::sys::REVEAL_LABEL), MenuDo::File(FileDo::Reveal, path.clone()))]);
                            if !plan.enlarge {
                                rows.push((if big { t("Restore") } else { t("Enlarge") }, MenuDo::FileHead(HeadDo::Enlarge)));
                            }
                            let at = this.drops.borrow().get("file-more").copied().unwrap_or_default().bottom_left();
                            this.open_menu(at + point(px(0.), px(4.)), rows, cx);
                        }))
                        .into_any_element()
                }))
                .children(part(there.enlarge, STEP, || {
                    act("file-enlarge", if big { "icons/minimize.svg" } else { "icons/maximize.svg" }, if big { t("Restore") } else { t("Enlarge") })
                        .on_click(cx.listener(|this, _, window, cx| {
                            swallow_click(window, cx);
                            this.file_enlarge(window, cx)
                        }))
                        .into_any_element()
                }))
                .child(self.file_close(dirty, &theme, cx))
        });
        h_flex()
            .h(HEAD_H)
            .flex_shrink_0()
            .pl(px(LEAD))
            .pr(px(TRAIL))
            .items_center()
            // One band with the names of the file's tools under it.
            .bg(file_view::look::layers(&theme).chrome)
            .border_t_1()
            .when(!matches!(v.shown, Shown::Pane(_)), |d| d.border_b_1())
            .border_color(theme.border)
            .child(
                h_flex()
                    .id("file-name")
                    .flex_shrink_0()
                    .items_center()
                    .whitespace_nowrap()
                    .child(crate::assets::file_icon(&name, theme.mode.is_dark(), px(16.)).flex_shrink_0().mr(px(ICON - 16.)))
                    .child(
                        h_flex()
                            .items_baseline()
                            .child(div().w(px(name_w)).flex_shrink_0().overflow_hidden().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).when(gone, |d| d.line_through().text_color(theme.muted_foreground)).child(shows))
                            .when(folder_now > 1., |d| d.child(div().ml(px(GAP)).w(px(folder_now)).flex_shrink_0().truncate().opacity(folders).font_family(theme.mono_font_family.clone()).text_size(px(10.5)).text_color(theme.muted_foreground).child(folder)))
                            .children(part(there.size, wants.size, || div().pl(px(GAP)).text_size(px(10.5)).text_color(theme.muted_foreground).child(size).into_any_element())),
                    )
                    .when_some(hint, |d, hint| d.managed_tooltip(move |window, cx| crate::workbench::tip(hint.clone(), window, cx))),
            )
            .when(!leaving, |d| {
                d.children(part(there.writes, RULE + STEP + 2. * STEP * there.history, || {
                    h_flex()
                        .child(file_view::office_ui::hairline(&theme).mx(px((RULE - 1.) / 2.)))
                        .children(save.map(|d| div().w(px(STEP)).flex_shrink_0().child(d)))
                        .children(undos.and_then(|d| part(there.history, 2. * STEP, || d)))
                        .into_any_element()
                }))
            })
            .child(div().flex_1())
            .children(ends)
            .into_any_element()
    }

    /// The close button, as an editor's tab has it: with changes not saved it
    /// is an orange dot, and the cross again under the pointer.
    fn file_close(&self, dirty: bool, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("file-close")
            .child(hover_layer("file-close"))
            .relative()
            .size(px(BUTTON))
            .flex_shrink_0()
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .lights("file-close", theme.secondary_hover)
            .text_color(file_view::widgets::mix(theme.muted_foreground, theme.foreground, over("file-close")))
            .managed_tooltip(move |window, cx| crate::workbench::tip(if dirty { t("Close (⌘W), not saved") } else { t("Close (⌘W)") }, window, cx))
            .on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.close_file_view(cx)
            }))
            .child(div().flex().items_center().justify_center().when(dirty, |d| d.opacity(over("file-close"))).child(Icon::new(IconName::Close).with_size(px(14.))))
            .when(dirty, |d| d.child(div().absolute().inset_0().flex().items_center().justify_center().opacity(1. - over("file-close")).child(div().size(px(8.)).rounded_full().bg(unsaved_dot()))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // Named one by one: gpui has a `test` of its own.
    use super::{cut, parts, plan, Wants, FILE_MIN, GIVING, LEAD, TRAIL};

    /// As many points as letters, for a face with all of one width.
    fn wide(words: &str) -> f32 {
        words.chars().count() as f32
    }

    #[test]
    fn a_long_name_keeps_its_extension() {
        assert_eq!(cut("notes.md", 8., wide), "notes.md");
        assert_eq!(cut("a very long name of a file.md", 12., wide), "a very l….md");
        // No space before the mark, and no part of a letter.
        assert_eq!(cut("a very long name.md", 11., wide), "a very….md");
        assert_eq!(cut("一個很長很長的檔案名稱.docx", 9., wide), "一個很….docx");
        // With no room at all something of both is said.
        assert_eq!(cut("a very long name.md", 0., wide), "a….md");
        // A dot that begins a name, or ends a sentence in one, is no extension's.
        assert_eq!(parts(".gitignore"), (".gitignore", ""));
        assert_eq!(parts("Dr. Smith and others"), ("Dr. Smith and others", ""));
        assert_eq!(parts("archive.tar.gz"), ("archive.tar", ".gz"));
    }

    /// Nothing in the row is cut at any width the pane has, what gives way
    /// goes in one order, and the name is whole while anything said after it
    /// is there.
    #[test]
    fn the_head_fits_at_every_width() {
        for name in [40., 90., 400.] {
            for (writes, ways, finds, exports) in [(true, true, true, true), (true, false, true, true), (false, true, true, true), (true, true, true, false), (false, false, false, false)] {
                let wants = Wants { name, folder: 80., size: 45., writes, ways, finds, exports };
                let mut last = 0;
                for w in (f32::from(FILE_MIN) as usize..1400).rev() {
                    let room = w as f32 - 1. - LEAD - TRAIL;
                    let plan = plan(&wants, room);
                    let at = GIVING.iter().position(|p| *p == plan).unwrap();
                    assert!(at >= last, "something came back at {w}");
                    last = at;
                    let left = room - wants.at_rest(&plan);
                    assert!(left >= 40f32.min(name), "{left} for the name at {w}, {plan:?}");
                    assert!(!(plan.size || plan.folder) || left >= wants.name_whole(), "{w}");
                }
            }
        }
    }
}
