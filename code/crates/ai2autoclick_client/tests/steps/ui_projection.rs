// ui_projection.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Fast in-memory Cucumber scenarios verifying Rust-owned menu bar UI projections.

use ai2autoclick_client::{
    contract::{Fault, ModifierFlags, Projection, ScreenPoint, State},
    projection::UiProjectionState,
};
use cucumber::{World, given, then, when};

#[derive(Debug, Default, World)]
struct UiWorld {
    state: UiProjectionState,
    rendered: Projection,
    delta: Projection,
    sparkle_deltas: Vec<Projection>,
    before_accessibility: String,
    after_accessibility: String,
}

#[given("a default UI projection state")]
fn default_ui(world: &mut UiWorld) {
    world.state = UiProjectionState::default();
}

#[when("the projection renders")]
fn render_now(world: &mut UiWorld) {
    world.rendered = world.state.render();
}

#[then(expr = "icon_asset is {string} and preview_asset is {string}")]
fn assert_icons(world: &mut UiWorld, icon: String, preview: String) {
    assert_eq!(world.rendered.text.get("icon_asset"), Some(&icon));
    assert_eq!(world.rendered.text.get("preview_asset"), Some(&preview));
}

#[when(expr = "status transitions to On at {int} tenths with Accessibility trusted")]
fn status_on(world: &mut UiWorld, tenths: u32) {
    let mut status = world.state.status.clone();
    status.is_on = Some(true);
    status.desired_on = true;
    status.state = State::On;
    status.clicks_per_sec_tenths = tenths;
    status.clicks_per_sec = f64::from(tenths) / 10.0;
    status.accessibility_trusted = Some(true);
    world.state.apply_status(status);
    world.rendered = world.state.render();
}

#[then(
    expr = "icon_asset is {string}, preview_asset is {string}, and status text contains {string}"
)]
fn assert_on_projection(world: &mut UiWorld, icon: String, preview: String, fragment: String) {
    assert_eq!(world.rendered.text.get("icon_asset"), Some(&icon));
    assert_eq!(world.rendered.text.get("preview_asset"), Some(&preview));
    let status = world.rendered.text.get("status").expect("status text");
    assert!(status.contains(&fragment), "status was: {status}");
}

#[then(expr = "icon_asset is {string} and status text is {string}")]
fn assert_paused_projection(world: &mut UiWorld, icon: String, expected: String) {
    assert_eq!(world.rendered.text.get("icon_asset"), Some(&icon));
    assert_eq!(world.rendered.text.get("status"), Some(&expected));
}

#[when(expr = "status transitions to Error with fault {string}")]
fn status_error(world: &mut UiWorld, message: String) {
    let mut status = world.state.status.clone();
    status.is_on = None;
    status.state = State::Error;
    world.state.apply_status(status);
    world
        .state
        .apply_fault(&Fault::new("accessibility_required", &message, true));
    world.rendered = world.state.render();
}

#[then(expr = "icon_asset is {string} and hover clicking value contains {string}")]
fn assert_error_projection(world: &mut UiWorld, icon: String, fragment: String) {
    assert_eq!(world.rendered.text.get("icon_asset"), Some(&icon));
    let hover = world
        .rendered
        .text
        .get("hover_clicking_value")
        .expect("hover clicking value");
    assert!(hover.contains(&fragment), "hover was: {hover}");
}

#[then(
    "hover labels include Clicking, Accessibility, Hotkey, Clicks per sec, Log, Version, and Website"
)]
fn assert_hover_labels(world: &mut UiWorld) {
    for (key, expected) in [
        ("hover_clicking_label", "Clicking:"),
        ("hover_accessibility_label", "Accessibility:"),
        ("hover_hotkey_label", "Hotkey:"),
        ("hover_rate_label", "Clicks per sec:"),
        ("hover_log_label", "Log:"),
        ("hover_version_label", "Version:"),
        ("hover_site_label", "Website:"),
    ] {
        assert_eq!(
            world.rendered.text.get(key).map(String::as_str),
            Some(expected)
        );
    }
    assert_eq!(
        world.rendered.text.get("info_url").map(String::as_str),
        Some("https://ai2ac.info")
    );
}

#[when(expr = "status rate updates to {int} tenths")]
fn rate_update(world: &mut UiWorld, tenths: u32) {
    let mut status = world.state.status.clone();
    status.clicks_per_sec_tenths = tenths;
    status.clicks_per_sec = f64::from(tenths) / 10.0;
    world.state.apply_status(status);
    world.rendered = world.state.render();
}

#[then(expr = "rate_value is {string} and rate_tooltip describes 0.0 to 200.0 in 0.1 increments")]
fn assert_rate_projection(world: &mut UiWorld, expected: String) {
    assert_eq!(world.rendered.text.get("rate_value"), Some(&expected));
    let tip = world.rendered.text.get("rate_tooltip").expect("tooltip");
    assert!(tip.contains("0.0") && tip.contains("200.0") && tip.contains("0.1"));
}

#[when("hotkey capture enters active capture with no modifiers")]
fn enter_capture(world: &mut UiWorld) {
    world.state.capture.capturing = true;
    world.state.capture.held_modifiers = ModifierFlags::default();
    world.rendered = world.state.render();
}

#[when("hotkey capture observes ctrl and opt held")]
fn capture_held(world: &mut UiWorld) {
    world.state.capture.capturing = true;
    world.state.capture.held_modifiers = ModifierFlags {
        ctrl: true,
        opt: true,
        ..ModifierFlags::default()
    };
    world.rendered = world.state.render();
}

#[when("hotkey is cleared to none")]
fn clear_hotkey(world: &mut UiWorld) {
    world.state.capture.capturing = false;
    world.state.capture.active_hotkey = None;
    world.state.status.hotkey = None;
    world.rendered = world.state.render();
}

#[then(expr = "hotkey_value is {string} and hotkey_italic is true")]
fn assert_hotkey_italic_true(world: &mut UiWorld, expected: String) {
    assert_eq!(world.rendered.text.get("hotkey_value"), Some(&expected));
    assert_eq!(world.rendered.flags.get("hotkey_italic"), Some(&true));
}

#[then(expr = "hotkey_value is {string} and hotkey_italic is false")]
fn assert_hotkey_italic_false(world: &mut UiWorld, expected: String) {
    assert_eq!(world.rendered.text.get("hotkey_value"), Some(&expected));
    assert_eq!(world.rendered.flags.get("hotkey_italic"), Some(&false));
}

#[when("Accessibility trust becomes false and then true")]
fn accessibility_flip(world: &mut UiWorld) {
    world.state.accessibility.trusted = Some(false);
    world.before_accessibility = world
        .state
        .render()
        .text
        .get("hover_accessibility_value")
        .cloned()
        .expect("before");
    world.state.accessibility.trusted = Some(true);
    world.after_accessibility = world
        .state
        .render()
        .text
        .get("hover_accessibility_value")
        .cloned()
        .expect("after");
}

#[then(expr = "accessibility switches from {string} to {string}")]
fn assert_accessibility_flip(world: &mut UiWorld, before: String, after: String) {
    assert_eq!(world.before_accessibility, before);
    assert_eq!(world.after_accessibility, after);
}

#[when(expr = "status rate updates from {int} to {int} tenths and projection diffs")]
fn diff_rate_change(world: &mut UiWorld, initial: u32, next: u32) {
    let mut s1 = world.state.status.clone();
    s1.clicks_per_sec_tenths = initial;
    s1.clicks_per_sec = f64::from(initial) / 10.0;
    world.state.apply_status(s1);
    let first = world.state.render();

    let mut s2 = world.state.status.clone();
    s2.clicks_per_sec_tenths = next;
    s2.clicks_per_sec = f64::from(next) / 10.0;
    world.state.apply_status(s2);
    let second = world.state.render();

    world.delta = UiProjectionState::diff(&first, &second);
}

#[then(
    expr = "the delta contains rate_value {string} and omits unchanged version and info_url keys"
)]
fn assert_delta(world: &mut UiWorld, expected: String) {
    assert_eq!(world.delta.text.get("rate_value"), Some(&expected));
    assert!(!world.delta.text.contains_key("version"));
    assert!(!world.delta.text.contains_key("info_url"));
}

#[when(expr = "two popup sparkle events arrive at x {float} y {float} and x {float} y {float}")]
fn emit_two_sparkles(world: &mut UiWorld, x1: f64, y1: f64, x2: f64, y2: f64) {
    world.sparkle_deltas = vec![
        world.state.next_sparkle_delta(ScreenPoint { x: x1, y: y1 }),
        world.state.next_sparkle_delta(ScreenPoint { x: x2, y: y2 }),
    ];
}

#[then(
    "the sparkle deltas carry only sparkle_x, sparkle_y, and monotonic sparkle_seq with no full-state keys"
)]
fn assert_sparkle_deltas(world: &mut UiWorld) {
    assert_eq!(world.sparkle_deltas.len(), 2);
    let first = &world.sparkle_deltas[0];
    let second = &world.sparkle_deltas[1];
    for delta in [first, second] {
        assert_eq!(delta.text.len(), 3);
        assert!(delta.flags.is_empty());
        assert!(!delta.text.contains_key("status"));
        assert!(!delta.text.contains_key("version"));
        assert!(!delta.text.contains_key("info_url"));
    }
    assert_eq!(
        first.text.get("sparkle_x").map(String::as_str),
        Some("140.50")
    );
    assert_eq!(
        first.text.get("sparkle_y").map(String::as_str),
        Some("210.25")
    );
    assert_eq!(first.text.get("sparkle_seq").map(String::as_str), Some("1"));
    assert_eq!(
        second.text.get("sparkle_x").map(String::as_str),
        Some("142.00")
    );
    assert_eq!(
        second.text.get("sparkle_y").map(String::as_str),
        Some("212.00")
    );
    assert_eq!(
        second.text.get("sparkle_seq").map(String::as_str),
        Some("2")
    );
}

fn main() {
    futures::executor::block_on(UiWorld::run("tests/features/ui_projection.feature"));
}
// end ui_projection.rs
