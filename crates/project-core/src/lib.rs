//! Read-only project scanner. Nothing in this crate writes to a repository:
//! it only runs `git` and `gh` query commands and reads files.

pub mod discover;
pub mod git;
pub mod model;
pub mod parse;
pub mod scan;

pub use discover::{discover, Found};
pub use model::*;
pub use scan::{scan_project, ScanOptions};
