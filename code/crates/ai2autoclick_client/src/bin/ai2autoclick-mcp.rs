// ai2autoclick-mcp.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Local stdio MCP entry point for AI2AutoClick; discovery never launches or enables clicking.

use ai2autoclick_client::mcp::{McpService, owner_connection::OwnerAdapter};
use std::{process::ExitCode, time::Duration};

fn main() -> ExitCode {
    if std::env::args().skip(1).eq(["--build-info"]) {
        println!(
            "{}",
            serde_json::json!({
                "version": ai2autoclick_client::build_info::VERSION,
                "stamp": ai2autoclick_client::build_info::STAMP,
            })
        );
        return ExitCode::SUCCESS;
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => {
            eprintln!("AI2AutoClick MCP runtime could not start.");
            return ExitCode::FAILURE;
        }
    };
    let outcome = runtime.block_on(async {
        let service = McpService::new(
            OwnerAdapter::bundled(),
            ai2autoclick_backend::mcp::tool_output_schema(),
        );
        match service
            .serve_io(tokio::io::stdin(), tokio::io::stdout())
            .await
        {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("AI2AutoClick MCP transport failed ({:?}).", error.kind());
                ExitCode::FAILURE
            }
        }
    });
    runtime.shutdown_timeout(Duration::from_secs(1));
    outcome
}
// end ai2autoclick-mcp.rs
