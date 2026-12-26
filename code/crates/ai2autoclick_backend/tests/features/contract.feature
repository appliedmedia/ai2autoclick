# contract.feature Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
Feature: AI2AutoClick domain contract invariants

  Scenario: Default owner status starts off with default rate and hotkey
    When I inspect the default off status
    Then the status is off with rate 1.0 clicks per second and default hotkey "⌃⌥C"

  Scenario: Default hotkey formats modifiers in canonical macOS order
    When I format a hotkey with cmd, ctrl, shift, opt, fn and key "K"
    Then the formatted hotkey is "⌃⌥⇧⌘🌐K"

  Scenario: Bare function key formats without modifier glyphs
    When I format a bare hotkey with key "F6"
    Then the formatted hotkey is "F6"

  Scenario: Modifier flags format held glyphs while capturing
    When I format modifier flags with ctrl and opt held
    Then the modifier glyphs are "⌃⌥"

  Scenario: Hotkey capture presentation switches cleanly between normal, capturing, held, and cleared states
    When I inspect hotkey capture button states
    Then capture button labels match normal, capturing, live modifiers, and cleared italic states

  Scenario: Click rate formatting renders exact tenths
    When I format click rate tenths 0, 1, 100, and 2000
    Then the formatted rates are "0.0", "0.1", "10.0", and "200.0"

  Scenario: Inter-click interval pauses at zero and computes exact nanosecond cadence above zero
    When I compute intervals for tenths 0, 10, 100, and 2000
    Then rate 0 pauses and nonzero rates yield 1000ms, 100ms, and 5ms

  Scenario: MCP click rate validation accepts 0.0 through 200.0 and rejects out-of-range values
    When I parse MCP click rates 0.0, 12.34, 200.0, -0.1, 200.1, and NaN
    Then valid rates round to tenths 0, 123, 2000 and invalid rates fail with "invalid_click_rate"

  Scenario: SHA-256 IdGeneration produces valid seven-segment entity IDs
    When I generate two entity IDs for the same action payload
    Then both IDs match the seven-segment SHA-256 format and are distinct

  Scenario: Genus moment validator accepts only the five canonical moments
    When I test canonical and non-canonical moment leaf words
    Then only Begin, Progress, End, Update, and Raise are accepted

  Scenario: KvEnvelope rejects non-canonical moment leaf words in current envelopes
    When I validate an envelope with leaf moment "Occurred"
    Then current envelope validation fails with "invalid_genus_form"

  Scenario: Registry dispatches commands to handlers and fans out events to observers
    When I register a query handler and emit a query action
    Then the observer receives the snapshot with the expected correlation

  Scenario: ReadableLogFormatter renders sequence, four-segment prefix, and correlation metadata
    When I format a logged envelope with ReadableLogFormatter
    Then the formatted line contains the four-segment genus prefix and correlation fields

  Scenario: MCP tool output schema exposes all canonical status fields
    When I generate the MCP tool output schema
    Then the schema requires status, error, clicks_per_sec_tenths, hotkey, accessibility_trusted, and click_count

  Scenario: Build id parsing encodes 30000 plus daily revision into genus format
    When I encode a control envelope with build version "v2026.12.24 (5)"
    Then the envelope genus includes build id 30005 and passes current validation

  Scenario: Rust UI click rate parser clamps out-of-range strings and preserves fallback on invalid text
    When I parse UI click rate strings "250.5", "-3.2", "12.3", and "abc" with fallback 100
    Then the parsed UI tenths are 2000, 0, 123, and 100

  Scenario: IPC admission accepts OwnerControl and rejects non-OwnerControl actions
    When I submit an inadmissible Quit envelope to admit_ipc
    Then admit_ipc rejects it with "inadmissible_action"

  Scenario: ScreenRect contains checks inclusive bounds and rejects non-positive or non-finite inputs
    When I evaluate ScreenRect containment for interior, boundary, outside, zero-size, negative-size, and NaN cases
    Then only valid interior and boundary points are contained

  Scenario: Synthetic click user data constant matches canonical AI2ACKLK tag
    When I inspect the synthetic click user data constant
    Then the synthetic click tag equals 0x41493241434B4C4B
# end contract.feature
