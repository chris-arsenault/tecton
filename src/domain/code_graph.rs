use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Python,
    Rust,
    TypeScript,
}

impl Language {
    pub fn label(self) -> &'static str {
        match self {
            Self::Python => "python",
            Self::Rust => "rust",
            Self::TypeScript => "typescript",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FileUnit {
    pub rel_path: String,
    pub language: Language,
    pub module_path: Option<String>,
    pub line_count: usize,
    pub imports: Vec<ImportEdge>,
    pub types: Vec<TypeDef>,
    pub top_level_functions: Vec<String>,
    pub top_level_fn_param_types: Vec<(String, String)>,
    pub imported_aliases: BTreeSet<String>,
    pub inline_suppressions: Vec<SuppressionComment>,
    pub arconis_backlinks: Vec<ArconisBacklink>,
    pub type_checks: Vec<TypeCheckSite>,
    pub discriminator_branches: Vec<DiscriminatorBranchSite>,
    pub tag_switches: Vec<TagSwitchSite>,
    pub registry_lookups: Vec<RegistryLookupSite>,
    pub call_sites: Vec<CallOrAttrSite>,
    pub attribute_chains: Vec<AttributeChainSite>,
    pub catalogue_instantiations: Vec<CatalogueEntryLiteral>,
    pub stated_records: Vec<StatedRecord>,
    pub identifiers: BTreeSet<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TagSwitchSite {
    pub subject: String,
    pub literals: Vec<String>,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegistryLookupSite {
    pub expression: String,
    pub key_literal: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportEdge {
    pub raw_target: String,
    pub resolved_module: String,
    pub imported_names: Vec<String>,
    pub line: usize,
    pub is_type_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TypeKind {
    Class,
    Protocol,
    Trait,
    Struct,
    Enum,
}

#[derive(Debug, Clone, Serialize)]
pub struct TypeDef {
    pub name: String,
    pub kind: TypeKind,
    pub line: usize,
    pub bases: Vec<String>,
    pub decorators: Vec<String>,
    pub is_explicit_frozen: bool,
    pub is_dataclass: bool,
    pub is_abstract: bool,
    pub declared_fields: Vec<String>,
    pub mutable_default_fields: Vec<String>,
    pub methods: Vec<MethodDef>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MethodDef {
    pub name: String,
    pub line: usize,
    pub required_arity: usize,
    pub has_varargs: bool,
    pub has_override_marker: bool,
    pub is_staticmethod_or_classmethod: bool,
    pub is_property: bool,
    pub is_abstract_or_not_implemented: bool,
    pub is_empty_stub: bool,
    pub read_self_members: BTreeSet<String>,
    pub mutated_self_fields: BTreeSet<String>,
    pub called_self_methods: BTreeSet<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SuppressionComment {
    pub directive: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArconisBacklink {
    pub diagram_path: String,
    pub item_id: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct TypeCheckSite {
    pub target_type: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiscriminatorBranchSite {
    pub field_name: String,
    pub compared_literals: Vec<String>,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CallOrAttrSite {
    pub name: String,
    pub is_attribute: bool,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct AttributeChainSite {
    pub expression: String,
    pub segments: Vec<String>,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogueEntryLiteral {
    pub type_name: String,
    pub key_literal: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatedRecord {
    pub builds: String,
    pub lines: (usize, usize),
}

#[derive(Debug, Default)]
pub struct CodeGraph {
    pub files: BTreeMap<String, FileUnit>,
    pub module_to_file: BTreeMap<String, String>,
    pub types_by_name: BTreeMap<String, Vec<(String, usize)>>,
}

impl CodeGraph {
    pub fn from_files(units: Vec<FileUnit>) -> Self {
        let mut files = BTreeMap::new();
        let mut module_to_file = BTreeMap::new();
        let mut types_by_name: BTreeMap<String, Vec<(String, usize)>> = BTreeMap::new();

        for unit in units {
            if let Some(module) = &unit.module_path {
                module_to_file.insert(module.clone(), unit.rel_path.clone());
                if unit.language == Language::TypeScript
                    && let Some(dir_mod) = module.strip_suffix("/index")
                {
                    module_to_file
                        .entry(dir_mod.to_string())
                        .or_insert_with(|| unit.rel_path.clone());
                }
            }
            for (idx, ty) in unit.types.iter().enumerate() {
                types_by_name
                    .entry(ty.name.clone())
                    .or_default()
                    .push((unit.rel_path.clone(), idx));
            }
            files.insert(unit.rel_path.clone(), unit);
        }

        Self {
            files,
            module_to_file,
            types_by_name,
        }
    }

    pub fn resolve_import_target_file(&self, edge: &ImportEdge) -> Vec<&str> {
        let mut resolved = Vec::new();
        let sep = if edge.resolved_module.contains("::") || edge.resolved_module == "crate" {
            "::"
        } else if edge.resolved_module.contains('/') {
            "/"
        } else {
            "."
        };
        // A submodule's name leads to that submodule. Any other name, or none, comes
        // from the named module itself.
        let mut from_module = edge.imported_names.is_empty();
        for name in &edge.imported_names {
            let candidate = format!("{}{sep}{name}", edge.resolved_module);
            match self.module_to_file.get(&candidate) {
                Some(file) if !resolved.contains(&file.as_str()) => resolved.push(file.as_str()),
                Some(_) => {}
                None => from_module = true,
            }
        }
        if from_module && let Some(file) = self.module_to_file.get(&edge.resolved_module) {
            resolved.push(file.as_str());
        }
        resolved
    }

    pub fn lookup_types(&self, short_name: &str) -> Vec<(&FileUnit, &TypeDef)> {
        let clean = strip_generics(short_name);
        self.types_by_name
            .get(clean)
            .into_iter()
            .flatten()
            .filter_map(|(path, idx)| {
                let unit = self.files.get(path)?;
                let ty = unit.types.get(*idx)?;
                Some((unit, ty))
            })
            .collect()
    }

    pub fn stated_record_at(&self, file: &str, start: usize, end: usize) -> Option<&str> {
        self.files
            .get(file)?
            .stated_records
            .iter()
            .find(|r| r.lines == (start, end))
            .map(|r| r.builds.as_str())
    }

    pub fn file_declares_symbol(&self, rel_path: &str, symbol: &str) -> bool {
        let Some(unit) = self.files.get(rel_path) else {
            return false;
        };
        unit.types
            .iter()
            .any(|t| t.name == symbol || t.methods.iter().any(|m| m.name == symbol))
            || unit.top_level_functions.iter().any(|f| f == symbol)
            || unit.identifiers.contains(symbol)
    }

    pub fn transitive_subtypes(&self, root_names: &[String]) -> BTreeSet<String> {
        let mut roots: BTreeSet<String> = root_names.iter().cloned().collect();
        let mut concrete_subtypes = BTreeSet::new();
        let mut changed = true;
        while changed {
            changed = false;
            for unit in self.files.values() {
                for ty in &unit.types {
                    let inherits_known = ty
                        .bases
                        .iter()
                        .map(|b| strip_generics(b))
                        .any(|b| roots.contains(b));
                    if inherits_known && roots.insert(ty.name.clone()) {
                        concrete_subtypes.insert(ty.name.clone());
                        changed = true;
                    } else if inherits_known && !root_names.contains(&ty.name) {
                        concrete_subtypes.insert(ty.name.clone());
                    }
                }
            }
        }
        concrete_subtypes
    }
}

pub fn strip_generics(raw: &str) -> &str {
    let before_generic = raw.split(['[', '<', '(']).next().unwrap_or(raw).trim();
    before_generic
        .rsplit(['.', ':'])
        .next()
        .unwrap_or(before_generic)
        .trim()
}
