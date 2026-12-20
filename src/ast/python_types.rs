use tree_sitter::Node;

use crate::ast::python_methods::extract_method;
use crate::domain::code_graph::{MethodDef, TypeDef, TypeKind, strip_generics};

pub fn collect_decorators(decorated: Node<'_>, bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = decorated.walk();
    for child in decorated.named_children(&mut cursor) {
        if child.kind() == "decorator" {
            let txt = node_text(child, bytes)
                .trim()
                .trim_start_matches('@')
                .trim();
            out.push(txt.to_string());
        }
    }
    out
}

pub fn extract_class(node: Node<'_>, decorators: &[String], bytes: &[u8]) -> Option<TypeDef> {
    let class_name = node_text(node.child_by_field_name("name")?, bytes)
        .trim()
        .to_string();
    let (bases, is_abstract) = parse_superclasses(node, bytes);
    let is_dataclass = decorators
        .iter()
        .any(|d| d == "dataclass" || d.starts_with("dataclass(") || d.contains(".dataclass"));
    let is_frozen = decorators
        .iter()
        .any(|d| d.contains("frozen=True") || d.contains("frozen = True"));
    let acc = collect_class_members(node, (is_abstract, is_frozen), bytes);

    Some(TypeDef {
        name: class_name,
        kind: classify_python_type(&bases),
        line: node.start_position().row + 1,
        bases,
        decorators: decorators.to_vec(),
        is_explicit_frozen: acc.is_frozen,
        is_dataclass,
        is_abstract: acc.is_abstract,
        declared_fields: acc.fields,
        mutable_default_fields: acc.mutable_default_fields,
        methods: acc.methods,
    })
}

struct ClassAccum {
    is_abstract: bool,
    is_frozen: bool,
    fields: Vec<String>,
    mutable_default_fields: Vec<String>,
    methods: Vec<MethodDef>,
}

fn node_text<'a>(node: Node<'_>, bytes: &'a [u8]) -> &'a str {
    node.utf8_text(bytes).unwrap_or("")
}

fn collect_class_members(node: Node<'_>, flags: (bool, bool), bytes: &[u8]) -> ClassAccum {
    let mut accum = ClassAccum {
        is_abstract: flags.0,
        is_frozen: flags.1,
        fields: Vec::new(),
        mutable_default_fields: Vec::new(),
        methods: Vec::new(),
    };
    if let Some(body) = node.child_by_field_name("body") {
        let mut cursor = body.walk();
        for stmt in body.named_children(&mut cursor) {
            inspect_class_stmt(stmt, bytes, &mut accum);
        }
    }
    accum
}

fn parse_superclasses(node: Node<'_>, bytes: &[u8]) -> (Vec<String>, bool) {
    let mut bases = Vec::new();
    let mut is_abstract = false;
    if let Some(superclasses) = node.child_by_field_name("superclasses") {
        let mut cursor = superclasses.walk();
        for arg in superclasses.named_children(&mut cursor) {
            if arg.kind() == "keyword_argument" {
                if node_text(arg, bytes).contains("ABCMeta") {
                    is_abstract = true;
                }
            } else {
                bases.push(node_text(arg, bytes).trim().to_string());
            }
        }
    }
    if bases.iter().any(|b| strip_generics(b) == "ABC") {
        is_abstract = true;
    }
    (bases, is_abstract)
}

fn classify_python_type(bases: &[String]) -> TypeKind {
    if bases.iter().any(|b| strip_generics(b) == "Protocol") {
        TypeKind::Protocol
    } else if bases
        .iter()
        .any(|b| matches!(strip_generics(b), "Enum" | "StrEnum" | "IntEnum"))
    {
        TypeKind::Enum
    } else {
        TypeKind::Class
    }
}

fn inspect_class_stmt(stmt: Node<'_>, bytes: &[u8], acc: &mut ClassAccum) {
    match stmt.kind() {
        "function_definition" => {
            if let Some(m) = extract_method(stmt, &[], bytes) {
                acc.methods.push(m);
            }
        }
        "decorated_definition" => {
            let decs = collect_decorators(stmt, bytes);
            if decs
                .iter()
                .any(|d| d == "abstractmethod" || d.ends_with(".abstractmethod"))
            {
                acc.is_abstract = true;
            }
            if let Some(def) = stmt.child_by_field_name("definition")
                && def.kind() == "function_definition"
                && let Some(m) = extract_method(def, &decs, bytes)
            {
                acc.methods.push(m);
            }
        }
        "expression_statement" => {
            if let Some(inner) = stmt.named_child(0)
                && inner.kind() == "assignment"
            {
                record_class_assignment(inner, bytes, acc);
            }
        }
        "assignment" => record_class_assignment(stmt, bytes, acc),
        _ => {}
    }
}

fn record_class_assignment(assign: Node<'_>, bytes: &[u8], acc: &mut ClassAccum) {
    let Some(left) = assign.child_by_field_name("left") else {
        return;
    };
    if left.kind() != "identifier" {
        return;
    }
    let name = node_text(left, bytes).trim();
    if name == "model_config" {
        let rhs = node_text(assign, bytes);
        if rhs.contains("frozen=True") || rhs.contains("frozen = True") {
            acc.is_frozen = true;
        }
        return;
    }
    let has_type = assign.child_by_field_name("type").is_some();
    let is_const_upper = name.chars().all(|c| !c.is_ascii_lowercase());
    if has_type || !is_const_upper {
        acc.fields.push(name.to_string());
        if assign
            .child_by_field_name("right")
            .is_some_and(|r| has_mutable_default_factory(node_text(r, bytes)))
        {
            acc.mutable_default_fields.push(name.to_string());
        }
    }
}

fn has_mutable_default_factory(rhs: &str) -> bool {
    let Some((_, after)) = rhs.split_once("default_factory") else {
        return false;
    };
    let rest = after
        .trim_start()
        .strip_prefix('=')
        .unwrap_or("")
        .trim_start();
    for container in ["list", "dict", "set", "bytearray"] {
        if let Some(tail) = rest.strip_prefix(container)
            && tail
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
        {
            return true;
        }
    }
    false
}
