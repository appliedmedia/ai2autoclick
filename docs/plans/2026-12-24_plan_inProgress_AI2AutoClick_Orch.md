<!-- 2026-12-24_plan_inProgress_AI2AutoClick_Orch.md Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute. -->
# AI2AutoClick Orchestration

* Milestone validator: [milestone.py](<https://github.com/appliedmedia/devtools/blob/main/milestone.py>)
* Authoritative milestone ledger: [milestone.py.yaml](<../../milestone.py.yaml>)
* Plain-English dashboard: [code/README.md](<../../code/README.md>)
* Shared workflow policy: `~/repos/devtools/main/ai.yaml` (`8f768d20`)

## Stated goals

* G1:SafeMenuAutoClicker: Users control synthetic left-clicking on macOS with a pointing-finger menu-bar icon (showing four semi-upward fingertip lightning bolts while active and an upper-right `X` badge on error) where clicking the menu-bar icon always immediately stops clicking and never starts it, real clicks on the popup preview icon or status label toggle clicking live while keeping the popup open, synthetic clicks skip our own popup (rendering a non-interactive sparkle burst under the cursor) and menu-bar status item, a configurable `0.0–200.0` clicks/sec rate (`1.0` default, `0.1` increments, `0.0` pauses), and an interactive global shortcut capture button (`⌃⌥C` default, live modifier glyphs, click-away/Escape clear to `(none)`).
* G2:LocalMcpControl: Local MCP clients inspect status (`is_on` without launching an offline app) and control clicking (`turn_on`, `turn_off`, `set_click_rate`) through the bundled `ai2autoclick-mcp` stdio server over a private same-user Unix socket.
* G3:AccessibleSetupAndDiagnostics: Users see live status, Accessibility setup (`Click to install` / `Installed`, where clicking Install prompts and opens System Settings → Privacy & Security → Accessibility directly when untrusted), version, website (`https://ai2ac.info`), and current read-only session log from a compact hover panel and dropdown without unsolicited permission prompts.

## Principles and constraints

* P1:ActionsAndThinUi: Every core read, write, and fault travels through 4-segment `Area:Thing:Operation:Moment` Actions (`Begin`, `Progress`, `End`, `Update`, `Raise` leaves only, with `build-id` in `_genus`) across three runtime artifacts (`ai2autoclick_backend`, `ai2autoclick_client`, `ai2autoclick_native`); Swift renders delta projections without folding domain state.
* P2:Sha256OnlyProvenance: Entity IDs, binary journals, license checks, asset manifests, and bundle provenance use SHA-256 exclusively with zero legacy digest algorithms.
* P3:TestProofLadder: `cargo xtask sanity` finishes in `<=10s` (zero disk/app launch/real waits); `cargo xtask check` finishes in `<10m` with `>=80%` fast in-memory Rust Cucumber unit cases, `<5` slow E2E cases, `0` app launches, and Swift AppKit contract verification.
* P4:SignedBundleDelivery: `cargo xtask build --profile release` signs `target/ai2ac/AI2AutoClick.app` with `Developer ID Application: Applied Media (BCBHVE4Q7Y)` when present in keychain (falling back to `-` or `AI2AC_SIGN_IDENTITY`) and verifies `codesign --verify --deep --strict` plus non-launching `ai2autoclick-mcp` discovery.

## Cross-cutting concerns

* **Analytics:** Local-only; no third-party telemetry or PostHog collector is wired in this utility (`N/A` for remote egress).
* **Observability:** Private SHA-256 write-ahead binary journal (`actions.journal`) plus append-only readable session log (`~/Library/Logs/AI2AutoClick/yyyyMMdd{DD}HHmmss_ai2ac.log`, mode `0600`) viewable in the read-only log window.
* **Auth:** Local macOS login-session same-UID peer verification (`getpeereid`, mode `0700` runtime directory, mode `0600` Unix socket); no user accounts or cloud auth (`N/A` for remote auth).
* **Security:** Hardened runtime Developer ID signing, `O_NOFOLLOW` symlink rejection on logs and build paths, strict 4-control IPC allowlist, non-prompting Accessibility checks except on explicit Install, and bounded 64 KiB JSON-RPC/IPC frames.
* **Accessibility:** Every menu-bar icon, popover control, hover link, and log view carries accessibility labels/roles/values; Escape closes the log window and cancels hotkey capture; clicking the menu-bar icon always stops clicking safely.
* **Internationalisation:** English-only UI copy in v1 (`N/A` for multi-locale translation bundles in this milestone); macOS standard modifier glyphs (`⌃⌥⇧⌘🌐`) and `x.y` monospaced numeric formatting are locale-safe.

## Current assignment

* **Current assignment:** m001s001 — Completed UX, icon, hotkey, Accessibility, and popup sparkle updates plus consolidated triad fix pass on branch `ai2ac-ux-updates`.

## ModelPicker

* Conversion worker: `mod:c85+s85='copilot:gemini-4-neon:long_context:high'` (c85 cross-crate architecture + macOS FFI seam; s85 explicit crate/UI/MCP contract).
* Conversion triad fix worker: `mod:c85+s90='copilot:gemini-4-neon:long_context:high'` (c85 Carbon main-thread marshaling + concurrency/IPC fixes; s90 verbatim triad findings and exact file/line targets).
* UX updates implementation worker (`ai2ac-ux-updates`): `mod:c75+s85='copilot:gemini-4-neon:long_context:high'` (c75 Carbon event dispatcher, CoreGraphics event tagging/exclusion, popup sparkle projection; s85 explicit 7-requirement brief + superseding icon spec).
* UX updates triad fix worker (`ai2ac-ux-updates`): `mod:c80+s90='copilot:gemini-4-neon:long_context:high'` (c80 non-journaled transient sparkle path, AB-BA hotkey lock-order fix, Core Animation transaction timing, non-blocking LaunchServices open; s90 verbatim ARCH/PROC/QUAL findings).

## TRD

* 1. Terminology and Scope
  * 1.1. Product: AI2AutoClick (`appliedmedia/ai2autoclick`, bundle ID `com.appliedmedia.AutoClick`, executable `ai2ac`, MCP server `ai2autoclick-mcp`).
  * 1.2. EXPLICITLY NOT DOING: No network cloud backend, no legacy digest algorithms, no background Accessibility prompting on startup or hover, no app launching during automated tests, and no edits outside this assigned worktree.
* 2. Architecture
  * 2.1. Three runtime artifacts (`P:T:three_artifacts`): `ai2autoclick_backend` (empty default features, `contract`, `mcp-schema`), `ai2autoclick_client` (single owner, lock-free atomic click counter + bounded-catchup `ClickScheduler` with 30ms transient sparkle coalescing, private Unix IPC, SHA-256 `ActionJournal`, UniFFI delta-projecting `NativeHost`, `ai2autoclick-mcp`), and `ai2autoclick_native` (macOS Accessibility with non-blocking `LSOpenCFURLRef` System Settings deep-link on explicit Install, `CGEventPost` clicker stamping `SYNTHETIC_CLICK_USER_DATA` with self-surface `ClickExclusion`, main-thread Carbon `GetEventDispatcherTarget()` / retained-runloop `CGEventTap` global hotkey with lock-free FFI handoff, login-session identity, bundle launcher).
  * 2.2. Strict 4-segment `Area:Thing:Operation:Moment` Actions (`P:ID:genus_form`) enforcing leaf words `Begin`, `Progress`, `End`, `Update`, `Raise` and `build-id` (`30000 + revision`) in `_genus`.
  * 2.3. Thin Swift shell (`code/macos/AutoClick`) rendering Rust-projected delta text/flags without clamping, formatting, or folding domain state.

## AUTODECISIONS

* D2 `LiveClickWorker` click counting vs per-click bus events | per-click bus event vs >>atomic counter + summary on stop/query<< | Eliminates 400x/s journal fsyncs and 6.6-minute `action_id` exhaustion while keeping Stop instantaneous via `emergency_stop()`.
* D1 `SystemHotkeyRegistrar` Carbon thread affinity | call on caller thread vs >>`dispatch_sync_f` onto `_dispatch_main_q` when `!pthread_main_np()`<< | Serializes `RegisterEventHotKey`, `carbon_handler`, `UnregisterEventHotKey`, and `CarbonContext` drop on the macOS main thread to prevent UAF.

## Review findings

* **UX updates triad batch identity:** branch `ai2ac-ux-updates`, comparison base `7983a25`, `triad_input_sha` `21c02056e888870a5c5742dc56884d4b656762d35e4db5d739fad610c6b87e6e`.
* **Pre-triad receipts on `21c02056e888870a5c5742dc56884d4b656762d35e4db5d739fad610c6b87e6e`:**
  * `cargo xtask sanity`: exit 0, 19/19 in-memory scenarios in `4.49s`.
  * `cargo xtask check`: exit 0, 88 Rust Cucumber scenarios (85 in-memory = `96.6%`, 3 E2E, 0 app launches) + 6 Swift AppKit contract groups in `63.02s`.
  * `cargo xtask build --profile release`: exit 0, 19 artifacts in `33.69s`, signed `target/ai2ac/AI2AutoClick.app` (`Developer ID Application: Applied Media (BCBHVE4Q7Y)`), verified with `codesign --verify --deep --strict`.
* **UX updates ARCH (`msg_3b0323c3504d`), PROC (`msg_78bd6b049f8b`), and QUAL (`msg_ddfdaf39ce6f`) consolidated dispositions:**
  * ARCH-1 / QUAL-3 [HIGH]: Fixed — removed `Ui::Popup::Sparkle::Update` from the journaled Actions contract (`P:ID:genus_form:unused`) and routed ephemeral popup sparkle bursts through `RuntimeDeps::sparkle_observer` -> `HostSink::deliver_sparkle` over the single `NativeObserver` channel (`P:A:no_side_channels` transient animation), eliminating `FileJournal` fsync floods and `action_id` exhaustion; unified 30ms (`MIN_SPARKLE_SPACING_NANOS = 30_000_000`) coalescing across both `ClickScheduler::poll_due` and `LiveClickWorker`.
  * ARCH-2 / QUAL-1 [HIGH]: Fixed — wrapped attaching `container` and adding all three Core Animation groups (`ringBurst`, `raysBurst`, `coreFade`) inside one `CATransaction.begin()...commit()`, removed premature `CATransaction.setCompletionBlock` in favor of deterministic post-duration removal (`duration + 0.05s`), and added `clearPopupSparkles()` on `popoverWillClose`, `popoverDidClose`, and `quit()`.
  * ARCH-3 / QUAL-2 [HIGH/MEDIUM]: Fixed — detached previous registration under `SystemHotkeyRegistrar.inner`, dropped the mutex BEFORE calling `run_on_main_thread` / `register_carbon` / `register_fn_tap` / `clear()`, and committed or rolled back under a re-acquired lock guarded by a `generation` + `closed` fence.
  * ARCH-4 [MEDIUM]: Fixed — subscribed `MenuBarController` to `NSApplication.didChangeScreenParametersNotification` (cleaned up in `deinit`) to refresh `UpdateUiSurfaces` after display or resolution changes.
  * ARCH-5 [LOW]: Fixed — projected `toggle_help` from `UiProjectionState::render()` and removed the hardcoded toggle tooltip/accessibility copy from `MenuBarController.swift`.
  * QUAL-4 [HIGH]: Fixed — returned early on synthetic mouse events in `ClickableImageView`, `ClickableStatusLabel`, and `StatusHoverLink` without clearing `pressed` or calling `cancelMousePress()`.
  * QUAL-5 [MEDIUM]: Fixed — replaced blocking `/usr/bin/open` in `accessibility.rs` with non-blocking LaunchServices `LSOpenCFURLRef`, returning `Result<bool, Fault>` and dispatching failures via `Error::Native::Accessibility::Raise`.
  * QUAL-6 [MEDIUM]: Fixed — bypassed `currentEvent()` synthetic filtering for Accessibility presses (`preview`/`statusLine` `accessibilityPerformPress` and status button AX custom action) while guarding mouse-driven popover actions (`hotkeyButtonPressed`, `installAccessibilityPressed`, `showInfo`, `showLog`, `quit`, `rateStepperChanged`).
  * QUAL-7 [MEDIUM]: Fixed — added tests for 30 cps / 200 cps `ClickScheduler` and zero-sleep `LiveClickWorker` sparkle throttling, 100k+ sustained popup sparkles with zero errors, Accessibility prompt launch error dispatch, RunLoop-pumped sparkle persistence and cleanup, interleaved synthetic+real mouse presses, AX presses with stale synthetic `currentEvent()`, secondary-monitor `cgScreenRect` conversion, and `didChangeScreenParametersNotification`.
  * PROC-1 [MEDIUM]: Fixed — recorded this `ai2ac-ux-updates` batch identity, ModelPicker records, pre-triad receipts, and all ARCH/PROC/QUAL dispositions here and updated `milestone.py.yaml` branch to `ai2ac-ux-updates`.
  * PROC-2 [MEDIUM]: Fixed — refreshed `code/README.md` timestamps to `2026-12-25` and replaced technical jargon with plain everyday English.
  * PROC-3 [LOW]: Fixed — moved `GetEventDispatcherTarget()` from `G1:SafeMenuAutoClicker` to `## TRD` (`2.1`).
  * PROC-4 [LOW]: Fixed — updated `code/macos/AutoClick/README.md` and `code/crates/ai2autoclick_native/README.md` and added Rustdoc to `sanitize_screen_rect`, `macos::cursor_location`, and `macos::post_left_click_at`.

* **Prior conversion triad batch identity:** branch `convert-ai2autoclick`, comparison base `3bcae86`, `triad_input_sha` `9ea62fa8d2a11ef6f7ceaea8f464871f0fce4597134fe1e999b68305f905155c`.
* **Pre-triad receipts on `9ea62fa8d2a11ef6f7ceaea8f464871f0fce4597134fe1e999b68305f905155c`:**
  * `cargo xtask sanity`: exit 0, 12/12 in-memory scenarios in `2.26s`.
  * `cargo xtask check`: exit 0, 69 Rust Cucumber scenarios (66 in-memory = `95.7%`, 3 E2E, 0 app launches) + 5 Swift AppKit contract groups in `51.70s`; signed `target/ai2ac/AI2AutoClick.app` (`Developer ID Application: Applied Media (BCBHVE4Q7Y)`).
* **ARCH (`msg_950add7470ca`), PROC (`msg_177743ca41ac`), and QUAL (`msg_b4b942aadd99`) consolidated dispositions:**
  * ARCH-1 [HIGH]: Fixed — replaced per-click bus/fsync flood with `Arc<AtomicU64>` click counting, summary on stop, immediate non-queued `emergency_stop()`, lock release before `emit_left_click()`, and bounded real-time catch-up (`take_realtime_due`); added 85,000-click and bounded-catchup regressions.
  * ARCH-2 / QUAL-1 / QUAL-4 [CRITICAL]: Fixed — marshaled all Carbon FFI and `CarbonContext` teardown onto `_dispatch_main_q`, added `CFRetain`/`CFRelease` around cross-thread `CFRunLoopRef`, drove tap thread with `CFRunLoopRunInMode(..., 0.25, 0)` loop, and re-enabled on both timeout (`0xFFFF_FFFE`) and user-input (`0xFFFF_FFFF`) disable events.
  * QUAL-2 [CRITICAL]: Fixed — `Quit` handler and `OwnerRuntime::drop` now release `OwnerState` mutex BEFORE `worker.shutdown()` and `hotkey_registrar.unregister()`.
  * ARCH-3 / QUAL-6 [HIGH]: Fixed — `SystemHotkeyRegistrar` validates before clearing, attempts rollback on failure, and exposes `active_hotkey()`; `Hotkey::Shortcut::Configure` exclusively owns `status.hotkey` and `capture.active_hotkey`.
  * ARCH-4 / QUAL-7 / QUAL-8 [HIGH]: Fixed — stripped macOS implicit `.function` flag on F1–F20/navigation/arrow keys during capture and activated `.accessory` app in `openMenu()`.
  * ARCH-5 / QUAL-11 [HIGH]: Fixed — `query_without_launch` returns `Status::off()` only on `Offline` (`NotFound`/`ConnectionRefused`), `launcher.launch()` runs only on `Offline`, mutating controls never duplicate-retry after write, `stream` caches only on `Ok`, `encode_control` replaces `CaptureOne`, `admit_ipc` allowlists `OwnerControl` and prevents `tracked` leaks, and `bind` unlinks stale sockets/dangling symlinks unconditionally.
  * ARCH-6 / QUAL-12 [MEDIUM]: Fixed — drove `CloseLog`, `OpenInfo`, `Quit`, and `Log::History::Location::Update` through the Actions bus, attached `HostSink` before startup actions, cleared `self.host = nil` on app termination, and reset `isCapturingHotkey = false` before `popover.performClose` in `quit()`.
  * ARCH-7 [MEDIUM]: Fixed — moved rate parsing, clamping, and `x.y` formatting into Rust (`SetClicksPerSecInput`/`SetClicksPerSecStepper`), deduplicated Return vs `controlTextDidEndEditing`, and removed hardcoded URL/state gating from Swift.
  * ARCH-8 / QUAL-9 / QUAL-10 [MEDIUM]: Fixed — removed duplicate error dispatch in `settle`, cleared sticky `State::Error` back to `State::Off` when Accessibility becomes trusted while idle, and ignored late worker faults after stop/close.
  * ARCH-9 [MEDIUM]: Fixed — added `UiProjectionState::diff` in `HostSink` and delta merging in `MenuBarController.render` so post-attach updates carry only changed keys.
  * ARCH-10 / QUAL-14 [MEDIUM/LOW]: Fixed — removed unused Actions/dead helpers, unified hotkey capture under `Hotkey::Capture::Shortcut::{Begin, Progress, End}` (`HotkeyCaptureOutcome`), and added `build-id` (`30000 + revision`) into `_genus`.
  * ARCH-11 / PROC-5 / QUAL-13 [MEDIUM/LOW]: Fixed — upgraded `native.rs` to real macOS seam probes, added `resolve_signing_identity` and `cargo tree` isolation scenarios to `xtask.feature`/`xtask.rs`, expanded `MenuBarContractTests.swift` coverage, and replaced `e2e_ipc.rs`'s 80ms sleep with deterministic settlement synchronization.
  * PROC-1 [MEDIUM]: Fixed — added copyright headers and end markers to all 8 `.feature` files and `.gitignore`.
  * PROC-2 [MEDIUM]: Fixed — rewrote `code/README.md` in plain everyday English for non-coders.
  * PROC-3 [MEDIUM]: Fixed — updated this Orch with observable-only Stated goals, numbered principles, all 6 cross-cutting concerns, ModelPicker, AUTODECISIONS, and Review findings.
  * PROC-4 [LOW]: Fixed — removed `AI2AC_SIGN_IDENTITY: "-"` override from `.github/workflows/check.yml`.

## Operator next actions

* None currently blocking; after branch integration, the operator may manually launch `target/ai2ac/AI2AutoClick.app` on macOS to grant Accessibility permission and verify interactive desktop behavior.
<!-- end 2026-12-24_plan_inProgress_AI2AutoClick_Orch.md -->
