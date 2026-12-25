<!-- README.md Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute. -->
# AI2AutoClick xtask

Tooling-only Rust workspace task runner (`cargo xtask <command>`):

* `cargo xtask sanity`: fast representative in-memory Rust Cucumber sanity check (zero disk, zero app launch, zero real waits; ≤10s budget).
* `cargo xtask check`: full regression suite (<10m budget, ≥80% in-memory Rust Cucumber unit cases, <5 slow E2E cases, 0 app launches, Swift AppKit contract suite, dependency isolation, and signed release bundle verification).
* `cargo xtask assets [--check]`: pure-Rust SVG -> PNG and `app.icns` export and SHA-256 verification.
* `cargo xtask build --profile release`: builds, signs, and verifies `target/ai2ac/AI2AutoClick.app` (using `Developer ID Application: Applied Media (BCBHVE4Q7Y)` when present in keychain, or `AI2AC_SIGN_IDENTITY`, e.g. `-` in CI).
<!-- end README.md -->
