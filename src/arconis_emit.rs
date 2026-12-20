use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;

use crate::domain::code_graph::CodeGraph;
use crate::domain::manifest::{ComponentSpec, LayerTier, Manifest};
use crate::domain::matcher::CompiledComponentMatcher;

pub fn emit_arconis_layer(
    manifest: &Manifest,
    graph: &CodeGraph,
    layer_id: &str,
) -> Result<String> {
    let matcher = CompiledComponentMatcher::compile(manifest)?;
    let by_tier = group_components_by_tier(manifest);
    let observed_edges = collect_observed_edges(&matcher, graph);

    let mut lines = vec![
        format!(
            "layer {layer_id} \"Architecture manifest ({})\"",
            manifest.project.name
        ),
        format!(
            "frame r_{layer_id} \"{}\" region in-layer {layer_id} at 0,0 size 1800,1150 {{",
            manifest.project.name
        ),
    ];
    append_tier_cards(&by_tier, &mut lines);
    lines.push("}".to_string());
    append_dependency_connectors(&observed_edges, layer_id, &mut lines);
    Ok(lines.join("\n"))
}

fn group_components_by_tier(
    manifest: &Manifest,
) -> BTreeMap<LayerTier, Vec<(&str, &ComponentSpec)>> {
    let mut by_tier: BTreeMap<LayerTier, Vec<(&str, &ComponentSpec)>> = BTreeMap::new();
    for (id, comp) in &manifest.components {
        if let Some(role) = manifest.roles.get(&comp.role) {
            by_tier
                .entry(role.tier)
                .or_default()
                .push((id.as_str(), comp));
        }
    }
    by_tier
}

fn collect_observed_edges(
    matcher: &CompiledComponentMatcher,
    graph: &CodeGraph,
) -> BTreeSet<(String, String)> {
    let mut observed = BTreeSet::new();
    for (file, unit) in &graph.files {
        let Some(src_comp) = matcher.owner_of(file) else {
            continue;
        };
        for imp in &unit.imports {
            for dst_file in graph.resolve_import_target_file(imp) {
                if let Some(dst_comp) = matcher.owner_of(dst_file)
                    && dst_comp != src_comp
                {
                    observed.insert((src_comp.to_string(), dst_comp.to_string()));
                }
            }
        }
    }
    observed
}

fn append_tier_cards(
    by_tier: &BTreeMap<LayerTier, Vec<(&str, &ComponentSpec)>>,
    lines: &mut Vec<String>,
) {
    let tiers = [
        LayerTier::Delivery,
        LayerTier::Application,
        LayerTier::DomainPolicy,
        LayerTier::DomainMechanism,
        LayerTier::DomainValue,
        LayerTier::Foundation,
    ];
    let mut row_y = 90;
    for tier in tiers {
        let Some(comps) = by_tier.get(&tier) else {
            continue;
        };
        for (idx, (comp_id, comp)) in comps.iter().enumerate() {
            let col_x = 80 + idx * 350;
            let safe_id = sanitize_arconis_id(comp_id);
            let src = comp
                .paths
                .first()
                .map(|p| arconis_source_path(p))
                .filter(|s| !s.is_empty())
                .map(|s| format!(" source \"{s}\""))
                .unwrap_or_default();
            lines.push(format!(
                "  card {safe_id} \"{comp_id}\" / \"{}\" phys{src} at {col_x},{row_y} size 310,84",
                comp.role
            ));
        }
        row_y += 165;
    }
}

fn append_dependency_connectors(
    edges: &BTreeSet<(String, String)>,
    layer_id: &str,
    lines: &mut Vec<String>,
) {
    for (idx, (src, dst)) in edges.iter().enumerate() {
        let s = sanitize_arconis_id(src);
        let d = sanitize_arconis_id(dst);
        lines.push(format!(
            "{s}.bottom -> {d}.top \"uses\" as {layer_id}_dep_{idx} flow in r_{layer_id}"
        ));
    }
}

fn arconis_source_path(glob: &str) -> String {
    let Some(star_idx) = glob.find(['*', '?', '[']) else {
        return glob.to_string();
    };
    let prefix = &glob[..star_idx];
    prefix
        .rfind('/')
        .map(|slash| prefix[..=slash].to_string())
        .unwrap_or_default()
}

fn sanitize_arconis_id(raw: &str) -> String {
    format!(
        "arch_{}",
        raw.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect::<String>()
    )
}
