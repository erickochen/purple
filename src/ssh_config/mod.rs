//! Reads and edits `~/.ssh/config`. The parser keeps comments, indentation and
//! unknown options, so a file that purple saves still reads as its owner wrote it.

pub mod directive_category;
pub mod host_block;
pub mod match_block;
pub mod model;
pub mod parser;
pub mod pattern;
pub mod repair;
pub mod writer;
