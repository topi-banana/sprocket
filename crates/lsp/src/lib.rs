//! Minimal `no_std` Language Server Protocol implementation.
//!
//! The crate implements JSON-RPC framing, document synchronization, publish
//! diagnostics (syntax, lint, and type errors), document formatting, hover,
//! and keyword completion. Transport I/O is intentionally left to the CLI so
//! this crate remains `no_std`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod completions;
mod config;
mod features;
mod framing;
mod handlers;
mod json;
mod server;
mod text;

pub use config::LspConfig;
pub use framing::{FrameDecoder, encode_message};
pub use server::Server;
