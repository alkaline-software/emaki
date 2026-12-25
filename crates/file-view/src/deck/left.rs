//! Where a deck was left: its slide (`crate::left`).

use super::*;
use crate::left::{Left, Leaves};

impl Leaves for DeckPane {
    fn left(&mut self) -> &mut Left {
        &mut self.left
    }

    fn left_path(&self) -> &Path {
        &self.path
    }

    fn standing(&self, _: &App) -> Option<Value> {
        self.deck().map(|_| json!({"slide": self.slide()}))
    }

    fn go_back(&mut self, at: &Value, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(count) = self.deck().map(|d| d.slides.len()) else { return false };
        let to = (at["slide"].as_u64().unwrap_or(0) as usize).min(count.saturating_sub(1));
        if to != self.slide() {
            self.go(to, cx);
        }
        true
    }
}
