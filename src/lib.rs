//! Lexiploy CLI library: the parts of the command line tool that do not touch the network.

pub mod api;
pub mod arrange;
pub mod commands;
pub mod config;
pub mod formats;
pub mod mcp;
pub mod sources;

pub mod json {
    use serde_json::Value;

    /// Two-space indented JSON, the same text as JavaScript's `JSON.stringify(value, null, 2)`.
    pub fn pretty(value: &Value) -> String {
        serde_json::to_string_pretty(value).expect("JSON values always serialize")
    }
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
