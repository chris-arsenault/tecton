use std::fs;
use std::path::Path;

use tecton::arconis::{check_arconis_diagram, emit_arconis_layer};
use tecton::ast::WorkspaceScanner;
use tecton::domain::manifest::Manifest;
use tecton::rules::{ArchitectureEngine, CheckFilter};
use tempfile::TempDir;

fn write_repo_file(root: &Path, rel: &str, content: &str) {
    let full = root.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(full, content).unwrap();
}

fn base_manifest_toml() -> &'static str {
    r#"
[project]
name = "TestArch"
description = "Test workspace"
python_roots = ["src"]
scan_roots = ["src"]
forbid_inline_suppressions = true

[roles.foundation]
summary = "Primitives"
tier = "foundation"

[roles.catalogue]
summary = "Open/closed polymorphic domain facts"
tier = "domain-value"
immutability = "frozen-types"
polymorphic_roots = ["Entry", "Form"]
require_override = true
may_depend_on_roles = ["foundation", "catalogue"]

[roles.resolver]
summary = "Narrow capability protocols"
tier = "domain-mechanism"
max_protocol_methods = 3
may_depend_on_roles = ["foundation", "resolver"]

[roles.process]
summary = "Outcome orchestrator"
tier = "application"
require_override = true
max_stateful_lcom4 = 1
max_chain_depth = 3
may_depend_on_roles = ["foundation", "catalogue", "resolver", "process"]

[components.primitives]
role = "foundation"
responsibility = "Deterministic chance and shapes"
paths = ["src/pkg/chance.py"]

[components.catalogues]
role = "catalogue"
responsibility = "Polymorphic forms"
paths = ["src/pkg/catalogues/**/*.py"]

[components.resolver]
role = "resolver"
responsibility = "Shared resolution contracts"
paths = ["src/pkg/resolver.py"]

[components.processes]
role = "process"
responsibility = "World generation process"
paths = ["src/pkg/processes/**/*.py"]
public_contracts = ["pkg.processes"]

[[rules]]
id = "TEST-CHANCE"
principle = "Determinism"
description = "Use pkg.chance instead of stdlib random"
remedy = "Import pkg.chance"
applies_to_paths = ["src/pkg/**/*.py"]
forbid_imports = ["random"]
forbid_calls_or_attrs = ["model_construct", ".construct"]
"#
}

fn seed_clean_workspace(dir: &Path) -> Manifest {
    let toml_str = base_manifest_toml();
    write_repo_file(dir, "architecture.toml", toml_str);
    write_repo_file(
        dir,
        "src/pkg/chance.py",
        "def draw(seed: int) -> float:\n    return float(seed % 7) / 7.0\n",
    );
    write_repo_file(
        dir,
        "src/pkg/catalogues/forms.py",
        r#"from dataclasses import dataclass
from typing import override

@dataclass(frozen=True)
class Entry:
    key: str

@dataclass(frozen=True)
class Form(Entry):
    scale_m: float

    def weight(self, cold: float) -> float:
        raise NotImplementedError

    def clearance(self) -> float:
        return self.scale_m * 1.5

class Fjord(Form):
    @override
    def weight(self, cold: float) -> float:
        return cold * 2.0

FORMS = (
    Fjord(key="fjord-coast", scale_m=1200.0),
)
"#,
    );
    write_repo_file(
        dir,
        "src/pkg/resolver.py",
        r#"from typing import Protocol

class Placeable(Protocol):
    def locate(self) -> int: ...
    def settle(self) -> int: ...
"#,
    );
    write_repo_file(
        dir,
        "src/pkg/processes/__init__.py",
        r#"from pkg.catalogues.forms import FORMS
from pkg.processes.internal import Helper

def build(cold: float) -> list[float]:
    h = Helper(1.0)
    return [f.weight(cold) + h.step() for f in FORMS]
"#,
    );
    write_repo_file(
        dir,
        "src/pkg/processes/internal.py",
        r#"class Helper:
    def __init__(self, step_m: float) -> None:
        self.step_m = step_m

    @property
    def double(self) -> float:
        return self.step_m * 2.0

    def step(self) -> float:
        return self.double + 1.0
"#,
    );
    Manifest::load(&dir.join("architecture.toml")).unwrap()
}

fn run_check(dir: &Path, manifest: &Manifest) -> Vec<String> {
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan(dir, manifest).unwrap();
    let engine = ArchitectureEngine::new();
    let report = engine
        .check(
            dir,
            &dir.join("architecture.toml"),
            manifest,
            &graph,
            CheckFilter::default(),
        )
        .unwrap();
    report.violations.into_iter().map(|v| v.rule_id).collect()
}

#[test]
fn clean_workspace_with_transitive_frozen_subtypes_passes() {
    let tmp = TempDir::new().unwrap();
    let manifest = seed_clean_workspace(tmp.path());
    assert_eq!(run_check(tmp.path(), &manifest), Vec::<String>::new());
}

#[test]
fn a_subpackage_imported_through_its_parent_is_judged_as_the_subpackage() {
    for (line, reaches_in) in [
        ("from pkg.processes import open\n", false),
        ("from pkg.processes import open, helper\n", true),
        ("from pkg.processes import closed\n", true),
    ] {
        let tmp = TempDir::new().unwrap();
        let mut manifest = seed_clean_workspace(tmp.path());
        write_repo_file(tmp.path(), "src/pkg/processes/open.py", "");
        write_repo_file(tmp.path(), "src/pkg/processes/closed.py", "");
        write_repo_file(tmp.path(), "src/pkg/runner/run.py", line);
        let processes = manifest.components.get_mut("processes").unwrap();
        processes.public_contracts = vec!["pkg.processes.open".to_string()];
        let mut runner = processes.clone();
        runner.paths = vec!["src/pkg/runner/**/*.py".to_string()];
        runner.public_contracts = vec![];
        manifest.components.insert("runner".to_string(), runner);
        let rules = run_check(tmp.path(), &manifest);
        assert_eq!(
            rules.contains(&"ARCH-ENCAP".to_string()),
            reaches_in,
            "{line} gave {rules:?}"
        );
    }
}

#[test]
fn catches_dip_inversion_and_encapsulation_bypass() {
    let tmp = TempDir::new().unwrap();
    let mut manifest = seed_clean_workspace(tmp.path());

    // Inner catalogue illegally importing outer process AND bypassing public_contracts (`internal`).
    write_repo_file(
        tmp.path(),
        "src/pkg/catalogues/bad.py",
        "from pkg.processes.internal import Helper\n",
    );
    let rules = run_check(tmp.path(), &manifest);
    assert!(rules.contains(&"ARCH-DEP".to_string()), "got {rules:?}");

    // Add a peer process component that is allowed to depend on `processes`,
    // but reaches into private `pkg.processes.internal` instead of public `pkg.processes`.
    write_repo_file(
        tmp.path(),
        "src/pkg/catalogues/bad.py",
        "from dataclasses import dataclass\n@dataclass(frozen=True)\nclass Ok:\n    x: int\n",
    );
    write_repo_file(
        tmp.path(),
        "src/pkg/runner/run.py",
        "from pkg.processes.internal import Helper\n",
    );
    manifest.components.insert(
        "runner".to_string(),
        tecton::domain::manifest::ComponentSpec {
            role: "process".to_string(),
            responsibility: "Runner".to_string(),
            paths: vec!["src/pkg/runner/**/*.py".to_string()],
            exclude_paths: vec![],
            public_contracts: vec![],
            may_depend_on: vec![],
            forbid_depend_on: vec![],
            authorities: vec![],
        },
    );
    let rules = run_check(tmp.path(), &manifest);
    assert!(rules.contains(&"ARCH-ENCAP".to_string()), "got {rules:?}");
}

#[test]
fn catches_ocp_concrete_downcast_and_harvested_catalogue_key_switch() {
    let tmp = TempDir::new().unwrap();
    let manifest = seed_clean_workspace(tmp.path());

    write_repo_file(
        tmp.path(),
        "src/pkg/processes/__init__.py",
        r#"from pkg.catalogues.forms import FORMS, Fjord

def bad(item: object) -> float:
    if isinstance(item, Fjord):
        return 1.0
    first = FORMS[0]
    if first.key == "fjord-coast":
        return 2.0
    return 0.0
"#,
    );
    let rules = run_check(tmp.path(), &manifest);
    assert!(
        rules.contains(&"ARCH-OCP-DOWNCAST".to_string()),
        "got {rules:?}"
    );
    assert!(
        rules.contains(&"ARCH-OCP-SWITCH".to_string()),
        "got {rules:?}"
    );
}

#[test]
fn catches_lsp_missing_override_refused_bequest_and_strengthened_arity() {
    let tmp = TempDir::new().unwrap();
    let manifest = seed_clean_workspace(tmp.path());

    write_repo_file(
        tmp.path(),
        "src/pkg/catalogues/bad_sub.py",
        r#"from typing import override
from pkg.catalogues.forms import Form

class BadForm(Form):
    def weight(self, cold: float, extra_required: float) -> float:
        return cold + extra_required

    @override
    def clearance(self) -> float:
        raise NotImplementedError
"#,
    );
    let rules = run_check(tmp.path(), &manifest);
    assert!(
        rules.contains(&"ARCH-LSP-OVERRIDE".to_string()),
        "got {rules:?}"
    );
    assert!(
        rules.contains(&"ARCH-LSP-ARITY".to_string()),
        "got {rules:?}"
    );
    assert!(
        rules.contains(&"ARCH-LSP-REFUSED".to_string()),
        "got {rules:?}"
    );
}

#[test]
fn catches_isp_bloated_protocol_and_stubbed_implementation() {
    let tmp = TempDir::new().unwrap();
    let manifest = seed_clean_workspace(tmp.path());

    write_repo_file(
        tmp.path(),
        "src/pkg/resolver.py",
        r#"from typing import Protocol

class Bloated(Protocol):
    def a(self) -> int: ...
    def b(self) -> int: ...
    def c(self) -> int: ...
    def d(self) -> int: ...

class PartialImpl(Bloated):
    def a(self) -> int:
        return 1
    def b(self) -> int:
        pass
    def c(self) -> int:
        raise NotImplementedError
    def d(self) -> int:
        return 4
"#,
    );
    let rules = run_check(tmp.path(), &manifest);
    assert!(
        rules.contains(&"ARCH-ISP-BLOATED".to_string()),
        "got {rules:?}"
    );
    assert!(
        rules.contains(&"ARCH-ISP-STUB".to_string()),
        "got {rules:?}"
    );
}

#[test]
fn catches_mutable_value_type_low_cohesion_god_class_and_demeter_trainwreck() {
    let tmp = TempDir::new().unwrap();
    let manifest = seed_clean_workspace(tmp.path());

    // Mutable dataclass in frozen `catalogue` role.
    write_repo_file(
        tmp.path(),
        "src/pkg/catalogues/mutable.py",
        "from dataclasses import dataclass\n@dataclass\nclass MutableEntry:\n    x: int\n",
    );

    // Low-cohesion class (2 disconnected state islands: alpha vs beta) + 4-hop train wreck.
    write_repo_file(
        tmp.path(),
        "src/pkg/processes/internal.py",
        r#"class SplitBrain:
    def __init__(self) -> None:
        self.alpha = 1
        self.beta = 2

    def use_alpha(self) -> int:
        return self.alpha + 1

    def use_beta(self, ctx: object) -> int:
        _ = ctx.inner.deep.leaf.value
        return self.beta + 2
"#,
    );

    let rules = run_check(tmp.path(), &manifest);
    assert!(rules.contains(&"ARCH-IMMUT".to_string()), "got {rules:?}");
    assert!(
        rules.contains(&"ARCH-SRP-COHESION".to_string()),
        "got {rules:?}"
    );
    assert!(rules.contains(&"ARCH-LOD".to_string()), "got {rules:?}");
}

#[test]
fn catches_inline_suppressions_forbidden_mechanisms_and_manifest_weakening() {
    let tmp = TempDir::new().unwrap();
    let mut baseline = seed_clean_workspace(tmp.path());
    baseline.project.require_component_coverage = vec!["src".to_string()];

    // Top-level `construct()` function call must NOT trigger `.construct` attribute ban,
    // while `Foo.construct()` and `Foo.model_construct()` MUST trigger TEST-CHANCE.
    write_repo_file(
        tmp.path(),
        "src/pkg/processes/__init__.py",
        "import random  # type: ignore\ndef construct() -> int:\n    return 1\ny = construct()\nx = Foo.construct()\n",
    );
    write_repo_file(tmp.path(), "src/pkg/orphan.py", "VALUE = 1\n");

    let scanner = WorkspaceScanner::from_manifest(&baseline);
    let graph = scanner.scan(tmp.path(), &baseline).unwrap();
    let engine = ArchitectureEngine::new();
    let report = engine
        .check(
            tmp.path(),
            &tmp.path().join("architecture.toml"),
            &baseline,
            &graph,
            CheckFilter::default(),
        )
        .unwrap();
    let rules: Vec<String> = report
        .violations
        .iter()
        .map(|v| v.rule_id.clone())
        .collect();
    assert!(
        rules.contains(&"ARCH-SUPPRESS".to_string()),
        "got {rules:?}"
    );
    assert!(
        rules.contains(&"ARCH-UNMAPPED".to_string()),
        "got {rules:?}"
    );
    let chance_lines: Vec<usize> = report
        .violations
        .iter()
        .filter(|v| v.rule_id == "TEST-CHANCE")
        .map(|v| v.line)
        .collect();
    assert_eq!(chance_lines, vec![1, 5], "got {:#?}", report.violations);

    let mut weakened = baseline.clone();
    weakened
        .exemptions
        .push(tecton::domain::manifest::Exemption {
            rule: "TEST-CHANCE".to_string(),
            target: "src/pkg/processes/__init__.py".to_string(),
            reason: "Temporary test".to_string(),
        });
    let drift = weakened.diff_weakened_against(&baseline);
    assert_eq!(drift.len(), 1);
    assert!(drift[0].contains("added exemption"));
}

#[test]
fn verifies_arconis_links_and_emits_architecture_layer() {
    let tmp = TempDir::new().unwrap();
    let manifest = seed_clean_workspace(tmp.path());

    write_repo_file(
        tmp.path(),
        "docs/arch.arconis",
        r#"arconis 1
card forms_card "Forms" phys source "src/pkg/catalogues/forms.py" anchor "Form" at 10,10 size 200,80
card ghost_card "Ghost" phys source "src/pkg/missing.py" at 10,120 size 200,80
"#,
    );

    let report = check_arconis_diagram(tmp.path(), "docs/arch.arconis", &manifest).unwrap();
    assert_eq!(report.missing_paths.len(), 1);
    assert_eq!(report.items_missing_backlink.len(), 2);

    // Fix diagram and add source backlink comment.
    write_repo_file(
        tmp.path(),
        "docs/arch.arconis",
        r#"arconis 1
card forms_card "Forms" phys source "src/pkg/catalogues/forms.py" anchor "Form" at 10,10 size 200,80
"#,
    );
    let existing = fs::read_to_string(tmp.path().join("src/pkg/catalogues/forms.py")).unwrap();
    write_repo_file(
        tmp.path(),
        "src/pkg/catalogues/forms.py",
        &format!("# Arconis: docs/arch.arconis#item=forms_card\n{existing}"),
    );

    let clean_report = check_arconis_diagram(tmp.path(), "docs/arch.arconis", &manifest).unwrap();
    assert!(clean_report.is_clean(), "{clean_report:?}");

    let scanner = WorkspaceScanner::from_manifest(&manifest);
    let graph = scanner.scan(tmp.path(), &manifest).unwrap();
    let layer = emit_arconis_layer(&manifest, &graph, "architecture").unwrap();
    assert!(layer.contains("layer architecture"));
    assert!(layer.contains("arch_catalogues"));
}

#[test]
fn catches_cycles_tag_switches_self_lookups_and_ignores_imported_module_chains() {
    let tmp = TempDir::new().unwrap();
    let mut manifest = seed_clean_workspace(tmp.path());
    manifest
        .roles
        .get_mut("catalogue")
        .unwrap()
        .forbid_tag_switches = true;
    manifest
        .roles
        .get_mut("catalogue")
        .unwrap()
        .may_depend_on_roles
        .push("process".to_string());
    manifest.roles.get_mut("catalogue").unwrap().max_chain_depth = Some(2);

    // Create a component/module cycle (catalogues <-> processes), string-tag switch,
    // self-registry lookup, and an imported module constant chain (which must NOT trigger ARCH-LOD).
    write_repo_file(
        tmp.path(),
        "src/pkg/catalogues/forms.py",
        r#"import psycopg
from dataclasses import dataclass
from pkg.processes import build

BY_KEY: dict[str, object] = {}

@dataclass(frozen=True)
class Entry:
    key: str
    style: str = "a"

    def dispatch(self, a: int, b: int) -> int:
        _ = psycopg.pq.TransactionStatus.IDLE
        _ = BY_KEY["fjord-coast"]
        if self.style == "wave":
            return a + b
        elif self.style == "tidal":
            return a - b
        elif self.style == "glacial":
            return a
        return 0

@dataclass(frozen=True)
class Form(Entry):
    scale_m: float = 1.0
    def weight(self, cold: float) -> float:
        return cold
"#,
    );
    write_repo_file(
        tmp.path(),
        "src/pkg/catalogues/routes.py",
        r#"def parse_route(path: str) -> str:
    match path.split("/"):
        case ["", "api", "maps", map_id]:
            return map_id
        case _:
            raise ValueError("Unknown map route")
"#,
    );

    let scanner = WorkspaceScanner::from_manifest(&manifest);
    let graph = scanner.scan(tmp.path(), &manifest).unwrap();
    let engine = ArchitectureEngine::new();
    let report = engine
        .check(
            tmp.path(),
            &tmp.path().join("architecture.toml"),
            &manifest,
            &graph,
            CheckFilter::default(),
        )
        .unwrap();
    let rules: Vec<String> = report
        .violations
        .iter()
        .map(|v| v.rule_id.clone())
        .collect();
    assert!(
        !report
            .violations
            .iter()
            .any(|v| v.file.ends_with("routes.py") && v.rule_id == "ARCH-OCP-TAG-SWITCH"),
        "list destructuring match must not trigger ARCH-OCP-TAG-SWITCH: {:#?}",
        report.violations
    );
    assert!(
        rules.contains(&"ARCH-CYCLE-COMP".to_string()),
        "got {rules:?}"
    );
    assert!(
        rules.contains(&"ARCH-CYCLE-MOD".to_string()),
        "got {rules:?}"
    );
    assert!(
        rules.contains(&"ARCH-OCP-TAG-SWITCH".to_string()),
        "got {rules:?}"
    );
    assert!(
        rules.contains(&"ARCH-OCP-SELF-LOOKUP".to_string()),
        "got {rules:?}"
    );
    assert!(
        !rules.contains(&"ARCH-LOD".to_string()),
        "imported module namespace chain must not trigger ARCH-LOD, got {rules:?}"
    );
}

#[test]
fn catches_anti_gaming_loopholes_fake_frozen_indirect_tags_tier_bypass_and_anemic_bags() {
    let tmp = TempDir::new().unwrap();
    let mut manifest = seed_clean_workspace(tmp.path());
    manifest
        .roles
        .get_mut("catalogue")
        .unwrap()
        .forbid_tag_switches = true;
    // Illegal upward may_depend_on from Tier-1 `catalogues` into Tier-2 `resolver`.
    manifest
        .components
        .get_mut("catalogues")
        .unwrap()
        .may_depend_on
        .push("resolver".to_string());

    // Fake `@dataclass(frozen=True)` mutating `self.segs.append(...)` & `default_factory=list`,
    // plus indirect `frozenset` tag membership and string-keyed dict dispatch.
    write_repo_file(
        tmp.path(),
        "src/pkg/catalogues/cheats.py",
        r#"from dataclasses import dataclass, field

TERMINAL = frozenset(("outcrop", "spur"))
WEIGHTS = {"outcrop": 1.0, "spur": 0.5}

@dataclass(frozen=True)
class FakeFrozenGrower:
    kind: str
    segs: list[int] = field(default_factory=list, init=False)

    def grow(self) -> float:
        self.segs.append(1)
        if self.kind in TERMINAL:
            return WEIGHTS[self.kind]
        return 0.0
"#,
    );

    // 10-field anemic parameter bag unpacked by 2 procedural free functions.
    write_repo_file(
        tmp.path(),
        "src/pkg/processes/bag.py",
        r#"from dataclasses import dataclass

@dataclass(frozen=True)
class MegaInputs:
    f1: int
    f2: int
    f3: int
    f4: int
    f5: int
    f6: int
    f7: int
    f8: int
    f9: int
    f10: int

def part_one(bag: MegaInputs) -> int:
    return bag.f1 + bag.f2

def part_two(bag: MegaInputs) -> int:
    return bag.f9 + bag.f10
"#,
    );

    let scanner = WorkspaceScanner::from_manifest(&manifest);
    let graph = scanner.scan(tmp.path(), &manifest).unwrap();
    let engine = ArchitectureEngine::new();
    let report = engine
        .check(
            tmp.path(),
            &tmp.path().join("architecture.toml"),
            &manifest,
            &graph,
            CheckFilter::default(),
        )
        .unwrap();
    let rules: Vec<String> = report
        .violations
        .iter()
        .map(|v| v.rule_id.clone())
        .collect();
    assert!(
        rules.contains(&"ARCH-TIER-BYPASS".to_string()),
        "got {rules:?}"
    );
    assert!(rules.contains(&"ARCH-IMMUT".to_string()), "got {rules:?}");
    assert!(
        rules.contains(&"ARCH-SRP-ANEMIC".to_string()),
        "got {rules:?}"
    );
    let tag_hits = rules
        .iter()
        .filter(|r| r.as_str() == "ARCH-OCP-TAG-SWITCH")
        .count();
    assert_eq!(
        tag_hits, 2,
        "expected both frozenset and dict tag dispatch hits, got {:#?}",
        report.violations
    );
}

#[test]
fn catches_qlty_duplication_and_builds_inverted_remediation_playbooks() {
    let tmp = TempDir::new().unwrap();
    let manifest = seed_clean_workspace(tmp.path());

    let _ = std::process::Command::new("git")
        .arg("-C")
        .arg(tmp.path())
        .args(["init", "-q"])
        .status();
    write_repo_file(
        tmp.path(),
        ".qlty/qlty.toml",
        "config_version = \"0\"\n[smells]\nmode = \"comment\"\n[[source]]\nname = \"default\"\ndefault = true\n",
    );
    write_repo_file(
        tmp.path(),
        "src/pkg/processes/clones.py",
        r#"def alpha(items: list[int], scale: int, offset: int) -> list[int]:
    results: list[int] = []
    running = offset
    for idx, val in enumerate(items):
        if val > 10:
            step = (val * scale) + (idx * 3) - offset
            running += step
            results.append(running)
        elif val > 0:
            step = (val + scale) * 2 + idx
            running += step
            results.append(running)
        else:
            running -= idx + scale
            results.append(max(0, running))
    return results


def beta(values: list[int], factor: int, base: int) -> list[int]:
    outputs: list[int] = []
    accum = base
    for pos, num in enumerate(values):
        if num > 10:
            delta = (num * factor) + (pos * 3) - base
            accum += delta
            outputs.append(accum)
        elif num > 0:
            delta = (num + factor) * 2 + pos
            accum += delta
            outputs.append(accum)
        else:
            accum -= pos + factor
            outputs.append(max(0, accum))
    return outputs
"#,
    );

    let scanner = WorkspaceScanner::from_manifest(&manifest);
    let graph = scanner.scan(tmp.path(), &manifest).unwrap();
    let engine = ArchitectureEngine::new();
    let report = engine
        .check(
            tmp.path(),
            &tmp.path().join("architecture.toml"),
            &manifest,
            &graph,
            CheckFilter::default(),
        )
        .unwrap();

    if report.qlty_active {
        let dup_hits: Vec<_> = report
            .violations
            .iter()
            .filter(|v| v.rule_id == "ARCH-QLTY-DUP")
            .collect();
        assert_eq!(
            dup_hits.len(),
            1,
            "expected deduplicated clone cluster: {dup_hits:#?}"
        );
        assert!(dup_hits[0].summary.contains("YOU HAVE CODE DUPLICATION"));
        let pb = report
            .playbooks
            .get("ARCH-QLTY-DUP")
            .expect("playbook present");
        assert!(!pb.solid_recipe.is_empty());
        assert!(!pb.forbidden_bypasses.is_empty());
    }
}

fn duplicated_rows(extra_field: &str, logic: bool) -> String {
    let row = |name: &str, v: f64| {
        let traits: String = ["inlets", "capes", "bodies", "bars", "reefs"]
            .iter()
            .map(|t| {
                format!(
                    "    {t}=Trait(\n        rate=across(fine={v}, broad={v}),\n        aspect=steady({v}),\n        spread={v},\n        taper={v},\n        wander={v},\n    ),\n"
                )
            })
            .collect();
        format!("{name} = Shape(\n{traits}{extra_field})\n\n")
    };
    let copied = |name: &str| {
        let steps: String = (0..14)
            .map(|i| format!("    total += low * {i} + high if low > {i} else low - high / {i}\n"))
            .collect();
        format!(
            "def {name}(low: float, high: float) -> float:\n    total = 0.0\n{steps}    return total\n\n"
        )
    };
    let mut source = row("A", 0.1) + &row("B", 0.2);
    if logic {
        source += &(copied("first") + &copied("second"));
    }
    source
}

#[test]
fn accepted_rows_stay_accepted_when_edited_and_copied_logic_still_fails() {
    let tmp = TempDir::new().unwrap();
    let mut manifest = seed_clean_workspace(tmp.path());
    let init = std::process::Command::new("git")
        .arg("init")
        .current_dir(tmp.path())
        .output()
        .unwrap();
    assert!(init.status.success());
    write_repo_file(tmp.path(), ".qlty/qlty.toml", "config_version = \"0\"\n");
    let file = "src/pkg/catalogues/rows.py";
    let mut duplicates = |source: String, accepted: bool| {
        manifest.exemptions.clear();
        if accepted {
            manifest
                .exemptions
                .push(tecton::domain::manifest::Exemption {
                    rule: "ARCH-QLTY-DUP".to_string(),
                    target: format!("{file}:Shape"),
                    reason: "Rows state separately fitted values".to_string(),
                });
        }
        write_repo_file(tmp.path(), file, &source);
        let graph = WorkspaceScanner::from_manifest(&manifest)
            .scan(tmp.path(), &manifest)
            .unwrap();
        let report = ArchitectureEngine::new()
            .check(
                tmp.path(),
                &tmp.path().join("architecture.toml"),
                &manifest,
                &graph,
                CheckFilter::default(),
            )
            .unwrap();
        let found = report
            .violations
            .iter()
            .filter(|v| v.rule_id == "ARCH-QLTY-DUP")
            .count();
        report.qlty_active.then_some(found)
    };
    let Some(unaccepted) = duplicates(duplicated_rows("", false), false) else {
        return;
    };
    assert_eq!(unaccepted, 1);
    assert_eq!(duplicates(duplicated_rows("", false), true), Some(0));
    let edited = duplicated_rows("    grain=1.0,\n    coupling=0.5,\n", false);
    assert_eq!(duplicates(edited, true), Some(0));
    assert_eq!(duplicates(duplicated_rows("", true), true), Some(1));
}

#[test]
fn tecton_crate_upholds_its_own_clean_architecture_manifest() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest_path = Manifest::resolve_default_path(crate_dir);
    let manifest = Manifest::load(&manifest_path).unwrap();
    let scanner = WorkspaceScanner::from_manifest(&manifest);
    let graph = scanner.scan(crate_dir, &manifest).unwrap();
    let engine = ArchitectureEngine::new();
    let report = engine
        .check(
            crate_dir,
            &manifest_path,
            &manifest,
            &graph,
            CheckFilter::default(),
        )
        .unwrap();
    assert!(
        report.is_clean(),
        "self violations: {:#?}",
        report.violations
    );
    assert!(report.scanned_files >= 16);
}
