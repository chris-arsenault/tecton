pub mod args;
pub mod check_and_mutate;
pub mod init;
pub mod inspect;
pub mod queries;
pub mod report;

use anyhow::{Context, Result};

pub use crate::cli::args::{
    ArconisCommands, Cli, Commands, ComponentCommands, ExemptCommands, PatternCommands,
};
use crate::cli::check_and_mutate::{
    CheckArgs, cmd_arconis, cmd_check, cmd_component, cmd_exempt, cmd_pattern,
};
use crate::cli::init::cmd_init;
use crate::cli::inspect::{cmd_graph, cmd_inspect};
use crate::cli::queries::{cmd_brief, cmd_overview, cmd_patterns};
use crate::domain::manifest::Manifest;

pub fn run(cli: Cli) -> Result<i32> {
    let repo_root = cli
        .root
        .canonicalize()
        .with_context(|| format!("invalid repository root {}", cli.root.display()))?;
    let manifest_path = match &cli.manifest {
        Some(custom) if custom.is_absolute() => custom.clone(),
        Some(custom) => repo_root.join(custom),
        None => Manifest::resolve_default_path(&repo_root),
    };

    if let Commands::Init { name } = cli.command {
        return cmd_init(&repo_root, &manifest_path, name.as_deref());
    }

    let mut manifest = Manifest::load(&manifest_path)?;
    dispatch_loaded(
        cli.command,
        cli.json,
        &repo_root,
        &manifest_path,
        &mut manifest,
    )
}

fn dispatch_loaded(
    command: Commands,
    as_json: bool,
    repo_root: &std::path::Path,
    manifest_path: &std::path::Path,
    manifest: &mut Manifest,
) -> Result<i32> {
    match command {
        Commands::Init { .. } => unreachable!(),
        Commands::Overview => cmd_overview(repo_root, manifest, as_json),
        Commands::Brief { target } => cmd_brief(repo_root, manifest, &target, as_json),
        Commands::Patterns { role } => cmd_patterns(repo_root, manifest, role.as_deref(), as_json),
        Commands::Inspect { target } => cmd_inspect(repo_root, manifest, &target, as_json),
        Commands::Graph { component } => {
            cmd_graph(repo_root, manifest, component.as_deref(), as_json)
        }
        Commands::Check {
            component,
            changed,
            summary,
        } => cmd_check(
            repo_root,
            manifest_path,
            manifest,
            CheckArgs {
                component: component.as_deref(),
                changed_only: changed,
                summary_only: summary,
                as_json,
            },
        ),
        Commands::Component { action } => cmd_component(repo_root, manifest_path, manifest, action),
        Commands::Pattern { action } => cmd_pattern(repo_root, manifest_path, manifest, action),
        Commands::Exempt { action } => cmd_exempt(manifest_path, manifest, action, as_json),
        Commands::Arconis { action } => cmd_arconis(repo_root, manifest, action, as_json),
    }
}
