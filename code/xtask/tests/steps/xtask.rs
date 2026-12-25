// xtask.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Cucumber tests for `code/xtask` build version, signing resolver, bundle inventory, and dependency isolation.

#[allow(dead_code)]
#[path = "../../src/assets.rs"]
mod assets;
#[allow(dead_code)]
#[path = "../../src/build.rs"]
mod build;
#[allow(dead_code)]
#[path = "../../src/check.rs"]
mod check;

use build::version::BuildVersion;
use cucumber::{World, then, when};
use std::{collections::BTreeSet, path::Path, process::Command, sync::Mutex};

static ENV_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Default, World)]
struct XtaskWorld {
    versions: Vec<String>,
    plist_failed: bool,
    stamp_ok: bool,
    valid_count: Option<usize>,
    failed_rejected: bool,
    traversal_rejected: bool,
    bundle_count: usize,
    has_required_bundle_entries: bool,
    resolved_identity: String,
    isolation_passed: bool,
}

#[when("I advance BuildVersion across same-day and next-day dates")]
fn advance_versions(world: &mut XtaskWorld) {
    let v1 = BuildVersion::next("2026.12.24", None).expect("v1");
    let v2 = BuildVersion::next("2026.12.24", Some(&v1)).expect("v2");
    let v3 = BuildVersion::next("2026.12.25", Some(&v2)).expect("v3");
    world.versions = vec![v1.display(), v2.display(), v3.display()];
}

#[then(expr = "versions are {string}, {string}, and {string}")]
fn assert_versions(world: &mut XtaskWorld, a: String, b: String, c: String) {
    assert_eq!(world.versions, vec![a, b, c]);
}

#[when("I render a plist with missing placeholders")]
fn bad_plist(world: &mut XtaskWorld) {
    let v = BuildVersion::next("2026.12.24", None).expect("v");
    world.plist_failed = v.plist("<plist><dict></dict></plist>").is_err();
}

#[then("plist rendering fails")]
fn assert_bad_plist(world: &mut XtaskWorld) {
    assert!(world.plist_failed);
}

#[when("I verify a matching AI2AC_BUILD stamp inside binary bytes")]
fn verify_stamp(world: &mut XtaskWorld) {
    let v = BuildVersion::next("2026.12.24", None).expect("v");
    let sha = "0123456789abcdef0123456789abcdef01234567";
    let mut bytes = b"prefix-bytes-".to_vec();
    bytes.extend_from_slice(v.stamp(sha).as_bytes());
    bytes.extend_from_slice(b"-suffix");
    world.stamp_ok = v.verify_bytes(&bytes, sha).is_ok();
}

#[then("stamp verification succeeds")]
fn assert_stamp_ok(world: &mut XtaskWorld) {
    assert!(world.stamp_ok);
}

#[when("I parse valid and failed Cucumber summary lines")]
fn parse_summaries(world: &mut XtaskWorld) {
    world.valid_count = check::scenario_count("[Summary]\n12 scenarios (12 passed)\n").ok();
    world.failed_rejected =
        check::scenario_count("[Summary]\n12 scenarios (11 passed, 1 failed)\n").is_err();
}

#[then("only the wholly passing summary returns its positive count")]
fn assert_summaries(world: &mut XtaskWorld) {
    assert_eq!(world.valid_count, Some(12));
    assert!(world.failed_rejected);
}

#[when("I validate a path containing parent directory segments")]
fn bad_path(world: &mut XtaskWorld) {
    world.traversal_rejected = build::safe_path(Path::new("/tmp"), "../escape").is_err();
}

#[then("safe path validation rejects it")]
fn assert_bad_path(world: &mut XtaskWorld) {
    assert!(world.traversal_rejected);
}

#[when("I inspect the bundle inventory paths")]
fn inspect_bundle(world: &mut XtaskWorld) {
    let paths = build::bundle_paths();
    world.bundle_count = paths.len();
    world.has_required_bundle_entries = paths.contains("Contents/MacOS/ai2ac")
        && paths.contains("Contents/MacOS/ai2autoclick-mcp")
        && paths.contains("Contents/Info.plist")
        && paths.contains("Contents/Resources/LICENSE.txt")
        && paths.contains("Contents/Resources/app.icns");
}

#[then(
    "bundle paths include ai2ac, ai2autoclick-mcp, Info.plist, LICENSE.txt, and 13 artwork files"
)]
fn assert_bundle(world: &mut XtaskWorld) {
    assert!(world.has_required_bundle_entries);
    assert_eq!(world.bundle_count, 19);
}

#[when(expr = "I resolve the signing identity with AI2AC_SIGN_IDENTITY set to {string}")]
fn resolve_signing_with_override(world: &mut XtaskWorld, override_val: String) {
    let _guard = ENV_LOCK.lock().expect("env lock poisoned");
    let previous = std::env::var_os("AI2AC_SIGN_IDENTITY");
    // SAFETY: serialized under ENV_LOCK while no other thread mutates AI2AC_SIGN_IDENTITY.
    unsafe { std::env::set_var("AI2AC_SIGN_IDENTITY", &override_val) };
    world.resolved_identity = build::resolve_signing_identity();
    match previous {
        Some(value) => unsafe { std::env::set_var("AI2AC_SIGN_IDENTITY", value) },
        None => unsafe { std::env::remove_var("AI2AC_SIGN_IDENTITY") },
    }
}

#[then(expr = "the resolved signing identity is {string}")]
fn assert_resolved_identity(world: &mut XtaskWorld, expected: String) {
    assert_eq!(world.resolved_identity, expected);
}

fn tree_packages(root: &Path, package: &str, features: &str) -> BTreeSet<String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut cmd = Command::new(cargo);
    cmd.current_dir(root).args([
        "tree",
        "--locked",
        "-p",
        package,
        "--no-default-features",
        "--edges",
        "normal",
        "--prefix",
        "none",
        "--format",
        "{p}",
    ]);
    if !features.is_empty() {
        cmd.args(["--features", features]);
    }
    let output = cmd.output().expect("run cargo tree");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.split_whitespace().next().map(str::to_owned))
        .collect()
}

#[when("I inspect cargo tree graphs for backend, native, and client profiles")]
fn inspect_cargo_trees(world: &mut XtaskWorld) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root");
    let backend_default = tree_packages(&root, "ai2autoclick_backend", "");
    let backend_contract = tree_packages(&root, "ai2autoclick_backend", "contract");
    let native_default = tree_packages(&root, "ai2autoclick_native", "");
    let client_default = tree_packages(&root, "ai2autoclick_client", "");
    let client_ffi = tree_packages(&root, "ai2autoclick_client", "ffi");
    let client_mcp = tree_packages(&root, "ai2autoclick_client", "mcp");

    let forbidden = ["rmcp", "tokio", "tokio-util", "axum", "sqlx"];
    let clean = |pkgs: &BTreeSet<String>| forbidden.iter().all(|f| !pkgs.contains(*f));

    world.isolation_passed = backend_default == BTreeSet::from(["ai2autoclick_backend".into()])
        && clean(&backend_contract)
        && clean(&native_default)
        && clean(&client_default)
        && clean(&client_ffi)
        && client_mcp.contains("rmcp")
        && !client_mcp.contains("uniffi");
}

#[then(
    "default backend has zero dependencies and ffi/default client graphs exclude rmcp and tokio"
)]
fn assert_isolation(world: &mut XtaskWorld) {
    assert!(world.isolation_passed);
}

fn main() {
    futures::executor::block_on(XtaskWorld::run("tests/features/xtask.feature"));
}
// end xtask.rs
