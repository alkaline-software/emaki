//! How a cell of a workbook's table looks, for the sixty styles Excel has, as Excel itself draws them (`docs/sheet.md`). The engine knows their names and has looks of its own for them.

use gridcraft_core::CellRef;
use gridcraft_model::style::{BorderLine, BorderStyle, Fill, PatternType};
use gridcraft_model::{Color, Style, Table, Workbook};

const WHITE: Color = Color::Theme(0, 0);
const BLACK: Color = Color::Theme(1, 0);
const PALE: Color = Color::Theme(0, -150);
const GRAY: Color = Color::Theme(0, -350);

/// The lines of a table: round it, between its rows, between its columns and under its names.
#[derive(Clone, Copy, Default)]
struct Rules {
    round: Option<Line>,
    /// Whether what goes round it goes down its sides too.
    sides: bool,
    rows: Option<Line>,
    columns: Option<Line>,
    head: Option<Line>,
    total: Option<Line>,
}

type Line = (BorderStyle, Color);

pub struct Dress {
    pub head: Option<Color>,
    pub head_ink: Color,
    pub ink: Color,
    /// The first of each two rows, and the second.
    pub bands: [Option<Color>; 2],
    /// Its last row and its first and last columns, where they are marked with the color of its names.
    marked: bool,
    bold: bool,
    rules: Rules,
}

impl Dress {
    /// The line it would be known by in a small picture of it.
    pub fn round(&self) -> Option<Color> {
        self.rules.round.or(self.rules.rows).map(|l| l.1).filter(|c| *c != WHITE)
    }
}

/// A cell's own style with a look under it: what the cell has of its own stays.
pub fn under(own: &gridcraft_model::Style, look: &gridcraft_model::Style) -> gridcraft_model::Style {
    let mut s = own.clone();
    if s.fill.pattern == gridcraft_model::style::PatternType::None {
        s.fill = look.fill;
    }
    if matches!(s.font.color, Color::Auto | Color::Theme(1, 0)) {
        s.font.color = look.font.color;
    }
    s.font.bold |= look.font.bold;
    s.font.italic |= look.font.italic;
    for (mine, its) in [(&mut s.borders.top, look.borders.top), (&mut s.borders.bottom, look.borders.bottom), (&mut s.borders.left, look.borders.left), (&mut s.borders.right, look.borders.right)] {
        if mine.is_none() {
            *mine = its;
        }
    }
    s
}

/// The style of a name: its family, and its place in it from nought.
fn named(name: &str) -> (char, u32) {
    let rest = name.strip_prefix("TableStyle").unwrap_or(name);
    for (family, most) in [("Light", 21), ("Medium", 28), ("Dark", 11)] {
        if let Some(n) = rest.strip_prefix(family) {
            return (family.chars().next().unwrap_or('M'), n.parse::<u32>().unwrap_or(2).clamp(1, most) - 1);
        }
    }
    ('M', 1)
}

pub fn dress(style: &str) -> Dress {
    let (family, n) = named(style);
    let (set, of) = (n / 7, (n % 7) as u8);
    // The first of each seven is in blacks and grays, the others in one of the theme's six colors.
    let own = |tint: i16| Color::Theme(3 + of, tint);
    let plain = of == 0;
    let base = if plain { BLACK } else { own(0) };
    let pale = if plain { PALE } else { own(800) };
    let mid = if plain { GRAY } else { own(600) };
    let soft = if plain { BLACK } else { own(400) };
    let thin = |c: Color| Some((BorderStyle::Thin, c));
    let medium = |c: Color| Some((BorderStyle::Medium, c));
    let double = |c: Color| Some((BorderStyle::Double, c));
    let none = Dress { head: None, head_ink: BLACK, ink: Color::Auto, bands: [None, None], marked: false, bold: true, rules: Rules::default() };
    match (family, set) {
        ('L', 0) => {
            let ink = if plain { Color::Auto } else { own(-250) };
            Dress { head_ink: if plain { BLACK } else { ink }, ink, bands: [Some(pale), None], rules: Rules { round: thin(base), head: thin(base), total: thin(base), ..Default::default() }, ..none }
        }
        ('L', 1) => Dress { head: Some(base), head_ink: WHITE, rules: Rules { round: thin(base), sides: true, rows: thin(base), total: double(base), ..Default::default() }, ..none },
        ('L', _) => Dress { bands: [Some(pale), None], rules: Rules { round: thin(base), sides: true, rows: thin(base), columns: thin(base), head: medium(base), total: double(base) }, ..none },
        ('M', 0) => Dress { head: Some(base), head_ink: WHITE, bands: [Some(pale), None], rules: Rules { round: thin(soft), sides: true, rows: thin(soft), total: double(base), ..Default::default() }, ..none },
        ('M', 1) => Dress { head: Some(base), head_ink: WHITE, bands: [Some(mid), Some(pale)], marked: true, rules: Rules { rows: thin(WHITE), columns: thin(WHITE), head: medium(WHITE), total: medium(WHITE), ..Default::default() }, ..none },
        ('M', 2) => {
            let grid = if plain { thin(BLACK) } else { None };
            Dress { head: Some(base), head_ink: WHITE, bands: [Some(PALE), None], rules: Rules { round: medium(BLACK), sides: false, rows: grid, columns: grid, head: medium(BLACK), total: double(BLACK) }, ..none }
        }
        ('M', _) => Dress { head: Some(pale), bands: [Some(mid), Some(pale)], rules: Rules { round: thin(soft), sides: true, rows: thin(soft), columns: thin(soft), total: medium(soft), ..Default::default() }, ..none },
        ('D', 0) => {
            let bands = if plain { [Some(Color::Theme(1, 250)), Some(Color::Theme(1, 450))] } else { [Some(own(-250)), Some(own(0))] };
            Dress { head: Some(BLACK), head_ink: WHITE, ink: WHITE, bands, rules: Rules { head: medium(WHITE), total: medium(WHITE), ..Default::default() }, ..none }
        }
        // The last four put two of the theme's colors together.
        _ => {
            let pair = |tint: i16| Color::Theme(2 + of * 2, tint);
            let (head, bands) = if plain { (BLACK, [GRAY, PALE]) } else { (Color::Theme(3 + of * 2, 0), [pair(600), pair(800)]) };
            Dress { head: Some(head), head_ink: WHITE, bands: bands.map(Some), bold: false, rules: Rules { total: double(BLACK), ..Default::default() }, ..none }
        }
    }
}

/// A cell's own style over what its table gives it.
pub fn style(wb: &Workbook, sheet: usize, t: &Table, c: CellRef) -> Style {
    let own = wb.sheet(sheet).map(|s| wb.styles.get(s.style_id(c)).clone()).unwrap_or_default();
    let d = dress(&t.style);
    let mut s = own.clone();
    let (a, z) = (t.range.start, t.range.end);
    let head = t.header_row && c.row == a.row;
    let total = t.totals_row && c.row == z.row;
    let edge = (t.first_col && c.col == a.col) || (t.last_col && c.col == z.col);
    let (row, col) = (c.row.saturating_sub(a.row + t.header_row as u32), c.col.saturating_sub(a.col));
    let marked = d.marked && (total || edge);
    let ground = if head || marked {
        d.head
    } else if total {
        None
    } else {
        match (t.banded_rows, t.banded_cols) {
            (true, true) if row % 2 != 0 => d.bands[(col % 2) as usize],
            (true, _) => d.bands[(row % 2) as usize],
            (_, true) => d.bands[(col % 2) as usize],
            _ => d.bands[1],
        }
    };
    if let Some(f) = ground.filter(|_| own.fill.pattern == PatternType::None) {
        s.fill = Fill::solid(f);
    }
    if own.font.color == Color::Auto {
        s.font.color = if head || marked { d.head_ink } else { d.ink };
    }
    s.font.bold |= (head && d.bold) || total || edge;
    let line = |l: Option<Line>| l.map(|(style, color)| BorderLine { style, color }).unwrap_or_default();
    let r = &d.rules;
    let side = |at: bool| if at { r.round.filter(|_| r.sides) } else { r.columns };
    let sides = [
        (&mut s.borders.top, if c.row == a.row { r.round } else if total { r.total } else { None }),
        (&mut s.borders.bottom, if c.row == z.row { r.round } else if head { r.head.or(r.rows) } else { r.rows }),
        (&mut s.borders.left, if c.col == a.col { side(true) } else { None }),
        (&mut s.borders.right, side(c.col == z.col)),
    ];
    for (to, l) in sides {
        if to.is_none() {
            *to = line(l);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_has_the_look_excel_gives_it() {
        let of = |n: &str| dress(&format!("TableStyle{n}"));
        assert!(of("Light9").head == Some(Color::Theme(4, 0)) && of("Light9").bands == [None, None]);
        assert!(of("Light2").head.is_none() && of("Light2").ink == Color::Theme(4, -250));
        assert_eq!(of("Medium2").bands, [Some(Color::Theme(4, 800)), None]);
        assert_eq!(of("Medium9").bands, [Some(Color::Theme(4, 600)), Some(Color::Theme(4, 800))]);
        assert_eq!(of("Medium16").bands[0], Some(PALE));
        assert_eq!(of("Dark9").head, Some(Color::Theme(5, 0)));
        assert_eq!(of("Dark9").bands[0], Some(Color::Theme(4, 600)));
        assert_eq!((of("Dark11").head, of("Dark11").bands[0]), (Some(Color::Theme(9, 0)), Some(Color::Theme(8, 600))));
        // A name it does not know is the one a new table has.
        assert_eq!(dress("Of my own").head, of("Medium2").head);
    }
}
