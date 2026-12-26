//! Watermarks: words or a picture behind the text of every page. (Studio addition.)
//!
//! Word keeps one in the headers, a shape of its older drawing language (VML) known by its name, one
//! in each header a page can show. Here it is a picture or a box of letters standing in the same
//! paragraph, its markup kept beside it (`InlineObject::is_watermark`), so what is written is what
//! Word writes, and Word's own Remove Watermark finds it.

use std::collections::BTreeSet;
use std::sync::Arc;

use wordcraft_doc::connector::ShapeExtra;
use wordcraft_doc::graphic::{Embedded, EmbeddedRef};
use wordcraft_doc::para::{Anchor, Float, FloatAlign, ShapeKind, Wrap, OBJ};
use wordcraft_doc::props::{Align, CharProps, LineSpacing, Rgb, TextColor};
use wordcraft_doc::wordart::{TextEffects, TextFill, TextWarp};
use wordcraft_doc::{Document, InlineObject, Paragraph, PartKind, StoryRef, WATERMARK_PICTURE, WATERMARK_WORDS, para_block};

use crate::package::{EMBEDDED_PARTS, EmbeddedManifest, EmbeddedPart, rt};
use crate::xml::{El, Node, esc, parse};

/// What a watermark is.
#[derive(Clone, Debug, PartialEq)]
pub enum Watermark {
    Words {
        text: String,
        font: String,
        /// None: as large as its room.
        size: Option<f32>,
        color: Rgb,
        semitransparent: bool,
        diagonal: bool,
    },
    Picture {
        washout: bool,
    },
}

/// `t136`, letters over a box, and `t75`, a picture: Word names a shape's type before the shape.
const WORDS_TYPE: &str = r##"<v:shapetype id="_x0000_t136" coordsize="21600,21600" o:spt="136" adj="10800" path="m@7,l@8,m@5,21600l@6,21600e"><v:formulas><v:f eqn="sum #0 0 10800"/><v:f eqn="prod #0 2 1"/><v:f eqn="sum 21600 0 @1"/><v:f eqn="sum 0 0 @2"/><v:f eqn="sum 21600 0 @3"/><v:f eqn="if @0 @3 0"/><v:f eqn="if @0 21600 @1"/><v:f eqn="if @0 0 @2"/><v:f eqn="if @0 @4 21600"/><v:f eqn="mid @5 @6"/><v:f eqn="mid @8 @5"/><v:f eqn="mid @7 @8"/><v:f eqn="mid @6 @7"/><v:f eqn="sum @6 0 @5"/></v:formulas><v:path textpathok="t" o:connecttype="custom" o:connectlocs="@9,0;@10,10800;@11,21600;@12,10800" o:connectangles="270,180,90,0"/><v:textpath on="t" fitshape="t"/><v:handles><v:h position="#0,bottomRight" xrange="6629,14971"/></v:handles><o:lock v:ext="edit" text="t" shapetype="t"/></v:shapetype>"##;
const PICTURE_TYPE: &str = r##"<v:shapetype id="_x0000_t75" coordsize="21600,21600" o:spt="75" o:preferrelative="t" path="m@4@5l@4@11@9@11@9@5xe" filled="f" stroked="f"><v:stroke joinstyle="miter"/><v:formulas><v:f eqn="if lineDrawn pixelLineWidth 0"/><v:f eqn="sum @0 1 0"/><v:f eqn="sum 0 0 @1"/><v:f eqn="prod @2 1 2"/><v:f eqn="prod @3 21600 pixelWidth"/><v:f eqn="prod @3 21600 pixelHeight"/><v:f eqn="sum @0 0 1"/><v:f eqn="prod @6 1 2"/><v:f eqn="prod @7 21600 pixelWidth"/><v:f eqn="sum @8 21600 0"/><v:f eqn="prod @7 21600 pixelHeight"/><v:f eqn="sum @10 21600 0"/></v:formulas><v:path o:extrusionok="f" gradientshapeok="t" o:connecttype="rect"/><o:lock v:ext="edit" aspectratio="t"/></v:shapetype>"##;
const NAMES: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office""#;

/// A share as VML writes it: `.5`, `50%`, or 65536ths with an `f` after them.
pub(crate) fn share(v: &str) -> Option<f32> {
    let v = v.trim();
    let of = |v: &str, by: f32| v.trim().parse::<f32>().ok().map(|x| x / by);
    let v = if let Some(f) = v.strip_suffix('f') { of(f, 65_536.0) } else if let Some(p) = v.strip_suffix('%') { of(p, 100.0) } else { of(v, 1.0) };
    v.filter(|x| x.is_finite()).map(|x| x.clamp(0.0, 1.0))
}

/// The text of a shape of letters as a box's story: one line in the middle, small enough for the
/// box not to part it. It is drawn over the whole box whatever its size.
pub(crate) fn letters(doc: &mut Document, text: &str, font: Option<String>, color: Rgb, opacity: f32, (bold, italic): (bool, bool), (w, h): (f32, f32)) -> u32 {
    let wide: f32 = text.chars().map(|c| if c as u32 > 0x2E80 { 1.1 } else { 0.85 }).sum();
    let size = (h * 0.6).min((w - 18.0) / wide.max(1.0)).clamp(4.0, 400.0).round();
    let fill = (opacity < 1.0).then(|| Box::new(TextEffects { fill: Some(TextFill::Solid { color, transparency: (1.0 - opacity) * 100.0 }), ..Default::default() }));
    let chr = CharProps { font, size: Some(size), color: Some(TextColor::Rgb(color)), bold: bold.then_some(true), italic: italic.then_some(true), text_effects: fill, no_proof: Some(true), ..Default::default() };
    let mut p = Paragraph::with_text(&text.replace(['\n', '\r'], " "), chr);
    p.props.align = Some(Align::Center);
    (p.props.space_before, p.props.space_after, p.props.line_spacing) = (Some(0.0), Some(0.0), Some(LineSpacing::Multiple(1.0)));
    (p.props.indent_left, p.props.indent_right, p.props.indent_first) = (Some(0.0), Some(0.0), Some(0.0));
    doc.add_part(PartKind::TextBox, vec![para_block(p)])
}

/// The markup of a shape of letters with what its box says now.
pub(crate) fn saying(src: &Embedded, words: Option<&str>) -> Embedded {
    let changed = || {
        let words = words.map(str::trim).filter(|w| !w.is_empty())?;
        let mut root = parse(src.xml.as_bytes()).ok()?;
        fn path(e: &mut El) -> Option<&mut El> {
            if e.name == "v:textpath" && e.attrs.iter().any(|(k, _)| k == "string") {
                return Some(e);
            }
            e.kids.iter_mut().find_map(|k| if let Node::El(c) = k { path(c) } else { None })
        }
        let (_, was) = path(&mut root)?.attrs.iter_mut().find(|(k, _)| k == "string")?;
        if was.trim() == words {
            return None;
        }
        *was = words.to_string();
        Some(Embedded { xml: with_names(&root), refs: src.refs.clone() })
    };
    changed().unwrap_or_else(|| src.clone())
}

fn with_names(root: &El) -> String {
    let xml = root.to_xml();
    let rest = xml.get(1 + root.name.len()..).unwrap_or("");
    let names: String = crate::xml::NAMESPACES.iter().map(|(p, u)| format!(" xmlns:{p}=\"{}\"", esc(u))).collect();
    format!("<{}{names}{rest}", root.name)
}

fn float(diagonal: bool) -> Float {
    Float { wrap: Wrap::BehindText, h_rel: Anchor::Margin, v_rel: Anchor::Margin, h_align: Some(FloatAlign::Center), v_align: Some(FloatAlign::Center), rot: if diagonal { 315.0 } else { 0.0 }, ..Float::default() }
}

fn place(w: f32, h: f32, diagonal: bool) -> String {
    let pt = |v: f32| format!("{}", (v * 100.0).round() / 100.0);
    format!(
        "position:absolute;margin-left:0;margin-top:0;width:{}pt;height:{}pt;{}z-index:-251658752;mso-position-horizontal:center;mso-position-horizontal-relative:margin;mso-position-vertical:center;mso-position-vertical-relative:margin",
        pt(w),
        pt(h),
        if diagonal { "rotation:315;" } else { "" }
    )
}

/// How large words that fill their room are, `room` wide: a letter of the alphabet a third as wide
/// as it is tall, one of Chinese as wide, and slanted, corner to corner in the room.
pub fn filling(text: &str, room: f32, diagonal: bool) -> (f32, f32) {
    let wide: f32 = text.trim().chars().map(|c| if c as u32 > 0x2E80 { 1.0 } else { 1.0 / 3.0 }).sum::<f32>().max(1.0);
    if diagonal {
        let h = room * 1.41 / (wide + 1.0);
        (h * wide, h)
    } else {
        (room, room / wide)
    }
}

/// Puts a watermark in every header a page can show, in the place of the one there was; `size` is how
/// large it stands on a page. A picture's bytes come with it, and what it is shown as where that is
/// another picture (washed out).
pub fn set(doc: &mut Document, mark: &Watermark, (w, h): (f32, f32), picture: Option<(&[u8], &str, String)>) -> bool {
    let part = match (mark, &picture) {
        (Watermark::Picture { .. }, Some((bytes, ext, _))) => Some(add_part(doc, bytes, ext)),
        (Watermark::Picture { .. }, None) => return false,
        _ => None,
    };
    remove(doc);
    for (i, header) in headers(doc).into_iter().enumerate() {
        // The numbers Word gives the shapes of its headers begin here.
        let spid = 2049 + i;
        let o = match mark {
            Watermark::Words { text, font, size, color, semitransparent, diagonal } => {
                let opacity = if *semitransparent { 0.5 } else { 1.0 };
                let story = letters(doc, text, Some(font.clone()), *color, opacity, (false, false), (w, h));
                let points = size.map_or("1".to_string(), |s| format!("{}", (s * 10.0).round() / 10.0));
                let xml = format!(
                    r##"<w:pict {NAMES}>{WORDS_TYPE}<v:shape id="{WATERMARK_WORDS}{spid}" o:spid="_x0000_s{spid}" type="#_x0000_t136" alt="" style="{}" o:allowincell="f" fillcolor="#{}" stroked="f">{}<v:textpath style="font-family:&quot;{}&quot;;font-size:{points}pt" string="{}"/></v:shape></w:pict>"##,
                    place(w, h, *diagonal),
                    color.hex().to_ascii_lowercase(),
                    if *semitransparent { r#"<v:fill opacity=".5"/>"# } else { "" },
                    esc(font).replace('"', ""),
                    esc(text),
                );
                let vml = Some(Arc::new(Embedded { xml, refs: Vec::new() }));
                let extra = ShapeExtra { warp: TextWarp::new("textPlain"), vml, ..Default::default() };
                InlineObject::Shape { kind: ShapeKind::TextBox, w, h, fill: None, stroke: None, stroke_width: 0.0, float: float(*diagonal), story: Some(story), freeform: None, effects: Default::default(), extra }
            }
            Watermark::Picture { washout } => {
                let (Some((_, _, shown)), Some(target)) = (&picture, &part) else { return false };
                let xml = format!(
                    r##"<w:pict {NAMES}>{PICTURE_TYPE}<v:shape id="{WATERMARK_PICTURE}{spid}" o:spid="_x0000_s{spid}" type="#_x0000_t75" alt="" style="{}" o:allowincell="f"><v:imagedata r:id="rId1" o:title=""{}/></v:shape></w:pict>"##,
                    place(w, h, false),
                    if *washout { r#" gain="19661f" blacklevel="22938f""# } else { "" },
                );
                let refs = vec![EmbeddedRef { id: "rId1".into(), kind: rt::IMAGE.into(), target: target.clone(), external: false }];
                InlineObject::Image { media: shown.clone(), w, h, alt: String::new(), float: float(false), crop: [0.0; 4], ole: Some(Arc::new(Embedded { xml, refs })) }
            }
        };
        let story = StoryRef::Part(header);
        let first = doc.para_paths(story).into_iter().find(|p| p.depth() == 0);
        let at = match first {
            Some(path) => path,
            None => {
                if let Ok(blocks) = doc.story_mut(story) {
                    blocks.push(para_block(Paragraph::new().styled("Header")));
                }
                match doc.para_paths(story).into_iter().find(|p| p.depth() == 0) {
                    Some(path) => path,
                    None => continue,
                }
            }
        };
        if let Ok(p) = doc.para_mut(story, &at) {
            let _ = p.insert_object(0, o, &CharProps { no_proof: Some(true), ..Default::default() });
            p.touch();
        }
    }
    true
}

/// The bytes of a picture as a part of the package the markup points at.
fn add_part(doc: &mut Document, bytes: &[u8], ext: &str) -> String {
    let mut manifest = doc.passthrough.get(EMBEDDED_PARTS).map(|m| EmbeddedManifest::parse(m)).unwrap_or_default();
    let same = manifest.parts.keys().find(|k| k.starts_with("word/media/") && doc.passthrough.get(*k).is_some_and(|b| b.as_slice() == bytes)).cloned();
    same.unwrap_or_else(|| {
        let name = (1..).map(|n| format!("word/media/watermark{n}.{ext}")).find(|n| !doc.passthrough.contains_key(n)).unwrap_or_default();
        let content_type = if ext == "jpeg" || ext == "jpg" { "image/jpeg" } else { "image/png" }.to_string();
        manifest.parts.insert(name.clone(), EmbeddedPart { content_type, rels: Vec::new() });
        doc.passthrough.insert(name.clone(), Arc::new(bytes.to_vec()));
        doc.passthrough.insert(EMBEDDED_PARTS.into(), Arc::new(manifest.to_bytes()));
        name
    })
}

/// Every header a page of the document can show, those it lacks made: a section with none of a kind
/// shows the one before it.
fn headers(doc: &mut Document) -> Vec<u32> {
    let even = doc.settings.even_odd_headers;
    let sections: Vec<(usize, bool, [Option<u32>; 3])> = doc.sections().into_iter().map(|(end, s)| (end, s.title_page, [s.headers.default, s.headers.first, s.headers.even])).collect();
    let mut seen = [false; 3];
    let mut out = BTreeSet::new();
    let mut order = Vec::new();
    for (end, title, has) in sections {
        for (kind, wanted) in [true, title, even].into_iter().enumerate() {
            if let Some(id) = has[kind] {
                seen[kind] = true;
                if (wanted || kind == 0) && out.insert(id) {
                    order.push(id);
                }
            } else if wanted && !seen[kind] {
                let id = doc.add_part(PartKind::Header, vec![para_block(Paragraph::new().styled("Header"))]);
                let set = &mut doc.section_mut(end).headers;
                *(match kind {
                    0 => &mut set.default,
                    1 => &mut set.first,
                    _ => &mut set.even,
                }) = Some(id);
                seen[kind] = true;
                out.insert(id);
                order.push(id);
            }
        }
    }
    order
}

/// Where each watermark stands.
fn places(doc: &Document) -> Vec<(StoryRef, wordcraft_doc::Path, usize)> {
    let parts = doc.parts.iter().filter(|(_, p)| matches!(p.kind, PartKind::Header | PartKind::Footer)).map(|(id, _)| StoryRef::Part(*id));
    let mut out = Vec::new();
    for story in parts {
        for path in doc.para_paths(story) {
            let Some(p) = doc.para(story, &path) else { continue };
            out.extend(p.object_offsets().into_iter().filter(|off| p.object_at(*off).is_some_and(InlineObject::is_watermark)).map(|off| (story, path.clone(), off)));
        }
    }
    out
}

/// Takes every watermark out of the headers. Whether there was one.
pub fn remove(doc: &mut Document) -> bool {
    let all = places(doc);
    for (story, path, off) in all.iter().rev() {
        if let Ok(p) = doc.para_mut(*story, path) {
            let _ = p.delete(*off, off + OBJ.len_utf8());
            p.touch();
        }
    }
    doc.prune_text_boxes();
    !all.is_empty()
}

/// The document's watermark and how large it stands: the first there is.
pub fn of(doc: &Document) -> Option<(Watermark, (f32, f32))> {
    let (story, path, off) = places(doc).into_iter().next()?;
    let o = doc.para(story, &path)?.object_at(off)?;
    let (w, h, float) = o.frame()?;
    let src = match o {
        InlineObject::Image { ole, .. } => ole.as_deref()?,
        InlineObject::Shape { extra, .. } => extra.vml.as_deref()?,
        _ => return None,
    };
    let root = parse(src.xml.as_bytes()).ok()?;
    if let Some(img) = root.find("v:imagedata") {
        return Some((Watermark::Picture { washout: img.attr("gain").is_some() || img.attr("blacklevel").is_some() }, (w, h)));
    }
    let shape = root.els().find(|e| e.name == "v:shape")?;
    let path = shape.child("v:textpath")?;
    let look = |key: &str| path.attr("style").unwrap_or("").split(';').filter_map(|d| d.split_once(':')).find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().trim_matches(['"', '\'']).to_string());
    let story = o.text_box().map(StoryRef::Part)?;
    let text = doc.plain_text(story);
    let color = doc.para_at(&doc.start_of(story)).and_then(|p| p.props_at(0).color);
    Some((
        Watermark::Words {
            text,
            font: look("font-family").unwrap_or_default(),
            size: look("font-size").and_then(|s| s.trim_end_matches("pt").parse::<f32>().ok()).filter(|s| *s > 1.0),
            color: if let Some(TextColor::Rgb(c)) = color { c } else { Rgb(0xC0, 0xC0, 0xC0) },
            semitransparent: shape.child("v:fill").and_then(|f| f.attr("opacity")).and_then(share).is_some_and(|o| o < 1.0),
            diagonal: float.rot != 0.0,
        },
        (w, h),
    ))
}

/// The pictures of watermarks that are shown washed out: which picture of the document's each shows.
pub fn washed(doc: &Document) -> Vec<String> {
    let mut out = Vec::new();
    for (story, path, off) in places(doc) {
        if let Some(InlineObject::Image { media, ole: Some(o), .. }) = doc.para(story, &path).and_then(|p| p.object_at(off))
            && o.xml.contains("blacklevel=")
            && !out.contains(media)
        {
            out.push(media.clone());
        }
    }
    out
}

/// Shows another picture in the place of one of a watermark's; the file's own is not touched.
pub fn show(doc: &mut Document, was: &str, now: &str) {
    for (story, path, off) in places(doc) {
        if let Ok(p) = doc.para_mut(story, &path) {
            if let Some(InlineObject::Image { media, .. }) = p.object_at_mut(off)
                && media == was
            {
                *media = now.to_string();
            }
            p.touch();
        }
    }
}

/// The bytes of the picture a watermark is of, and what they are.
pub fn picture(doc: &Document) -> Option<(Arc<Vec<u8>>, String)> {
    let (story, path, off) = places(doc).into_iter().next()?;
    let InlineObject::Image { ole: Some(o), .. } = doc.para(story, &path)?.object_at(off)? else { return None };
    let target = &o.refs.first()?.target;
    Some((doc.passthrough.get(target)?.clone(), target.rsplit('.').next().unwrap_or("png").to_string()))
}
