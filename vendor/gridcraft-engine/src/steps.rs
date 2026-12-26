//! A formula worked out one step at a time, and the cells Excel's error checking would mark. (Studio addition.)

use gridcraft_core::{CellRef, RangeRef, Value};
use gridcraft_formula::{Expr, parse, print};
use gridcraft_model::Workbook;

/// How a value is written where it stands in a formula: words in their marks, a block as it is typed, and one with more cells than a person reads cut short.
fn written(v: &Value) -> String {
    let one = |v: &Value| match v {
        Value::Empty => "0".to_string(),
        Value::Number(n) => print(&Expr::Number(*n)),
        Value::Text(t) => print(&Expr::Text(t.as_ref().into())),
        Value::Bool(b) => print(&Expr::Bool(*b)),
        Value::Error(e) => print(&Expr::Error(*e)),
        Value::Array(_) => String::new(),
    };
    let Value::Array(a) = v else { return one(v) };
    const MOST: usize = 200;
    let mut out = String::from("{");
    for i in 0..(a.rows * a.cols).min(MOST) {
        let (r, c) = (i / a.cols.max(1), i % a.cols.max(1));
        if i > 0 {
            out.push(if c == 0 { ';' } else { ',' });
        }
        out.push_str(&one(&a.get(r, c).cloned().unwrap_or_default()));
    }
    out.push_str(if a.rows * a.cols > MOST { ",…}" } else { "}" });
    out
}

/// What a part has come to: a value, or the cells a function named (`OFFSET`, `INDEX`, `INDIRECT`), whose value is a step of its own.
#[derive(Clone, Debug)]
enum Came {
    To(Value),
    Cells(String),
}

/// A part by its way from the top.
type Way = Vec<usize>;

/// What is worked out next.
struct Next {
    way: Way,
    /// The names that `LET` has given by here, each with what it stands for.
    names: Vec<(String, Expr)>,
}

/// Why something is said of the step to come, as Excel says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Circular,
    /// Worked out anew each time, so that a step may not be what the cell shows.
    Volatile,
    Constant,
    Empty,
    /// The next step comes to an error.
    Error,
}

/// A formula as it stands while it is worked out: its words, the part that is next in them, and the one that came last, by their places.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub sheet: usize,
    pub at: CellRef,
    pub words: String,
    pub next: Option<(usize, usize)>,
    pub last: Option<(usize, usize)>,
}

/// One cell's formula being worked out.
#[derive(Clone, Debug)]
struct Level {
    sheet: usize,
    at: CellRef,
    formula: Expr,
    /// The cell has no formula.
    plain: bool,
    done: std::collections::HashMap<Way, Came>,
    /// The sides of a choice that were not taken.
    left: std::collections::HashSet<Way>,
    last: Option<Way>,
    /// The cells that were stepped into or worked out: one is stepped into the first time it stands in a formula.
    had: Vec<(usize, CellRef)>,
}

/// A formula worked out a part at a time, in the order Excel has it: what a sign or a function works with comes from left to right and then itself, a choice (`IF`, `CHOOSE`) goes down the side it takes alone, and cells a function takes as cells stay as they are. A cell named by it can be stepped into, and its formula worked out before it.
#[derive(Clone, Debug)]
pub struct Steps {
    levels: Vec<Level>,
}

/// The parts of a part.
fn kids(e: &Expr) -> Vec<&Expr> {
    match e {
        Expr::Unary(_, x) | Expr::Paren(x) => vec![x],
        Expr::Binary(_, a, b) => vec![a, b],
        Expr::Call(_, args) => args.iter().collect(),
        Expr::Invoke(c, args) => std::iter::once(&**c).chain(args).collect(),
        _ => vec![],
    }
}

fn with_kids(e: &Expr, mut new: Vec<Expr>) -> Expr {
    let mut next = || if new.is_empty() { Expr::Missing } else { new.remove(0) };
    match e {
        Expr::Unary(op, _) => Expr::Unary(*op, Box::new(next())),
        Expr::Paren(_) => Expr::Paren(Box::new(next())),
        Expr::Binary(op, ..) => {
            let (a, b) = (next(), next());
            Expr::Binary(*op, Box::new(a), Box::new(b))
        }
        Expr::Call(name, _) => Expr::Call(name.clone(), new),
        Expr::Invoke(..) => {
            let c = next();
            Expr::Invoke(Box::new(c), new)
        }
        _ => e.clone(),
    }
}

/// Whether a function takes this one of what it is given as cells, or as a block, and so does not have it worked out first.
fn takes_cells(name: &str, i: usize) -> bool {
    match name {
        "SUM" | "AVERAGE" | "AVERAGEA" | "COUNT" | "COUNTA" | "COUNTBLANK" | "MAX" | "MAXA" | "MIN" | "MINA" | "PRODUCT" | "STDEV" | "STDEV.S" | "STDEV.P" | "STDEVP" | "STDEVA" | "STDEVPA" | "VAR" | "VAR.S" | "VAR.P" | "VARP" | "VARA" | "VARPA" | "MEDIAN" | "MODE" | "MODE.SNGL"
        | "MODE.MULT" | "GEOMEAN" | "HARMEAN" | "DEVSQ" | "AVEDEV" | "SKEW" | "SKEW.P" | "KURT" | "SUMSQ" | "AND" | "OR" | "XOR" | "ROW" | "COLUMN" | "ROWS" | "COLUMNS" | "AREAS" | "ISREF" | "ISFORMULA" | "FORMULATEXT" | "SHEET" | "SHEETS" | "SUMPRODUCT" | "TRANSPOSE" | "FREQUENCY" | "MMULT" | "GCD" | "LCM"
        | "MULTINOMIAL" | "UNIQUE" | "SORTBY" | "HSTACK" | "VSTACK" | "TOCOL" | "TOROW" | "CONCAT" | "NPV" | "CORREL" | "PEARSON" | "SLOPE" | "INTERCEPT" | "RSQ" | "COVAR" | "COVARIANCE.P" | "COVARIANCE.S" | "SUMX2MY2" | "SUMX2PY2" | "SUMXMY2" | "ISBLANK" => true,
        "SUMIF" | "AVERAGEIF" => i != 1,
        "COUNTIF" | "LARGE" | "SMALL" | "PERCENTILE" | "PERCENTILE.INC" | "PERCENTILE.EXC" | "QUARTILE" | "QUARTILE.INC" | "QUARTILE.EXC" | "PERCENTRANK" | "PERCENTRANK.INC" | "PERCENTRANK.EXC" | "TRIMMEAN" | "INDEX" | "OFFSET" | "IRR" | "MIRR" | "SORT" | "TAKE" | "DROP" | "CHOOSECOLS" | "CHOOSEROWS" | "EXPAND" | "WRAPROWS"
        | "WRAPCOLS" | "TRIMRANGE" => i == 0,
        "COUNTIFS" => i % 2 == 0,
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => i == 0 || i % 2 == 1,
        "RANK" | "RANK.EQ" | "RANK.AVG" | "VLOOKUP" | "HLOOKUP" | "MATCH" | "XMATCH" | "CELL" => i == 1,
        "LOOKUP" | "XLOOKUP" => matches!(i, 1 | 2),
        "SUBTOTAL" => i >= 1,
        "AGGREGATE" => i >= 2,
        "FILTER" => i == 0,
        "TEXTJOIN" => i >= 2,
        "NETWORKDAYS" | "WORKDAY" => i == 2,
        "MAP" | "REDUCE" | "SCAN" | "BYROW" | "BYCOL" => true,
        "DSUM" | "DAVERAGE" | "DCOUNT" | "DCOUNTA" | "DGET" | "DMAX" | "DMIN" | "DPRODUCT" => i != 1,
        "FORECAST" | "FORECAST.LINEAR" | "TREND" | "GROWTH" | "LINEST" | "LOGEST" => true,
        _ => false,
    }
}

fn is_volatile(e: &Expr) -> bool {
    let mut any = false;
    e.walk(&mut |x| any |= matches!(x, Expr::Call(n, _) if matches!(n.as_str(), "RAND" | "RANDBETWEEN" | "RANDARRAY" | "NOW" | "TODAY" | "OFFSET" | "INDIRECT" | "CELL" | "INFO")));
    any
}

/// The same of those that come to something else each time.
fn is_new_each_time(e: &Expr) -> bool {
    let mut any = false;
    e.walk(&mut |x| any |= matches!(x, Expr::Call(n, _) if matches!(n.as_str(), "RAND" | "RANDBETWEEN" | "RANDARRAY" | "NOW")));
    any
}

fn literal(v: &Value) -> Option<Expr> {
    Some(match v {
        Value::Number(n) => Expr::Number(*n),
        Value::Text(t) => Expr::Text(t.as_ref().into()),
        Value::Bool(b) => Expr::Bool(*b),
        Value::Error(e) => Expr::Error(*e),
        Value::Empty | Value::Array(_) => return None,
    })
}

impl Level {
    fn new(wb: &Workbook, sheet: usize, at: CellRef, formula: Option<&str>) -> Option<Level> {
        let (formula, plain) = match formula {
            Some(f) => (parse(f.trim_start_matches('=')).ok()?, false),
            None => (literal(&wb.sheet(sheet)?.value(at)).unwrap_or(Expr::Number(0.)), true),
        };
        Some(Level { sheet, at, formula, plain, done: Default::default(), left: Default::default(), last: None, had: vec![(sheet, at)] })
    }

    fn part(&self, way: &[usize]) -> Option<&Expr> {
        way.iter().try_fold(&self.formula, |e, i| kids(e).get(*i).copied())
    }

    /// The first part that can be worked out by itself. `whole`: what is around it takes a value there, and not cells.
    fn find(&self, e: &Expr, way: &mut Way, names: &mut Vec<(String, Expr)>, whole: bool) -> Option<Next> {
        match self.done.get(way) {
            Some(Came::To(_)) => return None,
            Some(Came::Cells(_)) => return whole.then(|| Next { way: way.clone(), names: names.clone() }),
            None => {}
        }
        let own = |way: &Way, names: &Vec<(String, Expr)>| Some(Next { way: way.clone(), names: names.clone() });
        let here = way.clone();
        let way = &here;
        let under = |i: usize, x: &Expr, whole: bool, names: &mut Vec<(String, Expr)>| {
            let mut to = here.clone();
            to.push(i);
            self.find(x, &mut to, names, whole)
        };
        match e {
            Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::Error(_) | Expr::Missing | Expr::Array(_) => None,
            Expr::Ref(_) | Expr::Struct(_) | Expr::Name(_) => if whole { own(way, names) } else { None },
            Expr::Unary(gridcraft_formula::ast::UnOp::Neg, x) if matches!(**x, Expr::Number(_)) => None,
            Expr::Unary(op, x) => {
                use gridcraft_formula::ast::UnOp;
                let cells = matches!(op, UnOp::At | UnOp::Spill | UnOp::Trim(_));
                under(0, x, !cells, names).or_else(|| if whole || !cells { own(way, names) } else { None })
            }
            Expr::Paren(x) => under(0, x, whole, names),
            Expr::Binary(op, a, b) => {
                use gridcraft_formula::ast::BinOp;
                let cells = matches!(op, BinOp::Range | BinOp::Union | BinOp::Intersect);
                under(0, a, !cells, names).or_else(|| under(1, b, !cells, names)).or_else(|| if whole || !cells { own(way, names) } else { None })
            }
            Expr::Call(name, args) if matches!(name.as_str(), "IF" | "CHOOSE") && !args.is_empty() => {
                if let Some(next) = under(0, &args[0], true, names) {
                    return Some(next);
                }
                let taken = self.taken(name, args, way);
                taken.and_then(|i| under(i, args.get(i)?, true, names)).or_else(|| own(way, names))
            }
            Expr::Call(name, args) if name == "LET" && args.len() % 2 == 1 => {
                let had = names.len();
                for i in 0..args.len() / 2 {
                    if let Some(next) = under(i * 2 + 1, &args[i * 2 + 1], true, names) {
                        return Some(next);
                    }
                    if let Expr::Name(n) = &args[i * 2] {
                        names.push((n.clone(), args[i * 2 + 1].clone()));
                    }
                }
                let last = args.len() - 1;
                let found = under(last, &args[last], true, names);
                names.truncate(had);
                found.or_else(|| own(way, names))
            }
            // It is what is done with values, and none by itself.
            Expr::Call(name, _) if name == "LAMBDA" => if way.is_empty() { own(way, names) } else { None },
            Expr::Call(name, args) => {
                for (i, x) in args.iter().enumerate() {
                    if let Some(next) = under(i, x, !takes_cells(name, i), names) {
                        return Some(next);
                    }
                }
                own(way, names)
            }
            Expr::Invoke(_, args) => {
                for (i, x) in args.iter().enumerate() {
                    if let Some(next) = under(i + 1, x, true, names) {
                        return Some(next);
                    }
                }
                own(way, names)
            }
        }
    }

    /// The side a choice takes, where what it is chosen by is known.
    fn taken(&self, name: &str, args: &[Expr], way: &Way) -> Option<usize> {
        let mut first = way.clone();
        first.push(0);
        let known = |e: &Expr, way: &Way| -> Option<Value> {
            match (self.done.get(way), e) {
                (Some(Came::To(v)), _) => Some(v.clone()),
                (_, Expr::Number(n)) => Some(Value::Number(*n)),
                (_, Expr::Bool(b)) => Some(Value::Bool(*b)),
                _ => None,
            }
        };
        let mut e = args.first()?;
        while let Expr::Paren(x) = e {
            e = x;
            first.push(0);
        }
        let n = match known(e, &first)? {
            Value::Number(n) => n,
            Value::Bool(b) => f64::from(u8::from(b)),
            Value::Empty => 0.,
            _ => return None,
        };
        let i = if name == "IF" { if n != 0. { 1 } else { 2 } } else { n as usize };
        (i >= 1 && i < args.len()).then_some(i)
    }

    fn next(&self) -> Option<Next> {
        if self.plain {
            return None;
        }
        self.find(&self.formula, &mut vec![], &mut vec![], true)
    }

    /// A part as it is to be worked out: what comes to something else each time is what it was shown to be.
    fn settled(&self, e: &Expr, way: &mut Way) -> Expr {
        if let Some(Came::To(v)) = self.done.get(way)
            && is_new_each_time(e)
            && let Some(v) = literal(v)
        {
            return v;
        }
        let new = kids(e)
            .into_iter()
            .enumerate()
            .map(|(i, x)| {
                way.push(i);
                let x = self.settled(x, way);
                way.pop();
                x
            })
            .collect();
        with_kids(e, new)
    }

    fn value(&self, wb: &Workbook, e: Expr, names: &[(String, Expr)]) -> Value {
        let e = if names.is_empty() {
            e
        } else {
            let mut args: Vec<Expr> = names.iter().flat_map(|(n, v)| [Expr::Name(n.clone()), v.clone()]).collect();
            args.push(e);
            Expr::Call("LET".into(), args)
        };
        gridcraft_calc::recalc::evaluate_expr(wb, self.sheet, self.at, &e)
    }

    fn comes_to(&self, wb: &Workbook, next: &Next) -> Option<Came> {
        let part = self.part(&next.way)?;
        let e = self.settled(part, &mut next.way.clone());
        // Each a number of its own, though all are drawn from one beginning.
        let nth = self.done.len() as f64 + 2.;
        let drawn = match &e {
            Expr::Call(n, args) if n == "RAND" && args.is_empty() => Some(vec![Expr::Number(nth), Expr::Number(1.)]),
            Expr::Call(n, args) if n == "RANDBETWEEN" && args.len() == 2 => Some(vec![Expr::Number(nth), Expr::Number(1.), args[0].clone(), args[1].clone(), Expr::Bool(true)]),
            _ => None,
        };
        if let Some(args) = drawn {
            let all = self.value(wb, Expr::Call("RANDARRAY".into(), args), &next.names);
            return Some(Came::To(if let Value::Array(a) = all { a.get(a.rows.saturating_sub(1), 0).cloned().unwrap_or_default() } else { all }));
        }
        // One that names cells says which, and what is in them is the next step.
        if let (Expr::Call(n, _), None) = (&e, self.done.get(&next.way)) {
            if matches!(n.as_str(), "OFFSET" | "INDEX" | "INDIRECT") {
                let of = |f: &str| match self.value(wb, Expr::Call(f.into(), vec![e.clone()]), &next.names) {
                    Value::Number(n) => Some(n as u32),
                    Value::Array(a) => a.get(0, 0).and_then(|v| if let Value::Number(n) = v { Some(*n as u32) } else { None }),
                    _ => None,
                };
                if self.value(wb, Expr::Call("ISREF".into(), vec![e.clone()]), &next.names) == Value::Bool(true)
                    && let (Some(row), Some(col), Some(rows), Some(cols)) = (of("ROW"), of("COLUMN"), of("ROWS"), of("COLUMNS"))
                {
                    let cell = |r: u32, c: u32| format!("${}${r}", gridcraft_core::col_to_letters(c - 1));
                    let mut text = cell(row, col);
                    if rows * cols > 1 {
                        text = format!("{text}:{}", cell(row + rows - 1, col + cols - 1));
                    }
                    if let Some(s) = of("SHEET").and_then(|n| (n as usize).checked_sub(1)).filter(|s| *s != self.sheet).and_then(|s| wb.sheet(s)) {
                        text = format!("{}!{text}", gridcraft_formula::quote_sheet(&s.name));
                    }
                    return Some(Came::Cells(text));
                }
            }
        }
        Some(Came::To(self.value(wb, e, &next.names)))
    }

    /// The one cell that is next, where that is what is next.
    fn cell(&self, wb: &Workbook, next: &Next) -> Option<(usize, CellRef)> {
        let text = match (self.done.get(&next.way), self.part(&next.way)?) {
            (Some(Came::Cells(text)), _) => text.clone(),
            (_, e @ Expr::Ref(_)) => print(e),
            (_, e @ Expr::Name(n)) if !next.names.iter().any(|x| x.0 == *n) => print(e),
            _ => return None,
        };
        let (sheet, r) = wb.area_of(self.sheet, &text)?;
        r.is_single().then_some((sheet, r.start))
    }

    /// The formula as it stands, with the places of what is next and of what came last.
    fn shown(&self) -> Shown {
        const HOLE: char = '\u{E000}';
        let next = self.next().map(|n| n.way);
        // What stands for itself is put in after the rest is written.
        fn build(l: &Level, e: &Expr, way: &mut Way, next: Option<&Way>, held: &mut Vec<(Way, Expr)>, top: bool) -> Expr {
            let known = l.done.contains_key(way) || l.left.contains(way);
            if !top && (known || Some(&*way) == next) {
                held.push((way.clone(), e.clone()));
                return Expr::Name(format!("{HOLE}{}{HOLE}", held.len() - 1));
            }
            let new = kids(e)
                .into_iter()
                .enumerate()
                .map(|(i, x)| {
                    way.push(i);
                    let x = build(l, x, way, next, held, false);
                    way.pop();
                    x
                })
                .collect();
            with_kids(e, new)
        }
        fn write(l: &Level, e: &Expr, way: &Way, next: Option<&Way>, out: &mut Shown) {
            let from = out.words.len();
            match l.done.get(way) {
                Some(Came::To(v)) => out.words.push_str(&written(v)),
                Some(Came::Cells(text)) => out.words.push_str(text),
                None if l.left.contains(way) => out.words.push_str("#N/A"),
                None => {
                    let mut held = vec![];
                    let text = print(&build(l, e, &mut way.clone(), next, &mut held, true));
                    let mut rest = text.as_str();
                    while let Some((before, after)) = rest.split_once(HOLE) {
                        out.words.push_str(before);
                        let Some((n, after)) = after.split_once(HOLE) else { break };
                        if let Some((way, e)) = n.parse::<usize>().ok().and_then(|n| held.get(n)) {
                            write(l, e, way, next, out);
                        }
                        rest = after;
                    }
                    out.words.push_str(rest);
                }
            }
            let to = out.words.len();
            if Some(way) == next {
                out.next = Some((from, to));
            }
            if Some(way) == l.last.as_ref() {
                out.last = Some((from, to));
            }
        }
        let mut out = Shown { sheet: self.sheet, at: self.at, words: String::new(), next: None, last: None };
        write(self, &self.formula, &vec![], next.as_ref(), &mut out);
        out
    }

    fn step(&mut self, wb: &Workbook) -> bool {
        let Some(next) = self.next() else { return false };
        let Some(came) = self.comes_to(wb, &next) else { return false };
        if let Some(cell) = self.cell(wb, &next) {
            self.had.push(cell);
        }
        // The side of a choice that was not taken is seen to be left as the other is gone into.
        for up in 0..next.way.len() {
            let way = next.way[..up].to_vec();
            let i = next.way[up];
            if let Some(Expr::Call(name, args)) = self.part(&way)
                && matches!(name.as_str(), "IF" | "CHOOSE")
                && i > 0
            {
                let sides: Vec<usize> = (1..args.len()).filter(|n| *n != i).collect();
                self.left.extend(sides.into_iter().map(|n| way.iter().copied().chain([n]).collect::<Way>()));
            }
        }
        self.last = Some(next.way.clone());
        self.done.insert(next.way, came);
        true
    }
}

impl Steps {
    /// A cell's formula, or the one given, before its first step.
    pub fn new(wb: &Workbook, sheet: usize, at: CellRef, formula: &str) -> Option<Steps> {
        Some(Steps { levels: vec![Level::new(wb, sheet, at, Some(formula))?] })
    }

    /// The formula and those stepped into, one under another, as they stand.
    pub fn shown(&self) -> Vec<Shown> {
        self.levels.iter().map(Level::shown).collect()
    }

    /// Whether there is nothing more to work out in the cell that is gone into.
    pub fn over(&self) -> bool {
        self.levels.last().is_none_or(|l| l.next().is_none())
    }

    /// The part that is next, worked out. Whether there was one.
    pub fn evaluate(&mut self, wb: &Workbook) -> bool {
        self.levels.last_mut().is_some_and(|l| l.step(wb))
    }

    fn inner(&self, wb: &Workbook) -> Option<(usize, CellRef)> {
        let l = self.levels.last()?;
        let cell = l.cell(wb, &l.next()?)?;
        (!l.had.contains(&cell) && !self.levels.iter().any(|l| (l.sheet, l.at) == cell) && self.levels.len() < 64).then_some(cell)
    }

    /// Whether what is next is a cell that can be gone into.
    pub fn can_step_in(&self, wb: &Workbook) -> bool {
        self.inner(wb).is_some()
    }

    /// Into the cell that is next: its own formula is worked out now.
    pub fn step_in(&mut self, wb: &Workbook) -> bool {
        let Some((sheet, at)) = self.inner(wb) else { return false };
        let formula = wb.sheet(sheet).and_then(|s| s.cell(at)).and_then(|c| c.formula.as_ref()).map(|f| f.text.clone());
        let Some(level) = Level::new(wb, sheet, at, formula.as_deref()) else { return false };
        self.levels.push(level);
        true
    }

    pub fn can_step_out(&self) -> bool {
        self.levels.len() > 1
    }

    /// Back to the formula that named the cell, with what the cell comes to in its place.
    pub fn step_out(&mut self, wb: &Workbook) -> bool {
        if !self.can_step_out() {
            return false;
        }
        self.levels.pop();
        self.evaluate(wb)
    }

    /// What there is to say of where it stands. `circular`: the first cell reads itself.
    pub fn said(&self, wb: &Workbook, circular: bool) -> Option<Said> {
        let l = self.levels.last()?;
        if l.plain {
            return Some(if wb.sheet(l.sheet).is_some_and(|s| s.value(l.at) == Value::Empty) { Said::Empty } else { Said::Constant });
        }
        if circular {
            return Some(Said::Circular);
        }
        if let Some(Came::To(Value::Error(_))) = l.next().and_then(|n| l.comes_to(wb, &n)) {
            return Some(Said::Error);
        }
        is_volatile(&l.formula).then_some(Said::Volatile)
    }
}

/// Why a cell is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doubt {
    Error(gridcraft_core::CellError),
    /// It reads itself.
    Circular,
    /// Digits kept as words.
    NumberAsText,
    /// Not the formula those on both sides of it have.
    Inconsistent,
    /// The cells it adds up have others next to them.
    Omits,
    /// A formula in a cell that is not locked.
    Unlocked,
}

/// The cells of the workbook that Excel would mark, sheet by sheet, row by row.
pub fn doubts(wb: &Workbook, circular: &[(usize, CellRef)]) -> Vec<(usize, CellRef, Doubt)> {
    let mut out = vec![];
    for (si, sh) in wb.sheets.iter().enumerate() {
        let mut here: Vec<(CellRef, Doubt)> = vec![];
        let form = |c: CellRef, to: CellRef| {
            let e = parse(&sh.cell(c)?.formula.as_ref()?.text).ok()?;
            Some(print(&gridcraft_formula::adjust::shift_relative(e, i64::from(to.row) - i64::from(c.row), i64::from(to.col) - i64::from(c.col))))
        };
        for (c, cell) in sh.cells.iter() {
            if here.len() >= 5_000 {
                break;
            }
            if circular.contains(&(si, c)) {
                here.push((c, Doubt::Circular));
                continue;
            }
            if let Some(e) = cell.value.as_error() {
                here.push((c, Doubt::Error(e)));
                continue;
            }
            let st = wb.styles.get(cell.style);
            let Some(f) = &cell.formula else {
                if let Value::Text(t) = &cell.value
                    && t.len() < 40
                    && gridcraft_core::parse::parse_number_text(t.trim()).is_some()
                {
                    here.push((c, Doubt::NumberAsText));
                }
                continue;
            };
            let next = |dr: i64, dc: i64| {
                let (r, x) = (i64::from(c.row) + dr, i64::from(c.col) + dc);
                (r >= 0 && x >= 0).then(|| CellRef::new(r as u32, x as u32)).and_then(|n| form(n, c))
            };
            let own = form(c, c);
            let sides = [(next(-1, 0), next(1, 0)), (next(0, -1), next(0, 1))];
            if sides.iter().any(|(a, b)| a.is_some() && a == b) && !sides.iter().any(|(a, b)| *a == own || *b == own) {
                here.push((c, Doubt::Inconsistent));
                continue;
            }
            if let Ok(Expr::Call(name, args)) = parse(&f.text)
                && matches!(name.as_str(), "SUM" | "AVERAGE" | "COUNT" | "MAX" | "MIN" | "PRODUCT")
                && let [Expr::Ref(r)] = &args[..]
            {
                let r: RangeRef = r.range();
                let number = |c: CellRef| matches!(sh.value(c), Value::Number(_)) && sh.cell(c).is_some_and(|x| x.formula.is_none());
                let down = r.start.col == r.end.col && r.start.col == c.col && !r.is_full_cols();
                let across = r.start.row == r.end.row && r.start.row == c.row && !r.is_full_rows();
                let beside = |before: bool| match (down, before) {
                    (true, true) => r.start.row.checked_sub(1).map(|x| CellRef::new(x, c.col)),
                    (true, false) => Some(CellRef::new(r.end.row + 1, c.col)),
                    (_, true) => r.start.col.checked_sub(1).map(|x| CellRef::new(c.row, x)),
                    _ => Some(CellRef::new(c.row, r.end.col + 1)),
                };
                if (down || across) && [true, false].into_iter().filter_map(beside).any(|x| x != c && number(x)) {
                    here.push((c, Doubt::Omits));
                    continue;
                }
            }
            if !st.protection.locked {
                here.push((c, Doubt::Unlocked));
            }
        }
        here.sort_by_key(|(c, _)| (c.row, c.col));
        out.extend(here.into_iter().map(|(c, d)| (si, c, d)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;

    fn book() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("home.insertSheet", json!({})).unwrap();
        s.execute("sheet.activate", json!({"sheet": 0})).unwrap();
        s.execute("range.setValues", json!({"range": "A1", "values": [[2, 3, "=A1*B1"], [4, 5, "=C1+A2"], ["pen", "ink", null], ["=1/0", null, 7]]})).unwrap();
        s.execute("range.setValues", json!({"range": "Sheet2!B2", "sheet": 1, "values": [[40]]})).unwrap();
        s.execute("formulas.defineName", json!({"name": "Rate", "refersTo": "=Sheet1!$B$1"})).unwrap();
        s
    }

    /// Each step as Excel's dialog would have it: the formula, with what is next in [ ].
    fn walk(s: &Session, formula: &str) -> Vec<String> {
        let wb = &s.active().unwrap().wb;
        let mut steps = Steps::new(wb, 0, CellRef::new(9, 5), formula).unwrap();
        let mut out = vec![];
        for _ in 0..40 {
            let shown = steps.shown().pop().unwrap();
            let mut words = shown.words.clone();
            if let Some((a, z)) = shown.next {
                words = format!("{}[{}]{}", &words[..a], &words[a..z], &words[z..]);
            }
            out.push(words);
            if !steps.evaluate(wb) {
                break;
            }
        }
        out
    }

    #[test]
    fn a_formula_is_worked_out_a_part_at_a_time() {
        let s = book();
        let all: &[(&str, &[&str])] = &[
            // What Microsoft's own page of it has: the test, then the side that is taken.
            ("=IF(AVERAGE(A1:B2)>5,SUM(A1:B2),0)", &["IF([AVERAGE(A1:B2)]>5,SUM(A1:B2),0)", "IF([3.5>5],SUM(A1:B2),0)", "[IF(FALSE,SUM(A1:B2),0)]", "0"]),
            ("=IF(A1>1,SUM(A1:B2)*(A1+B1),0)", &["IF([A1]>1,SUM(A1:B2)*(A1+B1),0)", "IF([2>1],SUM(A1:B2)*(A1+B1),0)", "IF(TRUE,[SUM(A1:B2)]*(A1+B1),0)", "IF(TRUE,14*([A1]+B1),#N/A)", "IF(TRUE,14*(2+[B1]),#N/A)", "IF(TRUE,14*([2+3]),#N/A)", "IF(TRUE,[14*(5)],#N/A)", "[IF(TRUE,70,#N/A)]", "70"]),
            // Everything a function is given is worked out before it, and an error goes along.
            ("=IFERROR(A4,B1+1)", &["IFERROR([A4],B1+1)", "IFERROR(#DIV/0!,[B1]+1)", "IFERROR(#DIV/0!,[3+1])", "[IFERROR(#DIV/0!,4)]", "4"]),
            ("=A1+Sheet2!B2*Rate", &["[A1]+Sheet2!B2*Rate", "2+[Sheet2!B2]*Rate", "2+40*[Rate]", "2+[40*3]", "[2+120]", "122"]),
            ("=SUMPRODUCT((A1:A2>2)*B1:B2)", &["SUMPRODUCT(([A1:A2]>2)*B1:B2)", "SUMPRODUCT(([{2;4}>2])*B1:B2)", "SUMPRODUCT(({FALSE;TRUE})*[B1:B2])", "SUMPRODUCT([({FALSE;TRUE})*{3;5}])", "[SUMPRODUCT({0;5})]", "5"]),
            // A block that a function takes as cells stays.
            ("=VLOOKUP(\"p\"&\"en\",A1:B4,2,FALSE)", &["VLOOKUP([\"p\"&\"en\"],A1:B4,2,FALSE)", "[VLOOKUP(\"pen\",A1:B4,2,FALSE)]", "\"ink\""]),
            ("=SUM(OFFSET(A1,1,0,1,2))", &["SUM([OFFSET(A1,1,0,1,2)])", "[SUM($A$2:$B$2)]", "9"]),
            ("=INDEX(A1:B2,2,1)*2", &["[INDEX(A1:B2,2,1)]*2", "[$A$2]*2", "[4*2]", "8"]),
            ("=INDIRECT(\"Sheet2!B\"&A1)", &["INDIRECT(\"Sheet2!B\"&[A1])", "INDIRECT([\"Sheet2!B\"&2])", "[INDIRECT(\"Sheet2!B2\")]", "[Sheet2!$B$2]", "40"]),
            ("=CHOOSE(A1,B1,B2,9)", &["CHOOSE([A1],B1,B2,9)", "CHOOSE(2,B1,[B2],9)", "[CHOOSE(2,#N/A,5,#N/A)]", "5"]),
            ("=LET(x,A1+1,y,x*2,x+y)", &["LET(x,[A1]+1,y,x*2,x+y)", "LET(x,[2+1],y,x*2,x+y)", "LET(x,3,y,[x]*2,x+y)", "LET(x,3,y,[3*2],x+y)", "LET(x,3,y,6,[x]+y)", "LET(x,3,y,6,3+[y])", "LET(x,3,y,6,[3+6])", "[LET(x,3,y,6,9)]", "9"]),
            ("=LAMBDA(a,b,a*b)(A1,B1)", &["LAMBDA(a,b,a*b)([A1],B1)", "LAMBDA(a,b,a*b)(2,[B1])", "[LAMBDA(a,b,a*b)(2,3)]", "6"]),
            ("=DATE(2024,A1,29)+1", &["DATE(2024,[A1],29)+1", "[DATE(2024,2,29)]+1", "[45351+1]", "45352"]),
            ("=-A1^2", &["-[A1]^2", "[-2]^2", "[-2^2]", "4"]),
            ("=50%*A2", &["[50%]*A2", "0.5*[A2]", "[0.5*4]", "2"]),
            // An empty cell is shown as 0 and stays an empty one.
            ("=ISBLANK(C3)&C3", &["[ISBLANK(C3)]&C3", "TRUE&[C3]", "[TRUE&0]", "\"TRUE\""]),
            ("=(C3=\"\")*1", &["([C3]=\"\")*1", "([0=\"\"])*1", "[(TRUE)*1]", "1"]),
        ];
        for (formula, want) in all {
            assert_eq!(walk(&s, formula), *want, "{formula}");
        }
    }

    /// The last step is what the cell comes to, whatever the steps were.
    #[test]
    fn the_last_step_is_the_cells_value() {
        let s = book();
        let wb = &s.active().unwrap().wb;
        for f in ["=MAP(A1:B2,LAMBDA(x,x*2))", "=SUM(MAP(A1:B2,LAMBDA(x,x*2)))", "=IFS(A1>5,1,TRUE,2)", "=SWITCH(A3,\"pen\",1,2)", "=TEXT(A1,\"0.00\")&\"!\"", "=XLOOKUP(\"ink\",B1:B4,A1:A4)", "=AND(A1>1,B1>1)", "=NOT(A1=2)", "=REDUCE(0,A1:B1,LAMBDA(a,b,a+b))", "=LET(f,LAMBDA(x,x+1),f(A1))", "=A1:B2*2", "=IF(A1,,5)", "=1/0", "=NoSuch+1", "=COUNTIF(A1:B4,\">2\")", "=IF({TRUE,FALSE},1,2)"] {
            let mut steps = Steps::new(wb, 0, CellRef::new(9, 5), f).unwrap();
            let mut n = 0;
            while steps.evaluate(wb) {
                n += 1;
                assert!(n < 60, "{f}");
            }
            let own = gridcraft_calc::recalc::evaluate_expr(wb, 0, CellRef::new(9, 5), &parse(f.trim_start_matches('=')).unwrap());
            assert_eq!(steps.shown()[0].words, written(&own), "{f}");
        }
    }

    #[test]
    fn a_cell_is_stepped_into_once_and_out_of_with_its_value() {
        let s = book();
        let wb = &s.active().unwrap().wb;
        let mut steps = Steps::new(wb, 0, CellRef::new(9, 5), "=C2+C2").unwrap();
        assert!(steps.can_step_in(wb) && !steps.can_step_out());
        assert!(steps.step_in(wb));
        assert_eq!(steps.shown()[1].words, "C1+A2");
        assert!(steps.step_in(wb));
        assert_eq!((steps.shown().len(), steps.shown()[2].words.as_str()), (3, "A1*B1"));
        // A cell with no formula says so, and has nothing to work out.
        assert!(steps.step_in(wb));
        assert_eq!((steps.said(wb, false), steps.over()), (Some(Said::Constant), true));
        steps.step_out(wb);
        assert_eq!(steps.shown()[2].words, "2*B1");
        while steps.evaluate(wb) {}
        steps.step_out(wb);
        assert_eq!(steps.shown()[1].words, "6+A2");
        // Out before its end, the cell's value is taken all the same.
        steps.step_out(wb);
        assert_eq!(steps.shown().iter().map(|s| s.words.clone()).collect::<Vec<_>>(), ["10+C2"]);
        assert!(!steps.can_step_in(wb));
        while steps.evaluate(wb) {}
        assert_eq!(steps.shown()[0].words, "20");
        assert_eq!(Steps::new(wb, 0, CellRef::new(9, 5), "=A4+1").unwrap().said(wb, false), Some(Said::Error));
        assert_eq!(Steps::new(wb, 0, CellRef::new(9, 5), "=RAND()*2").unwrap().said(wb, false), Some(Said::Volatile));
    }

    /// What comes to something else each time is, from its step on, what it was shown to be.
    #[test]
    fn a_number_drawn_stays_through_the_steps() {
        let s = book();
        let all = walk(&s, "=RAND()+RAND()");
        assert_eq!(all.len(), 4, "{all:?}");
        let two: Vec<f64> = all[2].trim_matches(['[', ']']).split('+').map(|n| n.parse().unwrap_or_else(|_| panic!("{all:?}"))).collect();
        assert!(two[0] != two[1] && (two[0] + two[1] - all[3].parse::<f64>().unwrap()).abs() < 1e-9);
    }

    #[test]
    fn what_excel_would_mark_is_marked() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [[1, "=A1*2", "=1/0"], [2, "=A2*3", "'12"], [3, "=A3*2", null], ["=SUM(A2:A3)", null, null]]})).unwrap();
        let d = s.doc().unwrap();
        let said: Vec<_> = doubts(&d.wb, &[]).into_iter().map(|(_, c, w)| (c.a1(), w)).collect();
        assert_eq!(said, [("C1".to_string(), Doubt::Error(gridcraft_core::CellError::Div0)), ("B2".into(), Doubt::Inconsistent), ("C2".into(), Doubt::NumberAsText), ("A4".into(), Doubt::Omits)]);
    }
}
