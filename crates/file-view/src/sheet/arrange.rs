//! What is done to pictures, shapes and the others over the cells: turned, cut, colored, put in line, one over another, together and apart; and the list of them all.

use gridcraft_model::{Color, Image, ObjectTag, Recolor, Shape, Sheet, Turned};

use super::dialogs::{done, figure, is, Then, Topic};
use super::form::{field, flag, key_of, line, switch, Held, Part, Plan};
use super::more::one;
use super::objects::{Object, Place4, What};
use super::*;
use crate::i18n::phrase;
use crate::menu::Entry;
use crate::ribbon::{call, menu, named, Hue, Set, Tool};

/// The looks a picture's colors can be given at a press.
const COLORS: [(&str, &str); 4] = [("none", phrase("No Recolor")), ("gray", phrase("Grayscale")), ("ink", phrase("Black and White: 50%")), ("sepia", phrase("Sepia"))];

const CLEAR: [u32; 7] = [0, 15, 30, 50, 65, 80, 95];

/// The parts across and down a picture can be cut to.
const SHAPES: [(&str, f32); 8] = [("1:1", 1.), ("2:3", 2. / 3.), ("3:4", 0.75), ("4:5", 0.8), ("3:2", 1.5), ("4:3", 4. / 3.), ("5:4", 1.25), ("16:9", 16. / 9.)];

const DASHES: [(&str, &str); 7] = [("solid", phrase("Solid")), ("sysDot", phrase("Round Dot")), ("sysDash", phrase("Square Dot")), ("dash", phrase("Dash")), ("dashDot", phrase("Dash Dot")), ("lgDash", phrase("Long Dash")), ("lgDashDot", phrase("Long Dash Dot"))];
const WIDTHS: [f32; 8] = [0.25, 0.5, 0.75, 1., 1.5, 2.25, 3., 6.];

impl SheetPane {
    /// The sheet's objects changed as one step, where the sheet lets them be.
    fn rework(&mut self, label: &str, how: impl FnOnce(&mut Sheet) -> bool, cx: &mut Context<Self>) -> bool {
        self.mind();
        let Some(b) = self.data.book_mut() else { return false };
        if b.sheet().is_protected() && !b.sheet().protection.as_ref().is_some_and(|p| p.objects) {
            self.say(t("This sheet is protected."), cx);
            return false;
        }
        let ix = b.ix();
        let did = b.change(label, |wb| wb.sheets.get_mut(ix).map(Arc::make_mut).is_some_and(how));
        self.after(cx);
        did
    }

    /// Every chosen picture changed.
    pub(super) fn repicture(&mut self, how: impl Fn(&mut Image), cx: &mut Context<Self>) {
        let all: Vec<u32> = self.chosen_objects().into_iter().filter(|o| o.what == What::Image).map(|o| o.id).collect();
        self.rework(
            "Picture",
            |s| {
                let mut any = false;
                for i in s.images.iter_mut().filter(|i| all.contains(&i.id)) {
                    let was = i.clone();
                    how(i);
                    any |= *i != was;
                }
                any
            },
            cx,
        );
    }

    fn reshape_all(&mut self, how: impl Fn(&mut Shape), cx: &mut Context<Self>) {
        let all: Vec<u32> = self.chosen_objects().into_iter().filter(|o| o.what == What::Shape).map(|o| o.id).collect();
        self.rework(
            "Shape",
            |s| {
                let mut any = false;
                for i in s.shapes.iter_mut().filter(|i| all.contains(&i.id)) {
                    let was = i.clone();
                    how(i);
                    any |= *i != was;
                }
                any
            },
            cx,
        );
    }

    /// Those chosen, or this one, turned or seen from behind.
    pub(super) fn set_turn(&mut self, how: impl Fn(&mut Turned), only: Option<Object>, cx: &mut Context<Self>) {
        let all = only.map_or_else(|| self.chosen_objects(), |o| vec![o]);
        self.rework(
            "Rotate",
            |s| {
                let mut any = false;
                for o in &all {
                    let place = match o.what {
                        What::Image => s.images.iter_mut().find(|i| i.id == o.id).map(|i| &mut i.look.place),
                        What::Shape => s.shapes.iter_mut().find(|i| i.id == o.id).map(|i| &mut i.format.place),
                        _ => None,
                    };
                    let Some(place) = place else { continue };
                    let was = *place;
                    how(place);
                    place.angle = place.angle.rem_euclid(360.);
                    any |= *place != was;
                }
                any
            },
            cx,
        );
    }

    /// A picture's whole size, with what is cut off it, in points: its frame as `now` would have it cut.
    fn cut_by(&self, o: Object, now: Place4) -> Option<[f32; 4]> {
        let image = self.data.book()?.sheet().images.iter().find(|i| i.id == o.id)?;
        let carried = self.carried;
        let was = {
            // Where it stands in the file, whatever is being dragged.
            let geo = self.geo();
            let _ = carried;
            self.stands(&geo, o)?
        };
        let [l, t, r, b] = image.look.crop;
        let (w, h) = (was[2] / (1. - l - r).max(0.01), was[3] / (1. - t - b).max(0.01));
        let place = image.look.place;
        // From behind, its left is at the right.
        let (dl, dr) = ((now[0] - was[0]) / w, (was[0] + was[2] - now[0] - now[2]) / w);
        let (dt, db) = ((now[1] - was[1]) / h, (was[1] + was[3] - now[1] - now[3]) / h);
        let (dl, dr) = if place.flip_h { (dr, dl) } else { (dl, dr) };
        let (dt, db) = if place.flip_v { (db, dt) } else { (dt, db) };
        Some([l + dl, t + dt, r + dr, b + db])
    }

    /// Its look as it is being cut.
    pub(super) fn cut_look(&self, o: Object) -> Option<[f32; 4]> {
        let (_, place) = self.carried.filter(|(c, _)| *c == o && self.cutting == Some(o))?;
        self.cut_by(o, place)
    }

    pub(super) fn cut_to(&mut self, o: Object, place: Place4, cx: &mut Context<Self>) {
        let Some(crop) = self.cut_by(o, place) else { return };
        let mark = self.data.book().map(|b| b.mark());
        self.set_place(o, place, cx);
        self.rework("Crop", |s| s.images.iter_mut().find(|i| i.id == o.id).map(|i| i.look.crop = crop.map(|v| if v.abs() < 0.0005 { 0. } else { v })).is_some(), cx);
        if let Some((b, mark)) = self.data.book_mut().zip(mark) {
            b.gather(mark);
        }
    }

    /// A picture cut to a shape about its middle, as wide or as tall as it is.
    fn cut_as(&mut self, shape: f32, cx: &mut Context<Self>) {
        let Some(o) = self.object.filter(|o| o.what == What::Image) else { return };
        let geo = self.geo();
        let Some([x, y, w, h]) = self.stands(&geo, o) else { return };
        let (nw, nh) = if w / h > shape { (h * shape, h) } else { (w, w / shape) };
        self.cut_to(o, [x + (w - nw) / 2., y + (h - nh) / 2., nw, nh], cx);
    }

    /// The chosen ones put in line, or with the same room between them.
    fn line_up(&mut self, how: &str, cx: &mut Context<Self>) {
        let geo = self.geo();
        let all: Vec<(Object, Place4)> = self.chosen_objects().into_iter().filter_map(|o| Some((o, self.stands(&geo, o)?))).collect();
        if all.len() < 2 {
            return;
        }
        let least = |f: fn(&Place4) -> f32| all.iter().map(|a| f(&a.1)).fold(f32::MAX, f32::min);
        let most = |f: fn(&Place4) -> f32| all.iter().map(|a| f(&a.1)).fold(f32::MIN, f32::max);
        let (l, t, r, b) = (least(|p| p[0]), least(|p| p[1]), most(|p| p[0] + p[2]), most(|p| p[1] + p[3]));
        let mut to: Vec<(Object, Place4)> = all.clone();
        match how {
            "across" | "down" => {
                let i = usize::from(how == "down");
                to.sort_by(|a, b| a.1[i].total_cmp(&b.1[i]));
                let whole: f32 = to.iter().map(|a| a.1[i + 2]).sum();
                let gap = (if i == 0 { r - l } else { b - t } - whole) / (to.len() - 1) as f32;
                let mut at = if i == 0 { l } else { t };
                for p in &mut to {
                    p.1[i] = at;
                    at += p.1[i + 2] + gap;
                }
            }
            _ => {
                for (_, p) in &mut to {
                    match how {
                        "left" => p[0] = l,
                        "center" => p[0] = (l + r - p[2]) / 2.,
                        "right" => p[0] = r - p[2],
                        "top" => p[1] = t,
                        "middle" => p[1] = (t + b - p[3]) / 2.,
                        _ => p[1] = b - p[3],
                    }
                }
            }
        }
        let mark = self.data.book().map(|b| b.mark());
        for (o, p) in to {
            self.set_place(o, p, cx);
        }
        if let Some((b, mark)) = self.data.book_mut().zip(mark) {
            b.gather(mark);
        }
    }

    /// One over the next, or over all.
    fn lift(&mut self, up: bool, all: bool, cx: &mut Context<Self>) {
        let chosen: Vec<u32> = self.chosen_objects().into_iter().flat_map(|o| self.parts_of(o)).map(|o| o.id).collect();
        // Only what is seen counts as something to go over.
        let seen: Vec<u32> = self.objects().into_iter().flat_map(|o| self.parts_of(o)).map(|o| o.id).collect();
        self.rework(
            "Order",
            |s| {
                let was = s.stack();
                let mut order = was.clone();
                let (mine, others): (Vec<u32>, Vec<u32>) = order.iter().partition(|x| chosen.contains(x));
                if all {
                    order = if up { [others, mine].concat() } else { [mine, others].concat() };
                } else {
                    let next = if up { order.iter().rposition(|x| chosen.contains(x)).and_then(|i| order[i + 1..].iter().find(|x| seen.contains(x)).copied()) } else { order.iter().position(|x| chosen.contains(x)).and_then(|i| order[..i].iter().rev().find(|x| seen.contains(x)).copied()) };
                    let Some(next) = next else { return false };
                    // A group is gone over whole.
                    let next = s.ties.iter().find(|t| t.of.contains(&next)).and_then(|t| { let mut all = was.iter().filter(|x| t.of.contains(x)); if up { all.next_back() } else { all.next() } }).copied().unwrap_or(next);
                    let mut rest = others;
                    let at = rest.iter().position(|x| *x == next).unwrap_or(0) + usize::from(up);
                    rest.splice(at..at, mine);
                    order = rest;
                }
                let changed = order != was;
                s.order = order;
                changed
            },
            cx,
        );
    }

    fn together(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(b) = self.data.book() else { return };
        let (id, theme) = (b.wb().next_object_id(), b.wb().theme.clone());
        let all = self.chosen_objects();
        if on {
            let of = |what: What| all.iter().filter(|o| o.what == what).map(|o| o.id).collect::<Vec<_>>();
            if all.iter().any(|o| matches!(o.what, What::Control | What::Tie)) {
                if !self.groups() {
                    return self.say(t("Pictures and shapes can be grouped."), cx);
                }
                if let Some(o) = self.tie_up(&all, cx) {
                    self.choose_object(Some(o), cx);
                }
                return;
            }
            let (images, shapes) = (of(What::Image), of(What::Shape));
            if images.len() + shapes.len() < 2 || images.len() + shapes.len() < all.len() {
                return self.say(t("Pictures and shapes can be grouped."), cx);
            }
            if self.rework("Group", |s| gridcraft_xlsx::groups::group(s, &images, &shapes, &theme, id).is_some(), cx) {
                self.choose_object(Some(Object { what: What::Shape, id }), cx);
            }
            return;
        }
        let Some(o) = self.object else { return };
        if o.what == What::Tie {
            let parts = self.parts_of(o);
            if self.rework("Ungroup", |s| gridcraft_xlsx::groups::untie(s, o.id).is_some(), cx) {
                self.choose_object(parts.first().copied(), cx);
                self.also = parts.into_iter().skip(1).collect();
                cx.notify();
            }
            return;
        }
        let mut made = None;
        let did = self.rework(
            "Ungroup",
            |s| {
                made = gridcraft_xlsx::groups::ungroup(s, o.id, id);
                made.is_some()
            },
            cx,
        );
        match made.filter(|_| did) {
            Some(all) => {
                let mut all = all.into_iter().map(|(picture, id)| Object { what: if picture { What::Image } else { What::Shape }, id });
                self.choose_object(all.next(), cx);
                self.also = all.collect();
                cx.notify();
            }
            None => self.say(t("This group cannot be taken apart."), cx),
        }
    }

    /// Objects with a form control among them put together: the group.
    pub(super) fn tie_up(&mut self, all: &[Object], cx: &mut Context<Self>) -> Option<Object> {
        let id = self.data.book()?.wb().next_object_id();
        let ids: Vec<u32> = all.iter().map(|o| o.id).collect();
        self.rework("Group", |s| gridcraft_xlsx::groups::tie(s, &ids, id), cx).then_some(Object { what: What::Tie, id })
    }

    /// The choices of these menus, `arr-` before each.
    pub(super) fn arrange_act(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (what, with) = id.split_once('=').unwrap_or((id, ""));
        let n = with.parse::<f32>().unwrap_or(0.);
        match what {
            "up" => self.lift(true, false, cx),
            "down" => self.lift(false, false, cx),
            "top" => self.lift(true, true, cx),
            "under" => self.lift(false, true, cx),
            "line" => self.line_up(with, cx),
            "group" => self.together(true, cx),
            "apart" => self.together(false, cx),
            "turn" => self.set_turn(|p| p.angle += n, None, cx),
            "flip-h" => self.set_turn(|p| p.flip_h = !p.flip_h, None, cx),
            "flip-v" => self.set_turn(|p| p.flip_v = !p.flip_v, None, cx),
            "cut" => {
                self.cutting = if self.cutting.is_some() { None } else { self.object.filter(|o| o.what == What::Image) };
                cx.notify();
            }
            "cut-as" => self.cut_as(n, cx),
            "color" => {
                let look = match with {
                    "gray" => Recolor::Grayscale,
                    "ink" => Recolor::BlackAndWhite(50),
                    "sepia" => Recolor::Duotone(Color::rgb(0x2B, 0x1B, 0x0E), Color::rgb(0xF4, 0xE4, 0xC6)),
                    accent => accent.parse::<u8>().map_or(Recolor::None, |n| Recolor::Duotone(Color::rgb(0, 0, 0), Color::Theme(n, 600))),
                };
                self.repicture(|i| i.look.recolor = look, cx);
            }
            "clear" => self.repicture(|i| i.look.clear = n as u32, cx),
            "light" => self.repicture(|i| i.look.bright = n as i32, cx),
            "contrast" => self.repicture(|i| i.look.contrast = n as i32, cx),
            "reset" => {
                // As its file has it: the frame grows back to what was cut off.
                let geo = self.geo();
                if let Some((o, [x, y, w, h])) = self.object.and_then(|o| Some((o, self.stands(&geo, o)?))) {
                    let crop = self.data.book().and_then(|b| b.sheet().images.iter().find(|i| i.id == o.id)).map_or([0.; 4], |i| i.look.crop);
                    let mark = self.data.book().map(|b| b.mark());
                    if crop != [0.; 4] {
                        let (fw, fh) = (w / (1. - crop[0] - crop[2]).max(0.01), h / (1. - crop[1] - crop[3]).max(0.01));
                        self.set_place(o, [x - crop[0] * fw, y - crop[1] * fh, fw, fh], cx);
                    }
                    self.repicture(|i| i.look = Default::default(), cx);
                    self.cut_back(cx);
                    if let Some((b, mark)) = self.data.book_mut().zip(mark) {
                        b.gather(mark);
                    }
                }
            }
            "wide" => {
                self.repicture(|i| i.look.line = Some((i.look.line.map_or(Color::Theme(1, 0), |l| l.0), n)), cx);
                self.reshape_all(
                    |s| {
                        s.format.line_width = Some(n);
                        s.format.no_line = false;
                        if s.line == Color::Auto {
                            s.line = Color::Theme(1, 0);
                        }
                    },
                    cx,
                );
            }
            "dash" => self.reshape_all(|s| s.format.dash = Some(with.to_string()).filter(|d| d != "solid"), cx),
            "outline" => self.reshape_all(
                |s| {
                    if s.format.group.is_empty() {
                        (s.format.geom, s.format.adjust) = (Some(with.to_string()), vec![]);
                    }
                },
                cx,
            ),
            _ => {}
        }
        let _ = window;
        self.follow();
    }

    /// What every object has: its size, its place among the others, and its end.
    pub(super) fn arrange(&self, o: Object) -> Vec<Set<Self>> {
        let many = self.chosen_objects().len();
        let turns = matches!(o.what, What::Image | What::Shape) && !self.is_drawn(o);
        let grouped = self.shape_of(o).is_some_and(|s| !s.format.group.is_empty()) || o.what == What::Tie;
        let at = |how: &str, icon: &'static str, words: &'static str| Entry::choice(format!("arr-line={how}"), icon, t(words));
        let mut tools = vec![
            super::tools::size_tool(),
            menu(
                "sheet-object-order",
                "icons/bring-front.svg",
                phrase("Order"),
                vec![
                    one("arr-top", "icons/bring-front.svg", phrase("Bring to Front")),
                    one("arr-under", "icons/send-back.svg", phrase("Send to Back")),
                    Entry::Rule,
                    one("arr-up", "icons/arrow-up.svg", phrase("Bring Forward")),
                    one("arr-down", "icons/arrow-down.svg", phrase("Send Backward")),
                    Entry::Rule,
                    one("card:objects", "icons/stack-2.svg", phrase("Selection Pane…")),
                ],
            ),
            call("sheet-object-out", "icons/trash.svg", phrase("Delete"), |this: &mut Self, w, cx| this.object_act("out", w, cx)),
        ];
        if turns {
            tools.push(menu("sheet-object-turn", "icons/rotate-clockwise.svg", phrase("Rotate"), vec![
                one("arr-turn=90", "icons/arrow-forward-up.svg", phrase("Rotate Right 90°")),
                one("arr-turn=-90", "icons/arrow-back-up.svg", phrase("Rotate Left 90°")),
                Entry::Rule,
                one("arr-flip-v", "icons/flip-vertical.svg", phrase("Flip Vertical")),
                one("arr-flip-h", "icons/flip-horizontal.svg", phrase("Flip Horizontal")),
                Entry::Rule,
                one("card:turn", "icons/settings-2.svg", phrase("More Rotation Options…")),
            ]));
        }
        tools.push(
            menu("sheet-object-line", "icons/layout-align-center.svg", phrase("Align"), vec![
                at("left", "icons/layout-align-left.svg", phrase("Align Left|objects")),
                at("center", "icons/layout-align-center.svg", phrase("Align Center|objects")),
                at("right", "icons/layout-align-right.svg", phrase("Align Right|objects")),
                Entry::Rule,
                at("top", "icons/layout-align-top.svg", phrase("Align Top|objects")),
                at("middle", "icons/layout-align-middle.svg", phrase("Align Middle|objects")),
                at("bottom", "icons/layout-align-bottom.svg", phrase("Align Bottom|objects")),
                Entry::Rule,
                at("across", "icons/spacing-horizontal.svg", phrase("Distribute Horizontally")),
                at("down", "icons/spacing-vertical.svg", phrase("Distribute Vertically")),
            ])
            .live(many > 1),
        );
        tools.push(menu("sheet-object-group", "icons/group.svg", phrase("Group|objects"), vec![one("arr-group", "icons/group.svg", phrase("Group|objects")), one("arr-apart", "icons/ungroup.svg", phrase("Ungroup"))]).live(self.groups() || grouped));
        vec![named(Hue::Lay, tools)]
    }

    /// A picture's own tools, after the first.
    pub(super) fn picture_tools(&self) -> Vec<Tool<Self>> {
        let Some(image) = self.object.and_then(|o| self.data.book()?.sheet().images.iter().find(|i| i.id == o.id)) else { return Vec::new() };
        let look = &image.look;
        let mark = |id: String, icon: &'static str, words: String, on: bool| Entry::Choice { id: id.into(), icon, label: words.into(), picture: false, chosen: on };
        let signed = |n: i32| if n > 0 { format!("+{n}%") } else { format!("{n}%") };
        let mut lights = vec![Entry::Note(t("Brightness").into())];
        lights.extend([-40, -20, 0, 20, 40].map(|n| mark(format!("arr-light={n}"), "icons/sun.svg", signed(n), look.bright == n)));
        lights.extend([Entry::Rule, Entry::Note(t("Contrast").into())]);
        lights.extend([-40, -20, 0, 20, 40].map(|n| mark(format!("arr-contrast={n}"), "icons/contrast-2.svg", signed(n), look.contrast == n)));
        lights.extend([Entry::Rule, one("card:picture", "icons/settings-2.svg", phrase("Picture Corrections Options…"))]);
        let now = match look.recolor {
            Recolor::None => "none".to_string(),
            Recolor::Grayscale => "gray".into(),
            Recolor::BlackAndWhite(_) => "ink".into(),
            Recolor::Duotone(_, Color::Theme(n, _)) => n.to_string(),
            Recolor::Duotone(..) => "sepia".into(),
        };
        let mut inks: Vec<Entry> = COLORS.iter().map(|(k, words)| mark(format!("arr-color={k}"), "icons/palette.svg", t(words).into(), now == *k)).collect();
        inks.push(Entry::Rule);
        inks.extend((1..=6u8).map(|n| mark(format!("arr-color={}", n + 3), "icons/palette.svg", tf("Accent {n}", &[("n", &n)]), now == (n + 3).to_string())));
        let mut cuts = vec![one("arr-cut", "icons/crop.svg", phrase("Crop")), Entry::Rule];
        cuts.extend(SHAPES.iter().map(|(words, n)| Entry::choice(format!("arr-cut-as={n}"), if *n > 1. { "icons/rectangle.svg" } else if *n < 1. { "icons/rectangle-vertical.svg" } else { "icons/square.svg" }, *words)));
        vec![
            call("sheet-picture-cut", "icons/crop.svg", phrase("Crop"), |this: &mut Self, w, cx| this.arrange_act("cut", w, cx)).lit(self.cutting.is_some()).kinds("sheet-picture-cuts", phrase("Aspect Ratio"), crate::ribbon::Do::Menu(cuts)),
            menu("sheet-picture-light", "icons/brightness-up.svg", phrase("Corrections"), lights).lit(look.bright != 0 || look.contrast != 0),
            menu("sheet-picture-color", "icons/palette.svg", phrase("Color"), inks).lit(look.recolor != Recolor::None),
            menu("sheet-picture-clear", "icons/droplet-half.svg", phrase("Transparency"), CLEAR.iter().map(|n| mark(format!("arr-clear={n}"), "icons/droplet.svg", format!("{n}%"), look.clear == *n)).collect()).lit(look.clear > 0),
            call("sheet-picture-line", "icons/pencil.svg", phrase("Picture Border"), |this: &mut Self, w, cx| this.drop_colors("sheet-picture-line", w, cx)).short(phrase("Border")).kinds("sheet-picture-lines", phrase("Weight"), crate::ribbon::Do::Menu(WIDTHS.iter().map(|n| mark(format!("arr-wide={n}"), "icons/line-height.svg", format!("{} pt", super::strip::neat(*n as f64)), look.line.is_some_and(|l| (l.1 - n).abs() < 0.01))).collect())),
            call("sheet-picture-reset", "icons/refresh.svg", phrase("Reset Picture"), |this: &mut Self, w, cx| this.arrange_act("reset", w, cx)).short(phrase("Reset|picture")).live(!super::art::plain(look) || look.line.is_some() || self.is_cut()),
            crate::ribbon::does("part-cut", "icons/background.svg", phrase("Remove Background"), "cutout.open", serde_json::json!({})).lit(self.is_cut()),
        ]
    }

    /// The weights and the dashes of a shape's line.
    pub(super) fn line_rows(&self, s: &Shape) -> Vec<Entry> {
        let mut rows = vec![Entry::Note(t("Weight").into())];
        rows.extend(WIDTHS.iter().map(|n| Entry::Choice { id: format!("arr-wide={n}").into(), icon: "icons/line-height.svg", label: format!("{} pt", super::strip::neat(*n as f64)).into(), picture: false, chosen: (s.format.line_width.unwrap_or(0.75) - n).abs() < 0.01 }));
        rows.extend([Entry::Rule, Entry::Note(t("Dashes").into())]);
        rows.extend(DASHES.iter().map(|(k, w)| Entry::Choice { id: format!("arr-dash={k}").into(), icon: "icons/minus.svg", label: t(w).into(), picture: false, chosen: s.format.dash.as_deref().unwrap_or("solid") == *k }));
        rows
    }

    pub(super) fn plan_object(&self, topic: &Topic, held: Option<&Held>) -> Option<Plan> {
        let b = self.data.book()?;
        let s = b.sheet();
        let or = |key: &str, first: String| held.and_then(|h| h.get(key).cloned()).unwrap_or(first);
        Some(match topic.kind {
            "objects" => {
                let (mut lines, mut had) = (vec![], vec![]);
                let all = self.all_objects();
                let n = all.len();
                let writing = held.and_then(|h| h.get(super::form::WRITING)).cloned().unwrap_or_default();
                // The highest first, as they lie.
                for (i, o) in all.iter().rev().enumerate() {
                    let k = key_of(format!("name {}", o.id));
                    let hidden = s.tags.get(&o.id).is_some_and(|t| t.hidden);
                    // A name is words, and a field while it is written.
                    if writing == o.id.to_string() {
                        had.extend([(k, or(k, self.object_name(*o))), (super::form::WRITING, writing.clone())]);
                        lines.push(line("", vec![field(k)]));
                        continue;
                    }
                    let (go, name) = (key_of(format!("go {}", o.id)), key_of(format!("write {}", o.id)));
                    let mut one = super::form::thing(
                        self.object_name(*o),
                        (go, name),
                        self.object == Some(*o) || self.also.contains(o),
                        vec![
                            Part::Button { act: name, icon: "icons/pencil-simple.svg", words: phrase("Rename"), live: true },
                            Part::Button { act: key_of(format!("eye {}", o.id)), icon: if hidden { "icons/eye-off.svg" } else { "icons/eye.svg" }, words: if hidden { phrase("Show") } else { phrase("Hide") }, live: true },
                            Part::Button { act: key_of(format!("up {}", o.id)), icon: "icons/arrow-up.svg", words: phrase("Bring Forward"), live: i > 0 },
                            Part::Button { act: key_of(format!("down {}", o.id)), icon: "icons/arrow-down.svg", words: phrase("Send Backward"), live: i + 1 < n },
                        ],
                    );
                    one.off = hidden;
                    lines.push(one);
                }
                Plan::new(phrase("Done"), had, lines).foot("none", "icons/eye-off.svg", phrase("Hide All")).foot("all", "icons/eye.svg", phrase("Show All|objects")).wide(420., 0.)
            }
            "turn" => {
                let o = self.object?;
                let place = self.turn_of(o);
                Plan::new(
                    phrase("Done"),
                    vec![("angle", or("angle", super::strip::neat(place.angle as f64))), ("h", or("h", flag(place.flip_h))), ("v", or("v", flag(place.flip_v)))],
                    vec![line(t("Rotation"), vec![Part::Field { key: "angle", unit: "°" }]), line(t("Flip Horizontal"), vec![switch("h")]), line(t("Flip Vertical"), vec![switch("v")])],
                )
                .wide(300., 120.)
            }
            "picture" => {
                let i = s.images.iter().find(|i| Some(i.id) == self.object.map(|o| o.id))?;
                let l = &i.look;
                let pct = |v: f32| super::strip::neat((v * 1000.).round() as f64 / 10.);
                let per = |key: &'static str| Part::Field { key, unit: "%" };
                Plan::new(
                    phrase("Done"),
                    vec![
                        ("light", or("light", l.bright.to_string())),
                        ("contrast", or("contrast", l.contrast.to_string())),
                        ("clear", or("clear", l.clear.to_string())),
                        ("l", or("l", pct(l.crop[0]))),
                        ("t", or("t", pct(l.crop[1]))),
                        ("r", or("r", pct(l.crop[2]))),
                        ("b", or("b", pct(l.crop[3]))),
                    ],
                    vec![
                        line(t("Brightness"), vec![per("light")]),
                        line(t("Contrast"), vec![per("contrast")]),
                        line(t("Transparency"), vec![per("clear")]),
                        line(format!("{} {}, {}", t("Crop"), t("Left"), t("Right")), vec![per("l"), per("r")]),
                        line(format!("{} {}, {}", t("Crop"), t("Top"), t("Bottom")), vec![per("t"), per("b")]),
                    ],
                )
                .wide(380., 150.)
            }
            _ => return None,
        })
    }

    /// What an object is called: by its file, or by what it is.
    fn object_name(&self, o: Object) -> String {
        let s = self.data.book().map(|b| b.sheet());
        if let Some(c) = self.control_of(o).filter(|c| !c.name.is_empty()) {
            return c.name.clone();
        }
        if let Some(tag) = s.and_then(|s| s.tags.get(&o.id)).filter(|t| !t.name.is_empty()) {
            return tag.name.clone();
        }
        // One the engine reads nothing of says its name itself.
        let own = s.and_then(|s| crate::parts::take::sheet_xml(s, o.id)).and_then(|x| crate::parts::xml::parse(x.split("cNvPr ").nth(1)?.split('>').next().map(|a| format!("<x {}/>", a.trim_end_matches('/')))?.as_bytes())).and_then(|d| d.root.attr("name").map(str::to_string));
        if let Some(name) = own.filter(|n| !n.is_empty()) {
            return name;
        }
        let words = match o.what {
            What::Chart => t("Chart"),
            What::Image => t("Picture"),
            What::Slicer => t("Slicer"),
            What::Shape => t("Shape"),
            What::Control => t("Form Control"),
            What::Tie => t("Group|name"),
        };
        format!("{words} {}", o.id)
    }

    pub(super) fn answer_object(&mut self, topic: &Topic, act: &'static str, h: &Held, window: &mut Window, cx: &mut Context<Self>) -> Option<Then> {
        Some(match topic.kind {
            "objects" => {
                let nth = act.split_once(' ').and_then(|(w, i)| Some((w, i.parse::<u32>().ok()?)));
                let all = self.all_objects();
                // A name being written is taken with whatever is pressed.
                let writing = super::dialogs::said(h, super::form::WRITING).parse::<u32>().ok();
                if let Some((id, name)) = writing.and_then(|id| Some((id, h.get(format!("name {id}").as_str())?.clone()))) {
                    if !name.is_empty() && all.iter().find(|o| o.id == id).is_some_and(|o| self.object_name(*o) != name) {
                        self.rework(
                            "Rename",
                            |s| {
                                match s.controls.iter_mut().find(|c| c.id == id) {
                                    Some(c) => c.name = name,
                                    None => s.tags.entry(id).or_insert_with(ObjectTag::default).name = name,
                                }
                                true
                            },
                            cx,
                        );
                    }
                }
                match (act, nth) {
                    (_, Some(("write", id))) => return Some(Then::Again(std::iter::once((super::form::WRITING, id.to_string())).collect())),
                    ("done", _) if writing.is_none() => return Some(Then::Close),
                    ("done", _) => {}
                    (_, Some((what @ ("up" | "down"), id))) => {
                        let Some(o) = all.iter().find(|o| o.id == id) else { return Some(Then::Stay) };
                        let was = (self.object, self.also.clone());
                        (self.object, self.also) = (Some(*o), vec![]);
                        self.lift(what == "up", false, cx);
                        (self.object, self.also) = was;
                    }
                    (_, Some(("go", id))) => {
                        // With ⇧ or ⌘ it is chosen beside those that are.
                        if let Some(o) = all.into_iter().find(|o| o.id == id && self.objects().contains(o)) {
                            let m = window.modifiers();
                            if m.shift || m.secondary(cx) { self.choose_beside(o, cx) } else { self.choose_object(Some(o), cx) }
                        }
                    }
                    ("all" | "none", _) | (_, Some(("eye", _))) => {
                        let only = nth.map(|n| n.1);
                        let ids: Vec<u32> = all.iter().map(|o| o.id).filter(|id| only.is_none_or(|x| x == *id)).collect();
                        self.rework(
                            "Hide",
                            |s| {
                                for id in ids {
                                    let tag = s.tags.entry(id).or_default();
                                    tag.hidden = match act {
                                        "all" => false,
                                        "none" => true,
                                        _ => !tag.hidden,
                                    };
                                }
                                true
                            },
                            cx,
                        );
                        if self.object.is_some_and(|o| !self.objects().contains(&o)) {
                            self.choose_object(None, cx);
                        }
                    }
                    _ => return Some(Then::Close),
                }
                // Said again from the workbook as it now is, with nothing being written.
                let mut h = h.clone();
                h.retain(|k, _| *k != super::form::WRITING && !k.starts_with("name "));
                Then::Again(h)
            }
            "turn" => {
                let (angle, fh, fv) = (figure(h, "angle").unwrap_or(0.) as f32, is(h, "h"), is(h, "v"));
                self.set_turn(|p| *p = Turned { angle, flip_h: fh, flip_v: fv }, None, cx);
                Then::Close
            }
            "picture" => {
                let of = |k: &str, a: f64, z: f64| figure(h, k).unwrap_or(0.).clamp(a, z);
                let crop = ["l", "t", "r", "b"].map(|k| (of(k, -500., 99.) / 100.) as f32);
                if crop[0] + crop[2] > 0.99 || crop[1] + crop[3] > 0.99 {
                    return Some(Then::Stay);
                }
                let (light, contrast, clear) = (of("light", -100., 100.) as i32, of("contrast", -100., 100.) as i32, of("clear", 0., 100.) as u32);
                let geo = self.geo();
                let Some((o, was)) = self.object.and_then(|o| Some((o, self.stands(&geo, o)?))) else { return Some(Then::Close) };
                let old = self.data.book().and_then(|b| b.sheet().images.iter().find(|i| i.id == o.id)).map_or([0.; 4], |i| i.look.crop);
                let mark = self.data.book().map(|b| b.mark());
                // The picture stays as large as it is, and its frame is what is left of it.
                if old.iter().zip(&crop).any(|(a, b)| (a - b).abs() > 0.0005) {
                    let (w, hh) = (was[2] / (1. - old[0] - old[2]).max(0.01), was[3] / (1. - old[1] - old[3]).max(0.01));
                    self.set_place(o, [was[0] + (crop[0] - old[0]) * w, was[1] + (crop[1] - old[1]) * hh, w * (1. - crop[0] - crop[2]), hh * (1. - crop[1] - crop[3])], cx);
                }
                self.repicture(
                    |i| {
                        (i.look.bright, i.look.contrast, i.look.clear) = (light, contrast, clear);
                        i.look.crop = crop;
                    },
                    cx,
                );
                if let Some((b, mark)) = self.data.book_mut().zip(mark) {
                    b.gather(mark);
                }
                done(true)
            }
            _ => return None,
        })
    }
}
