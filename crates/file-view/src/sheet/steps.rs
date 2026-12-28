//! What the engine says of a formula's steps and of the cells to look at, in words.

use std::cell::RefCell;

use gridcraft_core::{CellError, CellRef};
use gridcraft_engine::steps::{self, Doubt, Said, Shown, Steps};

use super::data::BookData;
use crate::i18n::phrase;

/// A formula being worked out in its card.
pub(super) struct Working {
    pub steps: Steps,
    /// Where it began, and with what.
    at: CellRef,
    formula: String,
    circular: bool,
    /// How tall each formula has stood: as it gets shorter the card's buttons stay where they are.
    pub tall: RefCell<Vec<f32>>,
    /// Where each is scrolled to, past its most lines.
    pub scrolls: RefCell<Vec<gpui::ScrollHandle>>,
}

impl Working {
    pub fn new(b: &BookData, at: CellRef, formula: &str) -> Option<Working> {
        let steps = Steps::new(b.wb(), b.ix(), at, formula)?;
        Some(Working { steps, at, formula: formula.into(), circular: b.doc().calc.circular.contains(&(b.ix(), at)), tall: RefCell::default(), scrolls: RefCell::default() })
    }

    /// A press of the card's first button: the next step, or out of a cell that is done, or from the beginning again.
    pub fn on(&mut self, b: &BookData) {
        if !self.steps.over() {
            self.steps.evaluate(b.wb());
        } else if self.steps.can_step_out() {
            self.steps.step_out(b.wb());
        } else if let Some(new) = Working::new(b, self.at, &self.formula) {
            self.steps = new.steps;
        }
    }

    /// The formula and those gone into, each with the cell's name.
    pub fn shown(&self, b: &BookData) -> Vec<(String, Shown)> {
        let name = |s: &Shown| if s.sheet == b.ix() { s.at.a1() } else { b.wb().sheet(s.sheet).map(|x| format!("{}!{}", x.name, s.at.a1())).unwrap_or_default() };
        self.steps.shown().into_iter().map(|s| (name(&s), s)).collect()
    }

    /// What Excel says beside the step to come.
    pub fn said(&self, b: &BookData) -> Option<&'static str> {
        Some(match self.steps.said(b.wb(), self.circular)? {
            Said::Circular => phrase("This is a circular reference and may not evaluate to a result you expect."),
            Said::Volatile => phrase("A function in this formula causes the result to change each time the spreadsheet is calculated."),
            Said::Constant => phrase("The cell currently being evaluated contains a constant."),
            Said::Empty => phrase("The cell currently being evaluated is empty."),
            Said::Error => phrase("The next evaluation will result in an error."),
        })
    }
}

pub(super) fn wrongs(b: &BookData) -> Vec<(usize, CellRef, &'static str)> {
    let round: Vec<(usize, CellRef)> = b.doc().calc.circular.iter().copied().collect();
    steps::doubts(b.wb(), &round).into_iter().map(|(s, c, d)| (s, c, why(d))).collect()
}

fn why(d: Doubt) -> &'static str {
    match d {
        Doubt::Circular => phrase("Circular Reference"),
        Doubt::NumberAsText => phrase("Number Stored as Text"),
        Doubt::Inconsistent => phrase("Inconsistent Formula"),
        Doubt::Omits => phrase("Formula Omits Adjacent Cells"),
        Doubt::Unlocked => phrase("Unprotected Formula"),
        Doubt::Error(CellError::Div0) => phrase("Divide by Zero Error"),
        Doubt::Error(CellError::Name) => phrase("Invalid Name Error"),
        Doubt::Error(CellError::NA) => phrase("Value Not Available Error"),
        Doubt::Error(CellError::Num) => phrase("Number Error"),
        Doubt::Error(CellError::Ref) => phrase("Invalid Cell Reference Error"),
        Doubt::Error(CellError::Null) => phrase("Null Error"),
        Doubt::Error(CellError::Spill) => phrase("Spill range isn't blank"),
        Doubt::Error(_) => phrase("Error in Value"),
    }
}
