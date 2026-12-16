//! Unified Multi-Runtime Plugin Host for Tomoyo.
//!
//! Supports 3 clean tiers under one unified protocol:
//! - Tier 2A (`stdio_jsonrpc`): Lazy child process isolated via Windows Job Object + idle reaper.
//! - Tier 2B (`wasm`): Capability-sandboxed, fuel-metered, memory-capped `wasmi` sandbox (0 JIT bloat).
//! - Tier 3  (`webview`): Zero-idle-RAM trigger returning `ActionKind::OpenWebView` for ephemeral host.

pub mod discovery;
pub mod host;
mod host_bridge;
pub mod job;
pub mod permissions;
pub mod process;
mod process_resolve;
mod runtime;
mod search_meta;
pub mod v2_support;
mod v3_actions;
pub mod v3_support;
mod v3_text;
pub mod wasm;
mod wasm_kv;

pub use discovery::default_plugin_dirs;
pub use host::{PluginHost, PluginRuntimeInfo};
pub use host_bridge::discover_from;
pub use job::JobGuard;
pub use v2_support::ActivePluginHotkey;
pub use v3_support::ActivePluginTrayAction;
pub use v3_text::StdioOneShotSpec;
