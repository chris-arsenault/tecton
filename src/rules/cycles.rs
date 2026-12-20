use std::collections::{BTreeMap, BTreeSet};

use crate::domain::violation::Violation;
use crate::rules::contract::{EvaluationContext, RuleEvaluator};

pub struct AcyclicDependenciesRule;

impl RuleEvaluator for AcyclicDependenciesRule {
    fn evaluate(&self, ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
        if ctx.manifest.forbid_component_cycles() {
            check_component_cycles(ctx, out);
        }
        if ctx.manifest.forbid_module_cycles() {
            check_module_cycles(ctx, out);
        }
    }
}

type EdgeWitnessMap = BTreeMap<(String, String), (String, usize)>;

fn check_component_cycles(ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
    let (adj, witness) = collect_component_runtime_graph(ctx);
    for scc in tarjan_nontrivial_sccs(&adj) {
        emit_component_scc_violations(&scc, &adj, &witness, out);
    }
}

fn collect_component_runtime_graph(
    ctx: &EvaluationContext<'_>,
) -> (BTreeMap<String, BTreeSet<String>>, EdgeWitnessMap) {
    let mut adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut witness: EdgeWitnessMap = BTreeMap::new();

    for (src_file, unit) in &ctx.graph.files {
        let Some(src_comp) = ctx.matcher.owner_of(src_file) else {
            continue;
        };
        for edge in unit.imports.iter().filter(|e| !e.is_type_only) {
            for dst_file in ctx.graph.resolve_import_target_file(edge) {
                if let Some(dst_comp) = ctx.matcher.owner_of(dst_file)
                    && dst_comp != src_comp
                {
                    adj.entry(src_comp.to_string())
                        .or_default()
                        .insert(dst_comp.to_string());
                    witness
                        .entry((src_comp.to_string(), dst_comp.to_string()))
                        .or_insert_with(|| (src_file.clone(), edge.line));
                }
            }
        }
    }
    (adj, witness)
}

fn emit_component_scc_violations(
    scc: &[String],
    adj: &BTreeMap<String, BTreeSet<String>>,
    witness: &EdgeWitnessMap,
    out: &mut Vec<Violation>,
) {
    let scc_set: BTreeSet<&str> = scc.iter().map(String::as_str).collect();
    let cycle_label = format!("{} -> {}", scc.join(" <-> "), scc[0]);
    for member in scc {
        let Some(targets) = adj.get(member) else {
            continue;
        };
        for target in targets.iter().filter(|t| scc_set.contains(t.as_str())) {
            if let Some((file, line)) = witness.get(&(member.clone(), target.clone())) {
                out.push(Violation {
                    rule_id: "ARCH-CYCLE-COMP".to_string(),
                    principle: "Clean Architecture — Acyclic Dependencies (ADP)".to_string(),
                    file: file.clone(),
                    line: *line,
                    subject: Some(format!("{member} <-> {target}")),
                    summary: format!(
                        "Component dependency cycle detected: {cycle_label} (via '{member}' -> '{target}')"
                    ),
                    explanation: "Components in a cyclic dependency tangle cannot be reasoned about, tested, or evolved independently.".to_string(),
                    remedy: "Break the cycle by extracting shared value types/protocols into a lower-tier component or inverting one edge with a Protocol (DIP).".to_string(),
                    authority: None,
                });
            }
        }
    }
}

fn check_module_cycles(ctx: &EvaluationContext<'_>, out: &mut Vec<Violation>) {
    let mut adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut witness_line: BTreeMap<(String, String), usize> = BTreeMap::new();

    for (src_file, unit) in &ctx.graph.files {
        if ctx.matcher.owner_of(src_file).is_none() {
            continue;
        }
        for edge in unit.imports.iter().filter(|e| !e.is_type_only) {
            for dst_file in ctx.graph.resolve_import_target_file(edge) {
                if dst_file != src_file && ctx.matcher.owner_of(dst_file).is_some() {
                    adj.entry(src_file.clone())
                        .or_default()
                        .insert(dst_file.to_string());
                    witness_line
                        .entry((src_file.clone(), dst_file.to_string()))
                        .or_insert(edge.line);
                }
            }
        }
    }

    for scc in tarjan_nontrivial_sccs(&adj) {
        let first = &scc[0];
        let line = scc
            .iter()
            .find_map(|dst| witness_line.get(&(first.clone(), dst.clone())).copied())
            .unwrap_or(1);
        out.push(Violation {
            rule_id: "ARCH-CYCLE-MOD".to_string(),
            principle: "Clean Architecture — Acyclic Module Graph".to_string(),
            file: first.clone(),
            line,
            subject: Some(scc.join(" <-> ")),
            summary: format!(
                "Circular runtime import among {} modules: {}",
                scc.len(),
                scc.join(" <-> ")
            ),
            explanation: "Circular module imports couple initialization order and signal entangled responsibilities.".to_string(),
            remedy: "Extract shared contracts/types into a lower module so runtime dependencies form a strict DAG.".to_string(),
            authority: None,
        });
    }
}

struct TarjanState<'a> {
    adj: &'a BTreeMap<String, BTreeSet<String>>,
    index: usize,
    indices: BTreeMap<String, usize>,
    lowlink: BTreeMap<String, usize>,
    stack: Vec<String>,
    on_stack: BTreeSet<String>,
    sccs: Vec<Vec<String>>,
}

fn tarjan_nontrivial_sccs(adj: &BTreeMap<String, BTreeSet<String>>) -> Vec<Vec<String>> {
    let mut nodes: BTreeSet<String> = adj.keys().cloned().collect();
    for targets in adj.values() {
        nodes.extend(targets.iter().cloned());
    }
    let mut state = TarjanState {
        adj,
        index: 0,
        indices: BTreeMap::new(),
        lowlink: BTreeMap::new(),
        stack: Vec::new(),
        on_stack: BTreeSet::new(),
        sccs: Vec::new(),
    };
    for node in nodes {
        if !state.indices.contains_key(&node) {
            strongconnect(&node, &mut state);
        }
    }
    state.sccs
}

fn strongconnect(v: &str, st: &mut TarjanState<'_>) {
    let v_idx = st.index;
    st.index += 1;
    st.indices.insert(v.to_string(), v_idx);
    st.lowlink.insert(v.to_string(), v_idx);
    st.stack.push(v.to_string());
    st.on_stack.insert(v.to_string());

    if let Some(neighbors) = st.adj.get(v) {
        for w in neighbors {
            if !st.indices.contains_key(w) {
                strongconnect(w, st);
                let w_low = st.lowlink[w];
                let v_low = st.lowlink.get_mut(v).unwrap();
                *v_low = (*v_low).min(w_low);
            } else if st.on_stack.contains(w) {
                let w_idx = st.indices[w];
                let v_low = st.lowlink.get_mut(v).unwrap();
                *v_low = (*v_low).min(w_idx);
            }
        }
    }

    if st.lowlink[v] == st.indices[v] {
        pop_scc(v, st);
    }
}

fn pop_scc(v: &str, st: &mut TarjanState<'_>) {
    let mut comp = Vec::new();
    while let Some(w) = st.stack.pop() {
        st.on_stack.remove(&w);
        let done = w == v;
        comp.push(w);
        if done {
            break;
        }
    }
    if comp.len() >= 2 {
        comp.sort();
        st.sccs.push(comp);
    }
}
