# mcp_protocol.feature Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
Feature: In-memory MCP JSON-RPC protocol

  Scenario: Initialize returns AI2AutoClick server metadata and protocol version
    Given an in-memory MCP service
    When the client sends initialize
    Then initialize returns server "ai2autoclick-mcp" with tools capability

  Scenario: tools/list advertises exactly the four canonical tools
    Given an in-memory MCP service
    When the client sends initialize and tools/list
    Then the listed tools are exactly "is_on", "turn_on", "turn_off", and "set_click_rate"

  Scenario: is_on returns observed status without invoking start
    Given an in-memory MCP service
    When the client calls tool "is_on" with empty arguments
    Then the tool returns is_on false and click rate 10.0

  Scenario: turn_on accepts optional clicks_per_sec and starts clicking
    Given an in-memory MCP service
    When the client calls tool "turn_on" with clicks_per_sec 25.5
    Then the tool returns is_on true and clicks_per_sec_tenths 255

  Scenario: turn_off stops clicking and returns off status
    Given an in-memory MCP service
    When the client calls turn_on and then turn_off
    Then the final tool result reports is_on false

  Scenario: set_click_rate rounds to tenths within 0.0 through 200.0
    Given an in-memory MCP service
    When the client calls tool "set_click_rate" with clicks_per_sec 123.44
    Then the tool returns clicks_per_sec_tenths 1234

  Scenario: set_click_rate rejects out-of-range values with invalid params error
    Given an in-memory MCP service
    When the client calls tool "set_click_rate" with clicks_per_sec 250.0
    Then JSON-RPC returns an invalid params error

  Scenario: Unknown tool name returns method not found error
    Given an in-memory MCP service
    When the client calls unknown tool "not_a_tool"
    Then JSON-RPC returns a method not found error
# end mcp_protocol.feature
