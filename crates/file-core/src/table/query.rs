//! What is asked of a table: its rows in another order, the rows that fit
//! a filter, what a column holds, where words are found, and which rows
//! are there twice. All of it only reads, so it runs off the main thread on
//! a copy, which costs a list of places.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::HashMap;

/// Anything with cells to read: a text file's table, a sheet of a workbook.
pub trait Cells: Sync {
    fn rows(&self) -> usize;
    fn cols(&self) -> usize;
    fn cell(&self, row: usize, col: usize) -> Cow<'_, str>;
    /// Whether its figures have a comma for their point (`1.249,50`), as most of Europe writes them.
    fn comma(&self) -> bool {
        false
    }
}

impl Cells for super::Table {
    fn rows(&self) -> usize {
        super::Table::rows(self)
    }
    fn cols(&self) -> usize {
        super::Table::cols(self)
    }
    fn cell(&self, row: usize, col: usize) -> Cow<'_, str> {
        super::Table::cell(self, row, col)
    }
    /// Looked for where cells are parted by semicolons, which is what leaves the comma free: among the first rows there are figures that read only so, and none that read only the other way.
    fn comma(&self) -> bool {
        let mut found = false;
        for row in 0..if self.sep() == ';' { self.rows().min(60) } else { 0 } {
            for cell in self.row(row).iter().filter(|c| c.contains([',', '.'])) {
                match (number(cell).is_some(), number(&turned(cell)).is_some()) {
                    (false, true) => found = true,
                    (true, false) => return false,
                    _ => {}
                }
            }
        }
        found
    }
}

/// Commas for points, and points for commas.
fn turned(cell: &str) -> String {
    cell.chars().map(|c| match c { ',' => '.', '.' => ',', c => c }).collect()
}

/// A cell as a number, with a comma for the point where `comma` says so.
pub fn figure(cell: &str, comma: bool) -> Option<f64> {
    if comma { number(&turned(cell)) } else { number(cell) }
}

/// A cell as what stands in its order: a number or a date, `31.1.2026` among them where a comma is the point.
pub fn value(cell: &str, comma: bool) -> Option<f64> {
    let dotted = || {
        let mut parts = cell.trim().split('.');
        let (d, m, y) = (parts.next()?, parts.next()?, parts.next()?);
        let plain = |s: &str, n: usize| (1..=n).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
        (parts.next().is_none() && plain(d, 2) && plain(m, 2) && y.len() == 4 && plain(y, 4)).then(|| date(&format!("{m}/{d}/{y}"))).flatten()
    };
    figure(cell, comma).or_else(|| date(cell)).or_else(|| if comma { dotted() } else { None })
}

/// `each` over `rows` on a few threads, what it answers kept in order.
fn over<T: Send>(rows: &[u32], each: impl Fn(u32) -> Option<T> + Sync) -> Vec<T> {
    const PART: usize = 20_000;
    if rows.len() <= PART {
        return rows.iter().filter_map(|r| each(*r)).collect();
    }
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let part = rows.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let each = &each;
        let work: Vec<_> = rows.chunks(part).map(|chunk| scope.spawn(move || chunk.iter().filter_map(|r| each(*r)).collect::<Vec<T>>())).collect();
        work.into_iter().flat_map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    })
}

/// A cell as a number: `1,234.5`, `-3e8`, `$12`, `45%`, `(7)`.
pub fn number(cell: &str) -> Option<f64> {
    let s = cell.trim();
    // Most words are turned away by their first letter.
    let first = s.bytes().next()?;
    if !(first.is_ascii_digit() || b"+-.($".contains(&first) || first >= 0x80) {
        return None;
    }
    let (s, minus) = match s.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        Some(inner) => (inner.trim(), true),
        None => (s, false),
    };
    let (s, sign) = match s.strip_prefix('-').or_else(|| s.strip_prefix('−')) {
        Some(rest) => (rest, -1.),
        None => (s.strip_prefix('+').unwrap_or(s), 1.),
    };
    let s = s.trim_start_matches(['$', '€', '£', '¥', '￥', '₩', '₹']).trim_start();
    let (s, part) = match s.strip_suffix('%') {
        Some(rest) => (rest.trim_end(), 0.01),
        None => (s, 1.),
    };
    if !s.bytes().next().is_some_and(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let value: f64 = if s.contains(',') {
        let (whole, rest) = s.split_once('.').unwrap_or((s, ""));
        let mut groups = whole.split(',');
        if !(1..=3).contains(&groups.next()?.len()) || !groups.all(|g| g.len() == 3) {
            return None;
        }
        format!("{}.{rest}", whole.replace(',', "")).parse().ok()?
    } else {
        s.parse().ok()?
    };
    Some(value * sign * part * if minus { -1. } else { 1. })
}

/// A date as a number that stands in its order: `2026-12-20`, with a time
/// after it or not, `2026/1/3`, and `1/31/2026`.
fn date(cell: &str) -> Option<f64> {
    let s = cell.trim();
    if s.len() < 8 || !s.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    let (day, time) = match s.find([' ', 'T']) {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s, ""),
    };
    let parts: Vec<i64> = day.split(['-', '/']).map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let [a, b, c] = parts[..] else { return None };
    let (y, m, d) = if a > 31 { (a, b, c) } else if c > 31 { (c, a, b) } else { return None };
    let (m, d) = if m > 12 { (d, m) } else { (m, d) };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let mut secs = 0.;
    for (part, unit) in time.trim_end_matches('Z').split(':').zip([3600., 60., 1.]) {
        secs += part.parse::<f64>().unwrap_or(0.) * unit;
    }
    Some(super::ops::days_of(y, m, d) as f64 + secs / 86_400.)
}

/// What a column's cells are, for how they stand and how they are sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Number,
    Date,
}

/// What a column holds, from its first cells with something in them.
pub fn kind(cells: &dyn Cells, col: usize, from: usize) -> Kind {
    let (mut seen, mut numbers, mut dates) = (0, 0, 0);
    let comma = cells.comma();
    for row in from..cells.rows().min(from + 2000) {
        let cell = cells.cell(row, col);
        if cell.trim().is_empty() || matches!(cell.trim(), "NA" | "N/A" | "NaN" | "null" | "NULL" | "-") {
            continue;
        }
        seen += 1;
        if figure(&cell, comma).is_some() {
            numbers += 1;
        } else if value(&cell, comma).is_some() {
            dates += 1;
        }
        if seen >= 100 {
            break;
        }
    }
    if seen == 0 {
        Kind::Text
    } else if numbers * 10 >= seen * 9 {
        Kind::Number
    } else if dates * 10 >= seen * 9 {
        Kind::Date
    } else {
        Kind::Text
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Key {
    /// With its words where it has more figures than a float holds.
    Number(f64, Option<String>),
    Text(String),
    Empty,
}

fn key(cell: &str, comma: bool) -> Key {
    let cell = cell.trim();
    if cell.is_empty() {
        return Key::Empty;
    }
    match value(cell, comma) {
        Some(v) if !v.is_nan() => Key::Number(v, (cell.bytes().filter(u8::is_ascii_digit).count() > 15).then(|| cell.to_string())),
        _ => Key::Text(cell.to_lowercase()),
    }
}

/// Words in order, the numbers in them by what they are worth: `a2` before
/// `a10`.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.as_bytes(), b.as_bytes());
    let digits = |s: &[u8]| s.iter().take_while(|b| b.is_ascii_digit()).count();
    while let (Some(p), Some(q)) = (x.first(), y.first()) {
        if p.is_ascii_digit() && q.is_ascii_digit() {
            let (n, m) = (digits(x), digits(y));
            let strip = |s: &[u8]| s.iter().take_while(|b| **b == b'0').count();
            let (u, v) = (&x[strip(&x[..n])..n], &y[strip(&y[..m])..m]);
            match u.len().cmp(&v.len()).then_with(|| u.cmp(v)) {
                Ordering::Equal => (x, y) = (&x[n..], &y[m..]),
                other => return other,
            }
        } else if p == q {
            (x, y) = (&x[1..], &y[1..]);
        } else {
            return p.cmp(q);
        }
    }
    x.len().cmp(&y.len())
}

/// The rows of `rows` in order of some columns, the first counting most,
/// each up or down. Numbers stand before words and empty cells last, both
/// ways, and rows that are alike keep the order they had.
pub fn sorted(cells: &dyn Cells, rows: &[u32], by: &[(usize, bool)]) -> Vec<u32> {
    let comma = cells.comma();
    let mut keyed: Vec<(u32, Vec<Key>)> = over(rows, |r| Some((r, by.iter().map(|(c, _)| key(&cells.cell(r as usize, *c), comma)).collect())));
    keyed.sort_by(|(_, a), (_, b)| {
        for ((x, y), (_, down)) in a.iter().zip(b).zip(by) {
            let order = match (x, y) {
                (Key::Empty, Key::Empty) => Ordering::Equal,
                (Key::Empty, _) => return Ordering::Greater,
                (_, Key::Empty) => return Ordering::Less,
                (Key::Number(p, a), Key::Number(q, b)) => p.total_cmp(q).then_with(|| match (a, b) {
                    (Some(a), Some(b)) if *p < 0. => natural(b, a),
                    (Some(a), Some(b)) => natural(a, b),
                    _ => Ordering::Equal,
                }),
                (Key::Number(..), Key::Text(_)) => Ordering::Less,
                (Key::Text(_), Key::Number(..)) => Ordering::Greater,
                (Key::Text(p), Key::Text(q)) => natural(p, q),
            };
            if order != Ordering::Equal {
                return if *down { order.reverse() } else { order };
            }
        }
        Ordering::Equal
    });
    keyed.into_iter().map(|(r, _)| r).collect()
}

/// What a cell must be for its row to show.
#[derive(Clone, Debug, PartialEq)]
pub enum Rule {
    Contains(String),
    Lacks(String),
    Is(String),
    IsNot(String),
    Begins(String),
    Ends(String),
    Matches(String),
    Empty,
    Filled,
    Over(f64),
    AtLeast(f64),
    Under(f64),
    AtMost(f64),
    /// One of these.
    In(std::collections::BTreeSet<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Filter {
    pub col: usize,
    pub rule: Rule,
    pub on: bool,
}

/// The rows from `head` on that every filter lets through, or any one of
/// them with `any`. Words are compared without their case.
pub fn fits(cells: &dyn Cells, head: usize, filters: &[Filter], any: bool) -> Vec<u32> {
    type Test = Box<dyn Fn(&str) -> bool + Sync>;
    let comma = cells.comma();
    let value = move |cell: &str| value(cell, comma);
    let tests: Vec<(usize, Test)> = filters
        .iter()
        .filter(|f| f.on)
        .map(|f| {
            let test: Test = match f.rule.clone() {
                Rule::Contains(w) => Box::new({ let w = w.to_lowercase(); move |c| c.to_lowercase().contains(&w) }),
                Rule::Lacks(w) => Box::new({ let w = w.to_lowercase(); move |c| !c.to_lowercase().contains(&w) }),
                Rule::Is(w) => Box::new({ let w = w.to_lowercase(); move |c| c.to_lowercase() == w }),
                Rule::IsNot(w) => Box::new({ let w = w.to_lowercase(); move |c| c.to_lowercase() != w }),
                Rule::Begins(w) => Box::new({ let w = w.to_lowercase(); move |c| c.to_lowercase().starts_with(&w) }),
                Rule::Ends(w) => Box::new({ let w = w.to_lowercase(); move |c| c.to_lowercase().ends_with(&w) }),
                Rule::Matches(w) => match regex::RegexBuilder::new(&w).case_insensitive(true).build() {
                    Ok(re) => Box::new(move |c| re.is_match(c)),
                    Err(_) => Box::new(|_| false),
                },
                Rule::Empty => Box::new(|c| c.trim().is_empty()),
                Rule::Filled => Box::new(|c| !c.trim().is_empty()),
                Rule::Over(v) => Box::new(move |c| value(c).is_some_and(|x| x > v)),
                Rule::AtLeast(v) => Box::new(move |c| value(c).is_some_and(|x| x >= v)),
                Rule::Under(v) => Box::new(move |c| value(c).is_some_and(|x| x < v)),
                Rule::AtMost(v) => Box::new(move |c| value(c).is_some_and(|x| x <= v)),
                Rule::In(set) => Box::new(move |c| set.contains(c)),
            };
            (f.col, test)
        })
        .collect();
    let rows: Vec<u32> = (head as u32..cells.rows() as u32).collect();
    if tests.is_empty() {
        return rows;
    }
    over(&rows, |r| {
        let mut fit = tests.iter().map(|(c, test)| test(&cells.cell(r as usize, *c)));
        if any { fit.any(|f| f) } else { fit.all(|f| f) }.then_some(r)
    })
}

/// What a column holds, in figures.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Figures {
    pub cells: usize,
    pub empty: usize,
    pub numbers: usize,
    pub sum: f64,
    pub mean: f64,
    pub median: f64,
    pub spread: f64,
    pub min: f64,
    pub max: f64,
    /// Each thing it says and how often, the most often first.
    pub values: Vec<(String, usize)>,
    /// How many of its numbers fall in each of `BINS` even steps from the
    /// least to the most.
    pub bins: Vec<usize>,
}

pub const BINS: usize = 18;

pub fn figures(cells: &dyn Cells, rows: &[u32], col: usize) -> Figures {
    let mut out = Figures { cells: rows.len(), ..Default::default() };
    let mut often: HashMap<String, usize> = HashMap::new();
    let mut nums: Vec<f64> = Vec::new();
    let comma = cells.comma();
    for (cell, value) in over(rows, |r| { let c = cells.cell(r as usize, col).into_owned(); let n = figure(&c, comma); Some((c, n)) }) {
        if cell.trim().is_empty() {
            out.empty += 1;
        }
        nums.extend(value);
        *often.entry(cell).or_default() += 1;
    }
    out.values = often.into_iter().collect();
    out.values.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| natural(&a.0, &b.0)));
    if !nums.is_empty() {
        nums.sort_by(f64::total_cmp);
        let n = nums.len();
        out.numbers = n;
        out.sum = nums.iter().sum();
        out.mean = out.sum / n as f64;
        out.median = if n % 2 == 1 { nums[n / 2] } else { (nums[n / 2 - 1] + nums[n / 2]) / 2. };
        out.spread = if n > 1 { (nums.iter().map(|v| (v - out.mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt() } else { 0. };
        (out.min, out.max) = (nums[0], nums[n - 1]);
        if out.max > out.min {
            out.bins = vec![0; BINS];
            for v in &nums {
                out.bins[(((v - out.min) / (out.max - out.min) * BINS as f64) as usize).min(BINS - 1)] += 1;
            }
        }
    }
    out
}

/// The rows that say in `cols` what a row before them said, without the
/// spaces around it or its case.
pub fn repeated(cells: &dyn Cells, rows: &[u32], cols: &[usize]) -> Vec<usize> {
    let mut seen = std::collections::HashSet::new();
    let keys = over(rows, |r| Some((r, cols.iter().map(|c| cells.cell(r as usize, *c).trim().to_lowercase()).collect::<Vec<_>>())));
    keys.into_iter().filter(|(_, k)| !seen.insert(k.clone())).map(|(r, _)| r as usize).collect()
}

/// What is looked for, and how.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Find {
    pub words: String,
    pub case: bool,
    pub whole: bool,
    pub regex: bool,
}

impl Find {
    /// None where there is nothing to look for, or the pattern is none.
    pub fn ready(&self) -> Option<regex::Regex> {
        if self.words.is_empty() {
            return None;
        }
        let mut pattern = if self.regex { self.words.clone() } else { regex::escape(&self.words) };
        if self.whole {
            pattern = format!("^(?:{pattern})$");
        }
        regex::RegexBuilder::new(&pattern).case_insensitive(!self.case).build().ok()
    }
}

/// Every cell of `rows` the words are in, row by row.
pub fn found(cells: &dyn Cells, rows: &[u32], cols: std::ops::Range<usize>, find: &regex::Regex) -> Vec<(u32, u32)> {
    over(rows, |r| {
        let hits: Vec<(u32, u32)> = cols.clone().filter(|c| { let cell = cells.cell(r as usize, *c); !cell.is_empty() && find.is_match(&cell) }).map(|c| (r, c as u32)).collect();
        (!hits.is_empty()).then_some(hits)
    })
    .concat()
}

#[cfg(test)]
mod tests {
    use super::super::Table;
    use super::*;

    fn table() -> Table {
        Table::new("name,qty,when\nb10,\"1,200\",2026-01-03\nB2,5,1/2/2026\n,,\na,x,2025-12-31\nb2,5,2026-02-01\n", ',')
    }

    /// A file of Europe's: semicolons between the cells and a comma for the point.
    #[test]
    fn a_comma_is_a_point_where_the_file_has_it_so() {
        let t = Table::new("name;price;day\na;1.249,00;03.02.2026\nb;49,90;15.01.2026\nc;12;1.12.2025\n", ';');
        assert!(t.comma());
        assert_eq!((kind(&t, 1, 1), kind(&t, 2, 1)), (Kind::Number, Kind::Date));
        assert_eq!(figures(&t, &[1, 2, 3], 1).sum, 1310.9);
        assert_eq!((sorted(&t, &[1, 2, 3], &[(1, false)]), sorted(&t, &[1, 2, 3], &[(2, false)])), (vec![3, 2, 1], vec![3, 2, 1]));
        assert_eq!(figure("-12,5 %", true), Some(-0.125));
        // The same signs the other way, and a file that says neither.
        assert!(!Table::new("a;12.5\nb;1,249.00\n", ';').comma() && !Table::new("a;1\n", ';').comma() && !Table::new("a,\"1,5\"\n", ',').comma());
    }

    #[test]
    fn numbers_and_dates_are_read() {
        let n = |s| number(s);
        assert_eq!((n("1,234.5"), n("$12"), n("45%"), n("(7)"), n("-3e2")), (Some(1234.5), Some(12.), Some(0.45), Some(-7.), Some(-300.)));
        assert_eq!((n("12,34"), n("1.2.3"), n("inf"), n("nan"), n("-"), n("2026-01-02"), n("")), (None, None, None, None, None, None, None));
        assert!(date("2026-01-02 10:00") > date("2026-01-02"));
        assert_eq!(date("1/31/2026"), date("2026-01-31"));
        assert_eq!(date("12-34"), None);
        let t = table();
        assert_eq!((kind(&t, 0, 1), kind(&t, 2, 1)), (Kind::Text, Kind::Date));
    }

    #[test]
    fn rows_are_sorted() {
        let t = table();
        let rows = [1, 2, 3, 4, 5];
        assert_eq!(sorted(&t, &rows, &[(0, false)]), [4, 2, 5, 1, 3]);
        assert_eq!(sorted(&t, &rows, &[(1, true)]), [4, 1, 2, 5, 3]);
        assert_eq!(sorted(&t, &rows, &[(2, false)]), [4, 2, 1, 5, 3]);
        assert_eq!(sorted(&t, &rows, &[(1, false), (2, true)]), [5, 2, 1, 4, 3]);
        // More figures than a float tells apart.
        let ids = Table::new("12345678901234567893\n12345678901234567891\n12345678901234567892\n", ',');
        assert_eq!(sorted(&ids, &[0, 1, 2], &[(0, false)]), [1, 2, 0]);
    }

    #[test]
    fn rows_are_let_through() {
        let t = table();
        let f = |col, rule| Filter { col, rule, on: true };
        assert_eq!(fits(&t, 1, &[f(0, Rule::Begins("B".into()))], false), [1, 2, 5]);
        assert_eq!(fits(&t, 1, &[f(0, Rule::Begins("b".into())), f(1, Rule::Over(5.))], false), [1]);
        assert_eq!(fits(&t, 1, &[f(0, Rule::Empty), f(1, Rule::Over(5.))], true), [1, 3]);
        assert_eq!(fits(&t, 1, &[f(2, Rule::AtLeast(value("2026-01-03", false).unwrap()))], false), [1, 5]);
        assert_eq!(fits(&t, 1, &[f(0, Rule::Matches("[".into()))], false), [0u32; 0]);
    }

    #[test]
    fn a_column_is_summed_up() {
        let t = table();
        let f = figures(&t, &[1, 2, 3, 4, 5], 1);
        assert_eq!((f.cells, f.empty, f.numbers, f.sum, f.median, f.max), (5, 1, 3, 1210., 5., 1200.));
        assert_eq!(f.values[0], ("5".to_string(), 2));
        assert_eq!((f.bins[0], f.bins[BINS - 1], f.bins.iter().sum::<usize>()), (2, 1, 3));
        assert_eq!(repeated(&t, &[1, 2, 3, 4, 5], &[0, 1]), [5]);
    }

    #[test]
    fn words_are_found() {
        let t = table();
        let at = |find: Find| found(&t, &[0, 1, 2, 3, 4, 5], 0..3, &find.ready().unwrap());
        assert_eq!(at(Find { words: "b2".into(), ..Default::default() }), [(2, 0), (5, 0)]);
        assert_eq!(at(Find { words: "b2".into(), case: true, ..Default::default() }), [(5, 0)]);
        assert_eq!(at(Find { words: "b".into(), whole: true, ..Default::default() }), []);
        assert_eq!(at(Find { words: "^[0-9]$".into(), regex: true, ..Default::default() }), [(2, 1), (5, 1)]);
        assert!(Find { words: "(".into(), regex: true, ..Default::default() }.ready().is_none());
    }

    #[test]
    fn many_rows_are_asked_on_many_threads_in_order() {
        let t = Table::new((0..50_000).map(|i| format!("{},x\n", 50_000 - i)).collect::<String>(), ',');
        let rows: Vec<u32> = (0..50_000).collect();
        let order = sorted(&t, &rows, &[(0, false)]);
        assert_eq!((order[0], order[49_999]), (49_999, 0));
        assert_eq!(fits(&t, 0, &[Filter { col: 0, rule: Rule::AtMost(3.), on: true }], false), [49_997, 49_998, 49_999]);
    }
}
