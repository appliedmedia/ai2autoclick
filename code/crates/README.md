<!-- README.md Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute. -->

# AI2AutoClick runtime

Exactly three runtime artifacts share one contract and one owner:

* [Backend](<ai2autoclick_backend/README.md>): feature-isolated contracts, Actions framework, SHA-256 identity generation, and MCP schema.
* [Client](<ai2autoclick_client/README.md>): owner policy, deterministic click scheduler, private IPC, durable history, MCP server, and UniFFI host attachment.
* [Native](<ai2autoclick_native/README.md>): macOS Accessibility trust, synthetic mouse clicks, global hotkeys, login-session identity, and bundle launch.

Run `cargo xtask sanity` for fast in-memory checks, `cargo xtask check` for the full regression suite, and `cargo xtask build --profile release` for the [canonical worktree-local signed bundle](<../xtask/README.md>). The tooling-only `code/xtask` package is not a fourth runtime artifact.

<!-- end README.md -->
