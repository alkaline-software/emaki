//! Dates and figures in the languages a format names (`[$-804]dddd`, `[DBNum2]`, `ggge`), and the dates of the region the machine is set to. Every table and rule here was read off Excel 16.118 itself. (Studio addition.)

use std::sync::RwLock;

/// How the region writes a date and a time of day, as format codes. Excel shows its own dates (`m/d/yyyy`, and the "long" one) as the machine's region does, whatever the file says.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    /// `yyyy/m/d`.
    pub short: String,
    /// `yyyy"年"m"月"d"日" dddd`.
    pub long: String,
    /// The language of its names, as Windows numbers them: 0x804.
    pub lang: u16,
    /// Whether an hour of one digit has a nought before it.
    pub two_digit_hour: bool,
}

static REGION: RwLock<Option<Region>> = RwLock::new(None);

/// Sets the region, before any format is read.
pub fn set_region(region: Region) {
    *REGION.write().unwrap_or_else(|e| e.into_inner()) = Some(region);
}

/// The code a code stands for on this machine, and the language it brings: its own dates in the region's way.
pub(crate) fn of_region(code: &str) -> Option<(String, u16)> {
    let region = REGION.read().unwrap_or_else(|e| e.into_inner());
    let lower = code.trim().to_ascii_lowercase();
    if lower.starts_with("[$-f800]") || lower.starts_with("[$-x-sysdate]") {
        return Some(region.as_ref().map_or(("dddd, mmmm d, yyyy".into(), 0), |r| (r.long.clone(), r.lang)));
    }
    if lower.starts_with("[$-f400]") || lower.starts_with("[$-x-systime]") {
        return Some((if region.as_ref().is_some_and(|r| r.two_digit_hour) { "hh:mm:ss" } else { "h:mm:ss AM/PM" }.into(), 0));
    }
    let region = region.as_ref()?;
    let time = if region.two_digit_hour { "hh:mm" } else { "h:mm" };
    let code = match lower.as_str() {
        "m/d/yyyy" => region.short.clone(),
        "m/d/yyyy h:mm" | "m/d/yy h:mm" => format!("{} {time}", region.short),
        "h:mm" => time.into(),
        "h:mm:ss" => format!("{time}:ss"),
        _ => return None,
    };
    Some((code, 0))
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tongue {
    English,
    Hans,
    Hant,
    Japanese,
    Korean,
    French,
    German,
    Spanish,
}

pub(crate) fn tongue(lang: u16) -> Tongue {
    match (lang & 0x3ff, lang) {
        (0x04, 0x404 | 0xc04 | 0x1404 | 0x7c04) => Tongue::Hant,
        (0x04, _) => Tongue::Hans,
        (0x11, _) => Tongue::Japanese,
        (0x12, _) => Tongue::Korean,
        (0x0c, _) => Tongue::French,
        (0x07, _) => Tongue::German,
        (0x0a, _) => Tongue::Spanish,
        _ => Tongue::English,
    }
}

fn nth(words: &str, i: usize) -> String {
    words.split(' ').nth(i).unwrap_or("").to_string()
}

/// A weekday (0 is Sunday), short or whole. None in English, whose names the renderer has.
pub(crate) fn weekday(t: Tongue, day: usize, whole: bool) -> Option<String> {
    let han = |before: &str| format!("{before}{}", nth("日 一 二 三 四 五 六", day));
    Some(match (t, whole) {
        (Tongue::English, _) => return None,
        (Tongue::Hans | Tongue::Hant, true) => han("星期"),
        (Tongue::Hans, false) => han("周"),
        (Tongue::Hant, false) => han("週"),
        (Tongue::Japanese, _) => nth("日 月 火 水 木 金 土", day) + if whole { "曜日" } else { "" },
        (Tongue::Korean, _) => nth("일 월 화 수 목 금 토", day) + if whole { "요일" } else { "" },
        (Tongue::French, true) => nth("dimanche lundi mardi mercredi jeudi vendredi samedi", day),
        (Tongue::French, false) => nth("dim. lun. mar. mer. jeu. ven. sam.", day),
        (Tongue::German, true) => nth("Sonntag Montag Dienstag Mittwoch Donnerstag Freitag Samstag", day),
        (Tongue::German, false) => nth("So Mo Di Mi Do Fr Sa", day),
        (Tongue::Spanish, true) => nth("domingo lunes martes miércoles jueves viernes sábado", day),
        (Tongue::Spanish, false) => nth("do. lu. ma. mi. ju. vi. sá.", day),
    })
}

/// A month (1 to 12) as `mmm` (3), `mmmm` (4) or its first letter (5).
pub(crate) fn month(t: Tongue, month: usize, n: u8) -> Option<String> {
    let i = month.checked_sub(1)?;
    let whole = match t {
        Tongue::English => return None,
        Tongue::Hans if n != 3 => nth("一月 二月 三月 四月 五月 六月 七月 八月 九月 十月 十一月 十二月", i),
        Tongue::Hans | Tongue::Hant | Tongue::Japanese => format!("{month}月"),
        Tongue::Korean => format!("{month}월"),
        Tongue::French if n == 3 => nth("janv. févr. mars avr. mai juin juil. août sept. oct. nov. déc.", i),
        Tongue::French => nth("janvier février mars avril mai juin juillet août septembre octobre novembre décembre", i),
        Tongue::German if n == 3 => nth("Jan Feb Mär Apr Mai Jun Jul Aug Sep Okt Nov Dez", i),
        Tongue::German => nth("Januar Februar März April Mai Juni Juli August September Oktober November Dezember", i),
        Tongue::Spanish if n == 3 => nth("ene. feb. mar. abr. may. jun. jul. ago. sep. oct. nov. dic.", i),
        Tongue::Spanish => nth("enero febrero marzo abril mayo junio julio agosto septiembre octubre noviembre diciembre", i),
    };
    Some(if n == 5 { whole.chars().take(1).collect() } else { whole })
}

pub(crate) fn half_of_day(t: Tongue, after_noon: bool) -> &'static str {
    match (t, after_noon) {
        (Tongue::Hans | Tongue::Hant, false) => "上午",
        (Tongue::Hans | Tongue::Hant, true) => "下午",
        (Tongue::Japanese, false) => "午前",
        (Tongue::Japanese, true) => "午後",
        (Tongue::Korean, false) => "오전",
        (Tongue::Korean, true) => "오후",
        (_, false) => "AM",
        (_, true) => "PM",
    }
}

/// The Japanese era a day is in: its letter, its name, and the year of it.
pub(crate) fn era(year: i64, month: i64, day: i64) -> (&'static str, &'static str, i64) {
    const ERAS: [((i64, i64, i64), &str, &str); 5] = [((2019, 5, 1), "R", "令和"), ((1989, 1, 8), "H", "平成"), ((1926, 12, 25), "S", "昭和"), ((1912, 7, 30), "T", "大正"), ((1868, 1, 1), "M", "明治")];
    let (from, letter, name) = ERAS.into_iter().find(|(from, ..)| (year, month, day) >= *from).unwrap_or(ERAS[4]);
    (letter, name, year - from.0 + 1)
}

/// The figures a `[DBNum1]`, `[DBNum2]` or `[DBNum3]` writes with.
#[derive(Clone, Copy)]
pub(crate) struct Figures {
    digits: [char; 10],
    /// Ten, a hundred, a thousand.
    units: [char; 3],
    /// Ten thousand, a hundred million, and that ten thousand times.
    groups: [&'static str; 3],
    /// A one is not said before ten, a hundred and a thousand, and a nought in the middle never is.
    japanese: bool,
    ones_said: bool,
}

pub(crate) fn figures(db: u8, t: Tongue) -> Option<Figures> {
    let of = |digits: &str, units: &str, groups, japanese, ones_said| {
        let (mut d, mut u) = (['0'; 10], ['0'; 3]);
        digits.chars().zip(d.iter_mut()).for_each(|(c, at)| *at = c);
        units.chars().zip(u.iter_mut()).for_each(|(c, at)| *at = c);
        Some(Figures { digits: d, units: u, groups, japanese, ones_said })
    };
    let wide = "０１２３４５６７８９";
    match (db, t) {
        (0, _) | (_, Tongue::Korean) => None,
        (1, Tongue::Japanese) => of("〇一二三四五六七八九", "十百千", ["万", "億", "兆"], true, false),
        (2, Tongue::Japanese) => of("〇壱弐参四伍六七八九", "拾百阡", ["萬", "億", "兆"], true, true),
        (3, Tongue::Japanese) => of(wide, "十百千", ["万", "億", "兆"], true, false),
        (1, Tongue::Hant) => of("○一二三四五六七八九", "十百千", ["萬", "億", "兆"], false, true),
        (2, Tongue::Hant) => of("零壹貳參肆伍陸柒捌玖", "拾佰仟", ["萬", "億", "兆"], false, true),
        (1, _) => of("○一二三四五六七八九", "十百千", ["万", "亿", "兆"], false, true),
        (2, _) => of("零壹贰叁肆伍陆柒捌玖", "拾佰仟", ["万", "亿", "兆"], false, true),
        (3, _) => of(wide, "十百千", ["万", "亿", "兆"], false, true),
        _ => None,
    }
}

impl Figures {
    /// Each figure for a figure: 105 is 一○五.
    pub(crate) fn plain(&self, text: &str) -> String {
        text.chars().map(|c| c.to_digit(10).map_or(c, |d| self.digits[d as usize])).collect()
    }

    /// As it is said: 105 is 一百○五. A whole number's figures.
    fn whole(&self, text: &str) -> String {
        let digits: Vec<usize> = text.chars().filter_map(|c| c.to_digit(10)).map(|d| d as usize).collect();
        if digits.len() > 16 {
            return self.plain(text);
        }
        if digits.iter().all(|d| *d == 0) {
            return self.digits[0].to_string();
        }
        let (mut out, mut gap) = (String::new(), false);
        for (i, d) in digits.iter().copied().enumerate() {
            let place = digits.len() - 1 - i;
            if d == 0 {
                gap = !out.is_empty();
            } else {
                if gap && !self.japanese {
                    out.push(self.digits[0]);
                }
                gap = false;
                if d != 1 || place % 4 == 0 || self.ones_said {
                    out.push(self.digits[d]);
                }
                if let Some(unit) = (place % 4).checked_sub(1) {
                    out.push(self.units[unit]);
                }
            }
            if place % 4 == 0 && place > 0 && digits[(i + 1).saturating_sub(4)..=i].iter().any(|d| *d > 0) {
                out.push_str(self.groups[place / 4 - 1]);
                // Ten thousand and five hundred has its nought, a hundred and one ten thousands has none.
                gap = false;
            }
        }
        out
    }

    /// A number as it is said, with the figures after its point one by one.
    pub(crate) fn said(&self, text: &str) -> String {
        if text.contains(['E', 'e']) {
            return self.plain(text);
        }
        match text.split_once('.') {
            Some((whole, rest)) => format!("{}.{}", self.whole(whole), self.plain(rest)),
            None => self.whole(text),
        }
    }

    /// A month, a day or an hour: 十八, and where two figures are asked for ○九.
    pub(crate) fn in_date(&self, text: &str) -> String {
        match text.as_bytes() {
            [b'0', _] | [_] => self.plain(text),
            _ => {
                let said = self.whole(text);
                let ten = format!("{}{}", self.digits[1], self.units[0]);
                if said.starts_with(&ten) { said.chars().skip(1).collect() } else { said }
            }
        }
    }
}

/// A code as Excel will read it: letters that stand for nothing are put in quotes. Excel says a workbook with `0 kg` in its styles is damaged, and shows nothing of it.
pub fn tidy(code: &str) -> String {
    let sections: Vec<String> = crate::parse::split_sections(code).iter().map(|s| tidy_section(s)).collect();
    sections.join(";")
}

fn tidy_section(code: &str) -> String {
    let cs: Vec<char> = code.chars().collect();
    // What is outside quotes, tags and the letters that take the next with them.
    let mut free = vec![true; cs.len()];
    let mut i = 0;
    while i < cs.len() {
        let end = match cs[i] {
            '"' => cs[i + 1..].iter().position(|c| *c == '"').map_or(cs.len(), |p| i + p + 2),
            '[' => cs[i + 1..].iter().position(|c| *c == ']').map_or(i + 1, |p| i + p + 2),
            '\\' | '_' | '*' => (i + 2).min(cs.len()),
            _ => {
                i += 1;
                continue;
            }
        };
        free[i..end].fill(false);
        i = end;
    }
    let at = |i: usize, word: &str| cs[i..].iter().zip(word.chars()).filter(|(a, b)| a.eq_ignore_ascii_case(b)).count() == word.len() && word.len() <= cs.len() - i;
    for i in 0..cs.len() {
        if free[i] && at(i, "general") {
            free[i..i + 7].fill(false);
        }
    }
    // A date has no figure of a number in it, but for the parts of a second.
    let figure = cs.iter().enumerate().any(|(i, c)| free[i] && matches!(c, '0' | '#' | '?') && !cs[..i].iter().rev().find(|c| **c != '0').is_some_and(|c| *c == '.' && cs[..i].iter().any(|c| matches!(c, 's' | 'S'))));
    let date = !figure && cs.iter().enumerate().any(|(i, c)| free[i] && matches!(c.to_ascii_lowercase(), 'y' | 'm' | 'd' | 'h' | 's' | 'e') || free[i] && at(i, "aaa") || cs[i] == '[' && matches!(cs.get(i + 1).map(char::to_ascii_lowercase), Some('h' | 'm' | 's')));
    let (mut out, mut held) = (String::new(), String::new());
    let mut i = 0;
    while i < cs.len() {
        let known = if !free[i] || !cs[i].is_ascii_alphabetic() {
            1
        } else if at(i, "am/pm") {
            5
        } else if at(i, "a/p") {
            3
        } else if !date && matches!(cs[i], 'e' | 'E') && matches!(cs.get(i + 1), Some('+' | '-')) {
            1
        } else if date && at(i, "aaa") {
            if at(i, "aaaa") { 4 } else { 3 }
        } else if date && matches!(cs[i].to_ascii_lowercase(), 'y' | 'm' | 'd' | 'h' | 's' | 'e' | 'g') {
            1
        } else {
            held.push(cs[i]);
            i += 1;
            continue;
        };
        if !held.is_empty() {
            out.push_str(&format!("\"{}\"", std::mem::take(&mut held)));
        }
        out.extend(&cs[i..i + known]);
        i += known;
    }
    if !held.is_empty() {
        out.push_str(&format!("\"{held}\""));
    }
    out
}
