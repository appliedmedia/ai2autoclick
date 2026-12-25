@e2e
Feature: End-to-end local Unix socket IPC and durable SHA-256 journal

  Scenario: Real Unix socket owner handles is_on, set_click_rate, turn_on, and turn_off
    Given a live Unix socket owner in a private temporary directory
    When an MCP adapter calls is_on, set_click_rate 15.0, turn_on, and turn_off
    Then each control settles over the real socket with expected observed status

  Scenario: Real SHA-256 journal and readable _ai2ac.log persist with private 0600 permissions
    Given a live Unix socket owner in a private temporary directory
    When the owner handles a rate update and query
    Then actions.journal and the readable _ai2ac.log exist on disk with mode 0600 and valid lines

  Scenario: Offline is_on never invokes launcher while turn_on invokes launcher once
    Given an offline socket directory with a recording launcher
    When the client calls is_on without an owner and then calls turn_on
    Then is_on returned off with 0 launches and turn_on invoked the launcher once
