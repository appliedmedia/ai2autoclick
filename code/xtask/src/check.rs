// check.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Full regression gate enforcing <10m budget, >=80% in-memory Rust Cucumber ratio, <5 E2E, and 0 app launches.

use crate::{
    assets::{Result, head},
    build::{self, Artifact, artifact, safe_path, verify_artifacts, verify_license_sha256},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs::{self, File, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(crate) const EVIDENCE: &str = "target/check-evidence";
const BUDGET: Duration = Duration::from_secs(600);
const CLIENT: &str = "ai2autoclick_client";
const NATIVE: &str = "ai2autoclick_native";
const BACKEND: &str = "ai2autoclick_backend";
static TIMING: Mutex<()> = Mutex::new(());

#[derive(Debug, Deserialize)]
pub(crate) struct Metadata {
    packages: Vec<Package>,
}

#[derive(Debug, Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    features: BTreeMap<String, Vec<String>>,
    targets: Vec<Target>,
}

#[derive(Debug, Deserialize)]
struct Target {
    name: String,
    kind: Vec<String>,
    #[serde(default, rename = "required-features")]
    required_features: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Family {
    pub package: String,
    pub target: String,
    pub features: Vec<String>,
    pub slow_e2e: bool,
    directory: PathBuf,
}

impl Family {
    fn name(&self) -> String {
        format!("{}-{}", self.package, self.target)
    }
}

pub(crate) fn plan(root: &Path, metadata: Metadata) -> Result<Vec<Family>> {
    let runtime: BTreeSet<_> = metadata
        .packages
        .iter()
        .filter(|package| package.manifest_path.starts_with(root.join("code/crates")))
        .map(|package| package.name.as_str())
        .collect();
    if runtime != BTreeSet::from([BACKEND, CLIENT, NATIVE])
        || metadata.packages.len() != 4
        || !metadata
            .packages
            .iter()
            .any(|package| package.name == "xtask")
    {
        return Err("check requires exactly three runtime packages plus tooling-only xtask".into());
    }
    let mut families = Vec::new();
    for package in metadata.packages {
        if matches!(package.name.as_str(), BACKEND | CLIENT)
            && package
                .features
                .get("default")
                .is_none_or(|features| !features.is_empty())
        {
            return Err(format!("{} must have empty default features", package.name).into());
        }
        let relative = package
            .manifest_path
            .strip_prefix(root)?
            .to_str()
            .ok_or("invalid manifest path")?;
        safe_path(root, relative)?;
        let directory = package
            .manifest_path
            .parent()
            .ok_or("missing package directory")?;
        for target in package
            .targets
            .into_iter()
            .filter(|target| target.kind == ["test"])
        {
            let mut features = target.required_features;
            features.sort();
            features.dedup();
            if features.contains(&"ffi".into()) && features.contains(&"mcp".into()) {
                return Err("runtime test profiles must not unify ffi and MCP features".into());
            }
            let slow_e2e = package.name == CLIENT && target.name == "e2e_ipc";
            families.push(Family {
                package: package.name.clone(),
                target: target.name,
                features,
                slow_e2e,
                directory: directory.into(),
            });
        }
    }
    let inventory: BTreeSet<_> = families.iter().map(Family::name).collect();
    for (package, targets) in [
        (BACKEND, &["contract"][..]),
        (
            CLIENT,
            &[
                "foundation",
                "scheduler",
                "ui_projection",
                "mcp_protocol",
                "e2e_ipc",
            ][..],
        ),
        (NATIVE, &["native"][..]),
        ("xtask", &["xtask"][..]),
    ] {
        for target in targets {
            if !inventory.contains(&format!("{package}-{target}")) {
                return Err(
                    format!("required regression family is missing: {package}/{target}").into(),
                );
            }
        }
    }
    Ok(families)
}

pub(crate) fn scenario_count(output: &str) -> Result<usize> {
    let mut counts = Vec::new();
    for line in output.lines().map(str::trim) {
        let Some((number, rest)) = line.split_once(' ') else {
            continue;
        };
        let Ok(count) = number.parse::<usize>() else {
            continue;
        };
        if rest.starts_with("scenario ")
            || rest.starts_with("scenarios ")
            || rest == "scenarios"
            || rest == "scenario"
        {
            let expected = format!(
                "{} ({} passed)",
                if count == 1 { "scenario" } else { "scenarios" },
                count
            );
            if count == 0 || rest != expected {
                return Err(
                    format!("zero, skipped, failed, or malformed scenario result: {line}").into(),
                );
            }
            counts.push(count);
        }
    }
    if counts.len() != 1 {
        return Err("required runner did not report exactly one passing scenario summary".into());
    }
    Ok(counts[0])
}

#[derive(Clone)]
struct Attempt {
    root: PathBuf,
    sha: String,
    id: String,
    deadline: Instant,
}

#[derive(Debug, Serialize)]
struct Outcome {
    stage: String,
    count: usize,
    slow_e2e: bool,
    elapsed_seconds: f64,
    #[serde(skip)]
    output: String,
}

impl Attempt {
    fn new(root: &Path, sha: &str, id: &str) -> Self {
        Self {
            root: root.into(),
            sha: sha.into(),
            id: id.into(),
            deadline: Instant::now() + BUDGET,
        }
    }

    fn execute(
        &self,
        stage: &str,
        mut command: Command,
        workers: usize,
        slow_e2e: bool,
        validate: impl FnOnce(&str) -> Result<usize>,
    ) -> Result<Outcome> {
        if command.get_current_dir().is_none() {
            command.current_dir(&self.root);
        }
        let description = format!("{command:?}");
        let stdout = safe_path(
            &self.root,
            &format!("{EVIDENCE}/{}-{stage}.stdout", self.id),
        )?;
        let stderr = safe_path(
            &self.root,
            &format!("{EVIDENCE}/{}-{stage}.stderr", self.id),
        )?;
        fs::create_dir_all(stdout.parent().ok_or("missing check evidence parent")?)?;
        command
            .stdout(Stdio::from(File::create(&stdout)?))
            .stderr(Stdio::from(File::create(&stderr)?));
        let started_at = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
        let started = Instant::now();
        let mut exit_status = 1;
        println!("CHECK_STAGE_START {stage} command={description}");
        let result = (|| -> Result<(String, usize)> {
            if Instant::now() >= self.deadline {
                return Err("full check exceeded its 10-minute budget".into());
            }
            let mut child = build::OwnedChild::spawn(command, &stdout, &stderr)?;
            let waited = (|| -> Result<_> {
                let mut sizes = (0, 0);
                let mut progress = Instant::now();
                loop {
                    if let Some(status) = child.try_wait()? {
                        return Ok(status);
                    }
                    let observed = (stdout.metadata()?.len(), stderr.metadata()?.len());
                    if observed != sizes {
                        sizes = observed;
                        progress = Instant::now();
                    }
                    if Instant::now() >= self.deadline
                        || progress.elapsed() >= Duration::from_secs(300)
                    {
                        return Err("check stage exceeded its total/progress deadline".into());
                    }
                    thread::sleep(Duration::from_millis(20));
                }
            })();
            let outcome = (|| {
                let status = waited?;
                exit_status = status.code().unwrap_or(1);
                if !status.success() {
                    return Err(format!(
                        "{stage} exited {status}; see {}: {}",
                        stderr.display(),
                        fs::read_to_string(&stderr)?
                    )
                    .into());
                }
                let output = fs::read_to_string(&stdout)?;
                let count = validate(&output)?;
                Ok((output, count))
            })();
            child
                .finish(outcome.is_err())
                .map_err(|error| format!("{stage}: cleanup failed after {outcome:?}: {error}"))?;
            outcome
        })();
        if result.is_err() && exit_status == 0 {
            exit_status = 1;
        }
        let elapsed_seconds = started.elapsed().as_secs_f64();
        {
            let _guard = TIMING.lock().map_err(|_| "check timing lock poisoned")?;
            build::record_timing(
                &self.root,
                EVIDENCE,
                &json!({
                    "attempt": self.id, "stage": stage, "started_at": started_at,
                    "finished_at": SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis(),
                    "elapsed_seconds": elapsed_seconds, "git_sha": self.sha,
                    "environment": "macos-arm64:explicit-features:regression", "worker_count": workers,
                    "command": description, "exit_status": exit_status,
                    "scenario_count": result.as_ref().ok().map(|(_, count)| count),
                    "error": result.as_ref().err().map(ToString::to_string),
                    "stdout": stdout, "stderr": stderr,
                }),
            )?;
        }
        let (output, count) = result?;
        Ok(Outcome {
            stage: stage.into(),
            count,
            slow_e2e,
            elapsed_seconds,
            output,
        })
    }

    fn cargo(&self, arguments: &[&str]) -> Result<Command> {
        let mut command = Command::new(std::env::var_os("CARGO").ok_or("CARGO unavailable")?);
        command
            .current_dir(&self.root)
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .args(arguments);
        Ok(command)
    }

    fn cargo_stage(&self, stage: &str, arguments: &[&str]) -> Result<Outcome> {
        self.execute(stage, self.cargo(arguments)?, 1, false, |_| Ok(0))
    }
}

#[derive(Clone, Debug, Serialize)]
struct Prepared {
    family: Family,
    executable: PathBuf,
    artifacts: Vec<Artifact>,
    git_sha: String,
}

fn prepare(attempt: &Attempt, families: Vec<Family>) -> Result<Vec<Prepared>> {
    let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for family in families {
        groups
            .entry((family.package.clone(), family.features.clone()))
            .or_default()
            .push(family);
    }
    let mut prepared = Vec::new();
    for ((package, features), families) in groups {
        let mut command = attempt.cargo(&[
            "test",
            "--locked",
            "--no-default-features",
            "-p",
            &package,
            "--no-run",
            "--message-format=json",
        ])?;
        if !features.is_empty() {
            command.arg("--features").arg(features.join(","));
        }
        for family in &families {
            command.arg("--test").arg(&family.target);
        }
        let stage = format!(
            "prepare-{package}-{}",
            if features.is_empty() {
                "default".into()
            } else {
                features.join("+")
            }
        );
        let output = attempt
            .execute(&stage, command, 1, false, |_| Ok(0))?
            .output;
        let mut executables = BTreeMap::new();
        let mut artifacts = Vec::new();
        for line in output.lines() {
            let message: Value = serde_json::from_str(line)?;
            if message["reason"] != "compiler-artifact" {
                continue;
            }
            if let Some(path) = message["executable"].as_str() {
                let path = PathBuf::from(path);
                let relative = path
                    .strip_prefix(&attempt.root)?
                    .to_str()
                    .ok_or("invalid compiler executable path")?;
                if !path.starts_with(attempt.root.join("target")) {
                    return Err("cross-worktree test executable".into());
                }
                artifacts.push(artifact(&attempt.root, relative)?);
                if message["target"]["kind"] == json!(["test"]) {
                    let name = message["target"]["name"]
                        .as_str()
                        .ok_or("missing test target name")?;
                    if executables.insert(name.to_owned(), path).is_some() {
                        return Err("duplicate prepared test executable".into());
                    }
                }
            }
        }
        for family in families {
            let executable = executables.remove(&family.target).ok_or_else(|| {
                format!(
                    "no executable for required family {}/{}",
                    package, family.target
                )
            })?;
            prepared.push(Prepared {
                family,
                executable,
                artifacts: artifacts.clone(),
                git_sha: attempt.sha.clone(),
            });
        }
    }
    Ok(prepared)
}

fn run_family(attempt: &Attempt, prepared: Prepared) -> Result<Outcome> {
    if prepared.git_sha != attempt.sha || head(&attempt.root)? != attempt.sha {
        return Err("prepared check family has stale source identity".into());
    }
    verify_artifacts(&attempt.root, &prepared.artifacts)?;
    let mut command = Command::new(&prepared.executable);
    command.current_dir(&prepared.family.directory).args([
        "--concurrency",
        "1",
        "--color",
        "never",
    ]);
    attempt.execute(
        &prepared.family.name(),
        command,
        1,
        prepared.family.slow_e2e,
        scenario_count,
    )
}

fn parallel(attempt: &Attempt, families: Vec<Prepared>, workers: usize) -> Result<Vec<Outcome>> {
    let queue = Arc::new(Mutex::new(VecDeque::from(families)));
    let outcomes = Arc::new(Mutex::new(Vec::new()));
    thread::scope(|scope| {
        let mut threads = Vec::new();
        for _ in 0..workers {
            let queue = queue.clone();
            let outcomes = outcomes.clone();
            threads.push(scope.spawn(move || -> std::result::Result<(), String> {
                loop {
                    let next = queue
                        .lock()
                        .map_err(|_| "family queue poisoned")?
                        .pop_front();
                    let Some(prepared) = next else {
                        break;
                    };
                    let result = run_family(attempt, prepared).map_err(|e| e.to_string());
                    let failed = result.is_err();
                    outcomes
                        .lock()
                        .map_err(|_| "family results poisoned")?
                        .push(result);
                    if failed {
                        break;
                    }
                }
                Ok(())
            }));
        }
        for thread in threads {
            thread
                .join()
                .map_err(|_| "check family worker panicked")??;
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })?;
    let results = Arc::try_unwrap(outcomes)
        .map_err(|_| "family result ownership remained shared")?
        .into_inner()
        .map_err(|_| "family results poisoned")?;
    results
        .into_iter()
        .map(|result| result.map_err(Into::into))
        .collect()
}

fn graph(attempt: &Attempt, package: &str, features: &str, empty: bool) -> Result<()> {
    let mut command = attempt.cargo(&[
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
    ])?;
    if !features.is_empty() {
        command.args(["--features", features]);
    }
    let stage = format!(
        "graph-{package}-{}",
        if features.is_empty() {
            "default"
        } else {
            features
        }
    );
    attempt.execute(&stage, command, 1, false, |output| {
        let packages: BTreeSet<_> = output
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        if !packages.contains(package)
            || (empty && packages != BTreeSet::from([package]))
            || packages.iter().any(|package| {
                [
                    "rmcp",
                    "tokio",
                    "tokio-util",
                    "axum",
                    "sqlx",
                    "schemars",
                    "uniffi_bindgen",
                ]
                .contains(package)
            })
        {
            return Err(
                format!("forbidden dependency in isolated graph {stage}: {packages:?}").into(),
            );
        }
        Ok(0)
    })?;
    Ok(())
}

fn sources(attempt: &Attempt, phase: &str) -> Result<Vec<Artifact>> {
    let mut status = Command::new("git");
    status
        .current_dir(&attempt.root)
        .args(["status", "--porcelain", "--untracked-files=normal"]);
    attempt.execute(
        &format!("source-clean-{phase}"),
        status,
        1,
        false,
        |output| {
            if !output.is_empty() {
                return Err("check requires a clean committed source tree".into());
            }
            Ok(0)
        },
    )?;
    let mut files = Command::new("git");
    files.current_dir(&attempt.root).args(["ls-files", "-z"]);
    let files = attempt
        .execute(
            &format!("source-inventory-{phase}"),
            files,
            1,
            false,
            |_| Ok(0),
        )?
        .output;
    files
        .split('\0')
        .filter(|file| !file.is_empty())
        .map(|file| artifact(&attempt.root, file))
        .collect()
}

fn bundle_result(root: &Path, sha: &str, output: &str) -> Result<(PathBuf, usize, String)> {
    if !output
        .lines()
        .any(|line| line.starts_with("BUILD_OK ") && line.contains(sha))
    {
        return Err(
            "canonical release build did not identify a successful current-SHA bundle".into(),
        );
    }
    let paths: Vec<_> = output
        .lines()
        .filter_map(|line| {
            line.strip_prefix("BUILD_RECEIPT path=")?
                .split_once(" sha=")
                .map(|(path, _)| PathBuf::from(path))
        })
        .collect();
    if paths.len() != 1 || !paths[0].starts_with(root.join(build::EVIDENCE)) {
        return Err("canonical build must identify exactly one worktree-local receipt".into());
    }
    let receipt_path = safe_path(
        root,
        paths[0]
            .strip_prefix(root)?
            .to_str()
            .ok_or("invalid receipt path")?,
    )?;
    let receipt: Value = serde_json::from_slice(&fs::read(&receipt_path)?)?;
    if receipt["git_sha"] != sha
        || receipt["target"] != build::TARGET
        || receipt["source_root"] != json!(root)
        || receipt["configuration"] != "release"
        || receipt["app_launched"] != false
    {
        return Err(
            "canonical bundle receipt has stale or mixed source/configuration identity".into(),
        );
    }
    let signing_identity = receipt["signing_identity"]
        .as_str()
        .unwrap_or("-")
        .to_owned();
    let artifacts: Vec<Artifact> = serde_json::from_value(receipt["artifacts"].clone())?;
    let paths: BTreeSet<_> = artifacts.iter().map(|record| record.path.clone()).collect();
    if paths != build::bundle_paths() || paths.len() != artifacts.len() {
        return Err(
            "canonical signed bundle artifact inventory is incomplete or duplicated".into(),
        );
    }
    verify_artifacts(&root.join(build::TARGET), &artifacts)?;
    crate::assets::verify(root, sha)?;
    let contracts = receipt["commands"]
        .as_array()
        .ok_or("missing canonical build command evidence")?
        .iter()
        .find(|command| command["stage"] == "swift-contract-test")
        .and_then(|command| command["stdout"].as_str())
        .ok_or("canonical build omitted native support contract evidence")?;
    let groups = fs::read_to_string(safe_path(root, contracts)?)?
        .lines()
        .filter(|line| {
            line.starts_with("Given ") && line.contains(", When ") && line.contains(", Then ")
        })
        .count();
    if groups < 5 {
        return Err(
            "native support harness selected fewer than five required contract groups".into(),
        );
    }
    Ok((receipt_path, groups, signing_identity))
}

pub(crate) fn run(root: &Path, sha: &str, id: &str) -> Result<usize> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Err("check requires an arm64 macOS host".into());
    }
    let lock = safe_path(root, &format!("{EVIDENCE}/check.lock"))?;
    let _lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .mode(0o600)
        .open(lock)?;
    unsafe extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }
    use std::os::fd::AsRawFd;
    if unsafe { flock(_lock.as_raw_fd(), 2 | 4) } != 0 {
        return Err("another canonical check owns this worktree".into());
    }
    let attempt = Attempt::new(root, sha, id);
    let started = Instant::now();
    let source = sources(&attempt, "before")?;
    verify_license_sha256(root)?;
    let mut families = None;
    attempt.execute(
        "metadata-and-plan",
        attempt.cargo(&["metadata", "--locked", "--no-deps", "--format-version", "1"])?,
        1,
        false,
        |output| {
            families = Some(plan(root, serde_json::from_str(output)?)?);
            Ok(0)
        },
    )?;
    let families = families.ok_or("metadata did not produce a regression plan")?;
    attempt.cargo_stage("format", &["fmt", "--all", "--", "--check"])?;
    graph(&attempt, BACKEND, "", true)?;
    graph(&attempt, BACKEND, "contract", false)?;
    graph(&attempt, CLIENT, "", false)?;
    graph(&attempt, CLIENT, "ffi", false)?;
    attempt.cargo_stage(
        "backend-empty-default",
        &["check", "--locked", "-p", BACKEND, "--no-default-features"],
    )?;
    attempt.cargo_stage(
        "clippy-default",
        &[
            "clippy",
            "--locked",
            "--workspace",
            "--all-targets",
            "--no-default-features",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    for features in ["ffi", "mcp", "bindgen"] {
        let mut arguments = vec![
            "clippy",
            "--locked",
            "-p",
            CLIENT,
            "--no-default-features",
            "--features",
            features,
        ];
        if features == "bindgen" {
            arguments.extend(["--bin", "uniffi-bindgen"]);
        } else {
            arguments.push("--all-targets");
        }
        arguments.extend(["--", "-D", "warnings"]);
        attempt.cargo_stage(&format!("clippy-{features}"), &arguments)?;
    }
    let prepared = prepare(&attempt, families)?;
    let (serial, host): (Vec<_>, Vec<_>) = prepared.into_iter().partition(|p| p.family.slow_e2e);
    let workers = thread::available_parallelism()?.get().min(3);
    let mut outcomes = parallel(&attempt, host, workers)?;
    for prepared in serial {
        outcomes.push(run_family(&attempt, prepared)?);
    }

    let in_memory_scenarios: usize = outcomes
        .iter()
        .filter(|o| !o.slow_e2e)
        .map(|o| o.count)
        .sum();
    let e2e_scenarios: usize = outcomes
        .iter()
        .filter(|o| o.slow_e2e)
        .map(|o| o.count)
        .sum();
    let total_scenarios = in_memory_scenarios + e2e_scenarios;
    if total_scenarios == 0 {
        return Err("zero Cucumber scenarios executed".into());
    }
    let in_memory_ratio = (in_memory_scenarios as f64) / (total_scenarios as f64);
    if in_memory_ratio < 0.80 {
        return Err(format!(
            "in-memory Rust Cucumber ratio {:.1}% is below required 80% ({in_memory_scenarios}/{total_scenarios})",
            in_memory_ratio * 100.0
        )
        .into());
    }
    if e2e_scenarios >= 5 {
        return Err(format!("slow E2E case count {e2e_scenarios} must stay < 5").into());
    }

    let mut bundle_evidence = None;
    let mut signing_identity = String::new();
    let bundle = attempt.execute(
        "canonical-release-bundle",
        attempt.cargo(&["xtask", "build", "--profile", "release"])?,
        1,
        false,
        |output| {
            let (path, groups, identity) = bundle_result(root, sha, output)?;
            bundle_evidence = Some(path);
            signing_identity = identity;
            Ok(groups)
        },
    )?;
    verify_artifacts(root, &source)?;
    if head(root)? != sha || !sources(&attempt, "after")?.eq(&source) {
        return Err("source changed during canonical check".into());
    }
    let elapsed = started.elapsed().as_secs_f64();
    let summary = json!({
        "schema_version": 1, "attempt": id, "git_sha": sha, "command": "cargo xtask check",
        "elapsed_seconds": elapsed,
        "scenario_count": total_scenarios,
        "in_memory_scenarios": in_memory_scenarios,
        "e2e_scenarios": e2e_scenarios,
        "in_memory_ratio_percent": (in_memory_ratio * 1000.0).round() / 10.0,
        "app_launch_cases": 0,
        "actual_app_starts": 0,
        "native_appkit_groups": bundle.count,
        "signing_identity": signing_identity,
        "families": outcomes, "host_family_workers": workers,
        "canonical_bundle": build::TARGET, "bundle_receipt": bundle_evidence,
    });
    fs::write(
        safe_path(root, &format!("{EVIDENCE}/{id}-summary.json"))?,
        serde_json::to_vec_pretty(&summary)?,
    )?;
    if started.elapsed() >= BUDGET {
        return Err("full check exceeded its 10-minute budget".into());
    }
    println!(
        "CHECK_RESULT scenarios={total_scenarios} in_memory={in_memory_scenarios} ({:.1}%) e2e={e2e_scenarios} app_launches=0 swift_groups={} workers={workers} elapsed_seconds={elapsed:.6} sha={sha}",
        in_memory_ratio * 100.0,
        bundle.count,
    );
    Ok(total_scenarios)
}
// end check.rs
