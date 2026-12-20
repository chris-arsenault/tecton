use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::domain::manifest::Manifest;

const DEFAULT_QLTY_TOML: &str = r#"config_version = "0"

exclude_patterns = [
  "**/.artifacts/**",
  "**/.terraform/**",
  "**/.venv/**",
  "**/build/**",
  "**/coverage/**",
  "**/dist/**",
  "**/generated/**",
  "**/node_modules/**",
  "**/target/**",
  "**/target-clippy/**",
  "**/target-cov/**",
  "**/target-lambda/**",
  "**/vendor/**",
]

test_patterns = [
  "**/test/**",
  "**/tests/**",
  "**/spec/**",
  "**/*.test.*",
  "**/*.spec.*",
  "**/*_test.*",
  "**/*_spec.*",
  "**/test_*.*",
]

[smells]
mode = "comment"

[[source]]
name = "default"
default = true
"#;

pub fn cmd_init(
    repo_root: &Path,
    manifest_path: &Path,
    name_override: Option<&str>,
) -> Result<i32> {
    if manifest_path.exists() {
        bail!(
            "manifest already exists at {}; use `tecton component set` to update it",
            manifest_path.display()
        );
    }
    let project_name = name_override
        .map(str::to_string)
        .or_else(|| {
            repo_root
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "project".to_string());

    let (scan_roots, python_roots) = detect_project_roots(repo_root);
    let manifest = Manifest::starter(&project_name, scan_roots, python_roots);
    manifest.save(manifest_path)?;

    let qlty_path = repo_root.join(".qlty/qlty.toml");
    let created_qlty = if !qlty_path.exists() {
        if let Some(parent) = qlty_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        std::fs::write(&qlty_path, DEFAULT_QLTY_TOML)
            .with_context(|| format!("failed to write {}", qlty_path.display()))?;
        true
    } else {
        false
    };

    println!(
        "Initialized {} for '{}'{}. Map components next with `tecton component set <id> --role <role> --responsibility \"...\" --path \"<glob>\"`.",
        manifest_path.display(),
        project_name,
        if created_qlty {
            " and .qlty/qlty.toml"
        } else {
            ""
        }
    );
    Ok(0)
}

fn detect_project_roots(repo_root: &Path) -> (Vec<String>, Vec<String>) {
    let candidates = [
        "src",
        "crates",
        "backend/src",
        "backend",
        "frontend/src",
        "packages",
        "python/src",
        "apps",
    ];
    let mut scan_roots = Vec::new();
    for candidate in candidates {
        if candidate == "backend" && repo_root.join("backend/src").is_dir() {
            continue;
        }
        if repo_root.join(candidate).is_dir() {
            scan_roots.push(candidate.to_string());
        }
    }
    if scan_roots.is_empty() {
        scan_roots.push("src".to_string());
    }

    let mut python_roots = Vec::new();
    for py_candidate in ["python/src", "backend/src", "src"] {
        if repo_root.join(py_candidate).is_dir()
            && (repo_root.join("pyproject.toml").is_file()
                || repo_root.join("python/pyproject.toml").is_file()
                || py_candidate == "python/src")
        {
            python_roots.push(py_candidate.to_string());
        }
    }
    (scan_roots, python_roots)
}
