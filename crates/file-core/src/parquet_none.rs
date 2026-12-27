//! A Parquet file in a program built without the feature `parquet`: none is
//! read and none is written.

use std::path::Path;

use crate::table::Table;

pub const HERE: bool = false;

#[derive(Debug, Clone)]
pub struct Shape {
    pub total: usize,
    pub whole: bool,
}

impl Shape {
    pub fn kind(&self, _: u32) -> &str {
        ""
    }
}

#[derive(Clone)]
pub struct Read {
    pub table: Table,
    pub shape: Shape,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Widened {
    pub col: usize,
    pub of: Option<u32>,
    pub name: String,
    pub value: String,
    pub was: String,
    pub now: String,
}

const NONE: &str = "No Parquet file is read here.";

pub fn read(_: &Path, _: usize) -> Result<Read, String> {
    Err(NONE.into())
}

pub fn write(_: &Table, _: bool, _: Option<&Shape>) -> Result<(Vec<u8>, Vec<Widened>), String> {
    Err(NONE.into())
}
