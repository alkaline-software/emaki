//! What the engine says of a formula's steps and of the cells to look at, in words.

use gridcraft_core::{CellError, CellRef};
use gridcraft_engine::steps::{self, Doubt};

use super::data::BookData;
use crate::i18n::phrase;

pub(super) fn next(b: &BookData, at: CellRef, formula: &str) -> Option<(String, String)> {
    steps::next_step(b.wb(), b.ix(), at, formula)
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
