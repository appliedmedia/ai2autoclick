<!-- README.md Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute. -->
# AI2AutoClick macOS Shell

Minimal AppKit menu-bar shell (`ai2ac`). All state, validation, click timing, and UI text live in Rust (`ai2autoclick_client`); Swift renders Rust-projected text and flags and forwards user intents over UniFFI.

* `main.swift`: `NSApplicationDelegate` lifecycle, UniFFI observer glue, `--build-info`, and contract-test entry point.
* `MenuBarController.swift`: status-bar button (click always stops, never starts), 7-row hover panel, dropdown popover (clickable preview icon and status line toggle, `Clicks per sec:`, `On/off key/combo:` capture button, Accessibility status/Install, `(i)` info link, `Log...`, `Quit`), CoreGraphics UI surface bounds reporting across window/screen changes, synthetic-click filtering (`syntheticClickUserData`), non-interactive popup sparkle burst animation, and read-only log window.
* `MenuBarContractTests.swift`: non-UI AppKit contract suite executed during `cargo xtask build --profile release` and `cargo xtask check`.
* `Info.plist`: bundle metadata and `NSAccessibilityUsageDescription`.
* `Resources/Artwork/`: font-free SVG masters exported by `cargo xtask assets`.
<!-- end README.md -->
