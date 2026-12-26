//! What a drawing read from a file says of its looks beyond the fields of the model: its outline by name, a fill of several colors, dashes, a frame's style, the room round its text, a link. (Studio addition.)

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::graphic::Embedded;
use crate::{InlineObject, TextBody};

/// A drawing's own markup, written back wherever what the model has of it is as it was read.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    /// Its properties (`pic:spPr`, `wps:spPr`).
    pub props: Option<Arc<Embedded>>,
    /// How a picture fills its frame (`pic:blipFill`), where it says more than which picture and what is cropped.
    pub fill: Option<Arc<Embedded>>,
    /// The theme's looks it has (`wps:style`), and how its text stands in it (`wps:bodyPr`).
    pub style: Option<String>,
    pub body: Option<String>,
    /// What a press on it opens (`a:hlinkClick`).
    pub click: Option<Arc<Embedded>>,
    /// The object and its text's place as they were read.
    pub like: Box<InlineObject>,
    pub text: TextBody,
}

/// A drawing of a kind the model has none of, shown by the picture the file gives for a program that does not know it: ink, a 3D model. It is an [`InlineObject::Image`] to all that places it, turns it and draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Other {
    /// What a program has to know to read it, the prefix of its namespace (`wpi`, `am3d`), and that namespace.
    pub requires: String,
    pub space: String,
    /// The `a:graphic` for one that does.
    pub graphic: Arc<Embedded>,
    /// How far the picture goes past the drawing's own frame (left, top, right, bottom, points): ink is as wide as its pen and its frame as its points.
    pub over: [f32; 4],
    /// All of it as it was read, both ways it is drawn, and the object it was then.
    pub whole: Option<(Arc<Embedded>, Box<InlineObject>)>,
}

impl Other {
    pub fn is_ink(&self) -> bool {
        self.requires == "wpi"
    }
}

impl InlineObject {
    pub fn other(&self) -> Option<&Arc<Other>> {
        match self {
            InlineObject::Image { float, .. } => float.other.as_ref(),
            _ => None,
        }
    }

    pub fn is_ink(&self) -> bool {
        self.other().is_some_and(|o| o.is_ink())
    }
}

/// An outline by its name in DrawingML (`a:prstGeom/@prst`) with its guides (`a:avLst`), of a shape whose [`crate::ShapeKind`] is only the nearest of the model's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preset {
    pub name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<(String, i64)>,
}

impl Preset {
    pub fn new(name: &str) -> Preset {
        Preset { name: name.into(), guides: Vec::new() }
    }

    /// The guides by their number: `adj` and `adj1` are the first.
    pub fn values(&self, usual: &[f64]) -> Vec<f64> {
        let mut out = usual.to_vec();
        for (name, v) in &self.guides {
            let Some(n) = name.strip_prefix("adj") else { continue };
            let i = if n.is_empty() { 0 } else { n.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).unwrap_or(usize::MAX) };
            if i < 16 {
                if out.len() <= i {
                    out.resize(i + 1, 0.0);
                }
                out[i] = *v as f64;
            }
        }
        out
    }
}
