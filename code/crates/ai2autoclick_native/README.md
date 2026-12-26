<!-- README.md Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute. -->
# ai2autoclick_native

macOS OS-only seam for AI2AutoClick. Platform APIs end here.

* `accessibility`: non-prompting `AXIsProcessTrusted()` queries and explicit user-triggered `AXIsProcessTrustedWithOptions` prompts with non-blocking LaunchServices System Settings Accessibility deep-link (`LSOpenCFURLRef`).
* `clicker`: Accessibility-gated synthetic left-click emission via CoreGraphics `CGEventPost`, stamping `SYNTHETIC_CLICK_USER_DATA` and skipping clicks over our own popup and menu-bar status item via `ClickExclusion`.
* `hotkey`: global shortcut registration via main-thread Carbon `GetEventDispatcherTarget()` / `RegisterEventHotKey` with lock-free FFI handoff (and `CGEventTap` for `fn_key` combinations).
* `identity`: Darwin per-user login-session runtime directory and `~/Library/Logs/AI2AutoClick/yyyyMMdd{DD}HHmmss_ai2ac.log` naming.
* `launch`: LaunchServices bundle launcher for `AI2AutoClick.app`.
<!-- end README.md -->
