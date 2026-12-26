//! (Studio addition.) A text frame (`w:framePr`, ECMA-376 Part 1 §17.3.1.11): paragraphs that stand
//! at a place of their own on the page, the text going round them. [`ParaProps::frame`] keeps the
//! attributes as the file has them; this is what they say.

use crate::para::{Anchor, FloatAlign};
use crate::props::ParaProps;

/// How text goes by a frame (`w:wrap`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Beside {
    /// On both sides of it (`around`, `auto`, `tight`, `through`: Word draws the four alike).
    #[default]
    Around,
    /// Above and below it alone.
    Not,
    /// Over it, as if it were not there.
    Over,
}

/// Where a frame stands and how large it is, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Frame {
    /// None: as wide as its longest line.
    pub width: Option<f32>,
    /// None: as tall as what is in it. With whether it is exactly so tall, or at least.
    pub height: Option<(f32, bool)>,
    /// How far the text keeps from it at its sides, and over and under it.
    pub h_space: f32,
    pub v_space: f32,
    pub beside: Beside,
    /// What `x` and `y` are measured from: the page, its margins, or the text (the column, and the
    /// paragraph after the frame).
    pub h_rel: Anchor,
    pub v_rel: Anchor,
    pub x: f32,
    pub y: f32,
    pub h_align: Option<FloatAlign>,
    pub v_align: Option<FloatAlign>,
}

/// The names of the attributes a frame's place and size are said by.
const PLACED: [&str; 13] = ["w", "h", "hRule", "hSpace", "vSpace", "wrap", "hAnchor", "vAnchor", "x", "y", "xAlign", "yAlign", "anchorLock"];

/// A drop cap as Word sets one: a letter in a frame of its own, over the lines it drops through.
/// Read into the paragraph it begins, that paragraph's [`ParaProps::frame`] keeps the frame and,
/// on lines without a prefix, how tall its line is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cap {
    /// The exact height of the letter's line, in points.
    pub height: f32,
    /// How far the text keeps from it.
    pub h_space: f32,
    /// In the margin, the text not going round it.
    pub margin: bool,
}

impl Cap {
    pub fn of(p: &ParaProps) -> Option<Cap> {
        p.drop_cap.filter(|l| *l > 0)?;
        let height = p.frame.as_deref()?.lines().find_map(|l| l.strip_prefix("line=")?.parse::<f32>().ok()).filter(|h| h.is_finite() && *h > 0.0)? / 20.0;
        let h_space = p.framed("hSpace").and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()).map_or(0.0, |v| (v / 20.0).clamp(0.0, 1584.0));
        Some(Cap { height: height.min(1584.0), h_space, margin: p.framed("dropCap") == Some("margin") })
    }

    /// What a paragraph's `frame` says for this one, `lines` deep.
    pub fn written(&self, lines: u8) -> String {
        let (kind, across) = if self.margin { ("margin", "page") } else { ("drop", "text") };
        let space = if self.h_space > 0.0 { format!("w:hSpace={}\n", (self.h_space * 20.0).round()) } else { String::new() };
        format!("w:dropCap={kind}\nw:lines={lines}\n{space}w:wrap=around\nw:vAnchor=text\nw:hAnchor={across}\nline={}", (self.height * 20.0).floor())
    }
}

impl Frame {
    /// The frame paragraph properties say, a drop cap's left out: that one is a letter of its
    /// paragraph here.
    pub fn of(p: &ParaProps) -> Option<Frame> {
        p.frame.as_ref()?;
        if p.drop_cap.is_some() || p.framed("dropCap").is_some_and(|d| d != "none") {
            return None;
        }
        let length = |name: &str| p.framed(name).and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite()).map(|v| (v / 20.0).clamp(-1584.0, 1584.0));
        // Word has a frame's height as the line's, whatever is in it, where it is told none of these.
        let height = length("h").filter(|h| *h > 0.0).and_then(|h| match p.framed("hRule") {
            Some("exact") => Some((h, true)),
            Some("auto") => None,
            _ => Some((h, false)),
        });
        let anchor = |name: &str, text: Anchor, or: Anchor| match p.framed(name) {
            Some("page") => Anchor::Page,
            Some("margin") => Anchor::Margin,
            Some("text") => text,
            _ => or,
        };
        Some(Frame {
            width: length("w").filter(|w| *w > 0.0),
            height,
            h_space: length("hSpace").unwrap_or(0.0).max(0.0),
            v_space: length("vSpace").unwrap_or(0.0).max(0.0),
            beside: match p.framed("wrap") {
                Some("notBeside") => Beside::Not,
                Some("none") => Beside::Over,
                _ => Beside::Around,
            },
            h_rel: anchor("hAnchor", Anchor::Column, Anchor::Column),
            v_rel: anchor("vAnchor", Anchor::Paragraph, Anchor::Margin),
            x: length("x").unwrap_or(0.0),
            y: length("y").unwrap_or(0.0),
            h_align: p.framed("xAlign").and_then(|a| match a {
                "left" => Some(FloatAlign::Start),
                "center" => Some(FloatAlign::Center),
                "right" => Some(FloatAlign::End),
                "inside" => Some(FloatAlign::Inside),
                "outside" => Some(FloatAlign::Outside),
                _ => None,
            }),
            v_align: p.framed("yAlign").and_then(|a| match a {
                "top" => Some(FloatAlign::Start),
                "center" => Some(FloatAlign::Center),
                "bottom" => Some(FloatAlign::End),
                "inside" => Some(FloatAlign::Inside),
                "outside" => Some(FloatAlign::Outside),
                _ => None,
            }),
        })
    }

    /// This frame as `w:framePr` says it: `was`, the attributes there were, with these in the place
    /// of theirs. What is no place and no size (a lock) stays.
    pub fn written(&self, was: Option<&str>) -> String {
        let tw = |v: f32| ((v * 20.0).round() as i64).to_string();
        let mut out: Vec<(String, String)> = Vec::new();
        let mut put = |name: &str, value: Option<String>| out.extend(value.map(|v| (name.to_string(), v)));
        put("w", self.width.map(tw));
        put("h", self.height.map(|h| tw(h.0)));
        put("hRule", self.height.map(|h| if h.1 { "exact" } else { "atLeast" }.into()));
        put("hSpace", (self.h_space > 0.0).then(|| tw(self.h_space)));
        put("vSpace", (self.v_space > 0.0).then(|| tw(self.v_space)));
        put("wrap", Some(match self.beside { Beside::Around => "around", Beside::Not => "notBeside", Beside::Over => "none" }.into()));
        let rel = |a: Anchor| match a { Anchor::Page => "page", Anchor::Margin => "margin", _ => "text" }.to_string();
        put("vAnchor", Some(rel(self.v_rel)));
        put("hAnchor", Some(rel(self.h_rel)));
        let side = |a: FloatAlign, start: &str, end: &str| match a { FloatAlign::Start => start, FloatAlign::Center => "center", FloatAlign::End => end, FloatAlign::Inside => "inside", FloatAlign::Outside => "outside" }.to_string();
        put("xAlign", self.h_align.map(|a| side(a, "left", "right")));
        put("x", self.h_align.is_none().then(|| tw(self.x)).filter(|x| x != "0"));
        put("yAlign", self.v_align.map(|a| side(a, "top", "bottom")));
        // Nothing is "in line with the text" to Word, and one twentieth of a point is as good as it.
        put("y", self.v_align.is_none().then(|| tw(self.y)).map(|y| if y == "0" { "1".into() } else { y }));
        for line in was.unwrap_or("").lines() {
            if let Some((name, value)) = line.strip_prefix("w:").and_then(|l| l.split_once('='))
                && (name == "anchorLock" || !PLACED.contains(&name))
            {
                out.push((name.to_string(), value.to_string()));
            }
        }
        out.into_iter().map(|(n, v)| format!("w:{n}={v}")).collect::<Vec<_>>().join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(frame: &str) -> ParaProps {
        ParaProps { frame: Some(frame.lines().map(|l| format!("w:{l}")).collect::<Vec<_>>().join("\n")), ..Default::default() }
    }

    #[test]
    fn a_frame_says_its_place() {
        let f = Frame::of(&props("w=2880\nhSpace=180\nwrap=around\nvAnchor=text\nhAnchor=margin\nxAlign=right\ny=1")).unwrap();
        assert_eq!((f.width, f.height, f.h_space, f.h_rel, f.v_rel, f.h_align), (Some(144.0), None, 9.0, Anchor::Margin, Anchor::Paragraph, Some(FloatAlign::End)));
        // An anchor left out is the margin's down the page and the text's across it.
        let f = Frame::of(&props("w=3500\nh=1980\nhRule=exact\nwrap=auto\nyAlign=bottom")).unwrap();
        assert_eq!((f.height, f.h_rel, f.v_rel, f.v_align), (Some((99.0, true)), Anchor::Column, Anchor::Margin, Some(FloatAlign::End)));
        assert!(Frame::of(&props("dropCap=drop\nlines=3")).is_none());
        assert!(Frame::of(&ParaProps::default()).is_none());
    }

    #[test]
    fn a_frame_changed_keeps_its_lock() {
        let was = props("w=2880\nanchorLock=1\nwrap=around\nvAnchor=text\nhAnchor=text\ny=1");
        let mut f = Frame::of(&was).unwrap();
        (f.x, f.width) = (36.0, None);
        let now = ParaProps { frame: Some(f.written(was.frame.as_deref())), ..Default::default() };
        assert_eq!(Frame::of(&now), Some(f));
        assert_eq!((now.framed("anchorLock"), now.framed("w"), now.framed("x")), (Some("1"), None, Some("720")));
    }
}
