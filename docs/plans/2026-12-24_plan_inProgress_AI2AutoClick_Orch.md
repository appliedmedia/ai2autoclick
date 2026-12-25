<!-- 2026-12-24_plan_inProgress_AI2AutoClick_Orch.md Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute. -->
# AI2AutoClick Orchestration

* Milestone validator: [milestone.py](<https://github.com/appliedmedia/devtools/blob/main/milestone.py>)
* Authoritative milestone ledger: [milestone.py.yaml](<../../milestone.py.yaml>)
* Plain-English dashboard: [code/README.md](<../../code/README.md>)
* Shared workflow policy: `~/repos/devtools/main/ai.yaml` (`8f768d20`)

## Stated goals

* G1:SafeMenuAutoClicker: Users control synthetic left-clicking on macOS with a pointing-finger/closed-fist menu-bar icon where clicking the icon always immediately stops clicking and never starts it, a configurable `0.0–200.0` clicks/sec rate (`0.1` increments, `0.0` pauses), and an interactive global hotkey capture button (`⌃⌥C` default, live modifiers, click-away/Escape clear to `(none)`).
* G2:LocalMcpControl: Local MCP clients inspect status (`is_on` without launching an offline app) and control clicking (`turn_on`, `turn_off`, `set_click_rate`) through the bundled `ai2autoclick-mcp` stdio server over a private same-user Unix socket.
* G3:SignedVerifiedBundle: `cargo xtask sanity`, `cargo xtask check`, and `cargo xtask build --profile release` build, sign, and verify `target/ai2ac/AI2AutoClick.app` with SHA-256 provenance only and >=80% fast in-memory Rust Cucumber test coverage.

## Current assignment

* **Current assignment:** m001s001 — Complete deep conversion of AI2AutoClick crates, macOS UI, artwork, and xtask gates on branch `convert-ai2autoclick`.

## TRD

* 1. Terminology and Scope
  * 1.1. Product: AI2AutoClick (`appliedmedia/ai2autoclick`, bundle ID `com.appliedmedia.AutoClick`, executable `ai2ac`, MCP server `ai2autoclick-mcp`).
  * 1.2. EXPLICITLY NOT DOING: No network cloud backend, no legacy digest algorithms, no background Accessibility prompting on startup or hover, no app launching during automated tests, and no edits outside this assigned worktree.
* 2. Architecture
  * 2.1. Three runtime artifacts (`P:T:three_artifacts`): `ai2autoclick_backend` (empty default features, `contract`, `mcp-schema`), `ai2autoclick_client` (single owner, deterministic virtual-clock `ClickScheduler`, private Unix IPC, SHA-256 `ActionJournal`, UniFFI `NativeHost`, `ai2autoclick-mcp`), and `ai2autoclick_native` (macOS Accessibility, `CGEventPost` clicker, Carbon/`CGEventTap` global hotkey, login-session identity, bundle launcher).
  * 2.2. Strict 4-segment `Area:Thing:Operation:Moment` Actions (`P:ID:genus_form`) enforcing leaf words `Begin`, `Progress`, `End`, `Update`, `Raise` at compile time and runtime.
  * 2.3. Thin Swift shell (`code/macos/AutoClick`) rendering Rust-projected text and flags without folding domain state.
* 3. Verification and Budgets
  * 3.1. `cargo xtask sanity`: fast representative in-memory Rust Cucumber pass (`<=10s`, zero disk/app launch/real waits).
  * 3.2. `cargo xtask check`: full regression suite (`<10m`, `>=80%` fast in-memory Rust Cucumber cases, `<5` slow E2E cases, `0` app launches, Swift AppKit contracts, dependency isolation, and signed release bundle build).
  * 3.3. `cargo xtask build --profile release`: builds and signs `target/ai2ac/AI2AutoClick.app` using `Developer ID Application: Applied Media (BCBHVE4Q7Y)` when available in keychain (or `AI2AC_SIGN_IDENTITY`).

## Operator next actions

* None currently blocking; after branch review and merge, the operator may manually launch `target/ai2ac/AI2AutoClick.app` on macOS to grant Accessibility permission and verify interactive desktop behavior.
<!-- end 2026-12-24_plan_inProgress_AI2AutoClick_Orch.md -->
