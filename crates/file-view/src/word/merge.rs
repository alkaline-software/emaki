//! What a mail merge makes: whom it goes to, which of them and in what order, and each field of the
//! letter as one of them has it. The fields are Word's own, one inside another too, so a letter begun
//! in Word is merged here and the other way round. Nothing here knows the window (`mail.rs`).

use std::collections::BTreeSet;
use std::path::Path as FilePath;

use wordcraft_doc::section::{SectionProps, SectionStart};
use wordcraft_doc::{para::OBJ, para_block, Block, Blocks, Document, InlineObject, Paragraph, Part, PartKind, StoryRef};

/// How a recipient's own words are told from what is asked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Is {
    Same,
    Other,
    Less,
    More,
    AtMost,
    AtLeast,
    Blank,
    Filled,
    Holds,
    Lacks,
}

impl Is {
    pub(super) const ALL: [(Is, &'static str); 10] = [(Is::Same, "="), (Is::Other, "<>"), (Is::Less, "<"), (Is::More, ">"), (Is::AtMost, "<="), (Is::AtLeast, ">="), (Is::Blank, "blank"), (Is::Filled, "filled"), (Is::Holds, "holds"), (Is::Lacks, "lacks")];

    pub(super) fn sign(self) -> &'static str {
        Self::ALL.iter().find(|(is, _)| *is == self).map_or("=", |a| a.1)
    }

    pub(super) fn of(sign: &str) -> Option<Is> {
        Self::ALL.iter().find(|(_, s)| *s == sign).map(|a| a.0)
    }

    fn holds(self, value: &str, to: &str) -> bool {
        use std::cmp::Ordering::*;
        let (value, to) = (value.trim(), to.trim());
        // Numbers are told as numbers: 7 is 7.0, and 9 is less than 10.
        let order = match (value.replace(',', "").parse::<f64>(), to.replace(',', "").parse::<f64>()) {
            (Ok(a), Ok(b)) => a.partial_cmp(&b).unwrap_or(Equal),
            _ => value.to_lowercase().cmp(&to.to_lowercase()),
        };
        match self {
            // Word takes `*` and `?` in what is compared.
            Is::Same | Is::Other if to.contains(['*', '?']) => like(&value.to_lowercase(), &to.to_lowercase()) == (self == Is::Same),
            Is::Same => order == Equal,
            Is::Other => order != Equal,
            Is::Less => order == Less,
            Is::More => order == Greater,
            Is::AtMost => order != Greater,
            Is::AtLeast => order != Less,
            Is::Blank => value.is_empty(),
            Is::Filled => !value.is_empty(),
            Is::Holds => value.to_lowercase().contains(&to.to_lowercase()),
            Is::Lacks => !value.to_lowercase().contains(&to.to_lowercase()),
        }
    }
}

fn like(text: &str, by: &str) -> bool {
    match by.chars().next() {
        None => text.is_empty(),
        Some('*') => (0..=text.len()).filter(|i| text.is_char_boundary(*i)).any(|i| like(&text[i..], &by[1..])),
        Some(c) => text.chars().next().is_some_and(|t| (c == '?' || c == t) && like(&text[t.len_utf8()..], &by[c.len_utf8()..])),
    }
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Rule {
    pub(super) field: String,
    pub(super) is: Is,
    pub(super) to: String,
}

/// Whom it goes to: every one of the list, those let out by hand, and how the rest are asked for.
#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct People {
    pub(super) path: String,
    pub(super) sheet: String,
    pub(super) fields: Vec<String>,
    pub(super) all: Vec<Vec<String>>,
    pub(super) out: BTreeSet<usize>,
    pub(super) rules: Vec<Rule>,
    /// By which fields they are in order, and whether from the last.
    pub(super) order: Vec<(String, bool)>,
    /// Somebody's words were shown in the fields: a step of undo may have them.
    pub(super) shown: bool,
}

/// One name for a field however it is written: Word puts a line where a column's name has a space or a
/// mark, and an M before a number.
fn plain(name: &str) -> String {
    let name = name.trim().trim_matches('"').chars().map(|c| if c.is_alphanumeric() { c.to_lowercase().next().unwrap_or(c) } else { ' ' }).collect::<String>().split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    name.strip_prefix("m ").filter(|n| n.starts_with(|c: char| c.is_ascii_digit())).map(String::from).unwrap_or(name)
}

impl People {
    pub(super) fn field(&self, name: &str) -> Option<usize> {
        let name = plain(name);
        self.fields.iter().position(|f| plain(f) == name)
    }

    fn passes(&self, row: &[String]) -> bool {
        self.rules.iter().all(|r| r.is.holds(self.field(&r.field).and_then(|i| row.get(i)).map_or("", String::as_str), &r.to))
    }

    /// Which of them it goes to, in the order it does.
    pub(super) fn chosen(&self) -> Vec<usize> {
        let mut rows: Vec<usize> = (0..self.all.len()).filter(|i| !self.out.contains(i) && self.passes(&self.all[*i])).collect();
        let by: Vec<(usize, bool)> = self.order.iter().filter_map(|(f, back)| self.field(f).map(|i| (i, *back))).collect();
        let key = |row: usize, field: usize| self.all[row].get(field).map_or("", String::as_str);
        rows.sort_by(|a, b| {
            by.iter().map(|(f, back)| {
                let (x, y) = (key(*a, *f), key(*b, *f));
                let order = match (x.parse::<f64>(), y.parse::<f64>()) { (Ok(x), Ok(y)) => x.total_cmp(&y), _ => x.to_lowercase().cmp(&y.to_lowercase()) };
                if *back { order.reverse() } else { order }
            }).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal)
        });
        rows
    }

    pub(super) fn rows(&self) -> Vec<Vec<String>> {
        self.chosen().into_iter().map(|i| self.all[i].clone()).collect()
    }

    /// How they are asked for, as Word writes it in the file.
    pub(super) fn query(&self) -> String {
        let table = if self.sheet.is_empty() { self.path.clone() } else { format!("{}$", self.sheet) };
        let text = |s: &str| s.replace('\'', "''");
        let mut out = format!("SELECT * FROM `{table}`");
        let rules: Vec<String> = self.rules.iter().map(|r| {
            let field = format!("`{}`", r.field);
            match r.is {
                Is::Blank => format!("({field} IS NULL OR {field} = '')"),
                Is::Filled => format!("({field} IS NOT NULL AND {field} <> '')"),
                Is::Holds => format!("({field} LIKE '%{}%')", text(&r.to)),
                Is::Lacks => format!("({field} NOT LIKE '%{}%')", text(&r.to)),
                is => format!("({field} {} '{}')", is.sign(), text(&r.to)),
            }
        }).collect();
        if !rules.is_empty() {
            out.push_str(&format!(" WHERE ({})", rules.join(" AND ")));
        }
        if !self.order.is_empty() {
            out.push_str(&format!(" ORDER BY {}", self.order.iter().map(|(f, back)| format!("`{f}` {}", if *back { "DESC" } else { "ASC" })).collect::<Vec<_>>().join(", ")));
        }
        out
    }

    /// The table, the filter and the order of a question asked so; what is not understood of it is
    /// no filter.
    pub(super) fn asked(&mut self, query: &str) {
        let name = |s: &str| s.split('`').nth(1).map(str::to_string);
        let up = query.to_uppercase();
        let (from, filter, order) = (up.find(" FROM "), up.find(" WHERE "), up.find(" ORDER BY "));
        if let Some(at) = from {
            let table = name(&query[at..filter.or(order).unwrap_or(query.len())]).unwrap_or_default();
            if let Some(sheet) = table.strip_suffix('$') {
                self.sheet = sheet.into();
            }
        }
        if let Some(at) = order {
            self.order = query[at + 10..].split(", ").filter_map(|o| Some((name(o)?, o.to_uppercase().trim_end().ends_with("DESC")))).collect();
        }
        if let Some(at) = filter {
            let text = &query[at + 7..order.unwrap_or(query.len()).max(at + 7)];
            let mut rules = Vec::new();
            for part in text.split(") AND (") {
                let Some(field) = name(part) else { return };
                let to = part.split('\'').skip(1).collect::<Vec<_>>().join("'");
                let to = to.rsplit_once('\'').map_or("", |t| t.0).replace("''", "'");
                let after = part.split('`').nth(2).unwrap_or("").trim_start().to_uppercase();
                let is = if after.starts_with("IS NULL") { Is::Blank } else if after.starts_with("IS NOT NULL") { Is::Filled } else if after.starts_with("NOT LIKE") { Is::Lacks } else if after.starts_with("LIKE") { Is::Holds } else {
                    match Is::ALL.iter().take(6).filter(|(_, s)| after.starts_with(s)).max_by_key(|(_, s)| s.len()) { Some((is, _)) => *is, None => return }
                };
                let to = if matches!(is, Is::Holds | Is::Lacks) { to.trim_matches('%').to_string() } else if matches!(is, Is::Blank | Is::Filled) { String::new() } else { to };
                rules.push(Rule { field, is, to });
            }
            self.rules = rules;
        }
    }

    /// Put in a session, where the engine's own commands find them.
    pub(super) fn hand(&self, s: &mut wordcraft_engine::Session) {
        (s.merge.headers, s.merge.rows) = (self.fields.clone(), self.rows());
        s.merge.record = s.merge.record.min(s.merge.rows.len().saturating_sub(1));
    }
}

/// A list read from a file: a workbook's sheet, a table of a document, or text parted by commas or
/// tabs. The names of the sheets where there are several and none is said.
pub(super) fn read(path: &FilePath, sheet: Option<&str>) -> Result<Result<People, Vec<String>>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut people = People { path: path.to_string_lossy().into(), ..Default::default() };
    let mut rows: Vec<Vec<String>> = match ext.as_str() {
        "csv" | "tsv" | "txt" | "tab" => wordcraft_engine::cmd::mailings::parse_csv(&wordcraft_engine::io::decode_text(&bytes)),
        "xlsx" | "xlsm" | "ods" | "xls" => {
            let mut s = wordcraft_engine::Session::new(Document::new());
            let with = match sheet { Some(name) => serde_json::json!({"path": path, "sheet": name, "headers": false}), None => serde_json::json!({"path": path, "headers": false}) };
            let said = s.run("mailings.recipients", &with).map_err(|e| e.to_string())?;
            if said["chooseSheet"] == true {
                return Ok(Err(said["sheets"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()));
            }
            people.sheet = sheet.map(String::from).or_else(|| said["sheet"].as_str().map(String::from)).unwrap_or_default();
            std::mem::take(&mut s.merge.rows)
        }
        _ => {
            let doc = wordcraft_engine::io::open_bytes(&path.to_string_lossy(), &bytes)?;
            let table = doc.body.iter().find_map(|b| b.as_table()).ok_or("no table")?;
            let said = |c: &wordcraft_doc::Cell| c.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect::<Vec<_>>().join("\n").trim().to_string();
            table.rows.iter().map(|r| r.cells.iter().map(said).collect()).collect()
        }
    };
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    if rows.is_empty() {
        return Err("empty".into());
    }
    people.fields = wordcraft_formats_names(&rows.remove(0));
    let wide = people.fields.len();
    rows.iter_mut().for_each(|r| r.resize(wide, String::new()));
    people.all = rows;
    Ok(Ok(people))
}

/// A column with no name is called by its place, and one named twice is told from the first.
fn wordcraft_formats_names(row: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, name) in row.iter().enumerate() {
        let name = name.trim();
        let mut own = if name.is_empty() { format!("Column {}", i + 1) } else { name.to_string() };
        let first = own.clone();
        let mut n = 2;
        while out.contains(&own) {
            own = format!("{first} {n}");
            n += 1;
        }
        out.push(own);
    }
    out
}

/// The list written back to a file of text or a document of its own; a workbook is not written.
pub(super) fn write(people: &People) -> Result<(), String> {
    let path = FilePath::new(&people.path);
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let all = std::iter::once(&people.fields).chain(&people.all);
    let bytes = match ext.as_str() {
        "csv" | "tsv" | "txt" | "tab" => {
            let mark = if ext == "csv" { ',' } else { '\t' };
            let cell = |c: &String| if c.contains([mark, '"', '\n']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.clone() };
            // Word takes an end after the last line for one more recipient.
            all.map(|r| r.iter().map(cell).collect::<Vec<_>>().join(&mark.to_string())).collect::<Vec<_>>().join("\n").into_bytes()
        }
        "docx" => {
            // What else is in the document stays: its first table is what is written anew.
            let mut doc = std::fs::read(path).ok().and_then(|b| wordcraft_docx::read(&b).ok()).unwrap_or_default();
            let rows: Vec<&Vec<String>> = all.collect();
            let mut t = wordcraft_doc::Table::new(rows.len(), people.fields.len().max(1), doc.last_section.text_width());
            t.props.style = Some("TableGrid".into());
            for (row, own) in t.rows.iter_mut().zip(&rows) {
                for (cell, text) in row.cells.iter_mut().zip(own.iter()) {
                    cell.blocks = text.split('\n').map(|line| para_block(Paragraph::with_text(line, Default::default()))).collect();
                }
            }
            let t = std::sync::Arc::new(Block::Table(t));
            match doc.body.iter().position(|b| b.as_table().is_some()) {
                Some(at) => doc.body[at] = t,
                None => doc.body.insert(0, t),
            }
            wordcraft_docx::write(&doc).map_err(|e| e.to_string())?
        }
        _ => return Err("not written".into()),
    };
    file_core::paths::write_atomic(path, &bytes).map_err(|e| e.to_string())
}

pub(super) fn writes(path: &str) -> bool {
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    matches!(ext.as_str(), "csv" | "tsv" | "txt" | "tab" | "docx")
}

// -- the fields

/// What a letter is merged with: one recipient, and which that is of those it goes to.
pub(super) struct Now<'a> {
    pub(super) fields: &'a [String],
    pub(super) row: Option<&'a [String]>,
    /// From 1, of the list, and of the letters made.
    pub(super) record: usize,
    pub(super) letter: usize,
}

#[derive(Debug, PartialEq)]
pub(super) enum Act {
    Text(String),
    /// What comes after is of the next recipient.
    Next,
    /// No letter is made of this one.
    Skip,
}

/// A field's code cut into its words: in quotes, in braces (a field in it), a switch, or bare.
#[derive(Clone, PartialEq, Debug)]
enum Word {
    Bare(String),
    Quoted(String),
    Field(String),
}

fn words(code: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut all = code.chars().peekable();
    while let Some(c) = all.next() {
        match c {
            c if c.is_whitespace() => {}
            '"' | '“' | '”' => {
                let (mut text, mut deep) = (String::new(), 0);
                while let Some(c) = all.next() {
                    match c {
                        '{' => deep += 1,
                        '}' => deep -= 1,
                        '"' | '“' | '”' if deep == 0 => break,
                        // A quote or a stroke after a stroke is itself.
                        '\\' if matches!(all.peek(), Some('"' | '\\')) => {
                            text.push(all.next().unwrap_or('"'));
                            continue;
                        }
                        _ => {}
                    }
                    text.push(c);
                }
                out.push(Word::Quoted(text));
            }
            '{' => {
                let (mut text, mut deep) = (String::new(), 1);
                for c in all.by_ref() {
                    match c {
                        '{' => deep += 1,
                        '}' => deep -= 1,
                        _ => {}
                    }
                    if deep == 0 {
                        break;
                    }
                    text.push(c);
                }
                out.push(Word::Field(text.trim().into()));
            }
            c => {
                let mut text = String::from(c);
                while let Some(n) = all.peek().filter(|n| !n.is_whitespace() && !matches!(n, '"' | '{')) {
                    // A sign for comparing stands by itself.
                    if "=<>".contains(c) != "=<>".contains(*n) {
                        break;
                    }
                    text.push(*n);
                    all.next();
                }
                out.push(Word::Bare(text));
            }
        }
    }
    out
}

/// Text with the fields in it done.
fn filled(text: &str, now: &Now, deep: usize) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(from) = rest.find('{').filter(|_| deep < 12) {
        out.push_str(&rest[..from]);
        let mut level = 0;
        let end = rest[from..].char_indices().find_map(|(i, c)| {
            match c { '{' => level += 1, '}' => level -= 1, _ => {} }
            (level == 0).then_some(from + i)
        });
        let Some(end) = end else { break };
        if let Some(Act::Text(t)) = act(rest[from + 1..end].trim(), now, deep + 1) {
            out.push_str(&t);
        }
        rest = &rest[end + 1..];
    }
    out + rest
}

fn worth(word: &Word, now: &Now, deep: usize) -> String {
    match word {
        Word::Bare(t) => t.clone(),
        Word::Quoted(t) => filled(t, now, deep),
        Word::Field(code) => match act(code, now, deep + 1) { Some(Act::Text(t)) => t, _ => String::new() },
    }
}

fn value(name: &str, now: &Now) -> String {
    let name = plain(name);
    let at = now.fields.iter().position(|f| plain(f) == name);
    at.and_then(|i| now.row?.get(i)).cloned().unwrap_or_default()
}

/// Which columns the parts of an address are in, by the names they go by.
const PARTS: [(&str, &[&str]); 14] = [
    ("TITLE0", &["title", "courtesy title", "salutation", "称谓", "敬称"]),
    ("FIRST0", &["first name", "first", "given name", "firstname", "forename", "名", "名字", "名前", "vorname", "prénom", "nombre", "이름"]),
    ("NICK0", &["nickname", "nick name"]),
    ("MIDDLE0", &["middle name", "middle"]),
    ("LAST0", &["last name", "last", "surname", "family name", "lastname", "姓", "姓氏", "苗字", "nachname", "nom", "apellidos", "apellido", "성"]),
    ("SUFFIX0", &["suffix"]),
    ("NAME", &["name", "full name", "姓名", "氏名", "nom complet", "nombre completo"]),
    ("COMPANY", &["company", "company name", "organization", "organisation", "公司", "公司名称", "单位", "会社名", "firma", "société", "empresa", "회사"]),
    ("STREET1", &["address line 1", "address 1", "address1", "address", "street", "street address", "地址", "地址行 1", "住所", "straße", "adresse", "dirección", "주소"]),
    ("STREET2", &["address line 2", "address 2", "address2", "地址行 2"]),
    ("CITY", &["city", "town", "市/县", "城市", "市区町村", "ort", "stadt", "ville", "ciudad", "구/군/시"]),
    ("STATE", &["state", "province", "region", "省/市/自治区", "省", "都道府県", "bundesland", "estado", "시/도"]),
    ("POSTAL", &["zip code", "zip", "postal code", "postcode", "zipcode", "邮政编码", "邮编", "郵便番号", "plz", "code postal", "código postal", "우편 번호"]),
    ("COUNTRY", &["country or region", "country", "国家/地区", "国家", "国", "land", "pays", "país", "국가/지역"]),
];

/// The column a part of an address is in.
fn column<'a>(key: &str, fields: &'a [String]) -> Option<&'a str> {
    let names = PARTS.iter().find(|(k, _)| *k == key)?.1;
    names.iter().find_map(|n| fields.iter().find(|f| plain(f) == plain(n))).map(String::as_str)
}

/// A field with a column's words, its name as Word writes it: it finds no column by one with a space.
pub(super) fn code(name: &str) -> String {
    let name: String = name.trim().chars().take(40).map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    format!("MERGEFIELD {}{name}", if name.starts_with(|c: char| c.is_ascii_digit()) { "M_" } else { "" })
}

/// An address as a field for each of its parts, line by line. Word for Mac has no words for its own
/// one field of it (it says the list has no such column), so each is written out, for any Word to read.
pub(super) fn address_lines(fields: &[String]) -> Vec<Vec<String>> {
    let parted = column("FIRST0", fields).is_some() || column("LAST0", fields).is_some();
    let who: &[&str] = if parted { &["TITLE0", "FIRST0", "LAST0"] } else { &["NAME"] };
    let lines: [&[&str]; 6] = [who, &["COMPANY"], &["STREET1"], &["STREET2"], &["CITY", "STATE", "POSTAL"], &["COUNTRY"]];
    lines.iter().filter_map(|line| {
        let there: Vec<(&str, &str)> = line.iter().filter_map(|k| Some((*k, column(k, fields)?))).collect();
        let last = there.len().checked_sub(1)?;
        Some(there.iter().enumerate().map(|(i, (key, name))| match i == last {
            true => code(name),
            false => format!("{} \\f \"{}\"", code(name), if *key == "CITY" { ", " } else { " " }),
        }).collect())
    }).collect()
}

/// A greeting by name, or to no one by name where the list has none.
pub(super) fn greeting_code(fields: &[String], before: &str, after: &str, other: &str) -> Option<String> {
    let title = column("TITLE0", fields).map(|t| format!("{{ {} \\f \" \" }}", code(t))).unwrap_or_default();
    let name = column("LAST0", fields).or(column("NAME", fields)).or(column("FIRST0", fields))?;
    Some(format!("IF {{ {} }} = \"\" \"{other}\" \"{before}{title}{{ {} }}{after}\"", code(name), code(name)))
}

fn part(key: &str, now: &Now) -> String {
    let names = PARTS.iter().find(|(k, _)| *k == key).map_or(&[][..], |p| p.1);
    let found = names.iter().map(|n| value(n, now)).find(|v| !v.trim().is_empty());
    found.unwrap_or_default().trim().to_string()
}

/// Word's form for an address and a greeting: `<<before_PART_after>>`, each there where its part is.
fn formed(form: &str, now: &Now) -> String {
    let (mut out, mut rest) = (String::new(), form);
    while let Some(from) = rest.find("<<") {
        out.push_str(&rest[..from]);
        let Some(end) = rest[from..].find(">>").map(|i| from + i) else { break };
        let inside = &rest[from + 2..end];
        // The part's name stands between two lines.
        let named = PARTS.iter().map(|p| p.0).chain(["BEFORE", "AFTER"]).find_map(|k| Some((k, inside.find(&format!("_{k}_"))?)));
        if let Some((key, at)) = named {
            let (before, after) = (&inside[..at], &inside[at + key.len() + 2..]);
            match key {
                "BEFORE" | "AFTER" => out.push_str(&format!("{before}{after}")),
                key => {
                    let said = part(key, now);
                    if !said.is_empty() {
                        out.push_str(&format!("{before}{said}{after}"));
                    }
                }
            }
        }
        rest = &rest[end + 2..];
    }
    out + rest
}

const ADDRESS: &str = "<<_TITLE0_ >><<_FIRST0_>><< _LAST0_>><< _SUFFIX0_>>\n<<_COMPANY_\n>><<_STREET1_\n>><<_STREET2_\n>><<_CITY_>><<, _STATE_>><< _POSTAL_>><<\n_COUNTRY_>>";

fn address(form: Option<&str>, now: &Now) -> String {
    let mut text = formed(form.unwrap_or(ADDRESS), now);
    if part("FIRST0", now).is_empty() && part("LAST0", now).is_empty() {
        text = format!("{}\n{text}", part("NAME", now));
    }
    text.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

fn greeting(form: Option<&str>, other: Option<&str>, now: &Now) -> String {
    let (first, last, name) = (part("FIRST0", now), part("LAST0", now), part("NAME", now));
    if first.is_empty() && last.is_empty() && name.is_empty() {
        return other.unwrap_or("Dear Sir or Madam,").to_string();
    }
    let Some(form) = form else {
        let who = if name.is_empty() || !(first.is_empty() && last.is_empty()) { [part("TITLE0", now), first, last].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ") } else { name };
        return format!("Dear {who},");
    };
    if first.is_empty() && last.is_empty() {
        // The form asks for a first and a last name, and the list has one for both.
        let (before, after) = (form.find("_BEFORE_"), form.rfind("_AFTER_"));
        let cut = |at: Option<usize>, n: usize| at.map(|at| form[at + n..].split(">>").next().unwrap_or("").to_string()).unwrap_or_default();
        return format!("{}{name}{}", cut(before, 8), cut(after, 7).trim_start());
    }
    formed(form, now).trim().to_string()
}

/// What follows a switch of a field's code.
fn switch(words: &[Word], of: &str, now: &Now, deep: usize) -> Option<String> {
    let at = words.iter().position(|w| matches!(w, Word::Bare(t) if t.eq_ignore_ascii_case(of)))?;
    words.get(at + 1).map(|w| worth(w, now, deep))
}

/// A recipient's words dressed as the field's switches say.
fn dressed(mut text: String, words: &[Word], now: &Now, deep: usize) -> String {
    for (i, w) in words.iter().enumerate() {
        if !matches!(w, Word::Bare(t) if t == "\\*") {
            continue;
        }
        let Some(Word::Bare(how) | Word::Quoted(how)) = words.get(i + 1) else { continue };
        text = match how.to_lowercase().as_str() {
            "upper" => text.to_uppercase(),
            "lower" => text.to_lowercase(),
            "firstcap" => { let mut c = text.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default() }
            "caps" => text.split_inclusive(' ').map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default() }).collect(),
            _ => text,
        };
    }
    if text.is_empty() {
        return text;
    }
    format!("{}{text}{}", switch(words, "\\b", now, deep).unwrap_or_default(), switch(words, "\\f", now, deep).unwrap_or_default())
}

/// What a field of a merge comes to for a recipient; none for one that is not of a merge.
pub(super) fn act(code: &str, now: &Now, deep: usize) -> Option<Act> {
    let all = words(code);
    let Some(Word::Bare(first)) = all.first() else { return None };
    let rest = &all[1..];
    // `one sign other`, and what is after.
    let compared = || {
        let (one, sign, other) = (rest.first()?, rest.get(1)?, rest.get(2)?);
        let Word::Bare(sign) = sign else { return None };
        Some(Is::of(sign)?.holds(&worth(one, now, deep), &worth(other, now, deep)))
    };
    Some(match first.to_uppercase().as_str() {
        "MERGEFIELD" => {
            let name = rest.iter().take_while(|w| !matches!(w, Word::Bare(t) if t.starts_with('\\'))).map(|w| worth(w, now, deep)).collect::<Vec<_>>().join(" ");
            Act::Text(dressed(value(&name, now), rest, now, deep))
        }
        "ADDRESSBLOCK" => Act::Text(address(switch(rest, "\\f", now, deep).as_deref(), now)),
        "GREETINGLINE" => Act::Text(greeting(switch(rest, "\\f", now, deep).as_deref(), switch(rest, "\\e", now, deep).as_deref(), now)),
        "MERGEREC" => Act::Text(now.record.to_string()),
        "MERGESEQ" => Act::Text(now.letter.to_string()),
        "NEXT" => Act::Next,
        "NEXTIF" => if compared()? { Act::Next } else { Act::Text(String::new()) },
        "SKIPIF" => if compared()? { Act::Skip } else { Act::Text(String::new()) },
        "IF" if deep > 0 || code.contains('{') || code.to_uppercase().contains("MERGEFIELD") => {
            let holds = compared()?;
            Act::Text(rest.get(if holds { 3 } else { 4 }).map(|w| worth(w, now, deep)).unwrap_or_default())
        }
        _ => return None,
    })
}

/// What a field shows while no recipient's words are in its place; none for one not of a merge.
pub(super) fn holder(code: &str) -> Option<String> {
    let all = words(code);
    let Some(Word::Bare(first)) = all.first() else { return None };
    Some(match first.to_uppercase().as_str() {
        "MERGEFIELD" => format!("«{}»", all[1..].iter().take_while(|w| !matches!(w, Word::Bare(t) if t.starts_with('\\'))).map(|w| match w { Word::Bare(t) | Word::Quoted(t) | Word::Field(t) => t.clone() }).collect::<Vec<_>>().join(" ")),
        "ADDRESSBLOCK" => "«AddressBlock»".into(),
        "GREETINGLINE" => "«GreetingLine»".into(),
        "NEXT" => "«Next Record»".into(),
        "NEXTIF" => "«Next Record If»".into(),
        "SKIPIF" => "«Skip Record If»".into(),
        "MERGEREC" => "«Merge Record #»".into(),
        "MERGESEQ" => "«Merge Sequence #»".into(),
        "IF" if code.contains('{') => return None,
        _ => return None,
    })
}

fn is_if(code: &str) -> bool {
    code.trim_start().get(..3).is_some_and(|k| k.eq_ignore_ascii_case("IF ")) && code.to_uppercase().contains("MERGEFIELD")
}

fn heads(doc: &Document) -> Vec<u32> {
    doc.parts.iter().filter(|(_, p)| matches!(p.kind, PartKind::Header | PartKind::Footer)).map(|(id, _)| *id).collect()
}

/// Every field of the merge shown with the words of a recipient, or as what it is. Whether any is
/// another than it was.
pub(super) fn show(s: &mut wordcraft_engine::Session, people: Option<&[usize]>) -> bool {
    let (fields, rows) = (s.merge.headers.clone(), s.merge.rows.clone());
    let on = s.merge.preview && !rows.is_empty();
    let named: Vec<String> = fields.iter().map(|f| holder(&code(f)).unwrap_or_default()).collect();
    let mut stories = vec![StoryRef::Body];
    stories.extend(s.doc.parts.iter().filter(|(_, p)| !matches!(p.kind, PartKind::Comment)).map(|(id, _)| StoryRef::Part(*id)));
    let mut changed = false;
    for story in stories {
        let mut at = s.merge.record;
        for path in s.doc.para_paths(story) {
            let Some(p) = s.doc.para(story, &path) else { continue };
            let mut to = Vec::new();
            for (k, o) in p.objects.iter().enumerate() {
                let InlineObject::Field { instr, result, .. } = o else { continue };
                let now = Now { fields: &fields, row: rows.get(at).map(Vec::as_slice), record: people.and_then(|p| p.get(at)).map_or(at, |i| *i) + 1, letter: s.merge.record + 1 };
                let said = if on {
                    match act(instr, &now, 0) {
                        Some(Act::Text(t)) => t,
                        Some(Act::Next) => {
                            at += 1;
                            String::new()
                        }
                        Some(Act::Skip) => String::new(),
                        None => continue,
                    }
                } else {
                    match holder(instr) {
                        Some(t) => t,
                        // One that asks is shown as for somebody whose every word is a field's name.
                        None if is_if(instr) && !named.is_empty() => match act(instr, &Now { fields: &fields, row: Some(&named), record: 0, letter: 0 }, 0) { Some(Act::Text(t)) => t, _ => continue },
                        None => continue,
                    }
                };
                if said != *result {
                    to.push((k, said));
                }
            }
            if to.is_empty() {
                continue;
            }
            changed = true;
            if let Ok(p) = s.doc.para_mut(story, &path) {
                for (k, said) in to {
                    if let Some(InlineObject::Field { result, .. }) = p.objects.get_mut(k) {
                        *result = said;
                    }
                }
                p.touch();
            }
        }
    }
    if changed {
        s.touch();
    }
    changed
}

/// The names of the fields a letter has that the list has not.
pub(super) fn unknown(doc: &Document, people: &People) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for story in std::iter::once(StoryRef::Body).chain(heads(doc).into_iter().map(StoryRef::Part)) {
        for path in doc.para_paths(story) {
            for o in doc.para(story, &path).into_iter().flat_map(|p| &p.objects) {
                let InlineObject::Field { instr, .. } = o else { continue };
                if let Some(name) = holder(instr).filter(|_| instr.trim_start().to_uppercase().starts_with("MERGEFIELD")).map(|n| n.trim_matches(['«', '»']).to_string()) {
                    if people.field(&name).is_none() && !out.contains(&name) {
                        out.push(name);
                    }
                }
            }
        }
    }
    out
}

/// The most of a letter's paragraphs and tables there are of all of them.
const MOST: usize = 200_000;

/// The letters, one after another in one document: each on a page of its own with its own headers, or
/// for a directory each right after the last. How many there are.
pub(super) fn merged(doc: &Document, fields: &[String], rows: &[Vec<String>], records: &[usize], (from, to): (usize, usize), kind: &str) -> (Document, usize) {
    let straight = kind == "directory";
    let to = to.min(rows.len());
    let headed: Vec<u32> = heads(doc).into_iter().filter(|id| doc.parts.get(id).is_some_and(|p| has_fields(&p.blocks, 0))).collect();
    let mut out = doc.clone();
    out.settings.mail_merge = None;
    out.body.clear();
    let mut next_part = doc.parts.keys().next_back().map_or(1, |k| k + 1);
    let (mut at, mut letters) = (from, 0);
    let mut before: Option<SectionProps> = None;
    while at < to && out.body.len() < MOST {
        let start = at;
        let mut body = doc.body.clone();
        let of = Of { fields, rows, records, to, letter: letters + 1 };
        let kept = of.blocks(&mut body, &mut at, 0);
        at += 1;
        if !kept {
            continue;
        }
        letters += 1;
        if straight {
            out.body.extend(body);
            continue;
        }
        // Its headers, with its own recipient.
        let mut own = Vec::new();
        for id in &headed {
            let Some(part) = doc.parts.get(id) else { continue };
            let mut blocks = part.blocks.clone();
            of.blocks(&mut blocks, &mut start.clone(), 0);
            out.parts.insert(next_part, Part { kind: part.kind, blocks, body: part.body });
            own.push((*id, next_part));
            next_part += 1;
        }
        let mut first = true;
        for block in &mut body {
            if let Block::Para(p) = std::sync::Arc::make_mut(block) {
                if let Some(section) = p.section.as_deref_mut() {
                    dress(section, &own, first);
                    first = false;
                }
            }
        }
        let mut last = doc.last_section.clone();
        dress(&mut last, &own, first);
        if let Some(prev) = before.replace(last) {
            // Each letter is a section of its own, as Word makes them, so each begins a page and counts
            // its own from 1.
            match out.body.last_mut().map(std::sync::Arc::make_mut) {
                Some(Block::Para(p)) if p.section.is_none() => p.section = Some(Box::new(prev)),
                _ => {
                    let mut p = Paragraph::new();
                    p.section = Some(Box::new(prev));
                    out.body.push(para_block(p));
                }
            }
        }
        out.body.extend(body);
    }
    if let Some(last) = before {
        headed.iter().for_each(|id| drop(out.parts.remove(id)));
        out.last_section = last;
    } else {
        let of = Of { fields, rows, records, to, letter: 1 };
        for id in &headed {
            if let Some(part) = out.parts.get_mut(id) {
                of.blocks(&mut part.blocks, &mut from.clone(), 0);
            }
        }
    }
    out.ensure_nonempty();
    (out, letters)
}

fn dress(section: &mut SectionProps, own: &[(u32, u32)], first: bool) {
    let (h, f) = (&mut section.headers, &mut section.footers);
    for slot in [&mut h.default, &mut h.first, &mut h.even, &mut f.default, &mut f.first, &mut f.even] {
        if let Some((_, to)) = slot.and_then(|id| own.iter().find(|(was, _)| *was == id)) {
            *slot = Some(*to);
        }
    }
    if first {
        section.start = SectionStart::NextPage;
        section.page_num_start = section.page_num_start.or(Some(1));
    }
}

fn has_fields(blocks: &Blocks, deep: usize) -> bool {
    deep < 32 && blocks.iter().any(|b| match &**b {
        Block::Para(p) => p.objects.iter().any(|o| matches!(o, InlineObject::Field { instr, .. } if holder(instr).is_some() || is_if(instr))),
        Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).any(|c| has_fields(&c.blocks, deep + 1)),
    })
}

struct Of<'a> {
    fields: &'a [String],
    rows: &'a [Vec<String>],
    records: &'a [usize],
    to: usize,
    letter: usize,
}

impl Of<'_> {
    /// The fields of a letter's blocks as words. False where its recipient is passed over.
    fn blocks(&self, blocks: &mut Blocks, at: &mut usize, deep: usize) -> bool {
        if deep > 32 {
            return true;
        }
        let mut gone = Vec::new();
        for (n, block) in blocks.iter_mut().enumerate() {
            match std::sync::Arc::make_mut(block) {
                Block::Para(p) => {
                    let mut to = Vec::new();
                    // Which lines have a field of the merge.
                    let mut was: Vec<usize> = Vec::new();
                    for off in p.object_offsets() {
                        let Some(InlineObject::Field { instr, .. }) = p.object_at(off) else { continue };
                        if holder(instr).is_some() {
                            was.push(p.text[..off].matches('\n').count());
                        }
                        let row = self.rows.get(*at).filter(|_| *at < self.to).map(Vec::as_slice);
                        match act(instr, &Now { fields: self.fields, row, record: self.records.get(*at).map_or(*at, |i| *i) + 1, letter: self.letter }, 0) {
                            Some(Act::Text(t)) => to.push((off, t)),
                            Some(Act::Next) => {
                                *at += 1;
                                to.push((off, String::new()));
                            }
                            Some(Act::Skip) => return false,
                            None => {}
                        }
                    }
                    // A line that held nothing but fields that came to nothing goes, as Word lets it.
                    let mut blank = false;
                    for (off, text) in to.into_iter().rev() {
                        let props = p.props_of_char(off).clone();
                        let _ = p.delete(off, off + OBJ.len_utf8());
                        let _ = p.insert_text(off, &text, &props);
                        blank |= text.trim().is_empty();
                    }
                    if blank {
                        let mut from = 0;
                        while from <= p.len() {
                            let end = p.text[from..].find('\n').map_or(p.len(), |i| from + i);
                            // One whose fields made it blank: an empty line typed in the letter had none.
                            if p.text[from..end].trim().is_empty() && was.contains(&p.text[..from].matches('\n').count()) {
                                if end < p.len() {
                                    let _ = p.delete(from, end + 1);
                                    was = was.iter().map(|l| l.saturating_sub(1)).collect();
                                    continue;
                                }
                                if from > 0 {
                                    let _ = p.delete(from - 1, end);
                                } else if p.section.is_none() {
                                    gone.push(n);
                                }
                                break;
                            }
                            from = end + 1;
                        }
                    }
                }
                Block::Table(t) => {
                    for cell in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                        if !self.blocks(&mut cell.blocks, at, deep + 1) {
                            return false;
                        }
                    }
                }
            }
        }
        if gone.len() < blocks.len() {
            gone.into_iter().rev().for_each(|n| drop(blocks.remove(n)));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn people() -> People {
        let row = |r: [&str; 4]| r.map(String::from).to_vec();
        People { fields: row(["First Name", "Last Name", "City", "Age"]), all: vec![row(["Ada", "Lovelace", "London", "36"]), row(["Alan", "Turing", "Wilmslow", "41"]), row(["Grace", "Hopper", "", "85"]), row(["Edsger", "Dijkstra", "Nuenen", "9"])], ..Default::default() }
    }

    fn of(code: &str, row: usize) -> Option<Act> {
        let p = people();
        act(code, &Now { fields: &p.fields, row: Some(&p.all[row]), record: row + 1, letter: 1 }, 0)
    }

    fn text(code: &str, row: usize) -> String {
        match of(code, row) { Some(Act::Text(t)) => t, other => panic!("{code}: {other:?}") }
    }

    #[test]
    fn a_field_is_what_word_makes_of_it() {
        // By the column's name with a space or with Word's line in its place.
        assert_eq!(text("MERGEFIELD First_Name \\* MERGEFORMAT", 0), "Ada");
        assert_eq!(text("MERGEFIELD \"First Name\" \\* Upper", 0), "ADA");
        assert_eq!(text("MERGEFIELD City \\b \"of \" \\f \", UK\"", 0), "of London, UK");
        assert_eq!(text("MERGEFIELD City \\b \"of \"", 2), "");
        assert_eq!(text("IF { MERGEFIELD Age } > 40 \"old { MERGEFIELD Last_Name }\" \"young\"", 1), "old Turing");
        assert_eq!(text("IF { MERGEFIELD Age } > 40 \"old\" \"young\"", 3), "young");
        assert_eq!(text("IF { MERGEFIELD City } = \"Lon*\" \"yes\" \"no\"", 0), "yes");
        assert_eq!(of("NEXTIF { MERGEFIELD City } = \"\"", 2), Some(Act::Next));
        assert_eq!(of("SKIPIF { MERGEFIELD City } <> \"London\"", 1), Some(Act::Skip));
        assert_eq!(text("GREETINGLINE \\f \"<<_BEFORE_ Dear >><<_FIRST0_>><< _LAST0_>><<_AFTER_ ,>>\" \\l 1033 \\e \"Dear Sir or Madam,\"", 0), "Dear Ada Lovelace ,");
        assert_eq!(text("ADDRESSBLOCK", 0), "Ada Lovelace\nLondon");
        assert_eq!((code("First Name"), code("2nd line"), text(&code("First Name"), 0)), ("MERGEFIELD First_Name".into(), "MERGEFIELD M_2nd_line".into(), "Ada".into()));
        assert_eq!((text("MERGEREC", 2), of("PAGE", 0)), ("3".into(), None));
    }

    #[test]
    fn those_it_goes_to_are_asked_for_as_the_file_says() {
        let mut p = people();
        p.rules = vec![Rule { field: "Age".into(), is: Is::More, to: "10".into() }, Rule { field: "City".into(), is: Is::Filled, to: String::new() }];
        p.order = vec![("Last Name".into(), true)];
        assert_eq!(p.chosen(), [1, 0]);
        p.out.insert(1);
        assert_eq!(p.chosen(), [0]);
        let mut read = People { fields: p.fields.clone(), all: p.all.clone(), ..Default::default() };
        read.asked(&p.query());
        assert_eq!((&read.rules, &read.order), (&p.rules, &p.order), "{}", p.query());
        let mut read = People { fields: p.fields.clone(), all: p.all.clone(), ..Default::default() };
        read.rules = vec![Rule { field: "Last Name".into(), is: Is::Holds, to: "o'p".into() }];
        let q = read.query();
        read.rules.clear();
        read.asked(&q);
        assert_eq!(read.rules[0], Rule { field: "Last Name".into(), is: Is::Holds, to: "o'p".into() });
    }

    /// A list is written and read again as it was, as text and as a document with a table.
    #[test]
    fn a_list_goes_to_a_file_and_back() {
        let dir = std::env::temp_dir().join(format!("file-view-list-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["list.csv", "list.docx"] {
            let mut p = people();
            p.all[0][2] = "London, \"UK\"".into();
            p.path = dir.join(name).to_string_lossy().into();
            write(&p).unwrap();
            assert_eq!(read(FilePath::new(&p.path), None).unwrap().unwrap(), p, "{name}");
            // One just made has nobody in it yet.
            p.all.clear();
            write(&p).unwrap();
            assert_eq!(read(FilePath::new(&p.path), None).unwrap().unwrap(), p, "{name}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
