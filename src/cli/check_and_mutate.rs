use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::arconis::{check_arconis_diagram, emit_arconis_layer};
use crate::ast::WorkspaceScanner;
use crate::cli::args::{ArconisCommands, ComponentCommands, ExemptCommands, PatternCommands};
use crate::cli::report::render_check_report;
use crate::domain::manifest::{ComponentSpec, Exemption, Manifest, PatternSpec};
use crate::domain::matcher::CompiledComponentMatcher;
use crate::rules::{ArchitectureEngine, CheckFilter};

pub struct CheckArgs<'a> {
    pub component: Option<&'a str>,
    pub changed_only: bool,
    pub summary_only: bool,
    pub as_json: bool,
}

pub fn cmd_check(
    repo_root: &Path,
    manifest_path: &Path,
    manifest: &Manifest,
    args: CheckArgs<'_>,
) -> Result<i32> {
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan(repo_root, manifest)?;
    let changed_set = if args.changed_only {
        Some(git_changed_files(repo_root)?)
    } else {
        None
    };

    let engine = ArchitectureEngine::new();
    let report = engine.check(
        repo_root,
        manifest_path,
        manifest,
        &graph,
        CheckFilter {
            component: args.component,
            files: changed_set.as_ref(),
        },
    )?;

    if args.as_json {
        let _ = writeln!(
            std::io::stdout(),
            "{}",
            serde_json::to_string_pretty(&report)?
        );
        return Ok(if report.is_clean() { 0 } else { 1 });
    }

    let matcher = CompiledComponentMatcher::compile(manifest)?;
    render_check_report(&report, manifest, &matcher, args.summary_only);
    Ok(if report.is_clean() { 0 } else { 1 })
}

fn git_changed_files(repo_root: &Path) -> Result<BTreeSet<String>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        // Directory summaries do not match the scanner's individual file paths.
        // Disable rename pairing so each NUL-delimited entry has exactly one path.
        .args(["status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames"])
        .output()
        .context("failed to invoke git status --porcelain")?;
    if !out.status.success() {
        bail!(
            "cannot determine changed files: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(out
        .stdout
        .split(|byte| *byte == 0)
        .filter_map(|entry| entry.get(3..))
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect())
}

pub fn cmd_component(
    repo_root: &Path,
    manifest_path: &Path,
    manifest: &mut Manifest,
    action: ComponentCommands,
) -> Result<i32> {
    match action {
        ComponentCommands::Set {
            id,
            role,
            responsibility,
            paths,
            exclude_paths,
            public_contracts,
            may_depend_on,
            forbid_depend_on,
            authorities,
        } => {
            manifest.components.insert(
                id.clone(),
                ComponentSpec {
                    role,
                    responsibility,
                    paths,
                    exclude_paths,
                    public_contracts,
                    may_depend_on,
                    forbid_depend_on,
                    authorities,
                },
            );
            verify_and_save_component(repo_root, manifest_path, manifest, &id)
        }
        ComponentCommands::Remove { id } => {
            if manifest.components.remove(&id).is_none() {
                bail!("component '{id}' does not exist in manifest");
            }
            manifest.save(manifest_path)?;
            println!("Removed component '{id}' from {}", manifest_path.display());
            Ok(0)
        }
    }
}

fn verify_and_save_component(
    repo_root: &Path,
    manifest_path: &Path,
    manifest: &Manifest,
    id: &str,
) -> Result<i32> {
    manifest.validate_internal()?;
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan(repo_root, manifest)?;
    let matcher = CompiledComponentMatcher::compile(manifest)?;
    let matched = graph
        .files
        .keys()
        .filter(|p| matcher.owner_of(p) == Some(id))
        .count();
    if matched == 0 {
        bail!("refusing to save component '{id}': path globs matched 0 source files");
    }
    manifest.save(manifest_path)?;
    println!(
        "Saved component '{id}' ({matched} matched files) in {}",
        manifest_path.display()
    );
    Ok(0)
}

pub fn cmd_pattern(
    repo_root: &Path,
    manifest_path: &Path,
    manifest: &mut Manifest,
    action: PatternCommands,
) -> Result<i32> {
    match action {
        PatternCommands::Set {
            id,
            role,
            title,
            when,
            contracts,
            references,
            guarantees,
            authorities,
        } => {
            verify_pattern_locators(repo_root, manifest, &id, &contracts, &references)?;
            manifest.patterns.insert(
                id.clone(),
                PatternSpec {
                    role,
                    title,
                    when_to_use: when,
                    contracts,
                    references,
                    guarantees,
                    authorities,
                },
            );
            manifest.save(manifest_path)?;
            println!(
                "Saved extension pattern '{id}' in {}",
                manifest_path.display()
            );
            Ok(0)
        }
    }
}

fn verify_pattern_locators(
    repo_root: &Path,
    manifest: &Manifest,
    id: &str,
    contracts: &[String],
    references: &[String],
) -> Result<()> {
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan(repo_root, manifest)?;
    for loc in contracts.iter().chain(references.iter()) {
        if let Some((path, sym)) = loc.split_once(':') {
            if !graph.file_declares_symbol(path, sym) {
                bail!("refusing to save pattern '{id}': AST symbol '{sym}' not found in '{path}'");
            }
        } else if !graph.files.contains_key(loc) && !repo_root.join(loc).exists() {
            bail!("refusing to save pattern '{id}': reference file '{loc}' does not exist");
        }
    }
    Ok(())
}

pub fn cmd_exempt(
    manifest_path: &Path,
    manifest: &mut Manifest,
    action: ExemptCommands,
    as_json: bool,
) -> Result<i32> {
    match action {
        ExemptCommands::Add {
            rule,
            target,
            reason,
        } => {
            let ex = Exemption {
                rule,
                target,
                reason,
            };
            if !manifest.exemptions.contains(&ex) {
                manifest.exemptions.push(ex);
            }
            manifest.save(manifest_path)?;
            println!("Recorded exemption in {}", manifest_path.display());
            Ok(0)
        }
        ExemptCommands::List => {
            if as_json {
                println!("{}", serde_json::to_string_pretty(&manifest.exemptions)?);
            } else if manifest.exemptions.is_empty() {
                println!("No active architectural exemptions.");
            } else {
                for ex in &manifest.exemptions {
                    println!("  [{}] {} — {}", ex.rule, ex.target, ex.reason);
                }
            }
            Ok(0)
        }
    }
}

pub fn cmd_arconis(
    repo_root: &Path,
    manifest: &Manifest,
    action: ArconisCommands,
    as_json: bool,
) -> Result<i32> {
    match action {
        ArconisCommands::Check { diagram } => {
            let report = check_arconis_diagram(repo_root, &diagram, manifest)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&report)?);
                return Ok(if report.is_clean() { 0 } else { 1 });
            }
            if report.is_clean() {
                println!(
                    "tecton arconis check: OK ({} source-linked items verified in {})",
                    report.linked_items, report.diagram_path
                );
                return Ok(0);
            }
            for item in report
                .missing_paths
                .iter()
                .chain(report.unresolved_anchors.iter())
                .chain(report.items_missing_backlink.iter())
                .chain(report.orphan_backlinks.iter())
            {
                println!("  * {item}");
            }
            Ok(1)
        }
        ArconisCommands::Emit { layer } => {
            let scanner = WorkspaceScanner::from_manifest(manifest);
            let graph = scanner.scan(repo_root, manifest)?;
            let canvas = emit_arconis_layer(manifest, &graph, &layer)?;
            let _ = writeln!(std::io::stdout(), "{canvas}");
            Ok(0)
        }
    }
}
