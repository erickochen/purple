//! **purple** is a free, open-source terminal SSH manager and SSH config editor
//! for macOS and Linux. It syncs servers from 18 providers into
//! `~/.ssh/config` and manages SSH tunnels, Docker and Podman containers,
//! snippets and keys from one keyboard-driven TUI. An MCP server lets AI
//! clients work on the same hosts, within limits you set.
//!
//! [![The Hosts tab of purple](https://raw.githubusercontent.com/erickochen/purple/master/assets/png/hosts.png)](https://getpurple.sh)
//!
//! - Website and live demo: <https://getpurple.sh>
//! - User guide: <https://getpurple.sh/docs/>
//! - Source: <https://github.com/erickochen/purple>
//!
//! # Install
//!
//! ```sh
//! cargo install purple-ssh
//! ```
//!
//! The crate is called `purple-ssh`, the program is called `purple`. The
//! [install page](https://getpurple.sh/docs/start/install/) also covers the
//! install script, Homebrew, Nix and the AUR. Start with `purple --demo` to look
//! around without touching your own SSH config.
//!
//! # What purple does
//!
//! | Part | What you get | Guide | Module |
//! | --- | --- | --- | --- |
//! | Hosts | Search, tag, edit and connect to the hosts in your SSH config | [Hosts](https://getpurple.sh/docs/hosts/host-list/) | [`ssh_config`] |
//! | Providers | Servers from AWS, Azure, Hetzner, Proxmox VE and 14 others as hosts | [Providers](https://getpurple.sh/docs/providers/) | [`providers`] |
//! | Tunnels | Local, remote and dynamic forwards with live traffic | [Tunnels](https://getpurple.sh/docs/tunnels/) | [`tunnel`], [`tunnel_live`] |
//! | Containers | Docker and Podman over SSH, with nothing to install on the host | [Containers](https://getpurple.sh/docs/containers/) | [`containers`] |
//! | Snippets | One command on one or more hosts | [Snippets](https://getpurple.sh/docs/snippets/) | [`snippet`] |
//! | Files | Local and remote folders side by side, copied with `scp` | [File explorer](https://getpurple.sh/docs/hosts/file-explorer/) | [`file_browser`] |
//! | Keys | The keys in `~/.ssh` and a push to `authorized_keys` | [Keys](https://getpurple.sh/docs/keys/) | [`ssh_keys`], [`key_push`] |
//! | Sign-in | Passwords from a password source and short-lived SSH certificates | [Passwords](https://getpurple.sh/docs/sign-in/passwords/) | [`askpass`], [`vault_ssh`] |
//! | AI | An MCP server with a limit per tag, approvals and an audit log | [Connect a client](https://getpurple.sh/docs/ai/connect-a-client/) | [`mcp`], [`mcp_policy`] |
//!
//! purple is an alternative to Termius, lazyssh and sshs. The
//! [comparison](https://getpurple.sh/docs/start/compare/) shows what each of them
//! does.
//!
//! # About this crate
//!
//! These pages describe the modules behind the `purple` program. They help you
//! read the source or work on it. The modules are not a stable library: any
//! release can change them.
#![doc(
    html_logo_url = "https://raw.githubusercontent.com/erickochen/purple/master/site/purple-logo@2x.png",
    html_favicon_url = "https://getpurple.sh/docs/favicon.svg"
)]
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
pub mod mcp_args;
pub mod mcp_bundle;
pub mod mcp_exit;
pub mod mcp_feed;
pub mod mcp_fleet;
pub mod mcp_gate;
pub mod mcp_hint;
pub mod mcp_install;
pub mod mcp_mask;
pub mod mcp_message;
pub mod mcp_output;
pub mod mcp_policy;
pub mod mcp_protocol;
pub mod mcp_rate;
pub mod mcp_reads;
pub mod mcp_requests;
pub mod mcp_run;
#[cfg(unix)]
pub mod mcp_signal;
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
