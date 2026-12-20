use std::path::Path;

use crate::domain::code_graph::CodeGraph;
use crate::domain::manifest::Manifest;
use crate::domain::matcher::CompiledComponentMatcher;
use crate::domain::violation::Violation;

pub struct EvaluationContext<'a> {
    pub repo_root: &'a Path,
    pub manifest_rel_path: String,
    pub manifest: &'a Manifest,
    pub matcher: &'a CompiledComponentMatcher,
    pub graph: &'a CodeGraph,
}

pub trait RuleEvaluator {
    fn evaluate(&self, ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>);
}
