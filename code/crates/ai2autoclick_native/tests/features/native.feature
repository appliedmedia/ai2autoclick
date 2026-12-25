# native.feature Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
Feature: Native macOS OS seam contracts

  Scenario: Gated click device blocks clicks when Accessibility is untrusted
    Given Accessibility trust is denied
    When the gated click device emits a left click
    Then zero synthetic clicks are delivered and the fault is "accessibility_required"

  Scenario: Gated click device delivers left clicks when Accessibility is trusted
    Given Accessibility trust is granted
    When the gated click device emits a left click
    Then exactly 1 synthetic click is delivered without error

  Scenario: Real SystemAccessibility non-prompting probe completes without panicking
    When the real SystemAccessibility non-prompting trust probe runs
    Then it returns a boolean trust observation without prompting

  Scenario: Real SystemHotkeyRegistrar rejects an empty key label before clearing active state
    When the real SystemHotkeyRegistrar receives an invalid empty hotkey label
    Then registration fails with "invalid_hotkey" and active hotkey remains none

  Scenario: Real SystemHotkeyRegistrar clears cleanly to none and unregisters without error
    When the real SystemHotkeyRegistrar clears to none and unregisters
    Then active hotkey is none

  Scenario: Real runtime_directory resolves a private per-session ai2autoclick path
    When the real macOS runtime_directory helper runs
    Then it returns an absolute path containing "ai2autoclick-"

  Scenario: Readable log path formats AI2AutoClick filename under Library Logs
    When I format a readable log path for a fixed UTC instant
    Then the path ends with "_ai2ac.log" under "Library/Logs/AI2AutoClick"

  Scenario: LaunchServices rejects a relative or non-app bundle path
    When I attempt to launch a non-app path
    Then bundle launch fails with "owner_bundle_invalid"
# end native.feature
