// tools.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! MCP tool definitions and wire wrapping; domain status and schema stay in the backend contract.

use crate::contract::{ControlResult, parse_mcp_clicks_per_sec};
use rmcp::{
    ErrorData,
    model::{CallToolResult, ErrorCode, JsonObject, Tool},
};
use serde_json::{Map, Value, json};
use std::sync::Arc;

/// Closed MCP tool dispatch enum.
#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    /// Non-launching observation of current clicking status.
    IsOn,
    /// Start clicking, optionally setting a click rate in tenths (`0..=2000`).
    TurnOn {
        /// Optional click rate in tenths of a click per second.
        clicks_per_sec_tenths: Option<u32>,
    },
    /// Stop clicking immediately.
    TurnOff,
    /// Update the click rate (`0..=2000` tenths; `0` pauses clicking).
    SetClickRate {
        /// Validated click rate in tenths of a click per second.
        clicks_per_sec_tenths: u32,
    },
}

impl Control {
    /// Parse a tool name and JSON arguments into a validated `Control`.
    pub fn parse(name: &str, arguments: Option<&Map<String, Value>>) -> Result<Self, ErrorData> {
        let empty = Map::new();
        let args = arguments.unwrap_or(&empty);
        match name {
            "is_on" => {
                if !args.is_empty() {
                    return Err(ErrorData::invalid_params(
                        "is_on does not accept arguments.",
                        None,
                    ));
                }
                Ok(Self::IsOn)
            }
            "turn_off" => {
                if !args.is_empty() {
                    return Err(ErrorData::invalid_params(
                        "turn_off does not accept arguments.",
                        None,
                    ));
                }
                Ok(Self::TurnOff)
            }
            "turn_on" => {
                for key in args.keys() {
                    if key != "clicks_per_sec" {
                        return Err(ErrorData::invalid_params(
                            format!("Unknown argument '{key}' for turn_on."),
                            None,
                        ));
                    }
                }
                let tenths = match args.get("clicks_per_sec") {
                    None | Some(Value::Null) => None,
                    Some(value) => {
                        let number = value.as_f64().ok_or_else(|| {
                            ErrorData::invalid_params(
                                "clicks_per_sec must be a number between 0.0 and 200.0.",
                                None,
                            )
                        })?;
                        let tenths = parse_mcp_clicks_per_sec(number)
                            .map_err(|fault| ErrorData::invalid_params(fault.message, None))?;
                        Some(tenths)
                    }
                };
                Ok(Self::TurnOn {
                    clicks_per_sec_tenths: tenths,
                })
            }
            "set_click_rate" => {
                for key in args.keys() {
                    if key != "clicks_per_sec" {
                        return Err(ErrorData::invalid_params(
                            format!("Unknown argument '{key}' for set_click_rate."),
                            None,
                        ));
                    }
                }
                let number = args
                    .get("clicks_per_sec")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| {
                        ErrorData::invalid_params(
                            "set_click_rate requires clicks_per_sec (number in 0.0..=200.0).",
                            None,
                        )
                    })?;
                let tenths = parse_mcp_clicks_per_sec(number)
                    .map_err(|fault| ErrorData::invalid_params(fault.message, None))?;
                Ok(Self::SetClickRate {
                    clicks_per_sec_tenths: tenths,
                })
            }
            _ => Err(ErrorData::new(
                ErrorCode::METHOD_NOT_FOUND,
                "Unknown AI2AutoClick tool.",
                None,
            )),
        }
    }
}

/// Build the canonical four MCP tool definitions (`is_on`, `turn_on`, `turn_off`, `set_click_rate`).
pub fn definitions(output_schema: Arc<JsonObject>) -> Vec<Tool> {
    let empty_input = || {
        let mut input = JsonObject::new();
        input.insert("type".into(), json!("object"));
        input.insert("properties".into(), json!({}));
        input.insert("additionalProperties".into(), json!(false));
        input
    };
    let mut turn_on_input = JsonObject::new();
    turn_on_input.insert("type".into(), json!("object"));
    turn_on_input.insert(
        "properties".into(),
        json!({
            "clicks_per_sec": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 200.0,
                "description": "Optional click rate in clicks per second (0.0–200.0 in 0.1 increments; 0.0 pauses clicking)."
            }
        }),
    );
    turn_on_input.insert("additionalProperties".into(), json!(false));

    let mut set_rate_input = JsonObject::new();
    set_rate_input.insert("type".into(), json!("object"));
    set_rate_input.insert(
        "properties".into(),
        json!({
            "clicks_per_sec": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 200.0,
                "description": "Click rate in clicks per second (0.0–200.0 in 0.1 increments; 0.0 pauses clicking)."
            }
        }),
    );
    set_rate_input.insert("required".into(), json!(["clicks_per_sec"]));
    set_rate_input.insert("additionalProperties".into(), json!(false));

    vec![
        Tool::new(
            "is_on",
            "Return observed AI2AutoClick status without launching or starting clicking.",
            empty_input(),
        )
        .with_raw_output_schema(output_schema.clone()),
        Tool::new(
            "turn_on",
            "Start auto-clicking (connects to owner or launches bundled app Off first).",
            turn_on_input,
        )
        .with_raw_output_schema(output_schema.clone()),
        Tool::new("turn_off", "Stop auto-clicking immediately.", empty_input())
            .with_raw_output_schema(output_schema.clone()),
        Tool::new(
            "set_click_rate",
            "Set auto-click rate between 0.0 and 200.0 clicks per second (0.1 increments).",
            set_rate_input,
        )
        .with_raw_output_schema(output_schema),
    ]
}

/// Convert a `ControlResult` into a structured `CallToolResult`.
pub fn result(outcome: ControlResult) -> Result<CallToolResult, ErrorData> {
    let failed = outcome.error.is_some();
    let value = ai2autoclick_backend::mcp::tool_output(&outcome)
        .map_err(|_| ErrorData::internal_error("Cannot encode the observed owner result.", None))?;
    Ok(if failed {
        CallToolResult::structured_error(value)
    } else {
        CallToolResult::structured(value)
    })
}
// end tools.rs
