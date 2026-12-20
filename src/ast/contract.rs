use std::path::Path;

use anyhow::Result;

use crate::domain::code_graph::FileUnit;

pub trait LanguageExtractor {
    fn supports(&self, path: &Path) -> bool;
    fn extract(&self, rel_path: &str, source: &str) -> Result<FileUnit>;
}
