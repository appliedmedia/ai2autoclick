# scheduler.feature Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
Feature: Deterministic virtual-clock click scheduler

  Scenario: Idle scheduler emits zero clicks regardless of elapsed time
    Given a scheduler at 100 tenths
    When virtual time advances by 1000ms and scheduler polls
    Then total clicks emitted is 0

  Scenario: Ten clicks per second emits exact cadence over one second
    Given a scheduler at 100 tenths
    And the scheduler is started at 0ms
    When virtual time advances in 100ms steps for 10 steps
    Then total clicks emitted is 11

  Scenario: Half click per second emits one click every two seconds
    Given a scheduler at 5 tenths
    And the scheduler is started at 0ms
    When virtual time advances by 4000ms and scheduler polls
    Then total clicks emitted is 3

  Scenario: Maximum rate 200 clicks per second emits every five milliseconds
    Given a scheduler at 2000 tenths
    And the scheduler is started at 0ms
    When virtual time advances by 20ms and scheduler polls
    Then total clicks emitted is 5

  Scenario: Zero rate pauses active scheduler with no pending wait
    Given a scheduler at 0 tenths
    And the scheduler is started at 0ms
    When virtual time advances by 5000ms and scheduler polls
    Then total clicks emitted is 0 and next wait is none

  Scenario: Raising rate from zero resumes clicking immediately
    Given a scheduler at 0 tenths
    And the scheduler is started at 0ms
    When the scheduler rate changes to 100 tenths at 500ms
    And virtual time advances by 100ms and scheduler polls
    Then total clicks emitted is 2

  Scenario: Stopping scheduler halts clicking immediately
    Given a scheduler at 100 tenths
    And the scheduler is started at 0ms
    When the scheduler polls once, stops, and virtual time advances by 1000ms
    Then total clicks emitted is 1

  Scenario: Device fault stops the scheduler and propagates the fault code
    Given a scheduler at 100 tenths with a failing click device
    And the scheduler is started at 0ms
    When the scheduler polls at 0ms
    Then polling fails with "accessibility_required" and scheduler becomes inactive

  Scenario: Real-time polling bounds catch-up after a long stall to a single click
    Given a scheduler at 100 tenths
    And the scheduler is started at 0ms
    When virtual time jumps by 5000ms and real-time poll runs once
    Then total clicks emitted is 1 and next wait is 100ms
# end scheduler.feature
