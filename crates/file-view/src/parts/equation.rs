//! An equation in a box of words, as Excel and PowerPoint have them: Office's
//! own markup of mathematics inside `a14:m`, with a picture beside it for a
//! reader that knows neither. The engine is Word's: `wordcraft` reads the
//! markup, lays it out, draws it and writes it, and the editor (`view.rs`)
//! runs Word's own commands on it.

mod view;

use std::sync::Arc;

use wordcraft_doc::math::{to_linear, Arg, MNode, Math, MathJc};
use wordcraft_doc::math_latex::{parse_latex, to_latex};
use wordcraft_doc::props::{Align, CharProps, LineSpacing, Rgb, TextColor};
use wordcraft_doc::{Block, Document, InlineObject, Paragraph};

use crate::i18n::phrase;

use super::{emu, part_id, picture_part, sample, xml, Frame, Home, Piece, Theme, NS_A};

pub use view::{key_bindings, owns, page, EquationEvent, EquationView, Now, Writes};

const NS_M: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
const NS_W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const NS_A14: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const FACE: &str = "<a:latin typeface=\"Cambria Math\" panose=\"02040503050406030204\" pitchFamily=\"18\" charset=\"0\"/>";

/// The tool of the Insert page and the page of the thing: Word's own.
pub const INSERT: (&str, &str) = ("icons/equation.svg", phrase("Equation"));

#[derive(Clone, Debug, PartialEq)]
pub struct Equation {
    pub math: Math,
    /// On a line of its own, set large, or among the words of one.
    pub display: bool,
    /// How large its letters are, in points.
    pub size: f32,
    /// Its ink as `RRGGBB`, where it has one of its own.
    pub color: Option<u32>,
}

/// One drawn: straight pixels, its size in points, and how far under its
/// top the line it stands on is.
pub struct Drawn {
    pub picture: image::RgbaImage,
    pub size: (f32, f32),
    pub base: f32,
}

impl Default for Equation {
    fn default() -> Self {
        Equation::of(Arg::new())
    }
}

impl Equation {
    pub fn of(nodes: Arg) -> Self {
        Equation { math: Math { nodes, ..Default::default() }, display: true, size: 18., color: None }
    }

    /// One typed on a line: `x=(-b±√(b^2-4ac))/2a`.
    pub fn linear(text: &str) -> Self {
        Self::of(wordcraft_doc::math::parse_linear(text))
    }

    pub fn latex(text: &str) -> Self {
        Self::of(parse_latex(text))
    }

    /// Its words on a line, for a list, a find and who cannot see it.
    pub fn said(&self) -> String {
        to_linear(&self.math.nodes)
    }

    pub fn to_latex(&self) -> String {
        to_latex(&self.math.nodes)
    }

    pub fn is_empty(&self) -> bool {
        self.math.nodes.is_empty()
    }

    /// Reads one from a drawing's words or a page's: `m:oMathPara`, `m:oMath`,
    /// or the `a14:m` round either. Its markup is kept, and written back as
    /// it was as long as nothing in it is changed.
    pub fn read(markup: &str) -> Option<Equation> {
        let mut root = xml::parse(markup.as_bytes())?.root;
        while root.is("m") && root.name != "m:r" && root.child("oMath").is_none() {
            let next = root.els().next()?.clone();
            root = next;
        }
        if root.is("m") {
            let next = root.els().next()?.clone();
            root = next;
        }
        let (mut size, mut color) = (None, None);
        root.each(&mut |e| {
            if e.name == "a:rPr" {
                size = size.or_else(|| e.attr("sz")?.parse::<f32>().ok().map(|s| s / 100.));
                color = color.or_else(|| u32::from_str_radix(e.child("solidFill")?.child("srgbClr")?.attr("val")?, 16).ok());
            }
        });
        let display = root.is("oMathPara");
        // A page's reader knows a page's properties: a run's size and ink.
        root.each_mut(&mut |e| {
            if e.is("r") || e.is("ctrlPr") {
                for c in e.els_mut().filter(|c| c.name == "a:rPr") {
                    *c = worded(c);
                }
            }
            e.attrs.retain(|(n, _)| !n.starts_with("xmlns"));
        });
        let mut inner = String::new();
        root.write(&mut inner);
        let body = format!("<w:document xmlns:w=\"{NS_W}\" xmlns:m=\"{NS_M}\" xmlns:a=\"{NS_A}\"><w:body><w:p>{inner}</w:p><w:sectPr/></w:body></w:document>");
        let doc = wordcraft_docx::read(&docx(&body)).ok()?;
        let math = objects(&doc).into_iter().find_map(|o| match o {
            InlineObject::Equation { math, linear, .. } => {
                let mut math = math;
                if math.nodes.is_empty() {
                    math.nodes = wordcraft_doc::math::parse_linear(&linear);
                }
                Some(math)
            }
            _ => None,
        })?;
        Some(Equation { math: Math { omml: markup.trim().into(), ..math }, display, size: size.unwrap_or(18.), color })
    }

    /// Its markup as a drawing's words have it, without the `a14:m`.
    pub fn markup(&self) -> String {
        if !self.math.omml.is_empty() {
            let kept = xml::parse(self.math.omml.as_bytes()).map(|d| d.root);
            if let Some(mut root) = kept {
                while !root.is("oMathPara") && !root.is("oMath") {
                    let Some(next) = root.els().next().cloned() else { break };
                    root = next;
                }
                let mut out = String::new();
                root.write(&mut out);
                return out;
            }
        }
        let doc = self.document(1000., Align::Left);
        let made = wordcraft_docx::write(&doc).ok().map(|b| sample::read(&b)).and_then(|mut f| f.remove("word/document.xml"));
        let Some(mut root) = made.and_then(|b| xml::parse(&b)).map(|d| d.root) else { return String::new() };
        let Some(found) = root.find(if self.display { "oMathPara" } else { "oMath" }) else { return String::new() };
        root = found.clone();
        root.each_mut(&mut |e| {
            // What a run is set in: letters lean unless they are said not to.
            let style = e.child("rPr").and_then(|p| p.child("sty")).and_then(|s| s.attr("m:val")).map(str::to_string);
            let words = e.child("rPr").is_some_and(|p| p.child("nor").is_some());
            let upright = words || matches!(style.as_deref(), Some("p" | "b"));
            let bold = matches!(style.as_deref(), Some("b" | "bi"));
            if e.is("r") || e.is("ctrlPr") {
                for c in e.els_mut().filter(|c| c.name == "w:rPr") {
                    *c = drawn_words(c, self, upright, bold);
                }
            }
        });
        root.set("xmlns:m", NS_M);
        if root.is("oMathPara") && root.child("oMathParaPr").is_none() {
            let mut pr = xml::El::new("m:oMathParaPr");
            pr.children.push(xml::Node::El(xml::El::new("m:jc").with("m:val", "centerGroup")));
            root.children.insert(0, xml::Node::El(pr));
        }
        let mut out = String::new();
        root.write(&mut out);
        out
    }

    /// A paragraph of a drawing's words with the equation alone in it.
    pub fn paragraph(&self) -> String {
        let sz = (self.size * 100.).round() as i64;
        format!("<a:p><a14:m xmlns:a14=\"{NS_A14}\">{}</a14:m><a:endParaRPr lang=\"en-US\" sz=\"{sz}\"/></a:p>", self.markup())
    }

    /// A page of the engine's with the equation in its first line.
    fn document(&self, wide: f32, align: Align) -> Document {
        let props = CharProps { size: Some(self.size), color: self.color.map(|c| TextColor::Rgb(Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8))), ..Default::default() };
        let mut p = Paragraph::with_text("", props.clone());
        (p.props.align, p.props.space_before, p.props.space_after, p.props.line_spacing) = (Some(align), Some(0.), Some(0.), Some(LineSpacing::Multiple(1.)));
        let math = Math { omml: String::new(), ..self.math.clone() };
        // It takes one object, and the paragraph is empty.
        let _ = p.insert_object(0, InlineObject::Equation { linear: self.said(), display: self.display, math }, &props);
        let mut doc = Document::new();
        doc.body = vec![Arc::new(Block::Para(p))];
        let s = &mut doc.last_section;
        (s.page_w, s.page_h) = (wide.max(20.), 2000.);
        (s.margin_left, s.margin_right, s.margin_top, s.margin_bottom) = (0., 0., 100., 0.);
        doc
    }

    /// The equation drawn `scale` pixels a point, in its own ink or in `ink`,
    /// on nothing. One wider than `wide` runs on to another line, as in Office.
    pub fn drawn(&self, wide: f32, scale: f32, ink: u32) -> Option<Drawn> {
        if self.is_empty() {
            return None;
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let doc = self.document(wide, Align::Left);
            let laid = wordcraft_layout::layout(&doc, &mut wordcraft_layout::LayoutCache::new(), &Default::default());
            shot(&doc, &laid, &wordcraft_doc::Pos::body(0, 0), scale, self.color.unwrap_or(ink), false)
        }))
        .ok()
        .flatten()
    }

    /// The equation as a box of words of its own: what Office writes for
    /// one, and the picture of it for a reader that draws none.
    pub fn piece(&self, frame: &Frame, theme: &Theme) -> Option<Piece> {
        /// The empty edge inside a box of words, at the sides and over them, in points.
        const SIDE: f32 = 7.2;
        const TOP: f32 = 3.6;
        let ink = theme.colors[0];
        let drawn = self.drawn(frame.size.0.max(40.), 4., ink)?;
        let picture = Arc::new(super::draw::png(drawn.picture.width(), drawn.picture.height(), drawn.picture.clone().into_raw())?);
        if frame.home == Home::Page {
            // A page has the markup in its own text.
            return Some(Piece { xml: self.markup(), parts: Vec::new(), picture, size: drawn.size, fallback: None });
        }
        let n = frame.home.prefix();
        let (name, alt) = (xml::escape(&frame.name), xml::escape(&frame.alt));
        let at = format!("<a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>", emu(frame.at.0), emu(frame.at.1), emu(frame.size.0), emu(frame.size.1));
        let (own, slide, uid) = match frame.home {
            Home::Sheet => (" macro=\"\" textlink=\"\"", "", ""),
            _ => ("", "<p:nvPr/>", ""),
        };
        let head = |locks: &str| format!("<{n}:sp{own}><{n}:nvSpPr><{n}:cNvPr id=\"{}\" name=\"{name}\" descr=\"{alt}\"{uid}/><{n}:cNvSpPr txBox=\"1\">{locks}</{n}:cNvSpPr>{slide}</{n}:nvSpPr>", frame.id);
        let body = "<a:bodyPr wrap=\"square\" rtlCol=\"0\"><a:spAutoFit/></a:bodyPr><a:lstStyle/>";
        let choice = format!("{}<{n}:spPr>{at}<a:noFill/></{n}:spPr><{n}:txBody>{body}{}</{n}:txBody></{n}:sp>", head(""), self.paragraph());
        // The picture stands where the words would, by its distances from the box's edges.
        let part = |of: f32, whole: f32| (f64::from(of / whole.max(1.)) * 100_000.).round() as i64;
        let (w, h) = frame.size;
        let left = if self.display && matches!(self.math.jc, MathJc::CenterGroup | MathJc::Center) { ((w - drawn.size.0) / 2.).max(SIDE) } else { SIDE };
        let rect = format!("<a:fillRect l=\"{}\" t=\"{}\" r=\"{}\" b=\"{}\"/>", part(left, w), part(TOP, h), part(w - left - drawn.size.0, w), part(h - TOP - drawn.size.1, h));
        let locks = "<a:spLocks noRot=\"1\" noChangeAspect=\"1\" noMove=\"1\" noResize=\"1\" noEditPoints=\"1\" noAdjustHandles=\"1\" noChangeArrowheads=\"1\" noChangeShapeType=\"1\" noTextEdit=\"1\"/>";
        let fallback = format!(
            "{}<{n}:spPr>{at}<a:blipFill><a:blip r:embed=\"{}\"/><a:stretch>{rect}</a:stretch></a:blipFill></{n}:spPr><{n}:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\"><a:noFill/></a:rPr><a:t> </a:t></a:r></a:p></{n}:txBody></{n}:sp>",
            head(locks),
            part_id(1)
        );
        let xml = format!("<mc:AlternateContent xmlns:mc=\"{NS_MC}\"><mc:Choice xmlns:a14=\"{NS_A14}\" Requires=\"a14\">{choice}</mc:Choice><mc:Fallback>{fallback}</mc:Fallback></mc:AlternateContent>");
        // What is shown fills the box, so it has the box's edges in it.
        let seen = image::RgbaImage::from_fn((w * 4.).round().max(1.) as u32, (h * 4.).round().max(1.) as u32, |x, y| {
            let (from, over) = ((left * 4.).round() as u32, (TOP * 4.).round() as u32);
            x.checked_sub(from).zip(y.checked_sub(over)).and_then(|(x, y)| drawn.picture.get_pixel_checked(x, y).copied()).unwrap_or(image::Rgba([0; 4]))
        });
        let shown = Arc::new(super::draw::png(seen.width(), seen.height(), seen.into_raw())?);
        Some(Piece { xml, parts: vec![picture_part(1, "png", picture)], picture: shown, size: frame.size, fallback: None })
    }

    /// The size a box takes that has the equation alone in it, in points.
    pub fn boxed(&self, wide: f32) -> (f32, f32) {
        let own = self.drawn(wide, 1., 0).map_or((40., self.size * 1.4), |d| d.size);
        ((own.0 + 14.4).clamp(60., wide), own.1 + 7.2)
    }
}

/// The equations a drawing's words have, from the XML of a shape (`p:sp`,
/// `xdr:sp`, or the `mc:AlternateContent` round one), each as `Equation::read` has it.
pub fn in_shape(shape: &str) -> Vec<Equation> {
    let Some(doc) = xml::parse(shape.as_bytes()) else { return Vec::new() };
    let mut out = Vec::new();
    doc.root.each(&mut |e| {
        if e.is("m") && e.name != "m:m" && (e.child("oMath").is_some() || e.child("oMathPara").is_some()) {
            let mut text = String::new();
            e.write(&mut text);
            out.extend(Equation::read(&text));
        }
    });
    out
}

/// Pixels of a page's equation at `at`, cut to it.
pub(crate) fn shot(doc: &Document, laid: &wordcraft_layout::DocLayout, at: &wordcraft_doc::Pos, scale: f32, ink: u32, empty_too: bool) -> Option<Drawn> {
    /// Round the ink: a leaning letter goes past its own width.
    const ROUND: f32 = 2.;
    let (page, x, base, math) = laid.equation_geom(at, 0)?;
    let (w, h) = (math.width + 2. * ROUND, math.ascent + math.descent + 2. * ROUND);
    let mut how = wordcraft_render::RenderOptions::default();
    how.display.placeholders = empty_too;
    let made = wordcraft_render::render_area(doc, laid.pages.get(page)?, x - ROUND, base - math.ascent - ROUND, w, h, scale, &how);
    let mut picture = image::RgbaImage::from_raw(made.width, made.height, made.to_straight())?;
    for p in picture.pixels_mut() {
        // Off its white paper: as much ink as its darkest part says, and of the color that leaves it as it was over white.
        let least = p.0[..3].iter().copied().min().unwrap_or(255);
        let a = 255 - u32::from(least);
        if a == 0 {
            p.0 = [0; 4];
            continue;
        }
        let own = |c: u8| ((u32::from(c) + a - 255) * 255 / a).min(255) as u8;
        let c = [own(p.0[0]), own(p.0[1]), own(p.0[2])];
        // What is black is in the ink asked for; an equation in a color has it from its document.
        let c = if c.iter().all(|c| *c < 24) { [(ink >> 16) as u8, (ink >> 8) as u8, ink as u8] } else { c };
        p.0 = [c[0], c[1], c[2], a as u8];
    }
    Some(Drawn { picture, size: (w, h), base: math.ascent + ROUND })
}

/// A run's properties as a page has them, of those a drawing has.
fn worded(e: &xml::El) -> xml::El {
    let mut out = xml::El::new("w:rPr");
    let mut push = |name: &str, value: String| out.children.push(xml::Node::El(xml::El::new(name).with("w:val", value)));
    if let Some(c) = e.child("solidFill").and_then(|f| f.child("srgbClr")).and_then(|c| c.attr("val")) {
        push("w:color", c.into());
    }
    if let Some(sz) = e.attr("sz").and_then(|s| s.parse::<i64>().ok()) {
        push("w:sz", (sz / 50).to_string());
    }
    out
}

/// And as a drawing has them, of those a page has.
fn drawn_words(e: &xml::El, of: &Equation, upright: bool, bold: bool) -> xml::El {
    let val = |name: &str| e.child(name).and_then(|c| c.attr("w:val")).map(str::to_string);
    let sz = val("w:sz").and_then(|s| s.parse::<f32>().ok()).map_or(of.size, |s| s / 2.);
    let mut out = xml::El::new("a:rPr").with("lang", "en-US").with("sz", ((sz * 100.).round() as i64).to_string());
    if bold {
        out.set("b", "1");
    }
    out.set("i", if upright { "0" } else { "1" });
    if let Some(c) = val("w:color").filter(|c| c != "auto").or_else(|| of.color.map(|c| format!("{c:06X}"))) {
        out.children.push(xml::Node::Raw(format!("<a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill>")));
    }
    let face = e.child("rFonts").and_then(|f| f.attr("w:ascii")).unwrap_or("Cambria Math");
    out.children.push(xml::Node::Raw(if face == "Cambria Math" { FACE.into() } else { format!("<a:latin typeface=\"{face}\"/>") }));
    out
}

/// The things in a document's first paragraph.
fn objects(doc: &Document) -> Vec<InlineObject> {
    let Some(Block::Para(p)) = doc.body.first().map(|b| &**b) else { return Vec::new() };
    p.object_offsets().into_iter().filter_map(|at| p.object_at(at).cloned()).collect()
}

/// A document of this part alone, for the page's reader.
fn docx(body: &str) -> Vec<u8> {
    sample::document(body)
}

/// Whether two are the same equation, however each was written down.
pub fn same(a: &Equation, b: &Equation) -> bool {
    a.said() == b.said() && a.display == b.display
}

/// Whether an equation has a place still empty, which is not to be shown on a slide.
pub fn has_gaps(nodes: &[MNode]) -> bool {
    use wordcraft_doc::math_edit::{child, child_count};
    nodes.iter().any(|n| (0..child_count(n)).any(|i| child(n, i).is_some_and(|c| c.is_empty() || has_gaps(c))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_equation_is_written_as_powerpoint_writes_it_and_read_again() {
        for (text, display) in [("x=(-b±√(b^2-4ac))/2a", true), ("a^2+b^2=c^2", false), ("∑_(k=0)^n▒k", true)] {
            let was = Equation { display, size: 24., color: Some(0xC00000), ..Equation::linear(text) };
            let markup = was.markup();
            assert!(markup.starts_with(if display { "<m:oMathPara" } else { "<m:oMath " }), "{markup}");
            assert!(!markup.contains("w:") && markup.contains("<a:rPr") && markup.contains("Cambria Math"), "{markup}");
            assert!(markup.contains("sz=\"2400\"") && markup.contains("C00000"), "{markup}");
            let again = Equation::read(&markup).expect("not read");
            assert_eq!(again.said(), was.said());
            assert_eq!((again.display, again.size, again.color), (display, 24., Some(0xC00000)));
            // Not touched, it goes back in its own words.
            assert_eq!(again.markup(), markup);
        }
    }

    /// PowerPoint's own markup, with what this engine has no place for.
    #[test]
    fn an_equation_of_powerpoints_goes_back_as_it_was() {
        let own = r#"<a14:m xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><m:oMathPara xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:oMathParaPr><m:jc m:val="centerGroup"/></m:oMathParaPr><m:oMath><m:f><m:fPr><m:ctrlPr><a:rPr lang="en-US" sz="4000" i="1" smtClean="0"><a:latin typeface="Cambria Math" panose="02040503050406030204" pitchFamily="18" charset="0"/></a:rPr></m:ctrlPr></m:fPr><m:num><m:r><a:rPr lang="en-US" sz="4000" b="0" i="1" smtClean="0"><a:latin typeface="Cambria Math" panose="02040503050406030204" pitchFamily="18" charset="0"/></a:rPr><m:t>𝑎</m:t></m:r></m:num><m:den><m:r><a:rPr lang="en-US" sz="4000" b="0" i="1" smtClean="0"><a:latin typeface="Cambria Math" panose="02040503050406030204" pitchFamily="18" charset="0"/></a:rPr><m:t>𝑏</m:t></m:r></m:den></m:f></m:oMath></m:oMathPara></a14:m>"#;
        let read = Equation::read(own).unwrap();
        assert_eq!(read.size, 40.);
        assert!(read.display && matches!(read.math.nodes[..], [MNode::Frac { .. }]), "{:?}", read.math.nodes);
        assert!(own.contains(&read.markup()));
        assert!(read.markup().contains("smtClean"));
        let shape = format!("<mc:AlternateContent xmlns:mc=\"x\"><mc:Choice Requires=\"a14\"><p:sp><p:txBody><a:p>{own}</a:p></p:txBody></p:sp></mc:Choice><mc:Fallback/></mc:AlternateContent>");
        assert_eq!(in_shape(&shape).len(), 1);
    }

    #[test]
    fn an_equation_is_drawn_in_the_ink_asked_for() {
        let e = Equation::linear("a/b");
        let drawn = e.drawn(400., 2., 0x3366CC).unwrap();
        let ink = drawn.picture.pixels().filter(|p| p.0[3] > 200).map(|p| &p.0[..3]).collect::<std::collections::HashSet<_>>();
        assert!(ink.contains(&[0x33, 0x66, 0xCC][..]), "{ink:?}");
        assert!(drawn.size.0 > 5. && drawn.base > 0. && drawn.base < drawn.size.1);
        let red = Equation { color: Some(0xC00000), ..e }.drawn(400., 2., 0).unwrap();
        assert!(red.picture.pixels().any(|p| p.0 == [0xC0, 0, 0, 255]));
        assert!(Equation::default().drawn(400., 1., 0).is_none());
    }

    #[test]
    fn a_box_of_an_equation_is_in_a_deck_and_a_sheet() {
        let e = Equation::linear("e^iπ+1=0");
        let theme = Theme::default();
        let (w, h) = e.boxed(400.);
        for home in [Home::Slide, Home::Sheet] {
            let frame = Frame { home, id: 4, name: "TextBox 3".into(), alt: e.said(), at: (100., 100.), size: (w, h) };
            let piece = e.piece(&frame, &theme).unwrap();
            assert_eq!(piece.parts.len(), 1);
            let bytes = if home == Home::Slide { sample::deck(&theme, (960., 540.), &[vec![piece]]) } else { sample::sheet(&theme, &[piece], &[(100., 100.)]) };
            let files = sample::read(&bytes);
            let xml = String::from_utf8_lossy(&files[if home == Home::Slide { "ppt/slides/slide1.xml" } else { "xl/drawings/drawing1.xml" }]).into_owned();
            roxmltree::Document::parse(&xml).unwrap();
            let read = in_shape(&xml);
            assert_eq!(read.len(), 1);
            assert!(same(&read[0], &e), "{} is not {}", read[0].said(), e.said());
            if home == Home::Slide {
                let deck = deckcraft_pptx::import(&bytes).unwrap();
                let words = deck.slides[0].shapes[0].text.as_ref().unwrap();
                assert!(words.paragraphs[0].runs.iter().any(|r| matches!(&r.kind, deckcraft_model::text::RunKind::Math { omml } if omml.contains("oMath"))));
            }
        }
    }
}
