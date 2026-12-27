//! purple is an open-source terminal SSH manager and SSH config editor for
//! macOS and Linux. It syncs servers from 18 providers into `~/.ssh/config`
//! and manages SSH tunnels, Docker and Podman containers, snippets and keys
//! from one keyboard-driven TUI.
//!
//! This crate holds the modules behind the `purple` binary. Install it with
//! `cargo install purple-ssh` or `curl -fsSL getpurple.sh | sh`.
//!
//! - Website and live demo: <https://getpurple.sh>
//! - Source: <https://github.com/erickochen/purple>
//! - User guide: <https://github.com/erickochen/purple/wiki>

// Library crate root. Hosts every module so the binary entry (src/main.rs)
// becomes a thin shim and integration tests can reach the same surface.

// `too_many_lines` (threshold 400 via clippy.toml) gates production functions
// against bloat. Test builds are exempt: long test bodies and fixtures are
// normal and splitting them adds noise, not clarity.
#![cfg_attr(test, allow(clippy::too_many_lines))]

pub mod animation;
pub mod app;
pub mod askpass;
pub(crate) mod askpass_env;
pub mod asset_gen;
pub mod changelog;
pub mod cli;
pub mod cli_args;
pub mod clipboard;
pub mod connection;
pub mod containers;
pub mod demo;
pub mod demo_bundle;
pub mod demo_flag;
pub mod event;
pub mod file_browser;
pub mod fs_util;
pub mod fuzzy;
pub mod handler;
pub mod history;
pub mod import;
pub mod key_activity;
pub mod key_push;
pub mod logging;
pub mod mcp;
pub mod mcp_approvals;
pub mod mcp_bundle;
pub mod mcp_feed;
pub mod mcp_gate;
pub mod mcp_hint;
pub mod mcp_install;
pub mod mcp_mask;
pub mod mcp_output;
pub mod mcp_policy;
pub mod mcp_protocol;
pub mod mcp_rate;
pub mod mcp_reads;
pub mod mcp_suggest;
pub mod messages;
pub mod onboarding;
pub mod ping;
pub mod preferences;
pub mod providers;
pub mod quick_add;
pub mod runtime;
pub mod secret;
pub mod security_key;
pub mod snippet;
pub mod snippet_impact;
pub mod snippet_runs;
pub mod ssh_config;
pub mod ssh_context;
pub mod ssh_keys;
pub mod ssh_launcher;
#[cfg(target_os = "linux")]
pub(crate) mod tcp_diag;
pub mod tui;
pub mod tui_loop;
pub mod tunnel;
pub mod tunnel_live;
pub mod ui;
pub mod update;
pub mod vault_ssh;

// Re-export runtime helpers at crate root so existing `crate::set_sync_summary`
// call sites in library modules (handler, tui_loop, cli, app/hosts) keep
// resolving without path changes.
pub use runtime::helpers::*;

#[cfg(test)]
#[path = "visual_regression_tests.rs"]
mod visual_regression_tests;
