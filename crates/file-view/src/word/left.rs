//! Where a document was left: its page and how far down it, and the caret
//! (`crate::left`).

use super::*;
use crate::left::{Left, Leaves};

impl Leaves for WordPane {
    fn left(&mut self) -> &mut Left {
        &mut self.left
    }

    fn left_path(&self) -> &Path {
        &self.path
    }

    fn standing(&self, _: &App) -> Option<Value> {
        let layout = self.laid.borrow().clone()?;
        let scale = self.scale(&layout);
        let at = -f32::from(self.scroll.offset().y);
        let tops = scale.tops(&layout.pages);
        let page = tops.iter().rposition(|top| *top <= at.max(PAD)).unwrap_or(0);
        let tall = scale.size(layout.pages.get(page)?).1.max(1.);
        let mut place = json!({"page": page, "down": ((at - tops[page]) / tall * 1000.).round() / 1000.});
        if self.session.sel.focus.story == wordcraft_doc::StoryRef::Body {
            place["caret"] = serde_json::to_value(&self.session.sel.focus).ok()?;
        }
        Some(place)
    }

    fn go_back(&mut self, at: &Value, _: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.scroll.bounds().size.height <= px(0.) || self.laid.borrow().is_none() {
            return false;
        }
        // Written in already, it stands where it is written.
        if self.session.rev() > 0 && self.session.dirty {
            return true;
        }
        let layout = self.session.layout();
        let scale = self.scale(&layout);
        let tops = scale.tops(&layout.pages);
        let page = at["page"].as_u64().unwrap_or(0) as usize;
        let last = tops.len().saturating_sub(1);
        let (page, down) = if page > last { (last, 0.) } else { (page, at["down"].as_f64().unwrap_or(0.) as f32) };
        let (Some(top), Some(tall)) = (tops.get(page), layout.pages.get(page)) else { return true };
        if let Ok(caret) = serde_json::from_value::<Pos>(at["caret"].clone()) {
            let caret = self.session.doc.clamp(&caret);
            self.session.sel = wordcraft_engine::Selection::caret(caret);
        }
        let to = (top + down * scale.size(tall).1).clamp(0., f32::from(self.scroll.max_offset().y).max(0.));
        self.scroll.set_offset(point(self.scroll.offset().x, px(-to)));
        cx.notify();
        true
    }
}
