// e2e_ipc.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Full-suite-only E2E Cucumber scenarios (<5 total) covering real Unix sockets and disk journals.

use ai2autoclick_client::{
    contract::{ClickRateUpdate, Clicking, ControlResult, Empty, Fault, HotkeySpec},
    ipc::{OwnerServer, for_current_user},
    mcp::{owner_connection::OwnerAdapter, tools::Control},
    runtime::RuntimeDeps,
    scheduler::VirtualClock,
};
use ai2autoclick_native::{
    accessibility::AccessibilityApi,
    clicker::ClickDevice,
    hotkey::{HotkeyCallback, HotkeyRegistrar},
    launch::OwnerLauncher,
};
use cucumber::{World, given, then, when};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use tempfile::TempDir;

struct StaticAccessibility(bool);
impl AccessibilityApi for StaticAccessibility {
    fn is_trusted(&self) -> bool {
        self.0
    }
    fn request_prompt(&self) -> bool {
        self.0
    }
}

struct NoopClicker;
impl ClickDevice for NoopClicker {
    fn emit_left_click(&self) -> Result<(), Fault> {
        Ok(())
    }
}

struct NoopHotkey;
impl HotkeyRegistrar for NoopHotkey {
    fn register(
        &self,
        _spec: Option<HotkeySpec>,
        _on_trigger: HotkeyCallback,
    ) -> Result<(), Fault> {
        Ok(())
    }
    fn unregister(&self) {}
}

struct RecordingLauncher {
    calls: AtomicUsize,
}

impl OwnerLauncher for RecordingLauncher {
    fn launch(&self) -> Result<(), Fault> {
        self.calls.fetch_add(1, Ordering::AcqRel);
        Err(Fault::new(
            "test_launch_recorded",
            "Test launcher invoked as expected.",
            true,
        ))
    }
}

#[derive(Default, World)]
struct E2eWorld {
    temp: Option<TempDir>,
    runtime_dir: PathBuf,
    log_path: PathBuf,
    server: Option<OwnerServer>,
    launcher: Option<Arc<RecordingLauncher>>,
    results: Vec<ControlResult>,
    is_on_offline_result: Option<ControlResult>,
    is_on_launches: usize,
    turn_on_launches: usize,
}

impl std::fmt::Debug for E2eWorld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("E2eWorld")
            .field("runtime_dir", &self.runtime_dir)
            .finish()
    }
}

#[given("a live Unix socket owner in a private temporary directory")]
fn live_owner(world: &mut E2eWorld) {
    let temp = tempfile::Builder::new()
        .prefix("ac-e2e-")
        .tempdir_in("/tmp")
        .expect("tempdir");
    let root = temp.path().canonicalize().expect("canonical tempdir");
    let runtime_dir = root.join("run");
    let log_dir = root.join("logs/AI2AutoClick");
    fs::create_dir_all(&log_dir).expect("log dir");
    fs::set_permissions(&log_dir, fs::Permissions::from_mode(0o700)).expect("chmod log dir");
    let log_path = log_dir.join("20261224th120000_ai2ac.log");
    let location = for_current_user(runtime_dir.clone());
    let server = OwnerServer::bind(
        location,
        Ok(log_path.clone()),
        RuntimeDeps {
            accessibility: Arc::new(StaticAccessibility(true)),
            click_device: Arc::new(NoopClicker),
            hotkey_registrar: Arc::new(NoopHotkey),
            clock: Arc::new(VirtualClock::default()),
            journal: None,
            spawn_click_worker: false,
        },
    )
    .expect("bind owner server");
    world.runtime_dir = runtime_dir;
    world.log_path = log_path;
    world.server = Some(server);
    world.temp = Some(temp);
    world.results.clear();
}

#[when("an MCP adapter calls is_on, set_click_rate 15.0, turn_on, and turn_off")]
async fn mcp_socket_roundtrip(world: &mut E2eWorld) {
    let launcher = Arc::new(RecordingLauncher {
        calls: AtomicUsize::new(0),
    });
    let adapter = OwnerAdapter::for_owner(for_current_user(world.runtime_dir.clone()), launcher);
    world
        .results
        .push(adapter.call(Control::IsOn).await.expect("is_on"));
    world.results.push(
        adapter
            .call(Control::SetClickRate {
                clicks_per_sec_tenths: 150,
            })
            .await
            .expect("set_click_rate"),
    );
    world.results.push(
        adapter
            .call(Control::TurnOn {
                clicks_per_sec_tenths: None,
            })
            .await
            .expect("turn_on"),
    );
    world
        .results
        .push(adapter.call(Control::TurnOff).await.expect("turn_off"));
}

#[then("each control settles over the real socket with expected observed status")]
fn assert_socket_roundtrip(world: &mut E2eWorld) {
    assert_eq!(world.results.len(), 4);
    assert_eq!(
        world.results[0].status.as_ref().and_then(|s| s.is_on),
        Some(false)
    );
    assert_eq!(
        world.results[1]
            .status
            .as_ref()
            .map(|s| s.clicks_per_sec_tenths),
        Some(150)
    );
    assert_eq!(
        world.results[2].status.as_ref().and_then(|s| s.is_on),
        Some(true)
    );
    assert_eq!(
        world.results[3].status.as_ref().and_then(|s| s.is_on),
        Some(false)
    );
    world.server = None;
}

#[when("the owner handles a rate update and query")]
fn owner_disk_actions(world: &mut E2eWorld) {
    let registry = world.server.as_ref().expect("server").runtime().registry();
    registry.emit::<Clicking::Rate::Set::Begin>(ClickRateUpdate {
        clicks_per_sec_tenths: 75,
        clamp: false,
    });
    registry.emit::<Clicking::Session::Query::Begin>(Empty {});
    // Wait briefly for the persistent dispatch thread to flush the journal.
    std::thread::sleep(std::time::Duration::from_millis(80));
}

#[then("actions.journal and the readable _ai2ac.log exist on disk with mode 0600 and valid lines")]
fn assert_disk_journal(world: &mut E2eWorld) {
    let journal = world.runtime_dir.join("actions.journal");
    let jmeta = fs::metadata(&journal).expect("journal metadata");
    assert_eq!(jmeta.permissions().mode() & 0o777, 0o600);
    assert!(jmeta.len() > 0);

    let lmeta = fs::metadata(&world.log_path).expect("readable log metadata");
    assert_eq!(lmeta.permissions().mode() & 0o777, 0o600);
    let text = fs::read_to_string(&world.log_path).expect("read log");
    assert!(text.contains("Clicking:Rate:Set:Begin"), "log was:\n{text}");
    world.server = None;
}

#[given("an offline socket directory with a recording launcher")]
fn offline_dir(world: &mut E2eWorld) {
    let temp = tempfile::Builder::new()
        .prefix("ac-off-")
        .tempdir_in("/tmp")
        .expect("tempdir");
    world.runtime_dir = temp.path().join("offline");
    fs::create_dir_all(&world.runtime_dir).expect("dir");
    world.launcher = Some(Arc::new(RecordingLauncher {
        calls: AtomicUsize::new(0),
    }));
    world.temp = Some(temp);
}

#[when("the client calls is_on without an owner and then calls turn_on")]
async fn call_offline_is_on_and_turn_on(world: &mut E2eWorld) {
    let launcher = world.launcher.as_ref().expect("launcher").clone();
    let adapter = OwnerAdapter::for_owner(
        for_current_user(world.runtime_dir.clone()),
        launcher.clone(),
    );
    world.is_on_offline_result = Some(adapter.call(Control::IsOn).await.expect("offline is_on"));
    world.is_on_launches = launcher.calls.load(Ordering::Acquire);
    let _ = adapter
        .call(Control::TurnOn {
            clicks_per_sec_tenths: None,
        })
        .await;
    world.turn_on_launches = launcher.calls.load(Ordering::Acquire);
}

#[then("is_on returned off with 0 launches and turn_on invoked the launcher once")]
fn assert_discovery_no_launch(world: &mut E2eWorld) {
    let res = world.is_on_offline_result.as_ref().expect("is_on result");
    assert_eq!(res.status.as_ref().and_then(|s| s.is_on), Some(false));
    assert_eq!(res.error, None);
    assert_eq!(world.is_on_launches, 0);
    assert_eq!(world.turn_on_launches, 1);
}

#[tokio::main]
async fn main() {
    E2eWorld::run("tests/features/e2e_ipc.feature").await;
}
// end e2e_ipc.rs
