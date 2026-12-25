// mcp.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Canonical public MCP tool projection and schema, independent of any MCP SDK.

use crate::contract::{ControlResult, Fault, Status};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value, json};

#[derive(JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
struct ToolFault<'a> {
    fault_code: &'a str,
    message: &'a str,
    recoverable: bool,
}

impl<'a> From<&'a Fault> for ToolFault<'a> {
    fn from(fault: &'a Fault) -> Self {
        Self {
            fault_code: &fault.fault_code,
            message: &fault.message,
            recoverable: fault.recoverable,
        }
    }
}

#[derive(JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
struct ToolOutput<'a> {
    status: &'a Option<Status>,
    error: Option<ToolFault<'a>>,
}

/// Serialize actual canonical state while redacting only internal error attribution.
pub fn tool_output(result: &ControlResult) -> Result<Value, serde_json::Error> {
    serde_json::to_value(ToolOutput {
        status: &result.status,
        error: result.error.as_ref().map(ToolFault::from),
    })
}

/// Generate the canonical tool-output JSON Schema from domain types.
pub fn tool_output_schema() -> Map<String, Value> {
    let mut schema: Value = schemars::schema_for!(ToolOutput<'static>).into();
    schema["required"] = json!(["status", "error"]);
    let status = &mut schema["$defs"]["Status"];
    status["required"] = json!([
        "is_on",
        "desired_on",
        "state",
        "revision",
        "operation_id",
        "clicks_per_sec_tenths",
        "clicks_per_sec",
        "max_clicks_per_sec_tenths",
        "hotkey",
        "accessibility_trusted",
        "click_count"
    ]);
    match schema {
        Value::Object(schema) => schema,
        _ => unreachable!("a derived tool output is an object schema"),
    }
}
// end mcp.rs
