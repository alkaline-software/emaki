//! What is done to the words in chosen cells, and how a fill goes on from
//! the cells it begins with.

use std::borrow::Cow;

use unicode_normalization::{char::is_combining_mark, UnicodeNormalization as _};

/// A change made to each chosen cell by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transform {
    Upper,
    Lower,
    Words,
    Sentences,
    Trim,
    Tidy,
    OneLine,
    Plain,
    UrlEncode,
    UrlDecode,
    HtmlEscape,
    HtmlUnescape,
    JsonPretty,
    JsonMinify,
}

impl Transform {
    /// What the cell says after it. A cell it cannot read (a JSON that is
    /// none) is left as it was.
    pub fn of(self, cell: &str) -> String {
        match self {
            Transform::Upper => cell.to_uppercase(),
            Transform::Lower => cell.to_lowercase(),
            Transform::Words => capital(cell, |before| before.is_none_or(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')),
            Transform::Sentences => {
                let mut due = true;
                let mut out = String::with_capacity(cell.len());
                for c in cell.to_lowercase().chars() {
                    if due && c.is_alphanumeric() {
                        out.extend(c.to_uppercase());
                        due = false;
                    } else {
                        due |= matches!(c, '.' | '!' | '?' | '\n');
                        out.push(c);
                    }
                }
                out
            }
            Transform::Trim => cell.trim().to_string(),
            Transform::Tidy => cell.split_whitespace().collect::<Vec<_>>().join(" "),
            Transform::OneLine => cell.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" "),
            Transform::Plain => cell.nfd().filter(|c| !is_combining_mark(*c)).nfc().collect(),
            Transform::UrlEncode => url_encode(cell),
            Transform::UrlDecode => url_decode(cell).unwrap_or_else(|| cell.to_string()),
            Transform::HtmlEscape => super::export::html(cell),
            Transform::HtmlUnescape => html_unescape(cell),
            Transform::JsonPretty => serde_json::from_str::<serde_json::Value>(cell).ok().and_then(|v| serde_json::to_string_pretty(&v).ok()).unwrap_or_else(|| cell.to_string()),
            Transform::JsonMinify => serde_json::from_str::<serde_json::Value>(cell).ok().map(|v| v.to_string()).unwrap_or_else(|| cell.to_string()),
        }
    }
}

fn capital(cell: &str, starts: impl Fn(Option<char>) -> bool) -> String {
    let mut before = None;
    let mut out = String::with_capacity(cell.len());
    for c in cell.chars() {
        if starts(before) { out.extend(c.to_uppercase()) } else { out.extend(c.to_lowercase()) }
        before = Some(c);
    }
    out
}

fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
    }
    out
}

fn url_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let (mut out, mut at) = (Vec::with_capacity(bytes.len()), 0);
    while at < bytes.len() {
        match bytes[at] {
            b'%' => {
                let hex = bytes.get(at + 1..at + 3).and_then(|h| std::str::from_utf8(h).ok())?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                at += 2;
            }
            b => out.push(b),
        }
        at += 1;
    }
    String::from_utf8(out).ok()
}

fn html_unescape(text: &str) -> String {
    static NAMED: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"&(#x[0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);").unwrap());
    NAMED
        .replace_all(text, |cap: &regex::Captures| {
            let name = &cap[1];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ => match (name.strip_prefix("#x"), name.strip_prefix('#')) {
                    (Some(hex), _) => u32::from_str_radix(hex, 16).ok().and_then(char::from_u32),
                    (_, Some(dec)) => dec.parse().ok().and_then(char::from_u32),
                    _ => None,
                },
            };
            c.map(String::from).unwrap_or_else(|| cap[0].to_string())
        })
        .into_owned()
}

/// What `count` more cells say after `seed`. Two numbers or more go on by
/// the step between them, and one by itself is repeated. A date goes on by
/// days, or by the step between two. Words that end in a number, the days
/// of the week and the months go on too. Anything else is repeated in turn.
/// `back` goes the other way, the nearest cell first.
pub fn series(seed: &[Cow<'_, str>], count: usize, back: bool) -> Vec<String> {
    if seed.is_empty() {
        return vec![String::new(); count];
    }
    let n = seed.len() as i64;
    // Which member of the series each new cell is, counted from the first
    // of the seed.
    let place = |k: usize| if back { -1 - k as i64 } else { n + k as i64 };
    let all = |of: &dyn Fn(i64) -> Option<String>| (0..count).map(|k| of(place(k))).collect::<Option<Vec<String>>>();
    if n > 1 {
        if let Some(nums) = seed.iter().map(|s| decimal(s)).collect::<Option<Vec<(i128, usize)>>>() {
            // Counted in whole figures: an id of twenty of them has more
            // than a float holds.
            let places = nums.iter().map(|v| v.1).max().unwrap_or(0);
            let whole = |v: &(i128, usize)| v.0.checked_mul(10i128.checked_pow((places - v.1) as u32)?);
            if let Some(nums) = nums.iter().map(whole).collect::<Option<Vec<i128>>>() {
                let step = nums[1] - nums[0];
                if nums.windows(2).all(|w| w[1] - w[0] == step) {
                    let on = |p: i64| Some(plain(nums[0].checked_add(step.checked_mul(p as i128)?)?, places));
                    if let Some(out) = all(&on) {
                        return out;
                    }
                }
            }
        }
    }
    if let Some(days) = seed.iter().map(|s| iso_day(s)).collect::<Option<Vec<i64>>>() {
        let step = if n > 1 { (days[days.len() - 1] - days[0]) / (n - 1) } else { 1 };
        if days.windows(2).all(|w| w[1] - w[0] == step) {
            return (0..count).map(|k| day_iso(days[0] + step * place(k))).collect();
        }
    }
    for names in NAMES {
        let at = |s: &str| names.iter().position(|w| w.eq_ignore_ascii_case(s.trim()));
        if let Some(places) = seed.iter().map(|s| at(s)).collect::<Option<Vec<usize>>>() {
            let len = names.len() as i64;
            let step = if n > 1 { (places[1] as i64 - places[0] as i64).rem_euclid(len) } else { 1 };
            if let Some(out) = all(&|p| Some(names[(places[0] as i64 + step * p).rem_euclid(len) as usize].to_string())) {
                return out;
            }
        }
    }
    let numbered = |s: &str| -> Option<(String, i128, usize)> {
        let at = s.rfind(|c: char| !c.is_ascii_digit()).map(|i| i + s[i..].chars().next().map_or(1, char::len_utf8))?;
        let digits = &s[at..];
        Some((s[..at].to_string(), digits.parse().ok()?, if digits.starts_with('0') { digits.len() } else { 0 }))
    };
    if let Some(parts) = seed.iter().map(|s| numbered(s)).collect::<Option<Vec<_>>>() {
        let step = if n > 1 { parts[1].1 - parts[0].1 } else { 1 };
        if parts.iter().enumerate().all(|(i, p)| p.0 == parts[0].0 && p.1 == parts[0].1 + step * i as i128) {
            let wide = parts[0].2;
            if let Some(out) = all(&|p| Some(parts[0].1 + step * p as i128).filter(|v| *v >= 0).map(|v| format!("{}{v:0wide$}", parts[0].0))) {
                return out;
            }
        }
    }
    (0..count).map(|k| seed[place(k).rem_euclid(n) as usize].to_string()).collect()
}

const NAMES: [&[&str]; 4] = [
    &["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
    &["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    &["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
    &["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
];

/// A plain number as all its figures, and how many of them stand after the
/// point. One with a nought before it is a code.
fn decimal(s: &str) -> Option<(i128, usize)> {
    let s = s.trim();
    let bare = s.strip_prefix(['-', '+']).unwrap_or(s);
    let (whole, part) = bare.split_once('.').unwrap_or((bare, ""));
    let figures = format!("{whole}{part}");
    if figures.is_empty() || figures.len() > 36 || !figures.bytes().all(|b| b.is_ascii_digit()) || (whole.len() > 1 && whole.starts_with('0')) {
        return None;
    }
    let v: i128 = figures.parse().ok()?;
    Some((if s.starts_with('-') { -v } else { v }, part.len()))
}

/// The same written out again.
fn plain(v: i128, places: usize) -> String {
    let figures = format!("{:0wide$}", v.unsigned_abs(), wide = places + 1);
    let (whole, part) = figures.split_at(figures.len() - places);
    format!("{}{whole}{}{part}", if v < 0 { "-" } else { "" }, if places > 0 { "." } else { "" })
}

/// `2026-12-20` as days from a fixed one.
pub(super) fn iso_day(s: &str) -> Option<i64> {
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (s.get(..4)?.parse().ok()?, s.get(5..7)?.parse().ok()?, s.get(8..)?.parse().ok()?);
    let days = days_of(y, m, d);
    (day_iso(days) == s).then_some(days)
}

pub(super) fn days_of(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy
}

fn day_iso(days: i64) -> String {
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{m:02}-{:02}", yoe + era * 400 + i64::from(m <= 2), doy - (153 * mp + 2) / 5 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(seed: &[&str], n: usize, back: bool) -> Vec<String> {
        series(&seed.iter().map(|s| Cow::Borrowed(*s)).collect::<Vec<_>>(), n, back)
    }

    #[test]
    fn a_fill_goes_on() {
        assert_eq!(go(&["5"], 2, false), ["5", "5"]);
        assert_eq!(go(&["1", "3"], 3, false), ["5", "7", "9"]);
        assert_eq!(go(&["1", "3"], 2, true), ["-1", "-3"]);
        assert_eq!(go(&["0.1", "0.25"], 1, false), ["0.40"]);
        assert_eq!(go(&["0.3", "0.2"], 4, false), ["0.1", "0.0", "-0.1", "-0.2"]);
        assert_eq!(go(&["12345678901234567891", "12345678901234567892"], 2, false), ["12345678901234567893", "12345678901234567894"]);
        assert_eq!(go(&["N12345678901234567899"], 1, false), ["N12345678901234567900"]);
        assert_eq!(go(&["2026-12-30"], 3, false), ["2026-12-31", "2027-01-01", "2027-01-02"]);
        assert_eq!(go(&["2024-02-28"], 2, false), ["2024-02-29", "2024-03-01"]);
        assert_eq!(go(&["Sat"], 2, false), ["Sun", "Mon"]);
        assert_eq!(go(&["Q1", "Q2"], 2, false), ["Q3", "Q4"]);
        assert_eq!(go(&["x08", "x09"], 1, false), ["x10"]);
        assert_eq!(go(&["a", "b"], 3, false), ["a", "b", "a"]);
        assert_eq!(go(&["a", "b"], 1, true), ["b"]);
        assert_eq!(go(&["007"], 1, false), ["007"]);
        assert_eq!(go(&["京都1"], 1, false), ["京都2"]);
    }

    #[test]
    fn cells_are_changed() {
        assert_eq!(Transform::Words.of("the o'brien-SMITH café"), "The O'brien-Smith Café");
        assert_eq!(Transform::Sentences.of("HELLO there. how ARE you?"), "Hello there. How are you?");
        assert_eq!(Transform::Plain.of("Café Đà Nẵng"), "Cafe Đa Nang");
        assert_eq!(Transform::Tidy.of("  a \n b  c "), "a b c");
        assert_eq!(Transform::UrlEncode.of("a b/京"), "a%20b%2F%E4%BA%AC");
        assert_eq!(Transform::UrlDecode.of("a%20b%2F%E4%BA%AC"), "a b/京");
        assert_eq!(Transform::UrlDecode.of("100%"), "100%");
        assert_eq!(Transform::HtmlUnescape.of("&lt;b&gt; &amp;amp; &#x4EAC; &nope;"), "<b> &amp; 京 &nope;");
        assert_eq!(Transform::JsonMinify.of("{ \"a\": [1, 2] }"), "{\"a\":[1,2]}");
        assert_eq!(Transform::JsonMinify.of("not"), "not");
    }
}
