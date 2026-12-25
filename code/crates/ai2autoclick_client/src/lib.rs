// lib.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Single-owner Actions runtime; native macOS APIs remain an injected boundary.

pub use ai2autoclick_backend::contract;
pub mod action_log;
pub mod build_info;
#[cfg(feature = "ffi")]
pub mod ffi;
#[cfg(unix)]
pub mod ipc;
#[cfg(feature = "mcp")]
pub mod mcp;
pub mod projection;
pub mod runtime;
pub mod scheduler;

#[cfg(feature = "ffi")]
uniffi::setup_scaffolding!("autoclick");
// end lib.rs
