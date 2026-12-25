<!-- README.md Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute. -->
# ai2autoclick_client

Single-owner Actions runtime, deterministic click scheduler, private local Unix IPC, UniFFI projection port, and `ai2autoclick-mcp` stdio server.

* `runtime`: owns clicking state, click rate (`0.0..=200.0`), hotkey capture lifecycle, and Accessibility trust state.
* `scheduler`: deterministic clock/emitter click scheduler (in-memory virtual clock for tests, real clock `Condvar` worker in production).
* `projection`: Rust-owned UI text and flag projection so Swift renders without folding domain state.
* `ipc`: single-instance login-session owner lock and private same-UID Unix domain socket transport.
* `mcp`: `ai2autoclick-mcp` stdio JSON-RPC server exposing `is_on`, `turn_on`, `turn_off`, and `set_click_rate`.
* `ffi`: UniFFI `NativeHost`, `NativeIntent`, and `NativeObserver` seam.
<!-- end README.md -->
