use std::collections::BTreeSet;

use crate::domain::code_graph::{
    CodeGraph, FileUnit, MethodDef, TypeDef, TypeKind, strip_generics,
};

impl CodeGraph {
    pub fn is_transitively_frozen(&self, unit: &FileUnit, ty: &TypeDef) -> bool {
        let mut visited = BTreeSet::new();
        check_frozen_type(self, unit, ty, &mut visited)
    }

    pub fn stateful_lcom4(ty: &TypeDef) -> Vec<Vec<String>> {
        compute_stateful_lcom4(ty)
    }
}

pub fn compute_stateful_lcom4(ty: &TypeDef) -> Vec<Vec<String>> {
    if matches!(
        ty.kind,
        TypeKind::Protocol | TypeKind::Trait | TypeKind::Enum
    ) {
        return Vec::new();
    }
    let callable_members: BTreeSet<&str> = ty.methods.iter().map(|m| m.name.as_str()).collect();
    let active_methods: Vec<&MethodDef> = ty
        .methods
        .iter()
        .filter(|m| is_stateful_instance_method(m))
        .collect();

    if active_methods.len() < 2 {
        return Vec::new();
    }

    let (fields_per_method, calls_per_method) =
        partition_method_dependencies(&active_methods, &callable_members);
    connected_method_clusters(&active_methods, &fields_per_method, &calls_per_method)
}

fn is_stateful_instance_method(m: &MethodDef) -> bool {
    !m.is_staticmethod_or_classmethod
        && !m.name.starts_with("__")
        && (!m.read_self_members.is_empty()
            || !m.mutated_self_fields.is_empty()
            || !m.called_self_methods.is_empty())
}

fn partition_method_dependencies(
    methods: &[&MethodDef],
    callable_members: &BTreeSet<&str>,
) -> (Vec<BTreeSet<String>>, Vec<BTreeSet<String>>) {
    let mut fields_out = Vec::with_capacity(methods.len());
    let mut calls_out = Vec::with_capacity(methods.len());

    for m in methods {
        let mut fields = BTreeSet::new();
        let mut calls = m.called_self_methods.clone();
        for member in m
            .read_self_members
            .iter()
            .chain(m.mutated_self_fields.iter())
        {
            if callable_members.contains(member.as_str()) {
                calls.insert(member.clone());
            } else {
                fields.insert(member.clone());
            }
        }
        fields_out.push(fields);
        calls_out.push(calls);
    }
    (fields_out, calls_out)
}

fn connected_method_clusters(
    methods: &[&MethodDef],
    fields: &[BTreeSet<String>],
    calls: &[BTreeSet<String>],
) -> Vec<Vec<String>> {
    let n = methods.len();
    let mut adj = vec![Vec::new(); n];
    for i in 0..n {
        for j in (i + 1)..n {
            let linked = !fields[i].is_disjoint(&fields[j])
                || calls[i].contains(&methods[j].name)
                || calls[j].contains(&methods[i].name)
                || !calls[i].is_disjoint(&calls[j]);
            if linked {
                adj[i].push(j);
                adj[j].push(i);
            }
        }
    }
    extract_clusters(methods, &adj)
}

fn extract_clusters(methods: &[&MethodDef], adj: &[Vec<usize>]) -> Vec<Vec<String>> {
    let mut visited = vec![false; methods.len()];
    let mut clusters = Vec::new();
    for start in 0..methods.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut stack = vec![start];
        let mut cluster = Vec::new();
        while let Some(curr) = stack.pop() {
            cluster.push(methods[curr].name.clone());
            for &nxt in &adj[curr] {
                if !visited[nxt] {
                    visited[nxt] = true;
                    stack.push(nxt);
                }
            }
        }
        cluster.sort();
        clusters.push(cluster);
    }
    clusters
}

pub fn check_frozen_type(
    graph: &CodeGraph,
    _unit: &FileUnit,
    ty: &TypeDef,
    visited: &mut BTreeSet<String>,
) -> bool {
    if has_mutable_state(ty) {
        return false;
    }
    if is_inherently_immutable(ty) {
        return true;
    }
    if ty.bases.is_empty() {
        let has_instance_fields = ty.methods.iter().any(|m| !m.mutated_self_fields.is_empty());
        return ty.declared_fields.is_empty() && !has_instance_fields;
    }
    if !visited.insert(ty.name.clone()) {
        return true;
    }
    inherits_frozen_base(graph, ty, visited)
}

fn is_inherently_immutable(ty: &TypeDef) -> bool {
    matches!(
        ty.kind,
        TypeKind::Protocol | TypeKind::Trait | TypeKind::Enum
    ) || ty.is_explicit_frozen
        || ty.bases.iter().any(|b| {
            matches!(
                strip_generics(b),
                "Protocol" | "Enum" | "StrEnum" | "IntEnum" | "NamedTuple"
            )
        })
}

fn has_mutable_state(ty: &TypeDef) -> bool {
    !ty.mutable_default_fields.is_empty()
        || (ty.is_dataclass && !ty.is_explicit_frozen)
        || ty
            .methods
            .iter()
            .any(|m| m.name != "__init__" && !m.mutated_self_fields.is_empty())
}

fn inherits_frozen_base(graph: &CodeGraph, ty: &TypeDef, visited: &mut BTreeSet<String>) -> bool {
    ty.bases.iter().any(|base| {
        let candidates = graph.lookup_types(strip_generics(base));
        !candidates.is_empty()
            && candidates.iter().all(|(u, b_ty)| {
                (ty.declared_fields.is_empty() || !b_ty.is_dataclass)
                    && check_frozen_type(graph, u, b_ty, visited)
            })
    })
}
