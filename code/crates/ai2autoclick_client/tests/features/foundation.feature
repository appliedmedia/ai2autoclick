# foundation.feature Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
Feature: AI2AutoClick core owner foundation

  Scenario: Owner starts off with default rate 1.0 and default hotkey
    Given an in-memory owner with Accessibility trusted
    Then the owner status is off at rate 1.0 with hotkey "⌃⌥C"

  Scenario: Global hotkey starts clicking when Accessibility is trusted
    Given an in-memory owner with Accessibility trusted
    When the global hotkey triggers
    Then the owner status is on and advancing virtual time by 2500ms emits 3 clicks

  Scenario: Global hotkey refuses to start when Accessibility is untrusted
    Given an in-memory owner with Accessibility denied
    When the global hotkey triggers
    Then the owner enters error state with fault "accessibility_required" and emits 0 clicks

  Scenario: Clicking the menu-bar icon immediately stops clicking when on
    Given an in-memory owner with Accessibility trusted
    And clicking is started via the global hotkey
    When the menu-bar icon is clicked
    Then the owner status is off and advancing virtual time by 500ms emits 0 additional clicks

  Scenario: Clicking the menu-bar icon never starts clicking when already off
    Given an in-memory owner with Accessibility trusted
    When the menu-bar icon is clicked
    Then the owner status remains off and advancing virtual time by 500ms emits 0 clicks

  Scenario: Rate 0.0 pauses clicking cleanly while active and nonzero rate resumes
    Given an in-memory owner with Accessibility trusted
    And the click rate is set to 0 tenths
    When clicking is started via MCP
    Then the owner status is on and advancing virtual time by 500ms emits 0 clicks
    When the click rate is set to 200 tenths
    Then advancing virtual time by 200ms emits 5 clicks

  Scenario: UI click rate clamps values above 200.0 clicks per second
    Given an in-memory owner with Accessibility trusted
    When a UI rate update requests 2500 tenths
    Then the configured rate is clamped to 2000 tenths

  Scenario: MCP click rate rejects values above 200.0 clicks per second
    Given an in-memory owner with Accessibility trusted
    When an MCP rate update requests 2001 tenths
    Then the request settles with error "invalid_click_rate"

  Scenario: Hotkey capture tracks live modifiers and commits a replacement combo
    Given an in-memory owner with Accessibility trusted
    When hotkey capture begins and cmd plus shift are held
    Then capture displays "⇧⌘…" without italics
    When hotkey capture commits cmd plus shift plus "K"
    Then the active hotkey becomes "⇧⌘K" and capture exits

  Scenario: Hotkey capture clears shortcut to none on click-away or Escape
    Given an in-memory owner with Accessibility trusted
    When hotkey capture begins and then clears
    Then the active hotkey is cleared and capture displays "(none)" in italics

  Scenario: Accessibility Query and Inspect never prompt while Install prompts once
    Given an in-memory owner with Accessibility denied
    When Accessibility Query and Inspect are dispatched
    Then the OS Accessibility prompt count is 0
    When Accessibility Install is dispatched
    Then the OS Accessibility prompt count is 1

  Scenario: Quit stops clicking, clears hotkey registration, and emits OwnerClosed
    Given an in-memory owner with Accessibility trusted
    And clicking is started via the global hotkey
    When Quit is dispatched
    Then the owner status is off, the hotkey is unregistered, and OwnerClosed is observed

  Scenario: Eighty-five thousand virtual clicks never exhaust action_id
    Given an in-memory owner with Accessibility trusted
    And the click rate is set to 2000 tenths
    When clicking is started via MCP
    And virtual time advances by 425000ms and scheduler steps
    Then the owner records 85001 clicks and stops cleanly without action_id exhaustion

  Scenario: Emergency stop halts clicking immediately
    Given an in-memory owner with Accessibility trusted
    And clicking is started via the global hotkey
    When emergency stop is triggered
    Then advancing virtual time by 500ms emits 0 clicks

  Scenario: Failed hotkey registration keeps status and capture synchronized with OS registrar
    Given an in-memory owner whose hotkey registrar rejects replacement shortcuts
    When hotkey capture commits cmd plus shift plus "K"
    Then status hotkey and capture active hotkey both remain synchronized as "⌃⌥C"

  Scenario: Sticky error state recovers to off when Accessibility becomes trusted
    Given an in-memory owner with Accessibility denied
    When the global hotkey triggers
    And Accessibility trust is granted and queried
    Then the owner recovers from error to off with is_on false and only one error event was dispatched

  Scenario: Popup click toggles clicking on and off while menu-bar click remains stop-only
    Given an in-memory owner with Accessibility trusted
    When the popup toggle is triggered
    Then the owner status is on and advancing virtual time by 1000ms emits 2 clicks
    When the popup toggle is triggered
    Then the owner status is off and advancing virtual time by 1000ms emits 0 additional clicks
    When the menu-bar icon is clicked
    Then the owner status remains off and advancing virtual time by 500ms emits 0 clicks

  Scenario: Clicks over open popup skip OS emission, emit sparkles, and resume clicking outside popup
    Given an in-memory owner with Accessibility trusted
    And popup surface is at x 100 y 40 width 264 height 276
    And status item surface is at x 1200 y 0 width 28 height 24
    And cursor moves to x 180 y 150
    When the popup toggle is triggered
    And virtual time advances by 2000ms and scheduler steps
    Then the owner remains on with 0 OS clicks emitted and 3 sparkles observed at x 180 y 150
    When cursor moves to x 600 y 400
    And virtual time advances by 1000ms and scheduler steps
    Then the owner remains on with 1 OS clicks emitted and 3 total sparkles observed

  Scenario: Clicks over status item skip OS emission with zero sparkles while clicking stays on
    Given an in-memory owner with Accessibility trusted
    And popup surface is at x 100 y 40 width 264 height 276
    And status item surface is at x 1200 y 0 width 28 height 24
    And cursor moves to x 1210 y 12
    When the global hotkey triggers
    And virtual time advances by 2000ms and scheduler steps
    Then the owner remains on with 0 OS clicks emitted and 0 total sparkles observed

  Scenario: Sustained popup sparkles at 200 clicks per second coalesce without exhausting action_id
    Given an in-memory owner with Accessibility trusted
    And popup surface is at x 100 y 40 width 264 height 276
    And cursor moves to x 180 y 150
    And the click rate is set to 2000 tenths
    When the popup toggle is triggered
    And virtual time advances by 3000000ms and scheduler steps
    Then the owner remains on with 0 OS clicks, 100001 coalesced sparkles, and zero error events

  Scenario: Failed System Settings launch during Accessibility Install dispatches an accessibility error
    Given an in-memory owner whose Accessibility prompt fails to open System Settings
    When Accessibility Install is dispatched
    Then an accessibility error "accessibility_settings_open_failed" is observed
# end foundation.feature
