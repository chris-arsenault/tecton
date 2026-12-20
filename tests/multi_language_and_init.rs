use std::fs;
use std::path::Path;

use clap::Parser;
use tecton::ast::WorkspaceScanner;
use tecton::cli::{Cli, run};
use tecton::domain::manifest::Manifest;
use tecton::rules::{ArchitectureEngine, CheckFilter};
use tempfile::TempDir;

fn write_file(root: &Path, rel: &str, content: &str) {
    let full = root.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(full, content).unwrap();
}

fn run_rules(root: &Path, manifest: &Manifest) -> Vec<String> {
    let manifest_path = root.join("tecton.toml");
    manifest.save(&manifest_path).unwrap();
    let scanner = WorkspaceScanner::from_manifest(manifest);
    let graph = scanner.scan(root, manifest).unwrap();
    let engine = ArchitectureEngine::new();
    let report = engine
        .check(
            root,
            &manifest_path,
            manifest,
            &graph,
            CheckFilter::default(),
        )
        .unwrap();
    let mut ids: Vec<String> = report.violations.into_iter().map(|v| v.rule_id).collect();
    ids.sort();
    ids.dedup();
    ids
}

#[test]
fn enforces_typescript_boundaries_cycles_and_solid_oop_rules() {
    let tmp = TempDir::new().unwrap();
    let manifest = Manifest::from_toml_str(
        r#"
[project]
name = "ts-app"
description = "TypeScript architecture test"
scan_roots = ["src"]
require_component_coverage = ["src"]

[roles.domain]
summary = "Pure TypeScript domain objects"
tier = "domain-value"
immutability = "frozen-types"
polymorphic_roots = ["Shape"]
require_override = true
forbid_tag_switches = true
max_protocol_methods = 2
max_stateful_lcom4 = 1
max_chain_depth = 2
may_depend_on_roles = ["domain"]

[roles.ui]
summary = "Frontend delivery views"
tier = "delivery"
forbid_tag_switches = true
max_stateful_lcom4 = 1
may_depend_on_roles = ["domain", "ui"]

[components."app.domain"]
role = "domain"
responsibility = "Domain geometry and contracts"
paths = ["src/domain/**/*.ts"]
public_contracts = ["src/domain/index"]

[components."app.ui"]
role = "ui"
responsibility = "Canvas views"
paths = ["src/ui/**/*.ts"]
"#,
    )
    .unwrap();

    write_file(
        tmp.path(),
        "src/domain/index.ts",
        r#"
export abstract class Shape {
    abstract area(): number;
}

export class Circle extends Shape {
    radius: number = 1; // missing readonly -> ARCH-IMMUT

    // missing `override` -> ARCH-LSP-OVERRIDE
    area(): number {
        this.radius += 1;
        return this.radius * this.radius;
    }
}

export interface BloatedPort {
    one(): void;
    two(): void;
    three(): void;
}
"#,
    );

    write_file(
        tmp.path(),
        "src/domain/internal.ts",
        r#"
import { renderView } from "../ui/view"; // upward import -> ARCH-DEP + cycle -> ARCH-CYCLE-MOD

export class DisjointService {
    readonly alpha: number = 1;
    readonly beta: number = 2;
    readonly gamma: number = 3;
    readonly delta: number = 4;
    readonly epsilon: number = 5;
    readonly zeta: number = 6;

    firstCluster(): number {
        return this.alpha + this.beta + this.gamma;
    }

    secondCluster(): number {
        return this.delta + this.epsilon + this.zeta;
    }

    deepChain(ctx: any): number {
        return ctx.session.account.balance; // 3 hops -> ARCH-LOD
    }
}
"#,
    );

    write_file(
        tmp.path(),
        "src/ui/view.ts",
        r#"
// @ts-ignore
import { Shape, Circle, BloatedPort } from "../domain";
import { DisjointService } from "../domain/internal"; // bypasses index -> ARCH-ENCAP

export class StubAdapter implements BloatedPort {
    one(): void {}
    two(): void {
        throw new Error("Not implemented");
    }
    three(): void {}
}

export function renderView(shape: Shape, item: { kind: string }): number {
    if (shape instanceof Circle) {
        return shape.area();
    }
    switch (item.kind) {
        case "alpha":
            return 1 + new DisjointService().firstCluster();
        case "beta":
            return 2;
        default:
            return 0;
    }
}
"#,
    );

    let rules = run_rules(tmp.path(), &manifest);
    for expected in [
        "ARCH-CYCLE-COMP",
        "ARCH-CYCLE-MOD",
        "ARCH-DEP",
        "ARCH-ENCAP",
        "ARCH-IMMUT",
        "ARCH-ISP-BLOATED",
        "ARCH-ISP-STUB",
        "ARCH-LOD",
        "ARCH-LSP-OVERRIDE",
        "ARCH-OCP-DOWNCAST",
        "ARCH-OCP-TAG-SWITCH",
        "ARCH-SRP-COHESION",
        "ARCH-SUPPRESS",
    ] {
        assert!(
            rules.contains(&expected.to_string()),
            "expected {expected} in {rules:?}"
        );
    }
}

#[test]
fn enforces_rust_multi_crate_boundaries_cohesion_anemic_bags_and_tag_switches() {
    let tmp = TempDir::new().unwrap();
    let manifest = Manifest::from_toml_str(
        r#"
[project]
name = "rust-ws"
description = "Multi-crate Rust workspace test"
scan_roots = ["crates"]
require_component_coverage = ["crates"]

[roles.core]
summary = "Pure frozen domain values"
tier = "domain-value"
immutability = "frozen-types"
forbid_tag_switches = true
max_protocol_methods = 2
max_stateful_lcom4 = 1
max_chain_depth = 2
may_depend_on_roles = ["core"]

[roles.service]
summary = "Application services"
tier = "application"
forbid_tag_switches = true
max_stateful_lcom4 = 1
max_chain_depth = 2
may_depend_on_roles = ["core", "service"]

[components."ws.core"]
role = "core"
responsibility = "Core billing values"
paths = ["crates/billing-core/src/**/*.rs"]
public_contracts = ["billing_core::invoice"]

[components."ws.service"]
role = "service"
responsibility = "Billing orchestration"
paths = ["crates/billing-service/src/**/*.rs"]
"#,
    )
    .unwrap();

    write_file(
        tmp.path(),
        "crates/billing-core/src/invoice.rs",
        r#"
use billing_service::runner::run_job;

pub struct MutableAccumulator {
    items: Vec<i32>,
}

impl MutableAccumulator {
    pub fn record(&mut self, v: i32) {
        self.items.push(v);
    }
}

pub trait WideTrait {
    fn a(&self);
    fn b(&self);
    fn c(&self);
}
"#,
    );

    write_file(
        tmp.path(),
        "crates/billing-core/src/secret.rs",
        "pub struct SecretInternal;\n",
    );

    write_file(
        tmp.path(),
        "crates/billing-service/src/runner.rs",
        r#"
use billing_core::secret::SecretInternal;

#[allow(dead_code)]
pub struct SplitService {
    left_a: i32,
    left_b: i32,
    right_a: i32,
    right_b: i32,
}

impl SplitService {
    pub fn mutate_left(&mut self) -> i32 {
        self.left_a += 1;
        self.left_a + self.left_b
    }

    pub fn mutate_right(&mut self) -> i32 {
        self.right_a += 1;
        self.right_a + self.right_b
    }
}

pub struct AnemicBag {
    pub f1: i32,
    pub f2: i32,
    pub f3: i32,
    pub f4: i32,
    pub f5: i32,
    pub f6: i32,
    pub f7: i32,
    pub f8: i32,
    pub f9: i32,
    pub f10: i32,
}

pub fn step_one(bag: &AnemicBag) -> i32 {
    bag.f1 + bag.f2
}

pub fn step_two(bag: &AnemicBag) -> i32 {
    bag.f3 + bag.f4
}

pub struct OrderView {
    pub kind: String,
}

pub fn run_job(order: &OrderView, ctx: & SecretWrapper) -> i32 {
    let _ = SecretInternal;
    let _ = ctx.inner.account.limit;
    match order.kind.as_str() {
        "standard" => 1,
        "express" => 2,
        _ => 0,
    }
}

pub struct SecretWrapper {
    pub inner: InnerA,
}
pub struct InnerA {
    pub account: InnerB,
}
pub struct InnerB {
    pub limit: i32,
}
"#,
    );

    let rules = run_rules(tmp.path(), &manifest);
    for expected in [
        "ARCH-CYCLE-COMP",
        "ARCH-DEP",
        "ARCH-ENCAP",
        "ARCH-IMMUT",
        "ARCH-ISP-BLOATED",
        "ARCH-LOD",
        "ARCH-OCP-TAG-SWITCH",
        "ARCH-SRP-ANEMIC",
        "ARCH-SRP-COHESION",
        "ARCH-SUPPRESS",
    ] {
        assert!(
            rules.contains(&expected.to_string()),
            "expected {expected} in {rules:?}"
        );
    }
}

#[test]
fn cli_init_bootstraps_manifest_and_qlty_config_and_supports_legacy_fallback() {
    let tmp = TempDir::new().unwrap();
    write_file(tmp.path(), "src/lib.rs", "pub fn hello() -> i32 { 42 }\n");

    let cli = Cli::parse_from([
        "tecton",
        "--root",
        tmp.path().to_str().unwrap(),
        "init",
        "--name",
        "demo-service",
    ]);
    assert_eq!(run(cli).unwrap(), 0);
    assert!(tmp.path().join("tecton.toml").is_file());
    assert!(tmp.path().join(".qlty/qlty.toml").is_file());

    let loaded = Manifest::load(&Manifest::resolve_default_path(tmp.path())).unwrap();
    assert_eq!(loaded.project.name, "demo-service");
    assert_eq!(loaded.project.scan_roots, vec!["src".to_string()]);
    assert!(loaded.roles.contains_key("domain-value"));

    // Duplicate init refuses to clobber existing manifest.
    let dup = Cli::parse_from(["tecton", "--root", tmp.path().to_str().unwrap(), "init"]);
    assert!(run(dup).is_err());

    // Legacy `architecture.toml` fallback resolves automatically when `tecton.toml` is absent.
    let legacy_dir = TempDir::new().unwrap();
    loaded
        .save(&legacy_dir.path().join("architecture.toml"))
        .unwrap();
    assert_eq!(
        Manifest::resolve_default_path(legacy_dir.path()),
        legacy_dir.path().join("architecture.toml")
    );
}

#[test]
fn catches_typescript_anti_gaming_indirect_tags_self_lookup_harvested_keys_dynamic_imports_and_fake_readonly()
 {
    let tmp = TempDir::new().unwrap();
    let manifest = Manifest::from_toml_str(
        r#"
[project]
name = "ts-parity"
description = "TypeScript anti-gaming parity test"
scan_roots = ["src"]
require_component_coverage = ["src"]

[roles.catalogue]
summary = "Frozen polymorphic TypeScript catalogue"
tier = "domain-value"
immutability = "frozen-types"
polymorphic_roots = ["Entry"]
forbid_tag_switches = true
may_depend_on_roles = ["catalogue"]

[roles.ui]
summary = "Outer UI layer"
tier = "delivery"
forbid_tag_switches = true
may_depend_on_roles = ["catalogue", "ui"]

[components."app.catalogue"]
role = "catalogue"
responsibility = "Polymorphic entries"
paths = ["src/catalogue/**/*.ts"]

[components."app.ui"]
role = "ui"
responsibility = "UI views"
paths = ["src/ui/**/*.ts"]
"#,
    )
    .unwrap();

    write_file(
        tmp.path(),
        "src/catalogue/entries.ts",
        r#"
export const BY_KEY: Record<string, Entry> = {};

export class Entry {
    readonly key: string;
    readonly items: string[] = []; // mutable array despite `readonly` -> ARCH-IMMUT

    constructor(opts: { key: string }) {
        this.key = opts.key;
    }

    siblingWeight(): number {
        const peer = BY_KEY["archipelago"]; // ARCH-OCP-SELF-LOOKUP
        return peer ? ["archipelago", "atoll"].indexOf(this.key) : 0;
    }

    async sneakyLazyImport(): Promise<unknown> {
        return await import("../ui/view"); // dynamic function-body import -> ARCH-DEP + ARCH-CYCLE-MOD
    }
}

export const ARCHIPELAGO = new Entry({ key: "archipelago" });
"#,
    );

    write_file(
        tmp.path(),
        "src/ui/view.ts",
        r#"
import { Entry } from "../catalogue/entries";

const SPECIAL_KINDS = new Set(["atoll", "volcanic"]);
const WEIGHTS = { atoll: 1.0, volcanic: 2.0 };

export function scoreEntry(entry: Entry, tagObj: { kind: string }): number {
    if (entry.key === "archipelago") { // harvested catalogue key -> ARCH-OCP-SWITCH
        return 99;
    }
    if (SPECIAL_KINDS.has(tagObj.kind)) { // indirect Set tag switch -> ARCH-OCP-TAG-SWITCH
        return WEIGHTS[tagObj.kind]; // indirect dict tag switch -> ARCH-OCP-TAG-SWITCH
    }
    return 0;
}
"#,
    );

    let rules = run_rules(tmp.path(), &manifest);
    for expected in [
        "ARCH-CYCLE-COMP",
        "ARCH-CYCLE-MOD",
        "ARCH-DEP",
        "ARCH-IMMUT",
        "ARCH-OCP-SELF-LOOKUP",
        "ARCH-OCP-SWITCH",
        "ARCH-OCP-TAG-SWITCH",
    ] {
        assert!(
            rules.contains(&expected.to_string()),
            "expected {expected} in {rules:?}"
        );
    }
}

#[test]
fn catches_rust_anti_gaming_indirect_tags_matches_macro_self_lookup_harvested_keys_nested_use_and_interior_mutability()
 {
    let tmp = TempDir::new().unwrap();
    let manifest = Manifest::from_toml_str(
        r#"
[project]
name = "rust-parity"
description = "Rust anti-gaming parity test"
scan_roots = ["crates"]
require_component_coverage = ["crates"]

[roles.catalogue]
summary = "Frozen polymorphic Rust catalogue"
tier = "domain-value"
immutability = "frozen-types"
polymorphic_roots = ["Entry"]
forbid_tag_switches = true
may_depend_on_roles = ["catalogue"]

[roles.service]
summary = "Outer service layer"
tier = "application"
forbid_tag_switches = true
may_depend_on_roles = ["catalogue", "service"]

[components."ws.catalogue"]
role = "catalogue"
responsibility = "Polymorphic catalogue entries"
paths = ["crates/cat/src/**/*.rs"]

[components."ws.service"]
role = "service"
responsibility = "Service runner"
paths = ["crates/svc/src/**/*.rs"]
"#,
    )
    .unwrap();

    write_file(
        tmp.path(),
        "crates/cat/src/entries.rs",
        r#"
use std::cell::RefCell;
use std::collections::BTreeMap;

pub struct Entry {
    pub key: String,
    pub hidden_cache: RefCell<Vec<i32>>, // interior mutability without `&mut self` -> ARCH-IMMUT
}

impl Entry {
    pub fn sibling_score(&self, by_key: &BTreeMap<String, Entry>) -> usize {
        let BY_KEY = by_key;
        let _ = BY_KEY.get("archipelago"); // ARCH-OCP-SELF-LOOKUP
        ["archipelago", "atoll"].iter().position(|k| *k == self.key).unwrap_or(0)
    }
}

pub fn seed_entry() -> Entry {
    use svc::runner::score_entry; // nested lazy fn-body `use` -> ARCH-DEP + ARCH-CYCLE-MOD
    let _ = score_entry;
    Entry {
        key: "archipelago".to_string(),
        hidden_cache: RefCell::new(Vec::new()),
    }
}
"#,
    );

    write_file(
        tmp.path(),
        "crates/svc/src/runner.rs",
        r#"
use cat::entries::Entry;

const SPECIAL_KINDS: &[&str] = &["atoll", "volcanic"];

pub struct Item {
    pub kind: String,
}

pub fn score_entry(entry: &Entry, item: &Item) -> i32 {
    if entry.key == "archipelago" { // harvested catalogue key -> ARCH-OCP-SWITCH
        return 100;
    }
    if SPECIAL_KINDS.contains(&item.kind.as_str()) { // indirect slice tag switch -> ARCH-OCP-TAG-SWITCH
        return 10;
    }
    if matches!(item.kind.as_str(), "reef" | "lagoon") { // matches! tag switch -> ARCH-OCP-TAG-SWITCH
        return 5;
    }
    0
}
"#,
    );

    let rules = run_rules(tmp.path(), &manifest);
    for expected in [
        "ARCH-CYCLE-COMP",
        "ARCH-CYCLE-MOD",
        "ARCH-DEP",
        "ARCH-IMMUT",
        "ARCH-OCP-SELF-LOOKUP",
        "ARCH-OCP-SWITCH",
        "ARCH-OCP-TAG-SWITCH",
    ] {
        assert!(
            rules.contains(&expected.to_string()),
            "expected {expected} in {rules:?}"
        );
    }
}
