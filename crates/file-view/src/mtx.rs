//! A font packed with MicroType Express, as PowerPoint puts one in a deck:
//! the W3C's note of March 5, 2008 (https://www.w3.org/submissions/MTX/),
//! from which the constants and the order of every step here are.
//!
//! The file is three streams, each packed by itself (`unpacked`): the font's
//! tables with its outlines written another way, the numbers each glyph's
//! instructions begin by pushing, and the instructions. `opened` makes a
//! TrueType font of them again. Its tables of widths and heights at one size
//! of dot (`hdmx`, `VDMX`) are left out, and its signature: no engine here
//! reads them.
//!
//! The bytes are a stranger's: nothing is read past their end, nothing is
//! made longer than the caller allows, and whatever does not add up is no font.

/// Bytes read one after another, none past the end.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Reader { data, at: 0 }
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let part = self.data.get(self.at..end)?;
        self.at = end;
        Some(part)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }

    fn i16(&mut self) -> Option<i16> {
        self.u16().map(|n| n as i16)
    }

    /// A number in one byte, two or three (6.1.1, 255USHORT).
    fn short(&mut self) -> Option<usize> {
        Some(match self.byte()? {
            253 => self.u16()? as usize,
            254 => 506 + self.byte()? as usize,
            255 => 253 + self.byte()? as usize,
            n => n as usize,
        })
    }

    /// A number that may be below zero (6.1.2, 255SHORT).
    fn signed(&mut self) -> Option<i16> {
        let mut code = self.byte()?;
        if code == 253 {
            return self.i16();
        }
        let below = code == 250;
        if below {
            code = self.byte()?;
        }
        let n = match code {
            254 => 500 + self.byte()? as i16,
            255 => 250 + self.byte()? as i16,
            n => n as i16,
        };
        Some(if below { -n } else { n })
    }
}

// -- the packing (chapter 3 and appendix C, LZCOMP) ------------------------------

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<bool> {
        let bit = self.data.get(self.at / 8)? >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(bit == 1)
    }
}

#[derive(Clone, Copy, Default)]
struct Node {
    up: u16,
    left: u16,
    right: u16,
    /// The symbol of a leaf.
    code: Option<u16>,
    weight: u32,
}

/// A tree that learns which symbols are common as it is read by. The first node is the root, and none weighs more than the one before it.
struct Tree {
    nodes: Vec<Node>,
    leaf: Vec<u16>,
}

const ROOT: u16 = 1;

impl Tree {
    fn new(symbols: usize) -> Self {
        let mut nodes = vec![Node::default(); 2 * symbols];
        for (i, node) in nodes.iter_mut().enumerate().skip(1) {
            node.up = (i / 2) as u16;
            node.weight = 1;
            match i.checked_sub(symbols) {
                Some(code) => node.code = Some(code as u16),
                None => (node.left, node.right) = (2 * i as u16, 2 * i as u16 + 1),
            }
        }
        for i in (1..symbols).rev() {
            nodes[i].weight = nodes[2 * i].weight + nodes[2 * i + 1].weight;
        }
        let mut tree = Tree { nodes, leaf: (symbols..2 * symbols).map(|i| i as u16).collect() };
        if symbols > 256 {
            // The commands begin as more likely than the bytes.
            for code in [256, 257].into_iter().chain([symbols - 3; 12]).chain([symbols - 2; 6]) {
                tree.weigh(tree.leaf[code]);
            }
        } else {
            for code in (0..symbols).chain(0..symbols) {
                tree.weigh(tree.leaf[code]);
            }
        }
        tree
    }

    /// Two nodes of one weight in each other's place, each with what hangs from it.
    fn swap(&mut self, a: u16, b: u16) {
        let (up_a, up_b) = (self.nodes[a as usize].up, self.nodes[b as usize].up);
        self.nodes.swap(a as usize, b as usize);
        (self.nodes[a as usize].up, self.nodes[b as usize].up) = (up_a, up_b);
        for at in [a, b] {
            let node = self.nodes[at as usize];
            match node.code {
                Some(code) => self.leaf[code as usize] = at,
                None => (self.nodes[node.left as usize].up, self.nodes[node.right as usize].up) = (at, at),
            }
        }
    }

    /// One more of a node, and of all it hangs from.
    fn weigh(&mut self, mut a: u16) {
        while a != ROOT {
            let weight = self.nodes[a as usize].weight;
            let mut first = a;
            while first > ROOT && self.nodes[first as usize - 1].weight == weight {
                first -= 1;
            }
            if first != a && first > ROOT {
                self.swap(a, first);
                a = first;
            }
            self.nodes[a as usize].weight = weight + 1;
            a = self.nodes[a as usize].up;
        }
        self.nodes[ROOT as usize].weight += 1;
    }

    fn read(&mut self, bits: &mut Bits) -> Option<usize> {
        let mut at = ROOT;
        loop {
            let node = self.nodes[at as usize];
            if let Some(code) = node.code {
                self.weigh(at);
                return Some(code as usize);
            }
            at = if bits.bit()? { node.right } else { node.left };
        }
    }
}

/// What stands before every stream, so that its first bytes may be copies too.
fn preloaded() -> Vec<u8> {
    let pairs = (0..32u8).flat_map(|k| (0..96u8).flat_map(move |j| [k, j]));
    pairs.chain((0..=255u8).flat_map(|j| [j; 4])).collect()
}

/// How many steps of three bits say a distance in a stream this long.
fn ranges(long: usize) -> usize {
    (1..8).find(|n| 1usize << (3 * n) >= long).unwrap_or(8)
}

/// One stream unpacked, where it comes to no more than `most` bytes.
fn unpacked(data: &[u8], version: u8, most: usize) -> Option<Vec<u8>> {
    let mut bits = Bits { data, at: 0 };
    // Whether what comes out has its runs of one byte written short.
    let runs = version != 1 && bits.bit()?;
    let long = (0..24).try_fold(0usize, |n, _| Some(n << 1 | usize::from(bits.bit()?)))?;
    if long > most {
        return None;
    }
    let ranges = ranges(long);
    let twice = 256 + 8 * ranges;
    let (mut places, mut lengths, mut symbols) = (Tree::new(8), Tree::new(8), Tree::new(twice + 3));
    let mut out = preloaded();
    let begin = out.len();
    while out.len() < begin + long {
        let symbol = symbols.read(&mut bits)?;
        if symbol < 256 {
            out.push(symbol as u8);
        } else if symbol >= twice {
            // The byte two back, four or six.
            out.push(out[out.len() - 2 * (symbol - twice + 1)]);
        } else {
            let steps = (symbol - 256) / 8 + 1;
            let mut part = (symbol - 256) % 8;
            let mut length = part & 3;
            while part & 4 != 0 {
                part = lengths.read(&mut bits)?;
                length = length << 2 | part & 3;
                if length > long {
                    return None;
                }
            }
            let mut away = 0;
            for _ in 0..steps {
                away = away << 3 | places.read(&mut bits)?;
            }
            away += 1;
            length += if away >= 512 { 3 } else { 2 };
            // The distance is to the end of what is copied.
            let from = (out.len() + 1).checked_sub(away + length)?;
            if out.len() + length > begin + long {
                return None;
            }
            out.extend_from_within(from..from + length);
        }
    }
    let plain = &out[begin..];
    if !runs {
        return Some(plain.to_vec());
    }
    let mut plain = Reader::new(plain);
    let mark = plain.byte()?;
    let mut whole = Vec::with_capacity(long);
    while let Some(b) = plain.byte() {
        match (b == mark).then(|| plain.byte()) {
            None => whole.push(b),
            Some(n) => match n? {
                0 => whole.push(mark),
                n => {
                    let b = plain.byte()?;
                    whole.resize(whole.len() + n as usize, b);
                }
            },
        }
        if whole.len() > most {
            return None;
        }
    }
    Some(whole)
}

// -- the font (chapters 5 to 7) ----------------------------------------------------

/// The font packed in these bytes, where it comes to no more than about `most`.
pub fn opened(data: &[u8], most: usize) -> Option<Vec<u8>> {
    let place = |at: usize| Some(u32::from_be_bytes([0, *data.get(at)?, *data.get(at + 1)?, *data.get(at + 2)?]) as usize);
    let (version, second, third) = (*data.first()?, place(4)?, place(7)?);
    if !(1..=3).contains(&version) {
        return None;
    }
    let rest = unpacked(data.get(10..second)?, version, most)?;
    let pushed = unpacked(data.get(second..third)?, version, most)?;
    let code = unpacked(data.get(third..)?, version, most)?;
    drawn(&rest, &pushed, &code, most)
}

/// A TrueType font of the three streams.
fn drawn(rest: &[u8], pushed: &[u8], code: &[u8], most: usize) -> Option<Vec<u8>> {
    let count = u16::from_be_bytes(rest.get(4..6)?.try_into().ok()?) as usize;
    let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    let mut outlines = None;
    let mut size = 0;
    for ix in 0..count {
        let line = rest.get(12 + ix * 16..28 + ix * 16)?;
        let number = |at: usize| u32::from_be_bytes([line[at], line[at + 1], line[at + 2], line[at + 3]]) as usize;
        let tag: [u8; 4] = line[..4].try_into().ok()?;
        let (at, long) = (number(8), number(12));
        let held = match &tag {
            b"hdmx" | b"VDMX" | b"DSIG" => continue,
            // Written once the outlines are.
            b"loca" => Vec::new(),
            b"glyf" => {
                outlines = Some(at);
                Vec::new()
            }
            b"cvt " => controls(rest.get(at..)?)?,
            _ => rest.get(at..at.checked_add(long)?)?.to_vec(),
        };
        // Tables that lie over one another could come to any size.
        size += held.len();
        if size > most || tables.iter().any(|(t, _)| *t == tag) {
            return None;
        }
        tables.push((tag, held));
    }
    let find = |tables: &[([u8; 4], Vec<u8>)], tag: &[u8; 4]| tables.iter().position(|(t, _)| t == tag);
    if let Some(outlines) = outlines {
        let top = find(&tables, b"maxp")?;
        let glyphs = u16::from_be_bytes(tables[top].1.get(4..6)?.try_into().ok()?) as usize;
        let mut from = Glyphs { shape: Reader::new(rest.get(outlines..)?), pushed: Reader::new(pushed), code: Reader::new(code), longest: 0 };
        let (mut glyf, mut loca) = (Vec::new(), vec![0u8; 4]);
        for _ in 0..glyphs {
            from.glyph(&mut glyf)?;
            glyf.resize(glyf.len().next_multiple_of(4), 0);
            if size + glyf.len() > most {
                return None;
            }
            loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        }
        // The pushes are written anew and may be longer than they were.
        if let Some(most) = tables[top].1.get_mut(26..28) {
            let was = u16::from_be_bytes([most[0], most[1]]);
            most.copy_from_slice(&was.max(from.longest).to_be_bytes());
        }
        let at = find(&tables, b"glyf")?;
        tables[at].1 = glyf;
        match find(&tables, b"loca") {
            Some(at) => tables[at].1 = loca,
            None => tables.push((*b"loca", loca)),
        }
        // Each place in four bytes.
        let head = find(&tables, b"head")?;
        tables[head].1.get_mut(50..52)?.copy_from_slice(&[0, 1]);
    }
    let many = tables.len();
    let power = many.checked_ilog2()?;
    let search = 16usize << power;
    let mut top = rest.get(..4)?.to_vec();
    for n in [many, search, power as usize, many * 16 - search] {
        top.extend_from_slice(&(n as u16).to_be_bytes());
    }
    crate::fonts::font_of(&top, &mut tables)
}

/// The table of control values, each kept as its difference from the one before (5.2).
fn controls(data: &[u8]) -> Option<Vec<u8>> {
    let mut data = Reader::new(data);
    let count = data.u16()?;
    let mut out = Vec::new();
    let mut last = 0i16;
    for _ in 0..count {
        let step = match data.byte()? {
            238 => data.i16()?,
            b @ 239..=247 => -(238 * (b as i16 - 239) + data.byte()? as i16),
            b @ 248..=255 => 238 * (b as i16 - 247) + data.byte()? as i16,
            b => b as i16,
        };
        last = last.wrapping_add(step);
        out.extend_from_slice(&last.to_be_bytes());
    }
    Some(out)
}

/// How a point's step is written (5.11): how many bytes follow, how many bits of them are across and how many down, what is added to each, and whether each goes back.
fn step(code: u8) -> (usize, u32, u32, i32, i32, bool, bool) {
    let n = code as i32;
    let (right, up) = (code & 1 == 1, code & 2 == 2);
    match code {
        0..=9 => (1, 0, 8, 0, n / 2 * 256, false, !right),
        10..=19 => (1, 8, 0, (n - 10) / 2 * 256, 0, !right, false),
        20..=83 => (1, 4, 4, (n - 20) / 16 * 16 + 1, (n - 20) / 4 % 4 * 16 + 1, !right, !up),
        84..=119 => (2, 8, 8, (n - 84) / 12 * 256 + 1, (n - 84) / 4 % 3 * 256 + 1, !right, !up),
        120..=123 => (3, 12, 12, 0, 0, !right, !up),
        _ => (4, 16, 16, 0, 0, !right, !up),
    }
}

struct Glyphs<'a> {
    shape: Reader<'a>,
    pushed: Reader<'a>,
    code: Reader<'a>,
    /// The most bytes of instructions a glyph has.
    longest: u16,
}

impl Glyphs<'_> {
    /// The next glyph, written as TrueType writes it. One with nothing drawn is no bytes.
    fn glyph(&mut self, out: &mut Vec<u8>) -> Option<()> {
        let said = self.shape.i16()?;
        if said < 0 {
            return self.composed(out);
        }
        let boxed = said == 0x7fff;
        let contours = if boxed { self.shape.i16()? } else { said };
        let frame = if boxed { Some(self.shape.take(8)?) } else { None };
        if contours <= 0 {
            return Some(());
        }
        let mut ends = Vec::new();
        let mut points = 0usize;
        for ix in 0..contours {
            // The first says where it ends, the others how long they are.
            points += self.shape.short()? + usize::from(ix == 0);
            ends.push(u16::try_from(points.checked_sub(1)?).ok()?);
        }
        let flags = self.shape.take(points)?;
        let mut steps = Vec::with_capacity(points);
        let (mut x, mut y) = (0i16, 0i16);
        let mut reach: Option<[i16; 4]> = None;
        for flag in flags {
            let (bytes, across, down, more_x, more_y, left, below) = step(flag & 0x7f);
            let held = self.shape.take(bytes)?.iter().fold(0u32, |n, b| n << 8 | *b as u32);
            let part = |bits: u32, over: u32| (held >> over & ((1u32 << bits) - 1)) as i32;
            let (dx, dy) = (part(across, bytes as u32 * 8 - across) + more_x, part(down, bytes as u32 * 8 - across - down) + more_y);
            let (dx, dy) = (if left { -dx } else { dx } as i16, if below { -dy } else { dy } as i16);
            (x, y) = (x.wrapping_add(dx), y.wrapping_add(dy));
            let r = reach.get_or_insert([x, y, x, y]);
            *r = [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)];
            steps.push((dx, dy));
        }
        let code = self.instructions()?;
        out.extend_from_slice(&contours.to_be_bytes());
        match frame {
            Some(frame) => out.extend_from_slice(frame),
            None => reach?.iter().for_each(|n| out.extend_from_slice(&n.to_be_bytes())),
        }
        ends.iter().for_each(|n| out.extend_from_slice(&n.to_be_bytes()));
        out.extend_from_slice(&(code.len() as u16).to_be_bytes());
        out.extend_from_slice(&code);
        // A step of nothing is no bytes, one under 256 is one with its way in the flag, and any other is two.
        let small = |n: i16| n != 0 && n.unsigned_abs() < 256;
        for (flag, (dx, dy)) in flags.iter().zip(&steps) {
            let way = |n: i16, short: u8, same: u8| match n {
                0 => same,
                n if small(n) => short | if n > 0 { same } else { 0 },
                _ => 0,
            };
            out.push(u8::from(flag & 0x80 == 0) | way(*dx, 0x02, 0x10) | way(*dy, 0x04, 0x20));
        }
        for n in steps.iter().map(|s| s.0).chain(steps.iter().map(|s| s.1)) {
            match n {
                0 => {}
                n if small(n) => out.push(n.unsigned_abs() as u8),
                n => out.extend_from_slice(&n.to_be_bytes()),
            }
        }
        Some(())
    }

    /// One made of others (5.10), which is as TrueType has it but for its instructions.
    fn composed(&mut self, out: &mut Vec<u8>) -> Option<()> {
        out.extend_from_slice(&(-1i16).to_be_bytes());
        out.extend_from_slice(self.shape.take(8)?);
        loop {
            let flags = self.shape.u16()?;
            let words = if flags & 0x0001 != 0 { 4 } else { 2 };
            let turned = if flags & 0x0008 != 0 { 2 } else if flags & 0x0040 != 0 { 4 } else if flags & 0x0080 != 0 { 8 } else { 0 };
            out.extend_from_slice(&flags.to_be_bytes());
            out.extend_from_slice(self.shape.take(2 + words + turned)?);
            if flags & 0x0020 == 0 {
                if flags & 0x0100 != 0 {
                    let code = self.instructions()?;
                    out.extend_from_slice(&(code.len() as u16).to_be_bytes());
                    out.extend_from_slice(&code);
                }
                return Some(());
            }
        }
    }

    /// A glyph's instructions: the pushes they begin with, then the rest of them (6.2, 7).
    fn instructions(&mut self) -> Option<Vec<u8>> {
        let (pushes, long) = (self.shape.short()?, self.shape.short()?);
        let mut held: Vec<i16> = Vec::new();
        while held.len() < pushes {
            // The value two back stands again at each side of the next one, or of the next two.
            let again = match self.pushed.data.get(self.pushed.at)? {
                251 => 1,
                252 => 2,
                _ => 0,
            };
            if again == 0 {
                held.push(self.pushed.signed()?);
                continue;
            }
            self.pushed.byte()?;
            let a = *held.get(held.len().checked_sub(2)?)?;
            held.push(a);
            for _ in 0..again {
                held.push(self.pushed.signed()?);
                held.push(a);
            }
        }
        let mut out = pushing(&held);
        out.extend_from_slice(self.code.take(long)?);
        self.longest = self.longest.max(u16::try_from(out.len()).ok()?);
        Some(out)
    }
}

/// The instructions that push these numbers: bytes where they are bytes, words where they are not.
fn pushing(mut held: &[i16]) -> Vec<u8> {
    let mut out = Vec::new();
    let byte = |n: &i16| (0..256).contains(n);
    while let Some(first) = held.first() {
        let bytes = byte(first);
        let many = held.iter().take(255).take_while(|n| byte(n) == bytes).count();
        // Up to eight have the count in the instruction itself.
        match (many, bytes) {
            (1..=8, true) => out.push(0xb0 + many as u8 - 1),
            (1..=8, false) => out.push(0xb8 + many as u8 - 1),
            (_, true) => out.extend_from_slice(&[0x40, many as u8]),
            (_, false) => out.extend_from_slice(&[0x41, many as u8]),
        }
        for n in &held[..many] {
            match bytes {
                true => out.push(*n as u8),
                false => out.extend_from_slice(&n.to_be_bytes()),
            }
        }
        held = &held[many..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// League Gothic (OFL, `league-gothic.txt`), packed by Monotype's own encoder.
    const PACKED: &[u8] = include_bytes!("../tests/files/league-gothic.fntdata");

    fn packed() -> &'static [u8] {
        let long = u32::from_le_bytes(PACKED[4..8].try_into().unwrap()) as usize;
        &PACKED[PACKED.len() - long..]
    }

    fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
        let at = font[12..].chunks(16).take(font[5] as usize).find(|r| &r[..4] == tag)?;
        let n = |i: usize| u32::from_be_bytes(at[i..i + 4].try_into().unwrap()) as usize;
        Some(&font[n(8)..n(8) + n(12)])
    }

    #[test]
    fn a_font_is_as_it_was_before_it_was_packed() {
        let font = opened(packed(), 4 << 20).expect("a font");
        // Its outlines and its instructions, compared point by point and step by step with the face as it was published, December 27, 2026.
        let sum = |data: &[u8]| data.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
        let glyf = table(&font, b"glyf").unwrap();
        assert_eq!((glyf.len(), sum(glyf)), (55156, 0xfcc2_8e1e_ae4c_e3f7));
        let loca: Vec<usize> = table(&font, b"loca").unwrap().chunks(4).map(|n| u32::from_be_bytes(n.try_into().unwrap()) as usize).collect();
        assert!(loca.len() == 346 && loca.is_sorted() && loca[345] == glyf.len());
        assert_eq!(table(&font, b"head").unwrap()[50..52], [0, 1]);
        assert!(table(&font, b"hdmx").is_none() && table(&font, b"VDMX").is_none());
        // One of the engines reads it, and it has letters.
        let db = wordcraft_fonts::FontDb::with_font_dirs(Vec::new());
        assert_eq!(db.add_named(std::sync::Arc::new(font), "Packed"), 1);
        let face = db.face("Packed", "Regular");
        assert!(face.glyph_for('A') != 0 && face.advance(face.glyph_for('W')) > face.advance(face.glyph_for('i')));
    }

    #[test]
    fn a_broken_one_is_no_font_and_takes_no_more_than_it_may() {
        let whole = packed();
        assert_eq!(opened(whole, 20_000), None, "more than was allowed");
        for end in [0, 1, 9, 10, 11, 100, whole.len() / 2, whole.len() - 1] {
            opened(&whole[..end], 1 << 20);
        }
        let mut seed = 88172645463325252u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as usize
        };
        for _ in 0..300 {
            let mut data = whole.to_vec();
            for _ in 0..1 + next() % 4 {
                let at = if next() % 3 == 0 { next() % 64 } else { next() % data.len() };
                data[at] = next() as u8;
            }
            assert!(opened(&data, 1 << 20).is_none_or(|font| font.len() < 3 << 20));
        }
    }

    #[test]
    fn numbers_are_read_as_they_are_written() {
        let mut r = Reader::new(&[5, 255, 3, 254, 4, 253, 1, 0]);
        assert_eq!((0..4).map(|_| r.short().unwrap()).collect::<Vec<_>>(), [5, 256, 510, 256]);
        let mut r = Reader::new(&[5, 250, 7, 255, 1, 250, 254, 2, 253, 0xff, 0xfe]);
        assert_eq!((0..5).map(|_| r.signed().unwrap()).collect::<Vec<_>>(), [5, -7, 251, -502, -2]);
        assert_eq!(r.signed(), None);
        // The control values, each from the one before: 10, then 238 more, then 2 less, then 1000 as a word.
        let held = controls(&[0, 4, 10, 248, 0, 239, 2, 238, 0x02, 0xf2]).unwrap();
        assert_eq!(held.chunks(2).map(|n| i16::from_be_bytes([n[0], n[1]])).collect::<Vec<_>>(), [10, 248, 246, 1000]);
        // A push of bytes, and one of words.
        assert_eq!(pushing(&[1, 2, -1]), [0xb1, 1, 2, 0xb8, 0xff, 0xff]);
        assert_eq!(pushing(&[7; 300])[..3], [0x40, 255, 7]);
    }
}
