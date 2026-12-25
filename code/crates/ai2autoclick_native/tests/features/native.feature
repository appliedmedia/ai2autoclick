Feature: Native macOS OS seam contracts

  Scenario: Gated click device blocks clicks when Accessibility is untrusted
    Given Accessibility trust is denied
    When the gated click device emits a left click
    Then zero synthetic clicks are delivered and the fault is "accessibility_required"

  Scenario: Gated click device delivers left clicks when Accessibility is trusted
    Given Accessibility trust is granted
    When the gated click device emits a left click
    Then exactly 1 synthetic click is delivered without error

  Scenario: Accessibility trust query never triggers an interactive prompt
    Given Accessibility trust is denied
    When non-prompting trust is checked twice
    Then the prompt counter remains 0

  Scenario: Explicit Accessibility Install invokes the prompt exactly once
    Given Accessibility trust is denied
    When explicit Accessibility prompt is requested
    Then the prompt counter is 1

  Scenario: Hotkey registrar registers, replaces, and clears shortcuts cleanly
    When I register the default hotkey, replace it with an fn-key combo, and clear it
    Then the registrar records the default hotkey, the fn-key combo, and then none

  Scenario: Hotkey trigger invokes the registered callback
    When I register the default hotkey and simulate a trigger
    Then the callback count is 1

  Scenario: Readable log path formats AI2AutoClick filename under Library Logs
    When I format a readable log path for a fixed UTC instant
    Then the path ends with "_ai2ac.log" under "Library/Logs/AI2AutoClick"

  Scenario: LaunchServices rejects a relative or non-app bundle path
    When I attempt to launch a non-app path
    Then bundle launch fails with "owner_bundle_invalid"
