//! The panel's views besides the list, as the Finder offers them: the
//! folder in columns and as icons. Each shows the rows the
//! list would (`picker_rows`), and chooses, drags, takes a drop, renames
//! and opens the menu as the list does; the arrows go as its layout has
//! its rows.

use super::name::NAME_IN;
use super::*;

/// The icons: a tile's least width (a row holds as many as fit, sharing
/// what is left), its height, the plate its picture stands on, the
/// picture, a line of its name, and the room at the grid's sides.
const TILE_MIN: f32 = 104.;
const TILE_H: f32 = 112.;
const TILE_BOX: f32 = 66.;
const TILE_ART: f32 = 52.;
const NAME_LINE: f32 = 15.;
/// From a tile's top to its name.
const NAME_Y: f32 = 5. + TILE_BOX + 3.;
const GRID_X: f32 = 10.;
const GRID_Y: f32 = 8.;
/// A column's width, the room over its first row, and the least width
/// of the preview after the last.
const COLUMN_W: f32 = 232.;
const COLUMN_Y: f32 = 4.;
/// The room under columns wider together than the pane, for their bar.
const COLS_FOOT: f32 = 12.;
const PREVIEW_MIN: f32 = 260.;
const PREVIEW_ART: f32 = 200.;
/// How long the columns slide across when one comes or goes.
const COLS_SLIDE: Duration = Duration::from_millis(280);
/// The longest side a picture is decoded at, in pixels, in each place
/// it shows: twice its box, for a Retina screen.
const TILE_PX: u32 = 132;
const PREVIEW_PX: u32 = 1600;

/// How a folder shows.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum View {
    #[default]
    List,
    Columns,
    Icons,
}

impl View {
    /// In the order they stand at the top, which their keys follow.
    pub(crate) const ALL: [View; 3] = [View::List, View::Columns, View::Icons];

    pub(crate) fn key(self) -> &'static str {
        match self {
            View::Icons => "icons",
            View::List => "list",
            View::Columns => "columns",
        }
    }

    pub(crate) fn parse(key: &str) -> Option<View> {
        View::ALL.into_iter().find(|v| v.key() == key)
    }

    fn word(self) -> &'static str {
        match self {
            View::Icons => phrase("Icons"),
            View::List => phrase("List"),
            View::Columns => phrase("Columns"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            View::Icons => "icons/view-icons.svg",
            View::List => "icons/view-list.svg",
            View::Columns => "icons/view-columns.svg",
        }
    }

    /// The digit ⌘ chooses it with.
    pub(crate) fn digit(self) -> &'static str {
        match self {
            View::List => "1",
            View::Columns => "2",
            View::Icons => "3",
        }
    }
}

/// The room around a theme's icon drawn large, in its own units (its
/// square is 16), so a folder's mark set off the middle is never cut;
/// and how much wider than its drawing that makes it.
const ICON_ROOM: f32 = 2.;
const ICON_FRAME: f32 = (16. + 2. * ICON_ROOM) / 16.;

/// The middle of what an icon draws, in its square's units.
fn drawing_middle(bytes: &[u8]) -> Option<(f32, f32)> {
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).ok()?;
    let b = tree.root().stroke_bounding_box();
    Some((b.x() + b.width() / 2., b.y() + b.height() / 2.))
}

/// A row's look, chosen or not, as the list draws it: the plate, its ink
/// and its quiet ink. Filled with the accent in the light appearance;
/// in the dark, a deep wash of it under the page's ink.
fn chosen_look(on: bool, theme: &gpui_component::Theme) -> (Hsla, Hsla, Hsla) {
    match (on, theme.mode.is_dark()) {
        (true, false) => (theme.primary, theme.primary_foreground, theme.primary_foreground.opacity(0.8)),
        (true, true) => (theme.primary.opacity(0.42), theme.foreground, theme.foreground.opacity(0.75)),
        _ => (theme.primary, theme.foreground, theme.muted_foreground),
    }
}

/// The plate a chosen picture stands on, and the one under the pointer.
fn plates(theme: &gpui_component::Theme) -> (Hsla, Hsla) {
    let dark = theme.mode.is_dark();
    (theme.foreground.opacity(if dark { 0.13 } else { 0.08 }), theme.foreground.opacity(if dark { 0.06 } else { 0.045 }))
}

/// Scroll a list so what stands from `top`, `tall` high, is in sight.
fn scroll_into(s: &ScrollHandle, top: f32, tall: f32) {
    let room = f32::from(s.bounds().size.height);
    if room <= 0. {
        return;
    }
    let at = -f32::from(s.offset().y);
    let to = if top < at { top } else if top + tall > at + room { top + tall - room } else { return };
    s.set_offset(point(px(0.), px(-to.max(0.))));
}

/// How wide a name may be in a tile `w` wide, in whole points: read or written,
/// it breaks at one place.
fn name_w(w: f32) -> f32 {
    (w - 12. - 2. * NAME_IN).floor()
}

impl Browser {
    /// The three views as one control, at the top as the Finder has it,
    /// each an icon, named with its keys on the hover.
    pub(crate) fn picker_views(&self, cx: &mut Context<Self>) -> AnyElement {
        let options = View::ALL.into_iter().map(|v| (v.key(), v.icon(), format!("{} (⌘{})", t(v.word()), v.digit()).into())).collect();
        let control = self.motion.segmented(
            "panel-view",
            options,
            self.view.key(),
            false,
            Rc::new(|this: &mut Self, key, _, cx| {
                if let Some(v) = View::parse(key) {
                    this.picker_set_view(v, cx);
                }
            }),
            cx,
        );
        div().flex_shrink_0().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(control).into_any_element()
    }

    /// Another view: what was chosen stays chosen where it can show. A
    /// row chosen in a folder opened in place in the list is in its
    /// column, the columns on the way to it open; in the list, the
    /// folders of the columns are opened in place; in the icons, a row
    /// further in is the folder it is in at the top.
    pub(super) fn picker_set_view(&mut self, view: View, cx: &mut Context<Self>) {
        let old = self.view;
        if old == view {
            return;
        }
        let p = &mut *self;
        let root = p.path.clone();
        // The folder of the one showing a path is in, at the top.
        let top_of = |path: &str| -> Option<String> {
            let mut at = path.to_string();
            loop {
                let up = parent_of(&at)?;
                if up == root {
                    return Some(at);
                }
                at = up;
            }
        };
        match view {
            View::Columns => {
                p.trail.clear();
                if let [one] = &p.chosen[..] {
                    if top_of(one).is_some() {
                        let mut at = one.clone();
                        while let Some(up) = parent_of(&at).filter(|u| *u != root) {
                            p.trail.push(up.clone());
                            at = up;
                        }
                        p.trail.reverse();
                        if !p.trail.iter().all(|d| matches!(p.kids.get(d), Some(Read::Ready(_)))) {
                            p.trail.clear();
                        }
                    }
                }
            }
            View::List => {
                for dir in std::mem::take(&mut p.trail) {
                    p.open.insert(dir);
                }
            }
            View::Icons => {
                p.trail.clear();
                let mut tops: Vec<String> = Vec::new();
                for c in &p.chosen {
                    if let Some(top) = top_of(c).filter(|t| !tops.contains(t)) {
                        tops.push(top);
                    }
                }
                p.chosen = tops;
            }
        }
        p.view = view;
        p.rows_moved.clear();
        p.cols_seen = 0;
        p.scroll.set_offset(point(px(0.), px(0.)));
        let rows = self.picker_rows(cx);
        let p = &mut *self;
        let there: HashSet<&str> = rows.iter().map(|r| r.path.as_str()).collect();
        p.chosen.retain(|c| there.contains(c.as_str()));
        p.anchor = p.chosen.last().cloned();
        p.reveal_after = p.chosen.last().cloned();
        self.keep(cx);
        cx.notify();
    }

    /// Before a draw: the icons a row holds at this width, the pictures
    /// of a folder left let go, and in columns the chosen folder's own
    /// read and a new column brought into sight; then a row waiting to
    /// be seen is scrolled to.
    pub(crate) fn view_prepare(&mut self, pane: f32, cx: &mut Context<Self>) {
        self.pane_w = pane;
        self.grid_cols = (((pane - 2. * GRID_X) / TILE_MIN).floor() as usize).max(1);
        if self.pictures_for != self.path {
            self.pictures_for = self.path.clone();
            if self.pictures.as_ref().is_some_and(|k| !k.is_empty(cx)) {
                self.pictures = self.host.pictures(cx);
                self.big_icons.borrow_mut().clear();
            }
        }
        // The picture shown large is let go as soon as another is.
        let large = match self.view {
            View::Columns => self.col_preview(cx).map(|r| r.path),
            _ => None,
        }
        .unwrap_or_default();
        if self.preview_for != large || self.preview_pictures.is_none() {
            self.preview_for = large;
            if self.preview_pictures.as_ref().is_none_or(|k| !k.is_empty(cx)) {
                self.preview_pictures = self.host.pictures(cx);
            }
        }
        if self.view == View::Columns && matches!(self.read, Read::Ready(_)) {
            if let Some(dir) = self.col_open_dir(cx).filter(|d| !self.kids.contains_key(d)) {
                self.picker_read_kids(&dir, cx);
            }
            let cols = self.view_columns(cx);
            for dir in &cols {
                self.col_scrolls.entry(dir.clone()).or_default();
            }
            let preview = self.col_preview(cx).is_some();
            let n = cols.len() + preview as usize;
            let seen = self.cols_seen;
            let s = &self.cols_scroll;
            let room = f32::from(s.bounds().size.width);
            if seen == 0 || room <= 0. {
                // A view just come to: at its last column, at once.
                s.scroll_to_item(n - 1);
            } else if n != seen {
                // A column come or gone: the columns slide across, as far
                // as brings the last into sight, or back as far as the
                // room it left.
                let at = -f32::from(s.offset().x);
                let most = (Self::cols_wide(cols.len(), preview) - room).max(0.);
                let to = if n > seen { at.max(most) } else { at.min(most) };
                if (to - at).abs() > 0.5 {
                    self.cols_slide.set(Some((at, to, Instant::now())));
                }
            }
            self.cols_seen = n;
        }
        if let Some(path) = self.reveal_after.take() {
            self.picker_reveal(&path, cx);
        }
    }

    /// Scroll so the `ix`-th row of the view is in sight.
    pub(crate) fn view_reveal(&mut self, ix: usize) {
        let p = &*self;
        let lead = p.naming.is_some() as usize;
        match p.view {
            View::Icons => scroll_into(&p.scroll, GRID_Y + ((ix + lead) / p.grid_cols.max(1)) as f32 * TILE_H, TILE_H),
            View::Columns => {
                if let Some(s) = p.col_scrolls.get(&self.picker_here()) {
                    scroll_into(s, COLUMN_Y + (ix + lead) as f32 * ROW_H, ROW_H);
                }
            }
            View::List => {}
        }
    }

    /// The arrows, as the view lays its rows out: in the icons left and
    /// right go a row at a time and up and down a line; in columns → goes into
    /// the folder chosen and ← back out, ↑ and ↓ staying in the column
    /// (`picker_key`, as the list's). ⇧ adds. Taken here, true.
    pub(crate) fn view_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let m = &k.modifiers;
        let key = k.key.as_str();
        if m.secondary(cx) || m.control || m.alt || !matches!(key, "left" | "right" | "up" | "down") {
            return false;
        }
        match self.view {
            View::List => false,
            View::Columns => match key {
                "right" if !m.shift => {
                    self.col_in(cx);
                    true
                }
                "left" if !m.shift => {
                    self.col_out();
                    true
                }
                _ => false,
            },
            View::Icons => {
                let rows = self.picker_rows(cx);
                if rows.is_empty() {
                    return true;
                }
                let cols = self.grid_cols.max(1) as isize;
                let step: isize = match key {
                    "up" => -cols,
                    "down" => cols,
                    "left" => -1,
                    _ => 1,
                };
                let len = rows.len() as isize;
                let last = self.anchor.clone().filter(|a| self.chosen.contains(a)).or_else(|| self.chosen.last().cloned());
                let at = last.and_then(|c| rows.iter().position(|r| r.path == c)).map(|i| i as isize);
                let mut i = match at {
                    None if step > 0 => 0,
                    None => len - 1,
                    Some(i) => i + step,
                };
                // Down from a line over the last, short one: its last icon.
                if i >= len && step == cols && at.is_some_and(|a| a / cols < (len - 1) / cols) {
                    i = len - 1;
                }
                // What cannot be chosen is passed over, the same way on.
                while (0..len).contains(&i) && !self.picker_takes(&rows[i as usize]) {
                    i += step.signum();
                }
                if !(0..len).contains(&i) {
                    return true;
                }
                let r = rows[i as usize].clone();
                let p = &mut *self;
                if m.shift && at.is_some() {
                    if !p.chosen.contains(&r.path) {
                        p.chosen.push(r.path.clone());
                    }
                } else {
                    p.chosen = vec![r.path.clone()];
                }
                p.anchor = Some(r.path);
                self.view_reveal(i as usize);
                true
            }
        }
    }

    // ------------------------------------------------------------ columns

    /// The one folder chosen in the column in use, whose own stand in
    /// the next.
    fn col_open_dir(&self, cx: &App) -> Option<String> {
        let [one] = &self.chosen[..] else { return None };
        self.picker_rows(cx).iter().find(|r| r.path == *one && r.entry.dir).map(|r| r.path.clone())
    }

    /// The one file chosen in the column in use, shown large after it.
    fn col_preview(&self, cx: &App) -> Option<Row> {
        let [one] = &self.chosen[..] else { return None };
        self.picker_rows(cx).iter().find(|r| r.path == *one && !r.entry.dir).cloned()
    }

    /// The columns' folders: the one showing, each of the trail, and the
    /// one chosen in the column in use.
    fn view_columns(&self, cx: &App) -> Vec<String> {
        let mut out = vec![self.path.clone()];
        out.extend(self.trail.iter().cloned());
        out.extend(self.col_open_dir(cx));
        out
    }

    /// How wide the columns stand: so many, and the preview at its least.
    fn cols_wide(columns: usize, preview: bool) -> f32 {
        columns as f32 * COLUMN_W + if preview { PREVIEW_MIN } else { 0. }
    }

    /// The `k`-th column is the one in use: one to its left, the trail
    /// cut there and its folder chosen; the chosen folder's own, gone
    /// into with nothing chosen.
    fn col_enter(&mut self, k: usize) {
        let p = &mut *self;
        if k < p.trail.len() {
            let was = p.trail[k].clone();
            p.trail.truncate(k);
            p.chosen = vec![was.clone()];
            p.anchor = Some(was);
        } else if k == p.trail.len() + 1 {
            if let [one] = &p.chosen[..] {
                let one = one.clone();
                p.trail.push(one);
                p.chosen.clear();
                p.anchor = None;
            }
        }
    }

    /// →: into the folder chosen, its first row chosen.
    fn col_in(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.col_open_dir(cx) else { return };
        let first = match self.kids.get(&dir) {
            Some(Read::Ready(l)) => self.level_rows(&dir, l).iter().find(|r| self.picker_takes(r)).map(|r| r.path.clone()),
            None => return self.picker_read_kids(&dir, cx),
            _ => None,
        };
        if let Some(first) = first {
            let p = &mut *self;
            p.trail.push(dir);
            p.chosen = vec![first.clone()];
            p.anchor = Some(first.clone());
            p.reveal_after = Some(first);
        }
    }

    /// ←: back out to the folder the column in use is of, chosen.
    fn col_out(&mut self) {
        let p = &mut *self;
        if let Some(dir) = p.trail.pop() {
            p.chosen = vec![dir.clone()];
            p.anchor = Some(dir.clone());
            p.reveal_after = Some(dir);
        }
    }

    // ------------------------------------------------------------ drawing

    /// The view showing, under a hairline from the top: while the folder
    /// is read, or could not be, as the list says it; read, faded in.
    pub(crate) fn view_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let line = div().h(px(1.)).flex_shrink_0().bg(theme.border.opacity(0.7));
        let inner = match self.picker_waiting(cx) {
            Some(waiting) => waiting,
            None => {
                let view = match self.view {
                    View::Icons => self.view_icons(cx),
                    View::Columns => self.view_cols(cx),
                    View::List => div().into_any_element(),
                };
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(view)
                    .with_animation(ElementId::Name(format!("browser-fade-{}-{}", self.serial, self.view.key()).into()), Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, t| d.opacity(t))
                    .into_any_element()
            }
        };
        v_flex().flex_1().min_h_0().child(line).child(inner).into_any_element()
    }

    /// What a press, a right press, a drag and a drop do on the ground
    /// under the rows, as on the list's: the chosen let go, the menu of
    /// the folder `dir`, what is let go moved or copied into it. In a
    /// column (`column`), the column is the one in use first.
    fn ground_events(&self, el: Stateful<Div>, column: Option<usize>, dir: String, cx: &mut Context<Self>) -> Stateful<Div> {
        let (to_move, to_copy) = (dir.clone(), dir);
        el.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                if std::mem::take(&mut this.row_pressed) {
                    return;
                }
                if let Some(f) = this.focus.clone() {
                    window.focus(&f, cx);
                }
                if let Some(k) = column {
                    this.col_enter(k);
                }
                this.chosen.clear();
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                if std::mem::take(&mut this.row_pressed) {
                    return;
                }
                if let Some(k) = column {
                    this.col_enter(k);
                }
                this.chosen.clear();
                this.crumbs = false;
                this.menu = Some((ev.position, Vec::new(), Hung::default()));
                cx.notify();
            }),
        )
        .on_drop(cx.listener(move |this, d: &DragItems, window, cx| this.picker_move(d.paths.clone(), to_move.clone(), window.modifiers().alt, cx)))
        .on_drop(cx.listener(move |this, d: &ExternalPaths, _, cx| this.picker_copy_in(d.paths(), to_copy.clone(), cx)))
    }

    /// What a row of any view does, as the list's row: a press chooses
    /// it (⌘ and ⇧ as there), two go into a folder or take a file, a
    /// right press opens the menu, it is dragged, and a folder takes
    /// what is let go on it. A dot folder where a folder is asked for takes two
    /// presses alone. In a column (`column`), the column is the one in
    /// use first.
    fn item_events(&self, el: Stateful<Div>, r: &Row, column: Option<usize>, title: String, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let dark = theme.mode.is_dark();
        let path = r.path.clone();
        let on = self.chosen.contains(&path);
        let mut el = el;
        if self.picker_takes(r) {
            let (press, release, right) = (path.clone(), path.clone(), path.clone());
            let paths = if on { self.chosen.clone() } else { vec![path.clone()] };
            let ghost: SharedString = match paths.as_slice() {
                [_] => title.into(),
                many => count(many.len(), "{n} item", "{n} items").into(),
            };
            el = el
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        this.row_pressed = true;
                        if let Some(f) = this.focus.clone() {
                            window.focus(&f, cx);
                        }
                        if let Some(k) = column {
                            this.col_enter(k);
                        }
                        this.picker_press(&press, ev.modifiers, ev.click_count, window, cx);
                    }),
                )
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    let keys = ev.modifiers();
                    if ev.click_count() == 1 && !keys.secondary(cx) && !keys.shift && this.chosen.len() > 1 && this.chosen.contains(&release) {
                        this.chosen = vec![release.clone()];
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        this.row_pressed = true;
                        if let Some(f) = this.focus.clone() {
                            window.focus(&f, cx);
                        }
                        if let Some(k) = column {
                            this.col_enter(k);
                        }
                        if !this.chosen.contains(&right) {
                            this.chosen = vec![right.clone()];
                            this.anchor = Some(right.clone());
                        }
                        this.crumbs = false;
                        this.menu = Some((ev.position, this.chosen.clone(), Hung::default()));
                        cx.notify();
                    }),
                )
                .on_drag(DragItems { paths }, move |_, _, _, cx| cx.new(|_| Ghost(ghost.to_string())));
        } else if r.entry.dir {
            let into = path.clone();
            el = el.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    this.row_pressed = true;
                    if let Some(k) = column {
                        this.col_enter(k);
                    }
                    this.picker_press(&into, ev.modifiers, ev.click_count, window, cx);
                }),
            );
        }
        if r.entry.dir && self.picker_local() {
            let tint = theme.primary.opacity(if dark { 0.3 } else { 0.18 });
            let (into, into_files) = (path.clone(), path);
            el = el
                .drag_over::<DragItems>(move |s, _, _, _| s.bg(tint))
                .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(tint))
                .on_drop(cx.listener(move |this, d: &DragItems, window, cx| {
                    cx.stop_propagation();
                    if !d.paths.contains(&into) {
                        this.picker_move(d.paths.clone(), into.clone(), window.modifiers().alt, cx);
                    }
                }))
                .on_drop(cx.listener(move |this, d: &ExternalPaths, _, cx| {
                    cx.stop_propagation();
                    this.picker_copy_in(d.paths(), into_files.clone(), cx);
                }));
        }
        el
    }

    /// The middle of the plain folder's drawing, which every folder is set
    /// by: measured once.
    fn folder_middle(&self) -> (f32, f32) {
        if self.folder_middle.get().is_none() {
            self.folder_middle.set(Some(self.host.icon_file(&self.host.icon("", true, false, false)).and_then(|b| drawing_middle(&b)).unwrap_or((8., 8.))));
        }
        self.folder_middle.get().unwrap_or((8., 8.))
    }

    /// One of the theme's icons, its drawing `size` points across, sharp:
    /// written at that size, since gpui draws an icon at twice the size
    /// it says it is and the theme's say 16. Drawn `ICON_FRAME` times as
    /// wide, with room around it, through the panel's pictures.
    ///
    /// Set in the middle of its square: a file by its own drawing; every
    /// folder as the plain one is set (`folder_middle`). A plain folder
    /// leaves room at its right for the mark others wear there, and stood
    /// off the middle of its plate; each folder set by its own drawing
    /// stood somewhere else. So their bodies stand in one place, the
    /// plain one in the middle, and a folder's mark reaches into the room
    /// around it.
    fn big_icon(&self, path: SharedString, size: f32, dir: bool) -> ImageSource {
        let Some(kept) = self.pictures.as_ref() else { return ImageSource::from(path) };
        let n = size.round() as u32;
        let image = self
            .big_icons
            .borrow_mut()
            .entry((path.clone(), n))
            .or_insert_with(|| {
                let bytes = self.host.icon_file(&path).map(|b| b.into_owned()).unwrap_or_default();
                let (x, y) = if dir { self.folder_middle() } else { drawing_middle(&bytes).unwrap_or((8., 8.)) };
                let side = 16. + 2. * ICON_ROOM;
                let wide = (n as f32 * side / 16.).round();
                let text = String::from_utf8_lossy(&bytes)
                    .replacen(r#"width="16" height="16""#, &format!(r#"width="{wide}" height="{wide}""#), 1)
                    .replacen(r#"viewBox="0 0 16 16""#, &format!(r#"viewBox="{} {} {side} {side}""#, x - side / 2., y - side / 2.), 1);
                Arc::new(Image::from_bytes(ImageFormat::Svg, text.into_bytes()))
            })
            .clone();
        kept.source(ImageSource::Image(image), 0)
    }

    /// A row's picture, `size` across: a picture of this computer drawn
    /// small through the panel's own (`most` pixels at most, `large` for
    /// the one shown large), else its kind's icon, a folder's whole.
    fn view_art(&self, r: &Row, size: f32, most: u32, large: bool, cx: &App) -> AnyElement {
        let dark = cx.theme().mode.is_dark();
        let name = step_name(&r.entry.name);
        let icon = self.host.icon(&name, r.entry.dir, false, dark);
        let kept = if large { self.preview_pictures.as_ref() } else { self.pictures.as_ref() };
        let drawn = if r.entry.dir { size } else { size * 0.8 };
        let icon = self.big_icon(icon, drawn, r.entry.dir);
        let framed = drawn * ICON_FRAME;
        if let Some(kept) = kept.filter(|k| !r.entry.dir && self.picker_local() && k.draws(&name)) {
            let source = kept.source(ImageSource::from(PathBuf::from(&r.path)), most);
            return img(source).size(px(size)).object_fit(ObjectFit::Contain).with_fallback(move || img(icon.clone()).size(px(framed)).into_any_element()).into_any_element();
        }
        img(icon).size(px(framed)).into_any_element()
    }

    /// What a row of the list or of a column begins with: a picture of this
    /// computer drawn small, as it is among the icons, and anything else by
    /// its kind's icon, which stands there too until the picture is read.
    pub(super) fn row_art(&self, r: &Row, open: bool, on_accent: bool, ink: Hsla, cx: &App) -> AnyElement {
        let name = step_name(&r.entry.name);
        let icon = self.host.icon(&name, r.entry.dir, open, cx.theme().mode.is_dark());
        let Some(kept) = self.pictures.as_ref().filter(|k| !r.entry.dir && self.picker_local() && k.draws(&name)) else { return row_icon(icon, on_accent, ink) };
        let source = kept.source(ImageSource::from(PathBuf::from(&r.path)), TILE_PX);
        let (waiting, failed) = (icon.clone(), icon);
        img(source)
            .size(px(ICON_W))
            .flex_shrink_0()
            .object_fit(ObjectFit::Contain)
            .with_loading(move || row_icon(waiting.clone(), on_accent, ink))
            .with_fallback(move || row_icon(failed.clone(), on_accent, ink))
            .into_any_element()
    }

    /// The name of a row being renamed, where there is one.
    fn renaming_of(&self, r: &Row) -> Option<&Name> {
        self.renaming.as_ref().filter(|(p, _)| *p == r.path).map(|(_, n)| n)
    }

    /// A name being written in a tile `w` wide. Longer than a tile has room for
    /// it goes on over what is under it, and the icons go up as far as shows all
    /// of it.
    fn tile_name(&self, name: &Name, w: f32, cx: &App) -> AnyElement {
        let (tall, scroll) = (self.name_tall.clone(), self.scroll.clone());
        let seen = move |bounds: Bounds<Pixels>, window: &mut Window| {
            let h = f32::from(bounds.size.height);
            if (tall.replace(h) - h).abs() > 0.5 {
                let (view, at) = (scroll.bounds(), scroll.offset());
                scroll_into(&scroll, f32::from(bounds.top() - view.top() - at.y), h + GRID_Y);
                window.request_animation_frame();
            }
        };
        div().h(px(NAME_LINE)).flex_shrink_0().text_size(px(12.)).child(name.in_tile(name_w(w), NAME_LINE, seen, cx.theme())).into_any_element()
    }

    // ---------------------------------------------------------------- icons

    /// The icons: a grid of tiles, as many to a line as fit, each a
    /// picture on its plate and its name under it in two lines at most.
    /// Only the lines in sight are drawn. A tile that came fades in, one
    /// that went fades where it stood, and one that stays slides to its
    /// new place.
    fn view_icons(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let p = self;
        let rows = self.picker_rows(cx);
        let lead = p.naming.is_some() as usize;
        let cols = p.grid_cols.max(1);
        let tile_w = (p.pane_w - 2. * GRID_X) / cols as f32;
        let n = rows.len() + lead;
        let tall = 2. * GRID_Y + n.div_ceil(cols) as f32 * TILE_H;
        // A name being written may go on past its tile, and past the last.
        let written = if p.naming.is_some() { Some(0) } else { rows.iter().position(|r| self.renaming_of(r).is_some()).map(|i| i + lead) };
        let tall = written.map_or(tall, |ix| tall.max(2. * GRID_Y + (ix / cols) as f32 * TILE_H + NAME_Y + p.name_tall.get()));
        let s = &p.scroll;
        let room = f32::from(s.bounds().size.height);
        let room = if room > 0. { room } else { 1200. };
        let at = scrolled(s, tall, room);
        let first = (((at - GRID_Y) / TILE_H).floor().max(0.) as usize).saturating_sub(1);
        let last = ((at + room - GRID_Y) / TILE_H).ceil().max(0.) as usize + 1;
        let place = |ix: usize| (GRID_X + (ix % cols) as f32 * tile_w, GRID_Y + (ix / cols) as f32 * TILE_H);
        let shows = |ix: usize| (first..=last).contains(&(ix / cols));
        let mut tiles: Vec<AnyElement> = Vec::new();
        let mut over = None;
        let mut moving = false;
        if let Some(input) = p.naming.clone() {
            let (x, y) = place(0);
            let dark = theme.mode.is_dark();
            over = Some(
                v_flex()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(tile_w))
                    .h(px(TILE_H))
                    .pt(px(5.))
                    .gap(px(3.))
                    .items_center()
                    .child(div().size(px(TILE_BOX)).flex().items_center().justify_center().child(img(self.big_icon(self.host.icon("", true, false, dark), TILE_ART, true)).size(px(TILE_ART * ICON_FRAME))))
                    .child(self.tile_name(&input, tile_w, cx))
                    .into_any_element(),
            );
        }
        for (i, r) in rows.iter().enumerate() {
            let ix = i + lead;
            let moved = p.rows_moved.get(&r.path).copied().filter(|(_, when)| when.elapsed() < FOLDER_ANIM);
            if !shows(ix) && moved.is_none_or(|(from, _)| !shows(from + lead)) {
                continue;
            }
            let (mut x, mut y) = place(ix);
            if let Some((from, when)) = moved {
                let t = run(when, FOLDER_ANIM).0;
                let (fx, fy) = place(from + lead);
                x = fx + (x - fx) * t;
                y = fy + (y - fy) * t;
                moving = true;
            }
            let mut tile = self.icon_tile(r, tile_w, true, cx).absolute().left(px(x)).top(px(y));
            if let Some(when) = p.rows_coming.get(&r.path).filter(|w| w.elapsed() < FOLDER_ANIM) {
                tile = tile.opacity(run(*when, FOLDER_ANIM).0);
                moving = true;
            }
            if written == Some(ix) {
                over = Some(tile.into_any_element());
            } else {
                tiles.push(tile.into_any_element());
            }
        }
        for (k, (_, ix, r, _)) in p.rows_gone.iter().enumerate().filter(|(_, (d, _, r, when))| *d == p.path && r.depth == 0 && when.elapsed() < FOLDER_ANIM) {
            let (x, y) = place(*ix + lead);
            let ghost = self.icon_tile(r, tile_w, false, cx);
            tiles.push(div().absolute().left(px(x)).top(px(y)).child(ghost).with_animation(ElementId::Name(format!("browser-tile-out-{}-{k}", r.path).into()), Animation::new(FOLDER_ANIM).with_easing(ease_out_quint()), |d, t| d.opacity(1. - t)).into_any_element());
        }
        let content = div().id(SharedString::from(format!("browser-icons-{}", p.serial))).relative().w_full().h(px(tall)).children(tiles).children(over).when(moving, |d| d.child(next_frame()));
        let content = self.ground_events(content, None, p.path.clone(), cx);
        let ground = theme.background;
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(div().id("browser-scroll").size_full().overflow_y_scroll().track_scroll(&p.scroll).child(content))
            .child(edge_fade(&p.scroll, ground, true))
            .child(edge_fade(&p.scroll, ground, false))
            .vertical_scrollbar(&p.scroll)
            .into_any_element()
    }

    /// One tile: the picture on a plate when chosen, the name under it
    /// on the accent, as the Finder has them.
    fn icon_tile(&self, r: &Row, w: f32, live: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme().clone();
        let takes = self.picker_takes(r);
        let on = live && self.chosen.contains(&r.path);
        let (sel, ink, _) = chosen_look(on, &theme);
        let (plate, hover) = plates(&theme);
        let group = SharedString::from(format!("browser-tile-g-{}", r.path));
        let home = self.homes.get(&self.place).map(|(h, _)| h.clone());
        let title = folder_title(&r.path, home.as_deref());
        let name = match self.renaming_of(r) {
            Some(name) => self.tile_name(name, w, cx),
            None => div()
                .px(px(NAME_IN))
                .rounded(px(4.))
                .when(on, |d| d.bg(sel))
                // The words' own width: with the room beside them in it, a line
                // was set wider than it showed, and cut at both its ends.
                .child(div().max_w(px(name_w(w))).text_size(px(12.)).line_height(px(NAME_LINE)).text_center().line_clamp(2).text_ellipsis().text_color(ink).child(title.clone()))
                .into_any_element(),
        };
        let tile = v_flex()
            .id(SharedString::from(format!("browser-tile-{}", r.path)))
            .w(px(w))
            .h(px(TILE_H))
            .pt(px(5.))
            .gap(px(3.))
            .items_center()
            .relative()
            .when(!takes, |d| d.opacity(0.4))
            .when(takes && live, |d| d.child(hover_layer(group.clone())))
            .child(
                div()
                    .size(px(TILE_BOX))
                    .flex_shrink_0()
                    .rounded(px(9.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(if on { plate } else { hover.opacity(lit(&group)) })
                    .child(self.view_art(r, TILE_ART, TILE_PX, false, cx)),
            )
            .child(name);
        if !live {
            return tile;
        }
        self.item_events(tile, r, None, title, cx)
    }

    // -------------------------------------------------------------- columns

    /// The columns: the folder showing's, then the one of each folder
    /// chosen on the way, the last the column in use, then the chosen
    /// folder's own; a file chosen alone is shown large after them. The
    /// columns scroll across, a new one brought into sight.
    fn view_cols(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let p = self;
        let Read::Ready(listing) = &p.read else { return div().into_any_element() };
        let listing = listing.clone();
        let searching = p.search.as_ref().is_some_and(|s| !s.read(cx).value().trim().is_empty());
        let active = p.trail.len();
        let mut children: Vec<AnyElement> = Vec::new();
        for (k, dir) in self.view_columns(cx).into_iter().enumerate() {
            let (rows, failed): (Rc<Vec<Row>>, Option<String>) = if k == 0 {
                (if searching && active == 0 { self.picker_rows(cx) } else { self.level_rows(&listing.path, &listing) }, None)
            } else {
                match p.kids.get(&dir) {
                    Some(Read::Ready(l)) => (self.level_rows(&dir, l), None),
                    Some(Read::Failed(e)) => (Rc::default(), Some(e.clone())),
                    _ => (Rc::default(), None),
                }
            };
            children.push(self.view_column(k, dir, rows, failed, k == active, cx));
        }
        let ground = theme.background;
        // Sliding, the columns are where the slide has them, off its own
        // clock; sliding back, the room the gone column left stays at
        // the end until it has passed, so nothing is cut short.
        let preview = self.col_preview(cx);
        let mut extra = 0.;
        let mut moving = false;
        if let Some((from, to, since)) = p.cols_slide.get() {
            let (t, running) = run(since, COLS_SLIDE);
            let x = from + (to - from) * t;
            p.cols_scroll.set_offset(point(px(-x), px(0.)));
            let room = f32::from(p.cols_scroll.bounds().size.width);
            extra = (x + room - Self::cols_wide(children.len(), preview.is_some())).max(0.);
            if running {
                moving = true;
            } else {
                p.cols_slide.set(None);
            }
        }
        children.push(match preview {
            Some(r) => div().flex_1().min_w(px(PREVIEW_MIN + extra)).h_full().flex().items_center().justify_center().p(px(20.)).child(self.view_preview(&r, PREVIEW_ART, PREVIEW_ART, cx)).into_any_element(),
            None => div().flex_1().min_w(px(extra)).into_any_element(),
        });
        if moving {
            children.push(next_frame());
        }
        div()
            .relative()
            .flex_1()
            .min_h_0()
            // More columns than the pane is wide leave the bar its room under
            // them, clear of their rows.
            .when(p.cols_scroll.max_offset().x > px(1.), |d| d.pb(px(COLS_FOOT)))
            .child(h_flex().id("browser-cols").size_full().items_stretch().overflow_x_scroll().track_scroll(&p.cols_scroll).children(children))
            .child(side_fade(&p.cols_scroll, ground, true))
            .child(side_fade(&p.cols_scroll, ground, false))
            .horizontal_scrollbar(&p.cols_scroll)
            .into_any_element()
    }

    /// One column: its folder's rows, the one chosen on the way to the
    /// column in use on a quiet plate, those chosen in the column in use
    /// on the accent. Rows come and go as the list's do.
    fn view_column(&self, k: usize, dir: String, rows: Rc<Vec<Row>>, failed: Option<String>, active: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        let p = self;
        let handle = p.col_scrolls.get(&dir).cloned().unwrap_or_default();
        let on_way = p.trail.get(k).cloned();
        let mut list = v_flex().py(px(COLUMN_Y));
        if let Some(input) = p.naming.clone().filter(|_| active) {
            list = list.child(
                h_flex()
                    .h(px(ROW_H))
                    .flex_shrink_0()
                    .mx(px(6.))
                    .px(px(CELL_X))
                    .gap(px(6.))
                    .items_center()
                    .child(icons::icon(self.host.icon("", true, false, dark), px(ICON_W)).flex_shrink_0())
                    .child(input.in_row(&theme)),
            );
        }
        let len = rows.len();
        let gone: Vec<(usize, Row, usize)> = p.rows_gone.iter().enumerate().filter(|(_, (d, _, r, when))| *d == dir && r.depth == 0 && when.elapsed() < FOLDER_ANIM).map(|(n, (_, ix, r, _))| ((*ix).min(len), r.clone(), n)).collect();
        let mut items: Vec<AnyElement> = Vec::new();
        let ghosts = |items: &mut Vec<AnyElement>, at: usize, this: &Self, cx: &mut Context<Self>| {
            for (_, r, n) in gone.iter().filter(|(ix, _, _)| *ix == at) {
                let row = this.col_row(k, r, &[], false, false, false, cx);
                items.push(div().overflow_hidden().flex_shrink_0().child(row).with_animation(ElementId::Name(format!("browser-colrow-out-{}-{n}", r.path).into()), Animation::new(FOLDER_ANIM).with_easing(ease_out_quint()), |d, t| d.h(px(ROW_H * (1. - t))).opacity(1. - t)).into_any_element());
            }
        };
        // Only the rows in sight are built, with room for the rest above
        // and below: a column of 3,000 built each row at
        // every draw. While a row comes or goes in it, every row is
        // built, so each stands where the motion has it.
        let moving = !gone.is_empty() || rows.iter().any(|r| p.rows_coming.get(&r.path).is_some_and(|w| w.elapsed() < FOLDER_ANIM));
        let lead = if p.naming.is_some() && active { ROW_H } else { 0. };
        let (sight, above, below) = if moving {
            (0..len, 0., 0.)
        } else {
            let room = f32::from(handle.bounds().size.height);
            let room = if room > 0. { room } else { 1200. };
            let at = (scrolled(&handle, 2. * COLUMN_Y + lead + len as f32 * ROW_H, room) - COLUMN_Y - lead).max(0.);
            let first = ((at / ROW_H).floor() as usize).saturating_sub(1).min(len);
            let last = (((at + room) / ROW_H).ceil() as usize + 1).clamp(first, len);
            (first..last, first as f32 * ROW_H, (len - last) as f32 * ROW_H)
        };
        if above > 0. {
            items.push(div().h(px(above)).flex_shrink_0().into_any_element());
        }
        for (i, r) in rows.iter().enumerate().take(sight.end).skip(sight.start) {
            ghosts(&mut items, i, self, cx);
            let row = self.col_row(k, r, &rows, active, on_way.as_deref() == Some(r.path.as_str()), true, cx).into_any_element();
            items.push(match p.rows_coming.get(&r.path).filter(|w| w.elapsed() < FOLDER_ANIM) {
                // Off its own clock on a box with no id (`the design standard`,
                // A motion keeps no id).
                Some(when) => {
                    let t = run(*when, FOLDER_ANIM).0;
                    div().overflow_hidden().flex_shrink_0().h(px(ROW_H * t)).opacity(t).child(row).child(next_frame()).into_any_element()
                }
                None => row,
            });
        }
        ghosts(&mut items, len, self, cx);
        if below > 0. {
            items.push(div().h(px(below)).flex_shrink_0().into_any_element());
        }
        list = list.children(items).children(failed.map(|e| div().px(px(14.)).py(px(8.)).text_size(px(12.)).text_color(theme.muted_foreground).child(e)));
        let body = div().id(("browser-col", k)).size_full().overflow_y_scroll().track_scroll(&handle).child(list);
        let body = self.ground_events(body, Some(k), dir, cx);
        let ground = theme.background;
        div()
            .relative()
            .w(px(COLUMN_W))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(theme.border.opacity(0.7))
            .child(body)
            .child(edge_fade(&handle, ground, true))
            .child(edge_fade(&handle, ground, false))
            .vertical_scrollbar(&handle)
            .into_any_element()
    }

    /// A row of a column: its icon (a folder open while its own show),
    /// its name, and a folder's arrow at the right.
    #[allow(clippy::too_many_arguments)]
    fn col_row(&self, k: usize, r: &Row, rows: &[Row], active: bool, on_way: bool, live: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        let takes = self.picker_takes(r);
        let on = live && active && self.chosen.contains(&r.path);
        // Whether the rows beside it are chosen too, asked only of a
        // chosen row.
        let ix = if on { rows.iter().position(|x| x.path == r.path) } else { None };
        let near = |d: isize| ix.and_then(|i| rows.get((i as isize + d) as usize).filter(|_| i as isize + d >= 0)).is_some_and(|x| self.chosen.contains(&x.path));
        let joined = (on && near(-1), on && near(1));
        let (sel, ink, quiet) = chosen_look(on, &theme);
        let (way, hover) = plates(&theme);
        let open = r.entry.dir && (on_way || (on && self.chosen.len() == 1));
        let group = SharedString::from(format!("browser-colrow-g-{}", r.path));
        let home = self.homes.get(&self.place).map(|(h, _)| h.clone());
        let title = folder_title(&r.path, home.as_deref());
        let name = self.renaming_of(r).map(|n| n.in_row(&theme)).unwrap_or_else(|| div().flex_1().min_w_0().truncate().text_color(ink).child(title.clone()).into_any_element());
        let row = h_flex()
            .id(SharedString::from(format!("browser-colrow-{}", r.path)))
            .h(px(ROW_H))
            .flex_shrink_0()
            .mx(px(6.))
            .px(px(CELL_X))
            .gap(px(6.))
            .items_center()
            .relative()
            .child(row_plate(6., joined).bg(if on {
                sel
            } else if on_way {
                way
            } else {
                hover.opacity(lit(&group))
            }))
            .when(takes && live, |d| d.child(hover_layer(group)))
            .when(!takes, |d| d.opacity(0.4))
            .child(self.row_art(r, open, on && !dark, ink, cx))
            .child(name)
            .when(r.entry.dir, |d| d.child(Icon::new(IconName::ChevronRight).with_size(px(10.)).flex_shrink_0().text_color(quiet)));
        if !live {
            return row;
        }
        self.item_events(row, r, Some(k), title, cx)
    }

    /// A row shown large, in a box `w` by `h`: a picture of this computer
    /// as it is, anything else by its kind's icon; under it its name and, in
    /// the quiet ink, its size and the day it was changed.
    fn view_preview(&self, r: &Row, w: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let home = self.homes.get(&self.place).map(|(h, _)| h.clone());
        let title = folder_title(&r.path, home.as_deref());
        let picture = !r.entry.dir && self.picker_local() && self.preview_pictures.as_ref().is_some_and(|k| k.draws(&step_name(&r.entry.name)));
        let art = if picture { div().w(px(w)).h(px(h)).flex().items_center().justify_center().child(self.view_art(r, w.min(h), PREVIEW_PX, true, cx)) } else { div().child(self.view_art(r, (h * 0.7).clamp(56., 128.), 0, true, cx)) };
        let changed = r.entry.modified.map(day);
        let facts = match (r.entry.size.filter(|_| !r.entry.dir), changed) {
            (Some(n), Some(d)) => format!("{} · {d}", human_size(n)),
            (Some(n), None) => human_size(n),
            (None, Some(d)) => d,
            (None, None) => String::new(),
        };
        // Written over in its column, it is read here as it is written.
        let title = self.renaming_of(r).map(|n| n.typed(cx)).unwrap_or(title);
        let name = div().max_w(px(w)).truncate().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child(title);
        v_flex().items_center().gap(px(6.)).max_w(px(w)).child(art).child(div().h(px(4.))).child(name).child(div().h(px(16.)).text_size(px(12.)).text_color(theme.muted_foreground).child(facts)).into_any_element()
    }
}
