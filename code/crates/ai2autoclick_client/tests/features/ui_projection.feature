# ui_projection.feature Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
Feature: Rust-owned menu bar UI projection

  Scenario: Off state projects pointing finger menu and preview icons without lightning
    Given a default UI projection state
    When the projection renders
    Then icon_asset is "menu-off" and preview_asset is "preview-off"

  Scenario: Active on state projects pointing finger with lightning icons and live click rate
    Given a default UI projection state
    When status transitions to On at 155 tenths with Accessibility trusted
    Then icon_asset is "menu-on", preview_asset is "preview-on", and status text contains "15.5/s"

  Scenario: Active zero rate projects paused status while keeping pointing finger icon
    Given a default UI projection state
    When status transitions to On at 0 tenths with Accessibility trusted
    Then icon_asset is "menu-on" and status text is "Clicking: Paused (0.0/s)"

  Scenario: Error state projects error icon and includes safe fault text in hover panel
    Given a default UI projection state
    When status transitions to Error with fault "Enable Accessibility in System Settings."
    Then icon_asset is "menu-error" and hover clicking value contains "Enable Accessibility in System Settings."

  Scenario: Hover panel projects all seven required rows
    Given a default UI projection state
    When the projection renders
    Then hover labels include Clicking, Accessibility, Hotkey, Clicks per sec, Log, Version, and Website

  Scenario: Click rate projection formats x.y value and canonical tooltip
    Given a default UI projection state
    When status rate updates to 42 tenths
    Then rate_value is "4.2" and rate_tooltip describes 0.0 to 200.0 in 0.1 increments

  Scenario: Hotkey capture projects italic placeholder when waiting for a key
    Given a default UI projection state
    When hotkey capture enters active capture with no modifiers
    Then hotkey_value is "(press a key/combo to use)" and hotkey_italic is true

  Scenario: Hotkey capture projects live modifier glyphs while held
    Given a default UI projection state
    When hotkey capture observes ctrl and opt held
    Then hotkey_value is "⌃⌥…" and hotkey_italic is false

  Scenario: Cleared hotkey projects italic none text
    Given a default UI projection state
    When hotkey is cleared to none
    Then hotkey_value is "(none)" and hotkey_italic is true

  Scenario: Accessibility state switches cleanly between Install and Installed
    Given a default UI projection state
    When Accessibility trust becomes false and then true
    Then accessibility switches from "Click to install" to "Installed"

  Scenario: Projection diff emits only changed keys after initial full attach
    Given a default UI projection state
    When status rate updates from 100 to 125 tenths and projection diffs
    Then the delta contains rate_value "12.5" and omits unchanged version and info_url keys

  Scenario: Sparkle delta projection emits only sparkle coordinates and monotonic sequence
    Given a default UI projection state
    When two popup sparkle events arrive at x 140.5 y 210.25 and x 142.0 y 212.0
    Then the sparkle deltas carry only sparkle_x, sparkle_y, and monotonic sparkle_seq with no full-state keys
# end ui_projection.feature
