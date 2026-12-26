//! Every shape Word has, by its name in the file: the engine's own model has nine of them, and the rest are its nearest one with the name beside it (`ShapeExtra::preset`). And what a hand does to one: its yellow dots, and the dot over it that turns it.

use wordcraft_doc::drawn::Preset;
use wordcraft_doc::para::ShapeKind;
use wordcraft_doc::{InlineObject, PartKind, StoryRef};
use wordcraft_engine::cmd::objects::selected;
use wordcraft_engine::{p, CmdError, CmdResult, CommandSpec, Session};
use wordcraft_layout::display::preset_geometry;
use wordcraft_layout::preset::{adjust_defaults, Handle};

use super::*;
use crate::shapes::size_of;

pub(super) fn specs() -> Vec<CommandSpec> {
    let shape = |s: &Session| if matches!(selected(s), Some((_, InlineObject::Shape { .. }))) { None } else { Some("select a shape first") };
    vec![
        CommandSpec::new("insert.shape", "Shapes", "Insert › Illustrations", insert).params(r#"{"kind": string (Word's name for it in a file, or the engine's), "width"?, "height"?, "arrow"?, …}"#),
        CommandSpec::new("shape.change", "Change Shape", "Shape Format › Insert Shapes", |s, v| {
            let name = p::str(v, "kind").unwrap_or("rect").to_string();
            let (kind, preset) = known(&name)?;
            on_shape(s, |o| {
                let InlineObject::Shape { kind: own, freeform, extra, story, .. } = o else { return };
                // One with words in it stays a box of words where it is a plain one.
                *own = if story.is_some() && kind == ShapeKind::Rectangle { ShapeKind::TextBox } else { kind };
                (*freeform, extra.preset) = (None, preset.clone());
            })
        })
        .params(r#"{"kind": string}"#)
        .when(shape),
        CommandSpec::new("shape.words", "Add Text", "Shape Format › Insert Shapes", |s, _| {
            let (_, o) = selected(s).ok_or_else(|| CmdError::Disabled("select a shape first".into()))?;
            let InlineObject::Shape { kind, story, fill, .. } = o else { return Err(CmdError::Disabled("select a shape first".into())) };
            let id = match story {
                Some(id) => id,
                None if kind.is_open() || kind == ShapeKind::Freeform => return Err(CmdError::Disabled("there is no room in it".into())),
                None => {
                    // As Word begins them: in the middle, white on a dark ground.
                    let dark = fill.is_some_and(|c| u32::from(c.0) * 3 + u32::from(c.1) * 6 + u32::from(c.2) < 1400);
                    let props = wordcraft_doc::props::CharProps { color: dark.then_some(wordcraft_doc::props::TextColor::Rgb(wordcraft_doc::props::Rgb::WHITE)), ..Default::default() };
                    let mut para = wordcraft_doc::Paragraph::with_text("", props);
                    para.props.align = Some(wordcraft_doc::props::Align::Center);
                    let id = s.doc.add_part(PartKind::TextBox, vec![wordcraft_doc::para_block(para)]);
                    if let Some(part) = s.doc.parts.get_mut(&id) {
                        part.body.anchor = wordcraft_doc::props::VAlign::Center;
                    }
                    on_shape(s, |o| {
                        if let InlineObject::Shape { kind, story, .. } = o {
                            *story = Some(id);
                            if *kind == ShapeKind::Rectangle {
                                *kind = ShapeKind::TextBox;
                            }
                        }
                    })?;
                    id
                }
            };
            s.sel = wordcraft_engine::Selection::caret(s.doc.start_of(StoryRef::Part(id)));
            Ok(json!({}))
        })
        .when(shape),
        CommandSpec::new("shape.adjust", "Edit Points", "Shape Format › Insert Shapes", |s, v| {
            let (i, to) = (p::req_f32(v, "index")? as usize, p::req_f32(v, "value")?);
            on_shape(s, |o| {
                let Some(mut preset) = preset_of(o) else { return };
                let usual = adjust_defaults(&preset.name);
                let mut values = preset.values(usual);
                if let Some(v) = values.get_mut(i) {
                    *v = f64::from(to);
                }
                let one = usual.len() == 1;
                let rest: Vec<(String, i64)> = preset.guides.iter().filter(|g| !g.0.starts_with("adj")).cloned().collect();
                preset.guides = values.iter().enumerate().map(|(i, v)| (if one { "adj".into() } else { format!("adj{}", i + 1) }, v.round() as i64)).chain(rest).collect();
                if let InlineObject::Shape { extra, .. } = o {
                    extra.preset = Some(preset);
                }
            })
        })
        .params(r#"{"index": n, "value": number}"#)
        .when(shape),
    ]
}

/// The model's kind for a name, and the name where the kind does not say it.
fn known(name: &str) -> Result<(ShapeKind, Option<Preset>), CmdError> {
    if let Ok(kind) = serde_json::from_value::<ShapeKind>(json!(name)) {
        // `line`, `ellipse`, `triangle`, `diamond` and `heart` are the same in both.
        return Ok((kind, None));
    }
    if wordcraft_layout::preset::info(name).is_none() {
        return Err(CmdError::Params(format!("no shape `{name}`")));
    }
    let (kind, same) = wordcraft_docx::nearest_kind(name);
    Ok((kind, (!same).then(|| Preset::new(name))))
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::str(v, "kind").unwrap_or("rect").to_string();
    let (kind, preset) = known(&name)?;
    let mut with = v.clone();
    with["kind"] = json!(kind);
    let (w, h) = size_of(&name);
    for (key, by) in [("width", w), ("height", h)] {
        if with.get(key).is_none() && kind != ShapeKind::Line {
            with[key] = json!(by);
        }
    }
    if name == "straightConnector1" && with.get("arrow").is_none() {
        with["arrow"] = json!("end");
    }
    let run = wordcraft_engine::cmd::registry().get("insert.shape").map(|spec| spec.run).ok_or_else(|| CmdError::Failed("no shapes".into()))?;
    let done = run(s, &with)?;
    if preset.is_some() {
        // Lines that are bent hold nothing, as Word puts them in.
        let bare = ["arc", "bracketPair", "bracePair", "leftBracket", "rightBracket", "leftBrace", "rightBrace"].contains(&name.as_str()) && v.get("fill").is_none();
        on_shape(s, |o| {
            if let InlineObject::Shape { extra, fill, .. } = o {
                extra.preset = preset.clone();
                if bare {
                    *fill = None;
                }
            }
        })?;
    }
    Ok(done)
}

/// The chosen shape, changed.
fn on_shape(s: &mut Session, f: impl Fn(&mut InlineObject)) -> CmdResult {
    let (at, _) = selected(s).ok_or_else(|| CmdError::Disabled("select a shape first".into()))?;
    let para = s.doc.para_mut(at.story, &at.path)?;
    let i = para.object_offsets().into_iter().position(|o| o == at.off).ok_or_else(|| CmdError::Disabled("select a shape first".into()))?;
    if let Some(o) = para.objects.get_mut(i) {
        f(o);
    }
    para.touch();
    Ok(json!({}))
}

/// The outline of a shape by name, whichever of the two says it; none for one drawn by points.
fn preset_of(o: &InlineObject) -> Option<Preset> {
    let InlineObject::Shape { kind, extra, .. } = o else { return None };
    extra.preset.clone().or_else(|| match kind {
        ShapeKind::RoundedRectangle => Some(Preset::new("roundRect")),
        ShapeKind::Arrow => Some(Preset::new("rightArrow")),
        ShapeKind::Star => Some(Preset::new("star5")),
        ShapeKind::Triangle => Some(Preset::new("triangle")),
        _ => None,
    })
}

impl WordPane {
    /// The yellow dots of the chosen shape, in its own frame.
    pub(super) fn dots(&self) -> Vec<Handle> {
        let Some((_, o)) = wordcraft_engine::cmd::objects::object_selection(&self.session) else { return Vec::new() };
        let Some((w, h, _)) = o.frame() else { return Vec::new() };
        preset_of(o).and_then(|p| preset_geometry(&p, w, h)).map(|g| g.handles).unwrap_or_default()
    }

    pub(super) fn drop_shapes(&mut self, under: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let now = match wordcraft_engine::cmd::objects::object_selection(&self.session) {
            Some((_, InlineObject::Shape { extra, .. })) if under == "word-shape-change" => extra.preset.as_ref().map(|p| p.name.clone().into()),
            _ => None,
        };
        self.drop(under, crate::shapes::gallery(now, under == "word-shape", window), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::super::own;
    use serde_json::json;
    use wordcraft_doc::InlineObject;

    /// Every one of Word's is put in, is in the file by its name, and is drawn; and its dots move it.
    #[test]
    fn every_shape_is_in_the_file() {
        let mut s = own::session(wordcraft_doc::Document::new());
        let names: Vec<&str> = crate::shapes::ALL.iter().flat_map(|(_, all)| all.iter().map(|a| a.0)).collect();
        for name in &names {
            s.run("insert.shape", &json!({ "kind": name })).unwrap_or_else(|e| panic!("{name}: {e}"));
            s.run("select.collapse", &json!({"end": true})).unwrap();
            s.run("text.insert", &json!({"text": " "})).unwrap();
        }
        s.run("insert.shape", &json!({"kind": "wedgeRectCallout"})).unwrap();
        s.run("shape.adjust", &json!({"index": 0, "value": 60000})).unwrap();
        let bytes = wordcraft_docx::write(&s.doc).unwrap();
        crate::office_faces::leave("every shape", "docx", &bytes);
        let xml = { use std::io::Read as _; let mut t = String::new(); zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap().by_name("word/document.xml").unwrap().read_to_string(&mut t).unwrap(); t };
        for name in &names {
            assert!(xml.contains(&format!("prst=\"{name}\"")), "{name}");
        }
        assert!(xml.contains("<a:gd name=\"adj1\" fmla=\"val 60000\"/>"));
        let doc = wordcraft_docx::read(&bytes).unwrap();
        let own = |d: &wordcraft_doc::Document| d.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.clone()).map(|o| match o { InlineObject::Shape { kind, extra, w, h, .. } => (kind, extra.preset, w, h), _ => panic!() }).collect::<Vec<_>>();
        assert_eq!(own(&doc), own(&s.doc));
    }

    /// Words in a shape turn with it, in the window, on paper and in Word; those told to stand upright do not.
    #[test]
    fn words_turn_with_their_shape() {
        let made = |degrees: i64, upright: bool| {
            let mut s = own::session(wordcraft_doc::Document::new());
            s.run("insert.shape", &json!({"kind": "rect"})).unwrap();
            s.run("arrange.bounds", &json!({"width": 200, "height": 200})).unwrap();
            s.run("shape.fill", &json!({"color": "FFFFFF"})).unwrap();
            s.run("shape.words", &json!({})).unwrap();
            s.run("format.color", &json!({"color": "FF0000"})).unwrap();
            s.run("text.insert", &json!({"text": "Words that turn"})).unwrap();
            let wordcraft_doc::StoryRef::Part(id) = s.sel.focus.story else { panic!("in the shape") };
            s.doc.parts.get_mut(&id).unwrap().body.upright = upright;
            let at = s.doc.start_of(wordcraft_doc::StoryRef::Body);
            s.sel = super::super::several::chosen_whole(&at);
            s.run("arrange.rotation", &json!({"degrees": degrees})).unwrap();
            wordcraft_docx::read(&wordcraft_docx::write(&s.doc).unwrap()).unwrap()
        };
        // How wide and how tall the red of the letters stands.
        let red = |doc: &wordcraft_doc::Document| {
            let laid = wordcraft_layout::layout(doc, &mut wordcraft_layout::LayoutCache::new(), &Default::default());
            let shot = wordcraft_render::render_area(doc, &laid.pages[0], 0., 0., 612., 500., 1., &Default::default());
            let (mut x, mut y) = ((u32::MAX, 0), (u32::MAX, 0));
            for (i, p) in shot.pixels.chunks_exact(4).enumerate().filter(|(_, p)| p[0] > 200 && p[1] < 90 && p[2] < 90) {
                let _ = p;
                let (px, py) = (i as u32 % shot.width, i as u32 / shot.width);
                (x, y) = ((x.0.min(px), x.1.max(px)), (y.0.min(py), y.1.max(py)));
            }
            (x.1.saturating_sub(x.0), y.1.saturating_sub(y.0))
        };
        let (level, up, held) = (red(&made(0, false)), red(&made(90, false)), red(&made(90, true)));
        assert!(level.0 > 3 * level.1 && level.0 > 40, "{level:?}");
        assert!(up.1 > 3 * up.0, "{up:?}");
        assert!(held.0 > 3 * held.1, "{held:?}");
        crate::office_faces::leave("words turned", "docx", &wordcraft_docx::write(&made(30, false)).unwrap());
        crate::office_faces::leave("words upright", "docx", &wordcraft_docx::write(&made(30, true)).unwrap());
    }
}
