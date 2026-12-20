use std::collections::BTreeMap;
use std::io::Write;

use crate::domain::manifest::Manifest;
use crate::domain::matcher::CompiledComponentMatcher;
use crate::domain::remediation::RemediationPlaybook;
use crate::domain::violation::{CheckReport, Violation};

struct RuleGroup<'a> {
    rule_id: &'a str,
    playbook: &'a RemediationPlaybook,
    items: Vec<&'a Violation>,
}

pub fn render_check_report(
    report: &CheckReport,
    manifest: &Manifest,
    matcher: &CompiledComponentMatcher,
    summary_only: bool,
) {
    let mut out = std::io::stdout();
    render_manifest_notices(&mut out, &report.manifest_notices);

    let qlty_badge = if report.qlty_active {
        "Qlty 0.641.0 active"
    } else {
        "AST-only"
    };

    if report.is_clean() {
        let _ = writeln!(
            out,
            "tecton check: OK ({} files, {} AST types, {} import edges verified; {qlty_badge})",
            report.scanned_files, report.scanned_types, report.evaluated_edges
        );
        return;
    }

    let groups = ordered_rule_groups(report);
    render_executive_header(&mut out, report, &groups, qlty_badge);
    render_execution_order(&mut out, &groups, summary_only);
    render_component_heatmap(&mut out, report, manifest, matcher);

    if !summary_only {
        for (idx, group) in groups.iter().enumerate() {
            render_rule_playbook_section(&mut out, idx + 1, groups.len(), group, matcher);
        }
    }

    eprintln!(
        "tecton check: FAILED with {} architectural, SOLID, and structural quality finding(s) across {} rule(s)",
        report.violations.len(),
        groups.len()
    );
}

fn render_manifest_notices(out: &mut dyn Write, notices: &[String]) {
    if notices.is_empty() {
        return;
    }
    let _ = writeln!(out, "MANIFEST BOUNDARY DRIFT vs HEAD:");
    for notice in notices {
        let _ = writeln!(out, "  ! {notice}");
    }
    let _ = writeln!(out);
}

fn ordered_rule_groups(report: &CheckReport) -> Vec<RuleGroup<'_>> {
    let mut buckets: BTreeMap<&str, Vec<&Violation>> = BTreeMap::new();
    for v in &report.violations {
        buckets.entry(v.rule_id.as_str()).or_default().push(v);
    }
    let mut groups: Vec<RuleGroup<'_>> = buckets
        .into_iter()
        .filter_map(|(rule_id, items)| {
            let playbook = report.playbooks.get(rule_id)?;
            Some(RuleGroup {
                rule_id,
                playbook,
                items,
            })
        })
        .collect();
    groups.sort_by(|a, b| {
        a.playbook
            .priority
            .cmp(&b.playbook.priority)
            .then(b.items.len().cmp(&a.items.len()))
            .then(a.rule_id.cmp(b.rule_id))
    });
    groups
}

fn render_executive_header(
    out: &mut dyn Write,
    report: &CheckReport,
    groups: &[RuleGroup<'_>],
    qlty_badge: &str,
) {
    let bar = "=".repeat(84);
    let _ = writeln!(out, "{bar}");
    let _ = writeln!(
        out,
        "ARCHITECTURE & SOLID VERIFICATION FAILED — {} findings across {} rules",
        report.violations.len(),
        groups.len()
    );
    let _ = writeln!(
        out,
        "Scanned: {} files | {} AST types | {} import edges | {qlty_badge}",
        report.scanned_files, report.scanned_types, report.evaluated_edges
    );
    let _ = writeln!(out, "{bar}\n");
}

fn render_execution_order(out: &mut dyn Write, groups: &[RuleGroup<'_>], summary_only: bool) {
    let _ = writeln!(
        out,
        "REMEDIATION EXECUTION ORDER (Fix root-cause boundaries first, local smells last):"
    );
    for (idx, g) in groups.iter().enumerate() {
        let _ = writeln!(
            out,
            "  {:>2}. [{:<44}] {:<22} ({:>3})  {}",
            idx + 1,
            g.playbook.phase_label,
            g.rule_id,
            g.items.len(),
            g.playbook.principle
        );
        if summary_only && let Some(step) = g.playbook.solid_recipe.first() {
            let _ = writeln!(out, "      -> Non-bypass fix: {step}");
        }
    }
    let _ = writeln!(out);
}

fn render_component_heatmap(
    out: &mut dyn Write,
    report: &CheckReport,
    manifest: &Manifest,
    matcher: &CompiledComponentMatcher,
) {
    let mut by_comp: BTreeMap<String, usize> = BTreeMap::new();
    for v in &report.violations {
        let label = if let Some(cid) = matcher.owner_of(&v.file) {
            if let Some(comp) = manifest.components.get(cid)
                && let Some(role) = manifest.roles.get(&comp.role)
            {
                format!("{cid} (role: {}, {})", comp.role, role.tier.label())
            } else {
                cid.to_string()
            }
        } else {
            "(manifest / unmapped)".to_string()
        };
        *by_comp.entry(label).or_default() += 1;
    }
    let mut rows: Vec<_> = by_comp.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

    let _ = writeln!(out, "COMPONENT HEATMAP:");
    for (label, count) in rows {
        let _ = writeln!(out, "  {:>4}  {label}", count);
    }
    let _ = writeln!(out);
}

fn render_rule_playbook_section(
    out: &mut dyn Write,
    index: usize,
    total: usize,
    group: &RuleGroup<'_>,
    matcher: &CompiledComponentMatcher,
) {
    let line = "-".repeat(84);
    let pb = group.playbook;
    let _ = writeln!(out, "{line}");
    let _ = writeln!(
        out,
        "[{index}/{total}] {} ({} findings) — {} [{}]",
        group.rule_id,
        group.items.len(),
        pb.principle,
        pb.phase_label
    );
    let _ = writeln!(out, "{line}");
    let _ = writeln!(out, "ARCHITECTURAL DIAGNOSIS:\n  {}\n", pb.diagnosis);

    let _ = writeln!(out, "CORRECT (NON-BYPASS) REMEDIATION:");
    for (i, step) in pb.solid_recipe.iter().enumerate() {
        let _ = writeln!(out, "  {}. {step}", i + 1);
    }
    let _ = writeln!(out);

    if !pb.forbidden_bypasses.is_empty() {
        let _ = writeln!(out, "FORBIDDEN SHORTCUTS (REJECTED BY HARDENED CHECKS):");
        for ban in &pb.forbidden_bypasses {
            let _ = writeln!(out, "  [X] {ban}");
        }
        let _ = writeln!(out);
    }

    if !pb.reference_patterns.is_empty() {
        let _ = writeln!(out, "REPO REFERENCE PATTERNS:");
        for pat in &pb.reference_patterns {
            let _ = writeln!(out, "  * {pat}");
        }
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "AFFECTED SITES ({}):", group.items.len());
    for v in &group.items {
        render_compact_site(out, v, matcher);
    }
    let _ = writeln!(out);
}

fn render_compact_site(out: &mut dyn Write, v: &Violation, matcher: &CompiledComponentMatcher) {
    let owner = matcher.owner_of(&v.file).unwrap_or("manifest");
    let _ = writeln!(out, "  * {}:{} [{}]", v.file, v.line, owner);
    let _ = writeln!(out, "    {}", v.summary);
    if v.rule_id.starts_with("ARCH-QLTY-") || v.explanation.contains("detected on") {
        let _ = writeln!(out, "    Detail: {}", v.explanation);
        let _ = writeln!(out, "    Action: {}", v.remedy);
    }
}
