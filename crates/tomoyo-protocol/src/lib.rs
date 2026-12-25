//! Open Plugin Protocol (v3, backward-compatible with v1/v2) for **Tomoyo Launcher**.
//!
//! Zero OS dependencies — shared between the Tomoyo Launcher core host
//! (`github.com/q871958549/Tomoyo`), built-in providers, and third-party plugins
//! authored in Rust or any JSON-RPC 2.0 / WebAssembly capable language.
//!
//! *Disambiguation: Tomoyo Launcher is an open-source Rust desktop launcher for Linux
//! and Windows, unrelated to the TOMOYO Linux kernel LSM module.*

#![warn(missing_docs)]

/// Action specifications, system commands, and internal host commands.
pub mod actions;
mod builders;
/// Built-in and custom result-type search filters and `@tag` parsing.
pub mod filter;
/// Plugin manifest (`tomoyo-plugin.toml`) schema, validation, and runtime descriptors.
pub mod manifest;
/// Decentralized open plugin registry index and multi-platform package resolution.
pub mod registry;
/// JSON-RPC 2.0 wire envelopes, method constants, and request/response payloads.
pub mod rpc;
/// Core query, result item, icon, attachment, and declarative preview types.
pub mod types;
/// Protocol v2 extensions: declarative hotkeys, events, and typed settings schema.
pub mod v2;
/// Protocol v3 extensions: Hybrid WebView RPC, tray/file/text actions, and quick entries.
pub mod v3;

pub use actions::*;
pub use filter::*;
pub use manifest::*;
pub use registry::*;
pub use rpc::*;
pub use types::*;
pub use v2::*;
pub use v3::*;

/// Current wire protocol version (v3 adds Hybrid WebView↔Plugin RPC, rich settings, tray/file actions & SelectionRead; v1/v2 compatible).
pub const PROTOCOL_VERSION: u32 = 3;
