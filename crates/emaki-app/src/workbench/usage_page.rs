//! What was used, in tokens and in dollars at the makers' API prices
//! (`emaki_core::usage`): the page of a folder with all that is under it, or
//! of everything, and the card of one session over its figure under the
//! composer. `docs/window.md`, The usage page.

use chrono::Datelike as _;
use emaki_core::usage::{self, Book, Line, Report, Sum};
use file_view::widgets::hover_layer;

use super::*;
use crate::format::{date, dollars, thousands, tokens};
use crate::look::{light, over, toward};

/// A row of the page's lists.
const ROW_H: f32 = 38.;
/// The columns at a row's end: its share, its tokens, its dollars.
const SHARE_W: f32 = 112.;
const TOKENS_W: f32 = 62.;
const DOLLARS_W: f32 = 76.;
/// Under this the page has no room for the shares, and its times stand
/// under its title.
const NARROW: f32 = 560.;
const CHART_H: f32 = 128.;
/// The most bars there are: past it a bar is a week, then a month.
const BARS: i32 = 62;
/// The room a day's name has under the chart.
const LABEL_W: f32 = 88.;
/// The sessions listed before the rest are asked for.
const HEAVY: usize = 8;
const CARD_W: f32 = 292.;
/// The folder every temporary one is counted under.
const TEMP: &str = "\u{1}temporary";

/// A session's card up: whose, the place it stands over or by, and where it
/// was asked for.
#[derive(Clone)]
pub(crate) struct UsageCard {
    pub(crate) key: String,
    /// The figure, or, of no size, the point a menu asked for it at.
    pub(crate) by: Bounds<Pixels>,
    /// What keeps it by that, wherever it goes.
    pub(crate) hung: Hung,
}

/// What the page shows and what it was worked out from.
#[derive(Default)]
pub(crate) struct UsageView {
    pub(crate) book: Arc<Book>,
    /// Goes up as the counts or the sessions change.
    pub(crate) rev: u64,
    /// The folder shown, or everything; the days back, or all of them.
    pub(crate) scope: Option<String>,
    pub(crate) days: Option<i32>,
    /// Every session is listed.
    pub(crate) more: bool,
    /// The turns the page has taken since it was opened: each fades in.
    pub(crate) turn: usize,
    pub(crate) scroll: ScrollHandle,
    /// What was last worked out for the page, and from what: the counts and
    /// the sessions as they were then, the day, the folder and the time.
    made: std::cell::RefCell<Option<(Of, Rc<Shown>)>>,
    /// Each folder's tokens, and those with all that is under it of the
    /// ones asked for, for the sessions page.
    folders: std::cell::RefCell<(u64, HashMap<String, u64>, HashMap<String, u64>)>,
    /// How many times the sessions were listed, and where each one was in
    /// the list the last time the page asked.
    pub(super) lists: u64,
    places: std::cell::RefCell<(u64, HashMap<String, usize>)>,
}

#[derive(PartialEq)]
struct Of {
    rev: u64,
    day: i32,
    scope: Option<String>,
    days: Option<i32>,
}

/// All that the page draws which goes by every session: worked out once, and
/// again when it changes, never at a frame.
struct Shown {
    report: Report,
    bars: Vec<Bar>,
    /// The projects the folder shown is in, the outermost first.
    over: Vec<String>,
    /// Which of the report's sessions are listed: one in the Trash was used,
    /// and is no way to anywhere.
    listed: Vec<usize>,
}

/// A bar of the chart: its days, first and last, and what was used on them.
struct Bar {
    from: i32,
    to: i32,
    sum: Sum,
}

/// The days of a report as bars, from `since` or its first day to `today`,
/// those with nothing on them too: a day each, a week, or a month where
/// there would be too many. Never fewer than a week of days.
fn bars(days: &[(i32, Sum)], since: Option<i32>, today: i32) -> Vec<Bar> {
    let first = since.unwrap_or_else(|| days.first().map_or(today, |d| d.0).min(today - 6));
    let last = days.last().map_or(today, |d| d.0.max(today));
    // Where the bar with this day in it begins.
    let begins = |day: i32| match last - first {
        n if n < BARS => day,
        n if n < BARS * 7 => day - usage::date_of(day).weekday().num_days_from_monday() as i32,
        _ => day - usage::date_of(day).day0() as i32,
    };
    let mut out: Vec<Bar> = Vec::new();
    for day in first..=last {
        match out.last_mut().filter(|b| begins(day) == begins(b.from)) {
            Some(b) => b.to = day,
            None => out.push(Bar { from: day, to: day, sum: Sum::default() }),
        }
    }
    for (day, sum) in days {
        if let Some(b) = out.iter_mut().find(|b| (b.from..=b.to).contains(day)) {
            b.sum.tokens.add(&sum.tokens);
            b.sum.dollars += sum.dollars;
            b.sum.unpriced += sum.unpriced;
        }
    }
    out
}

/// A folder as it is counted: a temporary one with every other.
fn counted(folder: &str) -> &str {
    if emaki_core::paths::is_temp_dir(folder) { TEMP } else { folder }
}

/// A model by its name, and the mark of the agent whose maker makes it.
fn model_face(model: &str) -> (String, Option<AgentId>) {
    let name = model.rsplit('/').next().unwrap_or(model);
    let of = [("claude-", AgentId::ClaudeCode), ("gpt-", AgentId::Codex), ("gemini-", AgentId::Antigravity)].into_iter().find(|(p, _)| name.starts_with(p)).map(|(_, a)| a);
    let said = match of {
        // With the effort in it, as the CLI has them apart.
        Some(AgentId::Antigravity) => name.split('-').filter(|p| *p != "tiered").map(|p| { let mut c = p.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }).collect::<Vec<_>>().join(" "),
        Some(_) => model_label(name),
        None => name.to_string(),
    };
    (said, of)
}

/// The dollars of a sum, or a dash where no price is known.
fn money(s: &Sum) -> String {
    if s.priced() { dollars(s.dollars) } else { "–".into() }
}

/// Which models' prices are not known, said in place of "at API prices".
fn price_words(sum: &Sum, models: &[(String, Sum)]) -> String {
    if sum.unpriced == 0 {
        return t("at API prices").into();
    }
    let out: Vec<String> = models.iter().filter(|(_, s)| s.unpriced > 0).map(|(m, _)| model_face(m).0).collect();
    match out.as_slice() {
        [one] => tf("at API prices, without {model}", &[("model", one)]),
        _ => tf("at API prices, without {n} models", &[("n", &out.len())]),
    }
}

fn price_tip() -> String {
    let on = usage::priced_on();
    tf("Prices of {date}", &[("date", &date(&on, true))])
}

fn exact(n: u64) -> String {
    tf("{n} tokens", &[("n", &thousands(n as usize))])
}

/// Words and, on their line, smaller ones, `drop` lower for the two to
/// stand on one baseline: in one line height each would be centered.
fn beside_words(row: Div, line: f32, first: Div, then: Option<Div>, drop: f32) -> Div {
    row.items_center().line_height(px(line)).child(first).children(then.map(|d| d.relative().top(px(drop)).flex_shrink_0()))
}

/// Figures that stand in columns.
fn figures(d: Div) -> Div {
    d.whitespace_nowrap().font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
}

impl Workbench {
    pub(super) fn usage_came(&mut self, book: Arc<Book>, cx: &mut Context<Self>) {
        // A window that shows none of it has nothing to draw: an agent at
        // work elsewhere is counted every few seconds.
        let here = self.selected.as_deref().filter(|_| self.page == Page::Session);
        let shows = matches!(self.page, Page::Usage | Page::Sessions) || here.is_some_and(|k| book.get(k) != self.usage.book.get(k));
        self.usage.book = book;
        self.usage.rev += 1;
        if shows {
            cx.notify();
        }
    }

    pub(super) fn usage_lines(&self, key: &str) -> Option<Arc<Vec<Line>>> {
        self.usage.book.get(key).cloned()
    }

    /// The page, on a folder or on everything. Asked for again where it is,
    /// it stays.
    pub(crate) fn show_usage(&mut self, scope: Option<String>, cx: &mut Context<Self>) {
        // A panel beside another app has no pages.
        if crate::beside::on() {
            return;
        }
        let here = self.page == Page::Usage;
        if !here || self.usage.scope != scope {
            self.usage.scroll.set_offset(point(px(0.), px(0.)));
            self.usage.more = false;
            self.usage.turn = if here { self.usage.turn + 1 } else { 0 };
        }
        self.usage.scope = scope;
        self.usage_card = None;
        self.page = Page::Usage;
        self.show_page_tab(Page::Usage);
        self.sidebar_peek = false;
        self.save_ui(true);
        cx.notify();
    }

    fn usage_days(&mut self, days: Option<i32>, cx: &mut Context<Self>) {
        if self.usage.days != days {
            self.usage.days = days;
            self.usage.turn += 1;
            cx.notify();
        }
    }

    /// What the page shows, made again once the counts, the sessions or the
    /// day change. What is in the Trash was used too.
    fn usage_shown(&self) -> Rc<Shown> {
        let (rev, day, scope, days) = (self.usage.rev, usage::today(), self.usage.scope.as_deref(), self.usage.days);
        let mut made = self.usage.made.borrow_mut();
        if let Some((_, shown)) = made.as_ref().filter(|(of, _)| (of.rev, of.day, of.scope.as_deref(), of.days) == (rev, day, scope, days)) {
            return shown.clone();
        }
        let all: Vec<(String, &str)> = self.refs.iter().chain(&self.trashed).map(|r| (key_of(r), counted(r.folder()))).collect();
        let since = days.map(|d| day - d + 1);
        let report = usage::report(&self.usage.book, all.iter().map(|(k, f)| (k.as_str(), *f)), scope, since);
        let trash: HashSet<&str> = all[self.refs.len()..].iter().map(|(k, _)| k.as_str()).collect();
        let listed = (0..report.heavy.len()).filter(|ix| !trash.contains(report.heavy[*ix].0.as_str())).collect();
        let mut over: Vec<&str> = scope.map_or(Vec::new(), |scope| self.refs.iter().map(|r| r.folder()).filter(|f| !f.is_empty() && f.len() < scope.len() && emaki_core::paths::is_within(scope, f)).collect());
        over.sort_unstable_by_key(|f| (f.len(), *f));
        over.dedup();
        over.retain(|f| !usage::is_shelf(f));
        let shown = Rc::new(Shown { bars: bars(&report.days, since, day), over: over.into_iter().map(str::to_string).collect(), listed, report });
        *made = Some((Of { rev, day, scope: scope.map(str::to_string), days }, shown.clone()));
        shown
    }

    /// A session of the list by its key, found where it was the last time.
    fn usage_ref(&self, key: &str) -> Option<&SessionRef> {
        let mut places = self.usage.places.borrow_mut();
        if places.0 != self.usage.lists {
            *places = (self.usage.lists, self.refs.iter().enumerate().map(|(ix, r)| (key_of(r), ix)).collect());
        }
        places.1.get(key).and_then(|ix| self.refs.get(*ix)).filter(|r| is_key(r, key)).or_else(|| self.refs.iter().find(|r| is_key(r, key)))
    }

    /// The sessions there are, looked at anew: what was added up over them
    /// stands until they or their folders change.
    pub(super) fn usage_sessions(&mut self) {
        use std::hash::{Hash as _, Hasher as _};
        self.usage.lists += 1;
        let mut h = std::hash::DefaultHasher::new();
        self.refs.len().hash(&mut h);
        self.refs.iter().chain(&self.trashed).for_each(|r| (&r.session_id, r.folder()).hash(&mut h));
        if std::mem::replace(&mut self.usage_of, h.finish()) != self.usage_of {
            self.usage.rev += 1;
        }
    }

    /// The tokens of a project with all that is under its folder, or nothing
    /// where none are recorded.
    pub(super) fn usage_of_folder(&self, folder: &str) -> Option<u64> {
        if folder.is_empty() {
            return None;
        }
        let mut kept = self.usage.folders.borrow_mut();
        let (rev, each, asked) = &mut *kept;
        if *rev != self.usage.rev {
            (*rev, *each, *asked) = (self.usage.rev, HashMap::new(), HashMap::new());
            for r in self.refs.iter().chain(&self.trashed) {
                if let Some(lines) = self.usage.book.get(&key_of(r)) {
                    let n = lines.iter().map(|l| l.tokens.total()).sum::<u64>();
                    match each.get_mut(r.folder()) {
                        Some(of) => *of += n,
                        None => drop(each.insert(r.folder().to_string(), n)),
                    }
                }
            }
        }
        let n = match asked.get(folder) {
            Some(n) => *n,
            None => {
                let n = each.iter().filter(|(f, _)| emaki_core::paths::is_within(f, folder)).map(|(_, n)| n).sum();
                asked.insert(folder.to_string(), n);
                n
            }
        };
        (n > 0).then_some(n)
    }

    fn usage_label(&self, folder: &str) -> String {
        match folder {
            TEMP => t("Temporary").into(),
            "" => t("No folder").into(),
            _ => self.label(&emaki_core::paths::project_slug(folder)),
        }
    }

    // -- the page ------------------------------------------------------------

    pub(super) fn render_usage(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let w = (f32::from(self.pane_w) - 48.).clamp(0., f32::from(CONTENT_W));
        let narrow = w < NARROW;
        let shown = self.usage_shown();
        let report = &shown.report;
        let body = if report.sessions == 0 {
            div().pt(px(48.)).text_size(px(13.)).text_color(theme.muted_foreground).child(t("No tokens recorded"))
        } else {
            v_flex()
                .w_full()
                .child(self.usage_figures(report, &theme))
                .child(self.usage_chart(&shown.bars, w, &theme))
                .child(self.usage_kinds(report, narrow, &theme))
                .children((!report.folders.is_empty()).then(|| self.usage_folders(report, narrow, cx)))
                .child(self.usage_models(report, narrow, &theme, cx))
                .child(self.usage_heavy(&shown, cx))
        };
        // A folder or a time chosen fades in under the page's head, which
        // stays; the page itself as it opens, whole.
        let turn = self.usage.turn;
        let body = if turn > 0 { body.with_animation(ElementId::Name(format!("usage-turn-{turn}").into()), Animation::new(PAGE_IN).with_easing(ease_out_quint()), |d, t| d.opacity(t)).into_any_element() } else { body.into_any_element() };
        let scroll = &self.usage.scroll;
        let inside = v_flex().w_full().max_w(CONTENT_W).pt(px(20.)).pb(px(48.)).child(self.usage_head(&shown.over, narrow, cx)).child(body);
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(theme.background)
            .child(self.render_topbar(String::new(), Vec::new(), cx))
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(v_flex().id("usage-page").flex_1().min_h_0().overflow_y_scroll().track_scroll(scroll).px(px(24.)).items_center().child(page_in("page-usage", inside)))
                    .child(crate::look::edge_fade(scroll, theme.background, true))
                    .child(crate::look::edge_fade(scroll, theme.background, false))
                    .vertical_scrollbar(scroll),
            )
            .into_any_element()
    }

    /// The page's name and, one after another, the folders down to the one
    /// shown, each a way back to it; at the right the time.
    fn usage_head(&self, over: &[String], narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let display = crate::fonts::display_family(cx);
        let mut way: Vec<(Option<String>, String)> = vec![(None, t("Usage").into())];
        if let Some(scope) = &self.usage.scope {
            way.extend(over.iter().map(|f| (Some(f.clone()), self.usage_label(f))));
            way.push((Some(scope.clone()), self.usage_label(scope)));
        }
        let last = way.len() - 1;
        let title = h_flex().flex_1().min_w_0().items_center().flex_wrap().gap_x(px(8.)).text_size(px(30.)).line_height(px(40.)).faced(display, cx).children(way.into_iter().enumerate().map(|(ix, (to, name))| {
            let id = SharedString::from(format!("usage-way-{ix}"));
            h_flex()
                .min_w_0()
                .gap(px(8.))
                .items_center()
                .when(ix > 0, |d| d.child(Icon::new(IconName::ChevronRight).with_size(px(16.)).flex_shrink_0().text_color(theme.muted_foreground.opacity(0.6))))
                .child(if ix == last {
                    div().min_w_0().truncate().child(name).into_any_element()
                } else {
                    div().id(id.clone()).min_w_0().truncate().cursor_pointer().text_color(toward(theme.muted_foreground, theme.foreground, id.clone())).child(hover_layer(light(id))).on_click(cx.listener(move |this, _, _, cx| this.show_usage(to.clone(), cx))).child(name).into_any_element()
                })
        }));
        let times = vec![("7", t("7 days").to_string(), None), ("30", t("30 days").to_string(), None), ("all", t("All time").to_string(), None)];
        let now = match self.usage.days { Some(7) => "7", Some(_) => "30", None => "all" };
        let times = div().flex_shrink_0().child(self.segmented("usage-days", times, now, Rc::new(|this, key, _, cx| this.usage_days(key.parse().ok(), cx)), cx));
        if narrow { v_flex().w_full().gap(px(10.)).child(h_flex().w_full().child(title)).child(h_flex().child(times)).into_any_element() } else { h_flex().w_full().gap(px(16.)).items_center().child(title).child(times).into_any_element() }
    }

    fn usage_figures(&self, r: &Report, theme: &gpui_component::Theme) -> Div {
        let figure = |id: &'static str, n: String, words: String, tip: Option<String>| {
            v_flex()
                .id(id)
                .gap(px(1.))
                .child(div().whitespace_nowrap().text_size(px(26.)).line_height(px(34.)).font_weight(FontWeight::MEDIUM).child(n))
                .child(div().text_size(px(12.5)).text_color(theme.muted_foreground).child(words))
                .when_some(tip, |d, tip| d.managed_tooltip(move |window, cx| crate::workbench::tip(tip.clone(), window, cx)))
        };
        let n = r.sum.tokens.total();
        let row = h_flex().w_full().flex_wrap().items_start().gap_x(px(44.)).gap_y(px(12.)).pt(px(20.));
        row.child(figure("usage-tokens", tokens(n), t("tokens").into(), Some(exact(n))))
            .when(r.sum.priced(), |d| d.child(figure("usage-dollars", dollars(r.sum.dollars), price_words(&r.sum, &r.models), Some(price_tip()))))
            .child(figure("usage-sessions", thousands(r.sessions), t(if r.sessions == 1 { phrase("session") } else { phrase("sessions") }).into(), None))
    }

    /// A bar a day, with the day and what was used on it under the pointer,
    /// anywhere over its column.
    fn usage_chart(&self, bars: &[Bar], w: f32, theme: &gpui_component::Theme) -> Div {
        let today = usage::today();
        let most = bars.iter().map(|b| b.sum.tokens.total()).max().unwrap_or(0).max(1);
        let year = usage::date_of(today).year();
        let said = |day: i32| { let d = usage::date_of(day); date(&d, d.year() != year) };
        let n = bars.len();
        let gap = if n > 40 { 2. } else { 4. };
        let step = w / n as f32;
        // Days named evenly back from the last, as many as have room, none
        // so near the start that it would be cut.
        let stride = (LABEL_W / step).ceil().max(1.) as usize;
        let named: Vec<usize> = (0..n).rev().step_by(stride).filter(|ix| (*ix as f32 + 0.5) * step > LABEL_W * 0.3 || *ix == n - 1).collect();
        let line = || div().absolute().left_0().right_0().h(px(1.)).bg(theme.border);
        let columns = h_flex().absolute().inset_0().items_end().children(bars.iter().enumerate().map(|(ix, b)| {
            let id = SharedString::from(format!("usage-bar-{ix}"));
            let used = b.sum.tokens.total();
            let h = if used == 0 { 0. } else { (used as f32 / most as f32 * CHART_H).max(2.) };
            let when = if b.from == b.to { said(b.from) } else { format!("{} – {}", said(b.from), said(b.to)) };
            let words = if used == 0 { when } else { format!("{when} · {} · {}", tokens(used), money(&b.sum)) };
            div()
                .id(id.clone())
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_end()
                .justify_center()
                .child(hover_layer(light(id.clone())))
                .child(div().w(px((step - gap).clamp(1., 26.))).h(px(h)).rounded_t(px(((step - gap) / 3.).clamp(0., 3.))).bg(theme.primary.opacity(0.62 + 0.38 * over(id))))
                .managed_tooltip(move |window, cx| crate::workbench::tip(words.clone(), window, cx))
        }));
        v_flex()
            .w_full()
            .pt(px(30.))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(CHART_H + 1.))
                    .child(line().top_0().opacity(0.6))
                    .child(figures(div()).absolute().top(px(-17.)).right_0().text_size(px(11.)).text_color(theme.muted_foreground).child(tokens(most)))
                    .child(line().bottom_0())
                    .child(div().absolute().top_0().left_0().right_0().bottom(px(1.)).child(columns)),
            )
            .child(div().relative().w_full().h(px(22.)).text_size(px(11.)).text_color(theme.muted_foreground).children(named.into_iter().map(|ix| {
                let b = &bars[ix];
                let words = if (b.from, b.to) == (today, today) { t("Today").to_string() } else { said(b.from) };
                // Under its bar, or in from the chart's end where that is
                // nearer than half of it.
                let mid = (ix as f32 + 0.5) * step;
                let at = div().absolute().top(px(6.)).whitespace_nowrap();
                if w - mid < LABEL_W * 0.3 { at.right_0().child(words) } else { at.left(px(mid - LABEL_W / 2.)).w(px(LABEL_W)).text_center().child(words) }
            })))
    }

    /// The four things a token is priced as, side by side.
    fn usage_kinds(&self, r: &Report, narrow: bool, theme: &gpui_component::Theme) -> Div {
        let names = [phrase("Input"), phrase("Output"), phrase("Cache write"), phrase("Cache read")];
        h_flex().w_full().flex_wrap().pt(px(18.)).gap_y(px(12.)).children(names.into_iter().zip(r.kinds).enumerate().map(|(ix, (name, (n, cost)))| {
            v_flex()
                .id(("usage-kind", ix))
                .w(relative(if narrow { 0.5 } else { 0.25 }))
                .min_w_0()
                .gap(px(1.))
                .child(div().truncate().text_size(px(12.5)).text_color(theme.muted_foreground).child(t(name)))
                .child(beside_words(h_flex().gap(px(8.)), 20., figures(div()).text_size(px(15.)).font_weight(FontWeight::MEDIUM).child(tokens(n)), r.sum.priced().then(|| figures(div()).text_size(px(12.5)).text_color(theme.muted_foreground).child(dollars(cost))), 1.))
                .managed_tooltip(move |window, cx| crate::workbench::tip(exact(n), window, cx))
        }))
    }

    fn usage_heading(&self, name: &'static str, cx: &App) -> Div {
        div().pt(px(32.)).pb(px(6.)).text_size(px(19.)).faced(crate::fonts::display_family(cx), cx).child(t(name))
    }

    /// The figures at a row's end: its share of the whole, its tokens and
    /// what they cost.
    fn usage_ends(&self, id: String, s: &Sum, whole: u64, narrow: bool, theme: &gpui_component::Theme) -> Div {
        let n = s.tokens.total();
        let share = n as f32 / whole.max(1) as f32;
        let part = if share > 0. && share < 0.01 { "<1%".to_string() } else { format!("{}%", (share * 100.).round()) };
        h_flex()
            .flex_shrink_0()
            .items_center()
            .when(!narrow, |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("{id}-share")))
                        .w(px(SHARE_W))
                        .h(px(22.))
                        .flex()
                        .items_center()
                        .managed_tooltip(move |window, cx| crate::workbench::tip(part.clone(), window, cx))
                        .child(div().w_full().h(px(4.)).rounded_full().bg(theme.muted).child(div().h_full().w(px((share * SHARE_W).max(4.))).rounded_full().bg(theme.primary.opacity(0.75)))),
                )
            })
            .child(figures(div()).id(SharedString::from(format!("{id}-tokens"))).w(px(TOKENS_W)).text_right().text_size(px(13.)).managed_tooltip(move |window, cx| crate::workbench::tip(exact(n), window, cx)).child(tokens(n)))
            .child(figures(div()).w(px(DOLLARS_W)).text_right().text_size(px(13.)).text_color(theme.muted_foreground).child(money(s)))
    }

    fn usage_row(&self, id: &str, cx: &App) -> Stateful<Div> {
        // The plate reaches into the margin, so the words stay on the
        // page's edge.
        h_flex().id(SharedString::from(id.to_string())).relative().h(px(ROW_H)).mx(px(-PAGE_HEAD_INSET)).px(px(PAGE_HEAD_INSET)).gap(px(10.)).flex_shrink_0().items_center().child(self.soft_plate(id, cx))
    }

    fn usage_folders(&self, r: &Report, narrow: bool, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let whole = r.sum.tokens.total();
        let rows = self.rows_placed_in(&self.usage.scroll, "usage-folders", ROW_H, 0., r.folders.len(), None, cx, |this, ix, cx| {
            let f = &r.folders[ix];
            let id = format!("usage-folder-{ix}");
            // The folder shown is no way to itself.
            let to = Some(f.folder.clone()).filter(|p| !p.is_empty() && Some(p) != this.usage.scope.as_ref());
            let icon = match f.folder.as_str() { TEMP => "icons/hourglass.svg", _ if f.own => "icons/folder-open.svg", _ => "icons/folder.svg" };
            let line = if to.is_some() { this.usage_row(&id, cx) } else { h_flex().id(SharedString::from(id.clone())).h(px(ROW_H)).gap(px(10.)).flex_shrink_0().items_center() };
            line.when_some(to, |d, to| d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.show_usage(Some(to.clone()), cx))))
                .child(Icon::default().path(icon).with_size(px(15.)).flex_shrink_0().text_color(theme.muted_foreground))
                .child(
                    beside_words(h_flex().flex_1().min_w_0().gap(px(8.)), 20., div().min_w_0().truncate().text_size(px(14.)).child(this.usage_label(&f.folder)), (f.own && !f.folder.is_empty()).then(|| div().text_size(px(12.)).text_color(theme.muted_foreground).child(t("this folder only"))), 1.)
                        .children(remote_name(&f.folder).map(|n| remote_chip(n, &theme))),
                )
                .child(this.usage_ends(id, &f.sum, whole, narrow, &theme))
                .into_any_element()
        });
        v_flex().w_full().child(self.usage_heading(phrase("Projects"), cx)).child(rows)
    }

    fn usage_models(&self, r: &Report, narrow: bool, theme: &gpui_component::Theme, cx: &App) -> Div {
        let whole = r.sum.tokens.total();
        v_flex().w_full().child(self.usage_heading(phrase("Models"), cx)).children(r.models.iter().enumerate().map(|(ix, (model, sum))| {
            let (name, maker) = model_face(model);
            h_flex()
                .h(px(ROW_H))
                .gap(px(10.))
                .flex_shrink_0()
                .items_center()
                .child(match maker {
                    Some(a) => agent_glyph(a, px(15.), agent_color(a, theme), false),
                    None => Icon::default().path("icons/cube.svg").with_size(px(15.)).text_color(theme.muted_foreground).into_any_element(),
                })
                .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).child(name))
                .child(self.usage_ends(format!("usage-model-{ix}"), sum, whole, narrow, theme))
        }))
    }

    /// The sessions that used the most, each a way to it; the rest at a
    /// press.
    fn usage_heavy(&self, shown: &Shown, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let (r, listed) = (&shown.report, &shown.listed);
        let shown = if self.usage.more { listed.len() } else { listed.len().min(HEAVY) };
        let rest = listed.len() - shown;
        let several = self.usage.scope.is_none() || !r.folders.is_empty();
        let rows = self.rows_placed_in(&self.usage.scroll, "usage-sessions", ROW_H, 0., shown, None, cx, |this, ix, cx| {
            let (key, s) = &r.heavy[listed[ix]];
            let Some(r) = this.usage_ref(key) else { return div().h(px(ROW_H)).into_any_element() };
            let key = key.clone();
            this.usage_row(&format!("usage-session-{ix}"), cx)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| this.open_and_focus(&key, window, cx)))
                .child(agent_glyph(r.agent, px(15.), theme.muted_foreground.opacity(0.75), false))
                .child(beside_words(h_flex().flex_1().min_w_0().gap(px(8.)), 20., div().min_w_0().truncate().text_size(px(14.)).when(this.unnamed(r), |d| d.italic()).child(r.title.clone()), several.then(|| div().max_w(relative(0.4)).truncate().text_size(px(12.)).text_color(theme.muted_foreground).child(this.label(&r.project()))), 1.))
                .child(this.usage_ends(format!("usage-session-{ix}"), s, 1, true, &theme))
                .into_any_element()
        });
        let all = (rest > 0).then(|| {
            self.usage_row("usage-more", cx)
                .cursor_pointer()
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.usage.more = true;
                    cx.notify();
                }))
                .child(div().w(px(15.)).flex().justify_center().child(Icon::new(IconName::ChevronDown).with_size(px(14.))))
                .child(tf("{n} more", &[("n", &rest)]))
        });
        v_flex().w_full().when(shown > 0, |d| d.child(self.usage_heading(phrase("Sessions"), cx)).child(rows)).children(all)
    }

    // -- a session's card ----------------------------------------------------

    /// What the session showing used, at the end of the row under the
    /// composer: a press opens its card, and a second one shuts it.
    pub(super) fn usage_piece(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let key = key_of(self.selected_ref()?);
        let n: u64 = self.usage_lines(&key)?.iter().map(|l| l.tokens.total()).sum();
        let theme = cx.theme().clone();
        let up = self.usage_card.as_ref().is_some_and(|c| c.key == key);
        Some(
            h_flex()
                .id("usage-piece")
                .relative()
                .gap(px(4.))
                .items_center()
                .cursor_pointer()
                .child(hover_layer(light("usage-piece")))
                .child(anchor(&self.drops, "usage-piece"))
                .text_color(if up { theme.foreground } else { toward(theme.muted_foreground, theme.foreground, "usage-piece") })
                .child(div().child(tf("{n} tokens", &[("n", &tokens(n))])))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, _| this.press_taken = true))
                .on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    this.usage_press(cx);
                }))
                .into_any_element(),
        )
    }

    /// The session's figure pressed.
    pub(super) fn usage_press(&mut self, cx: &mut Context<Self>) {
        self.usage_card = match (self.usage_card.take(), self.selected_ref()) {
            (None, Some(r)) => Some(UsageCard { key: key_of(r), by: self.drops.borrow().get("usage-piece").copied().unwrap_or_default(), hung: Hung::default() }),
            _ => None,
        };
        cx.notify();
    }

    pub(super) fn render_usage_card(&self, card: &UsageCard, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let lines = self.usage_lines(&card.key)?;
        let r = self.refs.iter().find(|r| is_key(r, &card.key))?;
        let sum = Sum::of(lines.iter());
        let (kinds, models) = (usage::by_kind(lines.iter()), usage::by_model(lines.iter()));
        let row = |name: AnyElement, n: u64, cost: String| {
            h_flex()
                .h(px(24.))
                .gap(px(8.))
                .items_center()
                .text_size(px(12.5))
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(figures(div()).child(tokens(n)))
                .child(figures(div()).w(px(64.)).text_right().text_color(theme.muted_foreground).child(cost))
        };
        let quiet = |words: &'static str| div().text_color(theme.muted_foreground).child(t(words)).into_any_element();
        let cost = |v: f64| if sum.priced() { dollars(v) } else { "–".into() };
        let rule = || div().h(px(1.)).my(px(7.)).bg(if theme.mode.is_dark() { theme.foreground.opacity(0.14) } else { theme.border });
        let n = sum.tokens.total();
        let folder = r.folder().to_string();
        let project = self.usage_of_folder(&folder).filter(|_| !crate::beside::on());
        let to = if emaki_core::paths::is_temp_dir(&folder) { TEMP.to_string() } else { folder.clone() };
        let body = v_flex()
            .id("usage-card")
            .absolute()
            .w(px(CARD_W))
            .px(px(16.))
            .pt(px(12.))
            .pb(px(if project.is_some() { 7. } else { 12. }))
            .rounded(px(12.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow(float_shadow(&theme))
            .text_color(theme.foreground)
            .on_mouse_down(MouseButton::Left, |_, window, cx| swallow_click(window, cx))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(beside_words(h_flex().gap(px(5.)), 24., div().text_size(px(19.)).font_weight(FontWeight::MEDIUM).child(tokens(n)), Some(div().text_size(px(12.)).text_color(theme.muted_foreground).child(t("tokens"))), 2.5).id("usage-card-tokens").managed_tooltip(move |window, cx| crate::workbench::tip(exact(n), window, cx)))
                    .when(sum.priced(), |d| d.child(div().text_size(px(19.)).line_height(px(24.)).font_weight(FontWeight::MEDIUM).child(dollars(sum.dollars)))),
            )
            .when(sum.priced(), |d| d.child(h_flex().justify_end().child(div().id("usage-card-prices").text_size(px(11.5)).text_color(theme.muted_foreground).managed_tooltip(move |window, cx| crate::workbench::tip(price_tip(), window, cx)).child(price_words(&sum, &models)))))
            .child(rule())
            .children([phrase("Input"), phrase("Output"), phrase("Cache write"), phrase("Cache read")].into_iter().zip(kinds).map(|(name, (n, c))| row(quiet(name), n, cost(c))))
            .child(rule())
            .children(models.iter().map(|(m, s)| {
                let (name, maker) = model_face(m);
                row(h_flex().gap(px(7.)).items_center().children(maker.map(|a| agent_glyph(a, px(13.), agent_color(a, &theme), false))).child(div().min_w_0().truncate().child(name)).into_any_element(), s.tokens.total(), money(s))
            }))
            .when_some(project, |d, n| {
                d.child(rule()).child(
                    h_flex()
                        .id("usage-card-project")
                        .relative()
                        .h(px(30.))
                        .mx(px(-9.))
                        .px(px(9.))
                        .gap(px(7.))
                        .items_center()
                        .cursor_pointer()
                        .text_size(px(12.5))
                        .child(hover_layer(light("usage-card-project")))
                        .child(crate::look::row_plate(7., (false, false)).bg((if theme.mode.is_dark() { theme.foreground.opacity(0.11) } else { theme.sidebar_accent }).opacity(over("usage-card-project"))))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            swallow_click(window, cx);
                            this.show_usage(Some(to.clone()), cx);
                        }))
                        .child(Icon::default().path("icons/folder.svg").with_size(px(13.)).flex_shrink_0().text_color(theme.muted_foreground))
                        .child(div().flex_1().min_w_0().truncate().child(self.usage_label(&folder)))
                        .child(figures(div()).child(tokens(n)))
                        .child(Icon::new(IconName::ChevronRight).with_size(px(12.)).flex_shrink_0().text_color(theme.muted_foreground)),
                )
            });
        let view = window.viewport_size();
        let hook = if card.by.size.width > px(0.) { Hook::Control(card.by) } else { Hook::Point(card.by.origin) };
        let by = match hook {
            Hook::Control(was) => card.hung.bounds(was),
            Hook::Point(at) => Bounds::new(card.hung.moved(at), card.by.size),
        };
        let left = by.left().min(view.width - px(CARD_W + 8.)).max(px(8.));
        // Over the figure in the window's foot; under where a menu asked
        // for it higher up.
        let body = if by.center().y > view.height * 0.5 { body.bottom(view.height - by.top() + px(8.)) } else { body.top(by.bottom() + px(8.)) };
        let gone = told(cx, |this: &mut Self, _, cx| {
            this.usage_card = None;
            cx.notify();
        });
        let body = hanging(&card.hung, hook, gone, body.left(left));
        let shut = |this: &mut Self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>| {
            swallow_click(window, cx);
            this.usage_card = None;
            cx.notify();
        };
        Some(div().id("usage-card-sheet").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(shut)).on_mouse_down(MouseButton::Right, cx.listener(shut)).child(body).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{bars, model_face, BARS};
    use emaki_core::usage::{Sum, Tokens};

    fn used(n: u64) -> Sum {
        Sum { tokens: Tokens { output: n, ..Default::default() }, ..Default::default() }
    }

    #[test]
    fn every_day_is_in_one_bar() {
        let today = 740_000;
        for back in [0, 5, 20, 61, 62, 200, 433, 434, 2000] {
            let days = vec![(today - back, used(1)), (today, used(2))];
            let bars = bars(&days, None, today);
            assert!((7..=BARS as usize + 8).contains(&bars.len()), "{} bars for {back} days", bars.len());
            assert!(bars.windows(2).all(|b| b[0].to + 1 == b[1].from), "{back}");
            assert_eq!((bars[0].from, bars.last().unwrap().to), (today - back.max(6), today));
            assert_eq!(bars.iter().map(|b| b.sum.tokens.output).sum::<u64>(), 3);
        }
        // A month asked for is a month of bars, whatever was used in it.
        assert_eq!(bars(&[(today, used(1))], Some(today - 29), today).len(), 30);
    }

    #[test]
    fn a_model_is_named_with_its_version() {
        let of = |m| model_face(m).0;
        assert_eq!((of("claude-opus-5-6"), of("openai/gpt-6.2-sol"), of("gemini-4-neon-high"), of("house-model-1")), ("Opus 5.6".into(), "GPT-6.2-Sol".into(), "Gemini 4 Neon High".into(), "house-model-1".into()));
    }
}
