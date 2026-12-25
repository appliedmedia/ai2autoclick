// mcp_protocol.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Fast in-memory Cucumber scenarios for the `ai2autoclick-mcp` JSON-RPC wire protocol.

use ai2autoclick_backend::mcp::tool_output_schema;
use ai2autoclick_client::{
    contract::{ControlResult, State, Status},
    mcp::{McpService, owner_connection::McpExecutor, tools::Control},
};
use cucumber::{World, given, then, when};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

struct InMemoryExecutor {
    status: Mutex<Status>,
}

impl Default for InMemoryExecutor {
    fn default() -> Self {
        let mut status = Status::off();
        status.accessibility_trusted = Some(true);
        Self {
            status: Mutex::new(status),
        }
    }
}

impl McpExecutor for InMemoryExecutor {
    fn execute(&self, control: Control) -> ControlResult {
        let mut status = self.status.lock().expect("lock");
        match control {
            Control::IsOn => {}
            Control::TurnOn {
                clicks_per_sec_tenths,
            } => {
                if let Some(tenths) = clicks_per_sec_tenths {
                    status.clicks_per_sec_tenths = tenths;
                    status.clicks_per_sec = f64::from(tenths) / 10.0;
                }
                status.is_on = Some(true);
                status.desired_on = true;
                status.state = State::On;
                status.revision += 1;
            }
            Control::TurnOff => {
                status.is_on = Some(false);
                status.desired_on = false;
                status.state = State::Off;
                status.revision += 1;
            }
            Control::SetClickRate {
                clicks_per_sec_tenths,
            } => {
                status.clicks_per_sec_tenths = clicks_per_sec_tenths;
                status.clicks_per_sec = f64::from(clicks_per_sec_tenths) / 10.0;
                status.revision += 1;
            }
        }
        ControlResult {
            status: Some(status.clone()),
            error: None,
        }
    }
}

#[derive(Default, World)]
struct McpWorld {
    responses: Vec<Value>,
}

impl std::fmt::Debug for McpWorld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpWorld")
            .field("responses", &self.responses)
            .finish()
    }
}

async fn exchange(messages: Vec<Value>) -> Vec<Value> {
    let executor = Arc::new(InMemoryExecutor::default());
    let service = McpService::with_executor(executor, tool_output_schema());
    let (client_in, server_in) = tokio::io::duplex(64 * 1024);
    let (server_out, client_out) = tokio::io::duplex(64 * 1024);
    let server = tokio::spawn(async move { service.serve_io(server_in, server_out).await });

    let mut writer = client_in;
    let mut reader = BufReader::new(client_out);
    let mut responses = Vec::new();
    let mut line = String::new();
    for msg in &messages {
        let mut bytes = serde_json::to_vec(msg).expect("serialize");
        bytes.push(b'\n');
        writer.write_all(&bytes).await.expect("write");
        writer.flush().await.expect("flush");
        if msg.get("id").is_some() {
            line.clear();
            let read = reader.read_line(&mut line).await.expect("read");
            assert!(read > 0, "expected JSON-RPC response for {msg}");
            responses.push(serde_json::from_str(&line).expect("json response"));
        }
    }
    drop(writer);
    server.await.expect("server join").expect("server ok");
    responses
}

fn init_messages() -> Vec<Value> {
    vec![
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test-client", "version": "0.1.0"}
            }
        }),
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }),
    ]
}

#[given("an in-memory MCP service")]
fn given_service(world: &mut McpWorld) {
    world.responses.clear();
}

#[when("the client sends initialize")]
async fn send_init(world: &mut McpWorld) {
    world.responses = exchange(init_messages()).await;
}

#[then(expr = "initialize returns server {string} with tools capability")]
fn assert_init(world: &mut McpWorld, server_name: String) {
    let first = world.responses.first().expect("init response");
    assert_eq!(first["result"]["serverInfo"]["name"], server_name);
    assert!(first["result"]["capabilities"]["tools"].is_object());
}

#[when("the client sends initialize and tools/list")]
async fn send_list(world: &mut McpWorld) {
    let mut msgs = init_messages();
    msgs.push(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}));
    world.responses = exchange(msgs).await;
}

#[then(expr = "the listed tools are exactly {string}, {string}, {string}, and {string}")]
fn assert_tool_list(world: &mut McpWorld, a: String, b: String, c: String, d: String) {
    let resp = world.responses.last().expect("list response");
    let tools = resp["result"]["tools"].as_array().expect("tools array");
    let names: BTreeSet<_> = tools
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(names, BTreeSet::from([a, b, c, d]));
}

#[when(expr = "the client calls tool {string} with empty arguments")]
async fn call_empty(world: &mut McpWorld, tool: String) {
    let mut msgs = init_messages();
    msgs.push(json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": tool, "arguments": {}}
    }));
    world.responses = exchange(msgs).await;
}

#[then("the tool returns is_on false and click rate 10.0")]
fn assert_is_on_false(world: &mut McpWorld) {
    let resp = world.responses.last().expect("response");
    let structured = &resp["result"]["structuredContent"];
    assert_eq!(structured["status"]["is_on"], json!(false));
    assert_eq!(structured["status"]["clicks_per_sec_tenths"], json!(100));
}

#[when(expr = "the client calls tool {string} with clicks_per_sec {float}")]
async fn call_with_rate(world: &mut McpWorld, tool: String, rate: f64) {
    let mut msgs = init_messages();
    msgs.push(json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": tool, "arguments": {"clicks_per_sec": rate}}
    }));
    world.responses = exchange(msgs).await;
}

#[then(expr = "the tool returns is_on true and clicks_per_sec_tenths {int}")]
fn assert_turn_on_rate(world: &mut McpWorld, tenths: u32) {
    let resp = world.responses.last().expect("response");
    let structured = &resp["result"]["structuredContent"];
    assert_eq!(structured["status"]["is_on"], json!(true));
    assert_eq!(structured["status"]["clicks_per_sec_tenths"], json!(tenths));
}

#[when("the client calls turn_on and then turn_off")]
async fn call_on_off(world: &mut McpWorld) {
    let mut msgs = init_messages();
    msgs.push(json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "turn_on", "arguments": {}}
    }));
    msgs.push(json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "turn_off", "arguments": {}}
    }));
    world.responses = exchange(msgs).await;
}

#[then("the final tool result reports is_on false")]
fn assert_final_off(world: &mut McpWorld) {
    let resp = world.responses.last().expect("response");
    assert_eq!(
        resp["result"]["structuredContent"]["status"]["is_on"],
        json!(false)
    );
}

#[then(expr = "the tool returns clicks_per_sec_tenths {int}")]
fn assert_rate_tenths(world: &mut McpWorld, tenths: u32) {
    let resp = world.responses.last().expect("response");
    assert_eq!(
        resp["result"]["structuredContent"]["status"]["clicks_per_sec_tenths"],
        json!(tenths)
    );
}

#[then("JSON-RPC returns an invalid params error")]
fn assert_invalid_params(world: &mut McpWorld) {
    let resp = world.responses.last().expect("response");
    assert_eq!(resp["error"]["code"], json!(-32602));
}

#[when(expr = "the client calls unknown tool {string}")]
async fn call_unknown(world: &mut McpWorld, tool: String) {
    let mut msgs = init_messages();
    msgs.push(json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": tool, "arguments": {}}
    }));
    world.responses = exchange(msgs).await;
}

#[then("JSON-RPC returns a method not found error")]
fn assert_method_not_found(world: &mut McpWorld) {
    let resp = world.responses.last().expect("response");
    assert_eq!(resp["error"]["code"], json!(-32601));
}

#[tokio::main]
async fn main() {
    McpWorld::run("tests/features/mcp_protocol.feature").await;
}
// end mcp_protocol.rs
