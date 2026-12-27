//! A cell whose words have looks of their own, while they are written in: they are painted by what paints them when they are only read, each letter with its face, its size, its line and its height over the others, with the caret and what is chosen beside them (`naming::Written`). A cell of one plain look is the field's own (`render_field`), whose letters stand in the same place.

use super::*;
use crate::naming::{Row, Written};

/// A line of them as it is set, from the cell's upper left corner.
pub(in crate::sheet) struct Line {
    span: std::ops::Range<usize>,
    set: Laid,
    at: Point<Pixels>,
    tall: Pixels,
}

/// How far along each letter of `words` begins, and where the last ends, in one walk: asked for one at a time each is looked for from the line's beginning. `from` is where the words begin, by byte and along.
fn places(line: &ShapedLine, words: &str, from: (usize, f32), out: &mut Vec<(usize, f32)>) {
    // Words that go the other way have their letters in no such order.
    let ordered = line.runs.iter().flat_map(|r| r.glyphs.iter()).is_sorted_by_key(|g| g.index);
    let mut set = line.runs.iter().flat_map(|r| r.glyphs.iter()).peekable();
    for (i, _) in words.char_indices() {
        let x = if ordered {
            while set.next_if(|g| g.index < i).is_some() {}
            set.peek().map_or(line.width(), |g| g.position.x)
        } else {
            line.x_for_index(i)
        };
        out.push((from.0 + i, from.1 + f32::from(x)));
    }
}

impl Line {
    fn x(&self, at: usize) -> f32 {
        f32::from(match &self.set {
            Laid::Even(l) => l.x_for_index(at),
            Laid::Runs { pieces, wide, .. } => {
                let mut x = px(0.);
                for (l, _, part) in pieces {
                    if at < part.end {
                        return f32::from(x + l.x_for_index(at.saturating_sub(part.start)));
                    }
                    x += l.width();
                }
                *wide
            }
        })
    }

    fn row(&self, words: &str, from: Point<Pixels>, size: Pixels) -> Row {
        let words = &words[self.span.clone()];
        let mut xs = Vec::with_capacity(words.len() + 1);
        let end = match &self.set {
            Laid::Even(l) => {
                places(l, words, (0, 0.), &mut xs);
                l.width()
            }
            Laid::Runs { pieces, .. } => pieces.iter().fold(px(0.), |x, (l, _, part)| {
                places(l, &words[part.clone()], (part.start, x.into()), &mut xs);
                x + l.width()
            }),
        };
        xs.push((words.len(), end.into()));
        let row = Row::along(self.span.start, words.len(), from + self.at, self.tall.into(), size.into(), xs);
        match &self.set {
            Laid::Even(_) => row,
            Laid::Runs { .. } => row.uneven(self.set.each(Point::default(), self.tall).into_iter().map(|(l, at, part)| (part.end, f32::from(at.y + self.tall / 2.), l.font_size.into())).collect()),
        }
    }
}

impl SheetPane {
    /// The cell being written in as it looks with what is written, where the field cannot show it so: letters of several looks, small ones over or under the line, a line under or through them.
    pub(in crate::sheet) fn painted(&self, theme: &gpui_component::Theme, cx: &App) -> Option<Look> {
        self.edit.as_ref().filter(|e| e.place == Place::Cell)?;
        let (look, uneven) = self.look_written(theme, cx)?;
        (!look.text.starts_with('=') && (uneven || look.over_line != 0 || look.under || look.strike || look.link)).then_some(Look { turn: 0, shrink: false, ..look })
    }

    /// The same whether the field can show it or not, and whether its letters are of several looks.
    pub(in crate::sheet) fn look_written(&self, theme: &gpui_component::Theme, cx: &App) -> Option<(Look, bool)> {
        let e = self.edit.as_ref().filter(|_| !self.away())?;
        let (b, letters) = (self.data.book()?, e.letters.as_ref()?);
        let words = self.written(cx);
        let look = self.look(e.at.0, e.at.1, theme);
        let several = letters.several() && !words.starts_with('=');
        let ground = look.fill.unwrap_or(sheet_ground(theme));
        let dressed = |f: &gridcraft_model::Font| (f.clone(), plain_ink(&f.color, &b.wb().theme).map(|i| readable(i, ground)));
        let runs: Vec<_> = if several { letters.runs.iter().map(|(n, f)| (*n, f.as_ref().map(dressed))).collect() } else { Vec::new() };
        // What was typed since they were counted is counted at the next frame.
        let runs = if runs.iter().map(|r| r.0).sum::<usize>() == words.len() { runs } else { Vec::new() };
        let side = self.side_written(e.at.0, e.at.1, &look);
        Some((Look { text: words, runs, side, figure: false, spread: None, ..look }, several))
    }

    /// Its lines in a cell so large, where they are when it is only read (`paint_words`).
    fn lines_written(&self, look: &Look, cell: Size<Pixels>, k: f32, theme: &gpui_component::Theme, window: &mut Window) -> Vec<Line> {
        let setting = Setting::of(look, true, theme, window);
        let whole = px(look.size * k);
        let words = if look.over_line == 0 { whole } else { whole * 0.66 };
        let (pad, indent) = (self.pad(k), px(look.indent * k));
        let top = |h: Pixels| look.top(cell.height, h).max(px(0.));
        let side = |w: Pixels| match look.side {
            0 => pad + indent,
            1 => (cell.width - w) / 2.,
            _ => cell.width - pad - indent - w,
        };
        let text = SharedString::from(look.text.clone());
        if look.wrap || text.contains('\n') {
            let measure = super::super::fit::Face::new(look.family.as_deref().unwrap_or_default(), look.size, look.bold, look.italic);
            let wide = if look.wrap { (f32::from(cell.width - indent) / k).round() } else { f32::MAX };
            let parts = look.broken(&text, &measure, wide);
            let mut y = top(px(parts.iter().map(|p| p.1).sum::<f32>() * k));
            return parts
                .into_iter()
                .map(|(span, tall)| {
                    let set = setting.lay(text[span.clone()].to_string().into(), span.clone(), words, window);
                    // The spaces a line ends in hang over it.
                    let seen = text[span.clone()].trim_end().len();
                    let mut line = Line { span, set, at: Point::default(), tall: px(tall * k) };
                    line.at = point(side(px(line.x(seen))), y);
                    y += line.tall;
                    line
                })
                .collect();
        }
        let tall = look.tall(words);
        let set = setting.lay(text.clone(), 0..text.len(), words, window);
        vec![Line { span: 0..text.len(), at: point(side(set.width()), top(tall) + look.lift(whole, tall)), set, tall }]
    }

    /// The place among the letters a point of the window is at.
    pub(in crate::sheet) fn letter_at(&self, p: Point<Pixels>, window: &mut Window, cx: &mut App) -> Option<usize> {
        let (theme, geo) = (cx.theme().clone(), self.geo());
        let look = self.painted(&theme, cx)?;
        let at = self.edit.as_ref()?.at;
        let b = self.cell_box(&geo, at.0, at.1);
        let lines = self.lines_written(&look, b.size, geo.k as f32, &theme, window);
        let rows: Vec<Row> = lines.iter().map(|l| l.row(&look.text, self.frame.get().origin + b.origin, px(look.size))).collect();
        Some(crate::naming::hit(&rows, p))
    }

    /// The cell with its words painted, or nothing where the field shows them itself.
    pub(in crate::sheet) fn render_painted(&mut self, b: Bounds<Pixels>, hidden: bool, geo: &Geo, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(look) = self.painted(theme, cx) else {
            self.lettered = None;
            return None;
        };
        self.field_wraps(false, window, cx);
        if self.lettered.is_none() {
            self.lettered = Some(Written::over((), self.field.clone(), cx));
        }
        let k = geo.k as f32;
        let lines = self.lines_written(&look, b.size, k, theme, window);
        let (words, pad) = (px(look.size * k), self.pad(k) + px(look.indent * k));
        let ink = if look.link { readable(theme.link, look.fill.unwrap_or(sheet_ground(theme))) } else { look.ink.unwrap_or(theme.foreground) };
        // As wide as its words, up to the edge of the view.
        let first = lines.iter().map(|l| l.at.x).fold(b.size.width, Pixels::min);
        let last = lines.iter().map(|l| l.at.x + l.set.width()).fold(px(0.), Pixels::max);
        let from = if look.wrap { px(0.) } else { (first - pad).min(px(0.)).max((px(geo.num_w) - b.left()).min(px(0.))) };
        let most = (self.frame.get().right() - self.frame.get().left() - b.left()).max(b.size.width);
        let end = if look.wrap { b.size.width } else { (last + pad + words).max(b.size.width).min(most) };
        let deep = lines.iter().map(|l| l.at.y + l.tall).fold(b.size.height, Pixels::max);
        // Longer than the view it goes along with the caret.
        let caret = self.field.read(cx).cursor();
        let held = lines.iter().rfind(|l| l.span.start <= caret && caret <= l.span.end).map_or(px(0.), |l| l.at.x + px(l.x(caret - l.span.start)));
        let along = if look.wrap { px(0.) } else { (held + pad - end).max(px(0.)) - (from + pad - held).max(px(0.)).min((from - first + pad).max(px(0.))) };
        let area = Bounds::new(Point::default(), size(end - from + EDGE * 2. - px(1.), deep + EDGE * 2. - px(1.)));
        let line = lines.first().map_or(words * 1.25, |l| l.tall);
        let written = self.lettered.as_ref()?;
        written.anew();
        let layer = written.layer(area, words, line, |this: &mut Self, _, window, cx| this.cancel(window, cx), cx);
        let me = cx.entity();
        let wrong = self.proofed.shown().to_vec();
        let at = self.edit.as_ref().map_or(self.sel.active, |e| e.at);
        Some(
            div()
                .id("sheet-field")
                .absolute()
                .left(b.left() + from - EDGE)
                .top(b.top() - EDGE)
                .w(area.size.width)
                .h(area.size.height)
                .occlude()
                .bg(look.fill.unwrap_or(sheet_ground(theme)))
                .rounded(px(3.))
                .shadow(crate::widgets::float_shadow(theme))
                .when(hidden, |d| d.opacity(0.))
                .capture_any_mouse_down(cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    if e.button == MouseButton::Right {
                        cx.stop_propagation();
                        this.field_asked(e.position, window, cx);
                    }
                }))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |own, _, window, cx| {
                            let corner = own.origin + point(EDGE - from - along, EDGE);
                            window.with_content_mask(Some(ContentMask { bounds: own.dilate(-EDGE) }), |window| {
                                me.update(cx, |this, cx| {
                                    for l in &lines {
                                        l.set.paint(corner + l.at, l.tall, window, cx);
                                        if look.double {
                                            l.set.paint_double(corner + l.at, l.tall, words, ink, window);
                                        }
                                        this.paint_wrong(at, &wrong, l.span.clone(), &l.set, corner + l.at, l.tall, own.bottom(), window, cx);
                                    }
                                    if let Some(w) = &this.lettered {
                                        for l in &lines {
                                            w.put(l.row(&look.text, corner, words));
                                        }
                                        w.paint(ink, window, cx);
                                    }
                                });
                            });
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(layer)
                .child(div().absolute().inset_0().border(EDGE).border_color(theme.primary).rounded(px(3.)))
                .into_any_element(),
        )
    }
}
