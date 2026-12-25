// lib.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Shared wire contracts for AI2AutoClick; no network service or OS handles live here.

#[cfg(feature = "contract")]
pub mod contract;
#[cfg(feature = "mcp-schema")]
#[path = "contract/mcp.rs"]
pub mod mcp;
// end lib.rs
