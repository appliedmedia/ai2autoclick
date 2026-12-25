<!-- README.md Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute. -->
# ai2autoclick_native

macOS OS-only seam for AI2AutoClick. Platform APIs end here.

* `accessibility`: non-prompting `AXIsProcessTrusted()` queries and explicit user-triggered `AXIsProcessTrustedWithOptions` prompts.
* `clicker`: Accessibility-gated synthetic left-click emission via CoreGraphics `CGEventPost`.
* `hotkey`: global shortcut registration via Carbon `RegisterEventHotKey` (and `CGEventTap` for `fn_key` combinations).
* `identity`: Darwin per-user login-session runtime directory and `~/Library/Logs/AI2AutoClick/yyyyMMdd{DD}HHmmss_ai2ac.log` naming.
* `launch`: LaunchServices bundle launcher for `AI2AutoClick.app`.
<!-- end README.md -->
