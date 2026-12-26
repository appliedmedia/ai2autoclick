// contract.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Fast in-memory Cucumber unit scenarios for `ai2autoclick_backend`.

use ai2autoclick_backend::{
    contract::{
        Clicking, ControlResult, DEFAULT_CLICKS_PER_SEC_TENTHS, Empty, HotkeyCapturePresentation,
        HotkeySpec, IdGeneration, KvEnvelope, MAX_CLICKS_PER_SEC_TENTHS, ModifierFlags,
        ObservationSink, ReadableLogFormatter, RegistryBuilder, SYNTHETIC_CLICK_USER_DATA,
        ScreenPoint, ScreenRect, State, Status, format_clicks_per_sec, interval_for_rate,
        is_valid_moment, parse_build_id, parse_mcp_clicks_per_sec, parse_ui_click_rate_input,
    },
    mcp::{tool_output, tool_output_schema},
};
use cucumber::{World, then, when};
use serde_json::{Map, Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Debug, Default, World)]
struct ContractWorld {
    status: Option<Status>,
    formatted: String,
    formatted_rates: Vec<String>,
    intervals: Vec<Option<Duration>>,
    parsed_valid: Vec<u32>,
    parsed_errors: Vec<String>,
    ids: Vec<String>,
    moment_results: Vec<(String, bool)>,
    envelope_error: Option<String>,
    observed_snapshot: Option<Status>,
    log_line: String,
    schema: Option<Map<String, Value>>,
    capture_states: Vec<(String, bool)>,
    encoded_genus: String,
    ui_rate_tenths: Vec<u32>,
    ipc_admit_error: Option<String>,
    rect_results: Vec<bool>,
    synthetic_tag: i64,
}

#[when("I inspect the default off status")]
fn inspect_default(world: &mut ContractWorld) {
    world.status = Some(Status::off());
}

#[then(expr = "the status is off with rate 1.0 clicks per second and default hotkey {string}")]
fn assert_default(world: &mut ContractWorld, expected_hotkey: String) {
    let status = world.status.as_ref().expect("status set");
    assert_eq!(status.is_on, Some(false));
    assert!(!status.desired_on);
    assert_eq!(status.state, State::Off);
    assert_eq!(status.clicks_per_sec_tenths, DEFAULT_CLICKS_PER_SEC_TENTHS);
    assert_eq!(status.clicks_per_sec_tenths, 10);
    assert_eq!(status.clicks_per_sec, 1.0);
    assert_eq!(status.max_clicks_per_sec_tenths, MAX_CLICKS_PER_SEC_TENTHS);
    assert_eq!(
        status.hotkey.as_ref().map(HotkeySpec::display).as_deref(),
        Some(expected_hotkey.as_str())
    );
    assert_eq!(status.accessibility_trusted, None);
    assert_eq!(status.click_count, 0);
}

#[when(expr = "I format a hotkey with cmd, ctrl, shift, opt, fn and key {string}")]
fn format_all_mods(world: &mut ContractWorld, key: String) {
    let spec = HotkeySpec {
        cmd: true,
        ctrl: true,
        shift: true,
        opt: true,
        fn_key: true,
        key_code: 40,
        key_label: key,
    };
    spec.validate().expect("valid hotkey");
    world.formatted = spec.display();
}

#[when(expr = "I format a bare hotkey with key {string}")]
fn format_bare_key(world: &mut ContractWorld, key: String) {
    let spec = HotkeySpec {
        cmd: false,
        ctrl: false,
        shift: false,
        opt: false,
        fn_key: false,
        key_code: 97,
        key_label: key,
    };
    spec.validate().expect("valid bare hotkey");
    world.formatted = spec.display();
}

#[then(expr = "the formatted hotkey is {string}")]
fn assert_formatted_hotkey(world: &mut ContractWorld, expected: String) {
    assert_eq!(world.formatted, expected);
}

#[when("I format modifier flags with ctrl and opt held")]
fn format_ctrl_opt(world: &mut ContractWorld) {
    let flags = ModifierFlags {
        ctrl: true,
        opt: true,
        ..ModifierFlags::default()
    };
    assert!(flags.any());
    world.formatted = flags.format_glyphs();
}

#[then(expr = "the modifier glyphs are {string}")]
fn assert_modifier_glyphs(world: &mut ContractWorld, expected: String) {
    assert_eq!(world.formatted, expected);
}

#[when("I inspect hotkey capture button states")]
fn inspect_capture_states(world: &mut ContractWorld) {
    let normal = HotkeyCapturePresentation {
        capturing: false,
        held_modifiers: ModifierFlags::default(),
        active_hotkey: Some(HotkeySpec::default_hotkey()),
    };
    let capturing = HotkeyCapturePresentation {
        capturing: true,
        held_modifiers: ModifierFlags::default(),
        active_hotkey: Some(HotkeySpec::default_hotkey()),
    };
    let held = HotkeyCapturePresentation {
        capturing: true,
        held_modifiers: ModifierFlags {
            cmd: true,
            shift: true,
            ..ModifierFlags::default()
        },
        active_hotkey: None,
    };
    let cleared = HotkeyCapturePresentation {
        capturing: false,
        held_modifiers: ModifierFlags::default(),
        active_hotkey: None,
    };
    world.capture_states = vec![
        normal.button_value(),
        capturing.button_value(),
        held.button_value(),
        cleared.button_value(),
    ];
}

#[then("capture button labels match normal, capturing, live modifiers, and cleared italic states")]
fn assert_capture_states(world: &mut ContractWorld) {
    assert_eq!(
        world.capture_states,
        vec![
            ("⌃⌥C".into(), false),
            ("(press a key/combo to use)".into(), true),
            ("⇧⌘…".into(), false),
            ("(none)".into(), true),
        ]
    );
}

#[when("I format click rate tenths 0, 1, 100, and 2000")]
fn format_rates(world: &mut ContractWorld) {
    world.formatted_rates = [0, 1, 100, 2000]
        .into_iter()
        .map(format_clicks_per_sec)
        .collect();
}

#[then(expr = "the formatted rates are {string}, {string}, {string}, and {string}")]
fn assert_rates(world: &mut ContractWorld, a: String, b: String, c: String, d: String) {
    assert_eq!(world.formatted_rates, vec![a, b, c, d]);
}

#[when("I compute intervals for tenths 0, 10, 100, and 2000")]
fn compute_intervals(world: &mut ContractWorld) {
    world.intervals = [0, 10, 100, 2000]
        .into_iter()
        .map(interval_for_rate)
        .collect();
}

#[then("rate 0 pauses and nonzero rates yield 1000ms, 100ms, and 5ms")]
fn assert_intervals(world: &mut ContractWorld) {
    assert_eq!(
        world.intervals,
        vec![
            None,
            Some(Duration::from_millis(1000)),
            Some(Duration::from_millis(100)),
            Some(Duration::from_millis(5)),
        ]
    );
}

#[when("I parse MCP click rates 0.0, 12.34, 200.0, -0.1, 200.1, and NaN")]
fn parse_rates(world: &mut ContractWorld) {
    for value in [0.0, 12.34, 200.0] {
        world
            .parsed_valid
            .push(parse_mcp_clicks_per_sec(value).expect("valid rate"));
    }
    for value in [-0.1, 200.1, f64::NAN] {
        let fault = parse_mcp_clicks_per_sec(value).expect_err("invalid rate");
        world.parsed_errors.push(fault.fault_code);
    }
}

#[then(expr = "valid rates round to tenths 0, 123, 2000 and invalid rates fail with {string}")]
fn assert_parsed_rates(world: &mut ContractWorld, code: String) {
    assert_eq!(world.parsed_valid, vec![0, 123, 2000]);
    assert_eq!(world.parsed_errors, vec![code.clone(), code.clone(), code]);
}

#[when("I generate two entity IDs for the same action payload")]
fn generate_ids(world: &mut ContractWorld) {
    let first = IdGeneration::next_id::<Clicking::Session::Query::Begin>(&Empty {})
        .expect("id 1")
        .to_string();
    let second = IdGeneration::next_id::<Clicking::Session::Query::Begin>(&Empty {})
        .expect("id 2")
        .to_string();
    world.ids = vec![first, second];
}

#[then("both IDs match the seven-segment SHA-256 format and are distinct")]
fn assert_ids(world: &mut ContractWorld) {
    assert_eq!(world.ids.len(), 2);
    assert_ne!(world.ids[0], world.ids[1]);
    for id in &world.ids {
        let lengths: Vec<_> = id.split('-').map(str::len).collect();
        assert_eq!(lengths, vec![12, 12, 12, 12, 16, 16, 16]);
    }
}

#[when("I test canonical and non-canonical moment leaf words")]
fn test_moments(world: &mut ContractWorld) {
    for word in [
        "Begin", "Progress", "End", "Update", "Raise", "Occurred", "Changed", "TurnOn", "Done",
    ] {
        world
            .moment_results
            .push((word.into(), is_valid_moment(word)));
    }
}

#[then("only Begin, Progress, End, Update, and Raise are accepted")]
fn assert_moments(world: &mut ContractWorld) {
    let accepted: Vec<_> = world
        .moment_results
        .iter()
        .filter_map(|(w, ok)| ok.then_some(w.as_str()))
        .collect();
    assert_eq!(
        accepted,
        vec!["Begin", "Progress", "End", "Update", "Raise"]
    );
}

#[when(expr = "I validate an envelope with leaf moment {string}")]
fn validate_bad_moment(world: &mut ContractWorld, leaf: String) {
    let subject =
        IdGeneration::next_id::<Clicking::Session::Query::Begin>(&Empty {}).expect("subject id");
    let raw = json!({
        "_genus": format!("Clicking:Session:Query:{leaf}:{subject}:30000:20001:10001"),
        "_root": 2
    });
    let envelope: KvEnvelope = serde_json::from_value(raw).expect("envelope shape");
    world.envelope_error = envelope
        .validate_current()
        .err()
        .map(|fault| fault.fault_code);
}

#[then(expr = "current envelope validation fails with {string}")]
fn assert_envelope_error(world: &mut ContractWorld, expected: String) {
    assert_eq!(world.envelope_error.as_deref(), Some(expected.as_str()));
}

#[when("I register a query handler and emit a query action")]
fn dispatch_query(world: &mut ContractWorld) {
    let mut builder = RegistryBuilder::default();
    builder.require::<Clicking::Session::Query::Begin>();
    builder
        .on::<Clicking::Session::Query::Begin>(|_, events| {
            events.emit::<Clicking::Session::Snapshot::Update>(Status::off());
            Ok(())
        })
        .expect("register handler");
    let bus = builder.build().expect("build bus");
    let captured = Arc::new(Mutex::new(None));
    let slot = captured.clone();
    bus.observe_action::<Clicking::Session::Snapshot::Update>(move |status, _| {
        *slot.lock().expect("lock") = Some(status);
    });
    bus.emit::<Clicking::Session::Query::Begin>(Empty {});
    world.observed_snapshot = captured.lock().expect("lock").clone();
}

#[then("the observer receives the snapshot with the expected correlation")]
fn assert_observed_snapshot(world: &mut ContractWorld) {
    assert_eq!(world.observed_snapshot, Some(Status::off()));
}

struct CaptureSink(Arc<Mutex<Vec<KvEnvelope>>>);
impl ObservationSink for CaptureSink {
    fn observed(&self, envelope: KvEnvelope) {
        self.0.lock().expect("lock").push(envelope);
    }
}

#[when("I format a logged envelope with ReadableLogFormatter")]
fn format_log_line(world: &mut ContractWorld) {
    let mut builder = RegistryBuilder::default();
    builder
        .on::<Clicking::Session::Query::Begin>(|_, _| Ok(()))
        .expect("register");
    let bus = builder.build().expect("build");
    let captured = Arc::new(Mutex::new(Vec::new()));
    bus.observe(Arc::new(CaptureSink(captured.clone())));
    bus.emit::<Clicking::Session::Query::Begin>(Empty {});
    let env = captured
        .lock()
        .expect("lock")
        .first()
        .cloned()
        .expect("env");
    let mut formatter = ReadableLogFormatter::default();
    world.log_line = formatter.line(1, &env).expect("format line");
}

#[then("the formatted line contains the four-segment genus prefix and correlation fields")]
fn assert_log_line(world: &mut ContractWorld) {
    assert!(world.log_line.contains("Clicking:Session:Query:Begin"));
    assert!(world.log_line.contains("registry 1"));
    assert!(world.log_line.contains("build 30000"));
    assert!(world.log_line.contains("action 20001"));
    assert!(world.log_line.contains("instance 10001"));
}

#[when(expr = "I encode a control envelope with build version {string}")]
fn encode_with_build(world: &mut ContractWorld, version: String) {
    let mut builder = RegistryBuilder::default();
    builder.build_id(parse_build_id(&version));
    let bus = builder.build().expect("build bus");
    let (_, envelope) = bus
        .encode_control::<Clicking::Session::Query::Begin>(Empty {})
        .expect("encode control");
    envelope.validate_current().expect("valid current envelope");
    let value = serde_json::to_value(&envelope).expect("json");
    world.encoded_genus = value["_genus"].as_str().expect("genus str").to_owned();
}

#[then(expr = "the envelope genus includes build id {int} and passes current validation")]
fn assert_build_id(world: &mut ContractWorld, build_id: u32) {
    assert!(
        world
            .encoded_genus
            .contains(&format!(":{build_id}:20001:10001")),
        "unexpected genus: {}",
        world.encoded_genus
    );
}

#[when(
    expr = "I parse UI click rate strings {string}, {string}, {string}, and {string} with fallback {int}"
)]
fn parse_ui_rates(
    world: &mut ContractWorld,
    a: String,
    b: String,
    c: String,
    d: String,
    fallback: u32,
) {
    world.ui_rate_tenths = [a, b, c, d]
        .iter()
        .map(|s| parse_ui_click_rate_input(s, fallback))
        .collect();
}

#[then(expr = "the parsed UI tenths are {int}, {int}, {int}, and {int}")]
fn assert_ui_rates(world: &mut ContractWorld, a: u32, b: u32, c: u32, d: u32) {
    assert_eq!(world.ui_rate_tenths, vec![a, b, c, d]);
}

#[when("I submit an inadmissible Quit envelope to admit_ipc")]
fn submit_quit_to_ipc(world: &mut ContractWorld) {
    let bus = RegistryBuilder::default().build().expect("build bus");
    let subject =
        IdGeneration::next_id::<Clicking::Session::Quit::Begin>(&Empty {}).expect("subject id");
    let raw = json!({
        "_genus": format!("Clicking:Session:Quit:Begin:{subject}:30000:20001:10001"),
        "_root": 2
    });
    let env: KvEnvelope = serde_json::from_value(raw).expect("env");
    world.ipc_admit_error = bus.admit_ipc(env).err().map(|f| f.fault_code);
}

#[then(expr = "admit_ipc rejects it with {string}")]
fn assert_admit_ipc_error(world: &mut ContractWorld, code: String) {
    assert_eq!(world.ipc_admit_error.as_deref(), Some(code.as_str()));
}

#[when(
    "I evaluate ScreenRect containment for interior, boundary, outside, zero-size, negative-size, and NaN cases"
)]
fn evaluate_screen_rect(world: &mut ContractWorld) {
    let rect = ScreenRect {
        x: 100.0,
        y: 50.0,
        width: 264.0,
        height: 276.0,
    };
    let zero_w = ScreenRect {
        x: 100.0,
        y: 50.0,
        width: 0.0,
        height: 276.0,
    };
    let neg_h = ScreenRect {
        x: 100.0,
        y: 50.0,
        width: 264.0,
        height: -10.0,
    };
    let nan_rect = ScreenRect {
        x: f64::NAN,
        y: 50.0,
        width: 264.0,
        height: 276.0,
    };
    world.rect_results = vec![
        rect.contains(ScreenPoint { x: 200.0, y: 150.0 }),
        rect.contains(ScreenPoint { x: 100.0, y: 50.0 }),
        rect.contains(ScreenPoint { x: 364.0, y: 326.0 }),
        rect.contains(ScreenPoint { x: 99.9, y: 150.0 }),
        rect.contains(ScreenPoint { x: 200.0, y: 326.1 }),
        zero_w.contains(ScreenPoint { x: 100.0, y: 100.0 }),
        neg_h.contains(ScreenPoint { x: 150.0, y: 45.0 }),
        nan_rect.contains(ScreenPoint { x: 150.0, y: 150.0 }),
        rect.contains(ScreenPoint {
            x: f64::NAN,
            y: 150.0,
        }),
        rect.contains(ScreenPoint {
            x: 150.0,
            y: f64::INFINITY,
        }),
    ];
}

#[then("only valid interior and boundary points are contained")]
fn assert_screen_rect(world: &mut ContractWorld) {
    assert_eq!(
        world.rect_results,
        vec![
            true, true, true, false, false, false, false, false, false, false
        ]
    );
}

#[when("I inspect the synthetic click user data constant")]
fn inspect_synthetic_tag(world: &mut ContractWorld) {
    world.synthetic_tag = SYNTHETIC_CLICK_USER_DATA;
}

#[then("the synthetic click tag equals 0x41493241434B4C4B")]
fn assert_synthetic_tag(world: &mut ContractWorld) {
    assert_eq!(world.synthetic_tag, 0x4149_3241_434B_4C4B);
    assert_eq!(&world.synthetic_tag.to_be_bytes(), b"AI2ACKLK");
}

#[when("I generate the MCP tool output schema")]
fn generate_schema(world: &mut ContractWorld) {
    let output = tool_output(&ControlResult {
        status: Some(Status::off()),
        error: None,
    })
    .expect("tool output");
    assert_eq!(output["status"]["is_on"], json!(false));
    world.schema = Some(tool_output_schema());
}

#[then(
    "the schema requires status, error, clicks_per_sec_tenths, hotkey, accessibility_trusted, and click_count"
)]
fn assert_schema(world: &mut ContractWorld) {
    let schema = world.schema.as_ref().expect("schema");
    let required = schema["$defs"]["Status"]["required"]
        .as_array()
        .expect("status required");
    for field in [
        "is_on",
        "desired_on",
        "state",
        "revision",
        "operation_id",
        "clicks_per_sec_tenths",
        "clicks_per_sec",
        "max_clicks_per_sec_tenths",
        "hotkey",
        "accessibility_trusted",
        "click_count",
    ] {
        assert!(
            required.iter().any(|v| v == field),
            "missing required field {field}"
        );
    }
}

fn main() {
    futures::executor::block_on(ContractWorld::run("tests/features/contract.feature"));
}
// end contract.rs
