//! Trigon without a window: the `trigon-cli` command line and the `trigon-mcp` agent server.
//!
//! The apps are native (apple/TrigonNative: SwiftUI and Metal on crates/trigon-core). This crate
//! opens, builds and renders Trigon documents from the command line and serves the design tools
//! to agents over MCP, on Trigon's engine (amiriteorg/trigon-engine).

pub mod analysis;
pub mod animate;
pub mod batch;
pub mod cli;
pub mod document;
pub mod mcp;
pub mod run;
