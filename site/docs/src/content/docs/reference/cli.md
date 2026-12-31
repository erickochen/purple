---
title: CLI reference
description: Every purple command, subcommand and option, generated from the binary so it always matches.
sidebar:
  label: CLI
  order: 2
editUrl: false
pageType: reference
---

This page is generated from the `purple` binary.

Run `purple` without a command to open the TUI. Every command accepts `--help` and `purple --version` prints the version.

## `purple`

Your SSH config is a mess. Purple fixes that.

```text
Purple is a terminal SSH client for managing your hosts.
Add, edit, delete and connect without opening a text editor.

Life's too short for nano ~/.ssh/config.
```

| Option | What it does |
| --- | --- |
| `[ALIAS]` | Connect to a host by alias, or filter the TUI |
| `--connect <CONNECT>`, `-c` | Connect directly to a host by alias (skip the TUI) |
| `--list`, `-l` | List all configured hosts |
| `--config <PATH>` | Path to SSH config file [default: PURPLE_SSH_CONFIG, then ssh_config in preferences, then \~/.ssh/config]. Works with every command |
| `--demo` | Launch with demo data (no real config needed) |
| `--completions <SHELL>` | Generate shell completions. One of: `bash`, `elvish`, `fish`, `powershell`, `zsh` |
| `--theme <THEME>` | Override theme for this session |
| `--verbose` | Enable verbose logging (debug level) |

`--verbose` in full:

```text
Enable verbose logging (debug level).

Logs are written to purple.log in the state directory,
~/.purple by default (rotates at 5MB). `purple logs` prints
the path; tail with `purple logs --tail`.

Set PURPLE_LOG=trace|debug|info|warn|error to override the
level without --verbose. PURPLE_LOG takes precedence.
```

## `purple add`

Quick-add a host: purple add user@host:port `--alias` myserver

| Option | What it does |
| --- | --- |
| `<TARGET>` | Target in user@hostname:port format |
| `--alias <ALIAS>`, `-a` | Alias for the host (default: derived from hostname) |
| `--key <KEY>`, `-k` | Path to identity file (SSH key) |

## `purple import`

Import hosts from a file or known_hosts

| Option | What it does |
| --- | --- |
| `[FILE]` | File with one host per line (user@host:port format) |
| `--known-hosts` | Import from \~/.ssh/known_hosts instead |
| `--group <GROUP>`, `-g` | Group label for imported hosts |

## `purple sync`

Sync hosts from cloud providers (DigitalOcean, Vultr, Linode, Hetzner, UpCloud, Proxmox VE, AWS EC2, Scaleway, GCP, Azure, Tailscale, Oracle Cloud, OVHcloud, Leaseweb, i3D.net, TransIP, Teleport, NetBox)

| Option | What it does |
| --- | --- |
| `[PROVIDER]` | Sync a specific provider (default: all configured) |
| `--dry-run` | Preview changes without modifying config |
| `--remove` | Remove hosts that are gone from the provider |

## `purple provider`

Manage cloud provider configurations

## `purple provider add`

Add or update a provider configuration

| Option | What it does |
| --- | --- |
| `<PROVIDER>` | Provider name (digitalocean, vultr, linode, hetzner, upcloud, proxmox, aws, scaleway, gcp, azure, tailscale, oracle, ovh, leaseweb, i3d, transip, teleport, netbox) |
| `--token <TOKEN>` | API token (or set PURPLE_TOKEN env var, or use `--token-stdin`) |
| `--token-stdin` | Read token from stdin (e.g. from a password manager) |
| `--prefix <PREFIX>` | Alias prefix (default: provider short label) |
| `--user <USER>` | Default SSH user (default: root) |
| `--key <KEY>` | Default identity file |
| `--url <URL>` | Base URL for self-hosted providers (required for Proxmox and NetBox) |
| `--profile <PROFILE>` | AWS credential profile from \~/.aws/config or \~/.aws/credentials. A profile with role_arn and source_profile is assumed via STS, so one key pair reaches several accounts. For Oracle: the profile to read from the OCI config file (default: DEFAULT) |
| `--ssm <MODE>` | Reach AWS instances through Systems Manager Session Manager: `off` (default), `auto` to route only the nodes Session Manager reports online or `always` to route every instance without asking |
| `--regions <REGIONS>` | Comma-separated regions, zones or subscription IDs (e.g. us-east-1,eu-west-1 for AWS, fr-par-1,nl-ams-1 for Scaleway, us-central1-a for GCP zones or subscription UUIDs for Azure) |
| `--project <PROJECT>` | Project ID (GCP and OVHcloud) |
| `--compartment <COMPARTMENT>` | OCI compartment OCID (Oracle) |
| `--filter <FILTER>` | NetBox filter query string (e.g. `"status=active&tag=ssh"`) |
| `--interface <INTERFACE>` | NetBox interface whose address hosts get (empty for the primary IP) |
| `--ssh-port <SSH_PORT>` | NetBox SSH port for synced hosts, 1-65535 (empty to clear) |
| `--no-verify-tls` | Skip TLS certificate verification (for self-signed certs) |
| `--verify-tls` | Explicitly enable TLS certificate verification (overrides stored setting) |
| `--auto-sync` | Enable automatic sync on startup |
| `--no-auto-sync` | Disable automatic sync on startup |
| `--label <LABEL>` | Optional label when adding a second config for the same provider (e.g. `--label` work, `--label` personal). Required once a provider already has a labeled config |

## `purple provider list`

List configured providers

## `purple provider remove`

Remove a provider configuration. Pass `provider` for ALL configs of that provider, or `provider:label` for one specific config

| Option | What it does |
| --- | --- |
| `<PROVIDER>` | Provider name (`digitalocean`) or `provider:label` (`digitalocean:work`) |

## `purple tunnel`

Manage SSH tunnels

## `purple tunnel list`

List configured tunnels

| Option | What it does |
| --- | --- |
| `[ALIAS]` | Show tunnels for a specific host |

## `purple tunnel add`

Add a tunnel to a host

| Option | What it does |
| --- | --- |
| `<ALIAS>` | Host alias |
| `<FORWARD>` | Forward spec: L:port:host:port (local), R:port:host:port (remote) or D:port (SOCKS) |

## `purple tunnel remove`

Remove a tunnel from a host

| Option | What it does |
| --- | --- |
| `<ALIAS>` | Host alias |
| `<FORWARD>` | Forward spec: L:port:host:port (local), R:port:host:port (remote) or D:port (SOCKS) |

## `purple tunnel start`

Start a tunnel (foreground, Ctrl+C to stop)

| Option | What it does |
| --- | --- |
| `<ALIAS>` | Host alias |

## `purple password`

Manage passwords in the OS keychain for SSH hosts

## `purple password set`

Store a password in the OS keychain for a host

| Option | What it does |
| --- | --- |
| `<ALIAS>` | Host alias |

## `purple password remove`

Remove a password from the OS keychain

| Option | What it does |
| --- | --- |
| `<ALIAS>` | Host alias |

## `purple snippet`

Manage command snippets for quick execution on hosts

## `purple snippet list`

List all saved snippets

## `purple snippet add`

Add a new snippet

| Option | What it does |
| --- | --- |
| `<NAME>` | Snippet name |
| `<COMMAND>` | Command to run on the remote host |
| `--description <DESCRIPTION>` | Short description |
| `--interactive` | Run in an interactive shell so \~/.bashrc or \~/.zshrc is loaded (e.g. for nvm) |

## `purple snippet remove`

Remove a snippet

| Option | What it does |
| --- | --- |
| `<NAME>` | Snippet name |

## `purple snippet run`

Run a snippet on one or more hosts

| Option | What it does |
| --- | --- |
| `<NAME>` | Snippet name |
| `[ALIAS]` | Host alias (run on a single host) |
| `--tag <TAG>` | Run on all hosts matching this tag |
| `--all` | Run on all hosts |
| `--parallel` | Run on hosts concurrently |
| `--param <NAME=VALUE>` | Value for a {{name}} parameter in the command (repeat for more) |

## `purple update`

Update purple to the latest version

## `purple mcp`

Start MCP server (Model Context Protocol) for AI agent integration

| Option | What it does |
| --- | --- |
| `--read-only` | Make every host Read only for this server, whatever the limits say. Denies run_command and container_action and removes them from tools/list. inspect and inspect_hosts stay |
| `--no-audit` | Disable the MCP audit log. By default every tool call is appended to mcp-audit.log in the state directory (\~/.purple by default) as JSON Lines |
| `--audit-log <PATH>` | Custom path for the MCP audit log (default: mcp-audit.log in the state directory, \~/.purple by default). Ignored when `--no-audit` is set |
| `--approval-wait <SECONDS>` | Seconds a call waits for your yes or no when the client cannot ask you itself. 0 returns at once and keeps the request open. Default: `45` |

## `purple mcp approve`

Answer the calls that wait for your yes or no

## `purple mcp install`

Connect purple to an AI client. Lists the clients when none is named

| Option | What it does |
| --- | --- |
| `[CLIENTS]...` | Clients to connect: claude, claude-desktop, codex, cursor or vscode |
| `--all` | Connect every client found on this machine |

## `purple mcp uninstall`

Remove purple from an AI client

| Option | What it does |
| --- | --- |
| `[CLIENTS]...` | Clients to remove purple from |
| `--all` | Remove purple from every client it connected |

## `purple mcp status`

Show which AI clients are found and connected

## `purple theme`

Manage color themes

## `purple theme list`

List available themes

## `purple theme set`

Set the active theme

| Option | What it does |
| --- | --- |
| `<NAME>` | Theme name |

## `purple vault`

HashiCorp Vault SSH secrets engine operations (signed SSH certificates)

## `purple vault sign`

Sign an SSH certificate for a host (or `--all`) via the Vault SSH secrets engine

```text
Sign one or more SSH certificates via the HashiCorp Vault SSH secrets engine.

Prerequisites:
- The `vault` CLI is installed and authenticated (run `vault login` or set VAULT_TOKEN)
- VAULT_ADDR points at your Vault server
- A role is configured on the host (Vault SSH role field in the host form) or
  on its provider (provider-level vault_role default)
- The SSH secrets engine is enabled on Vault and your token has `update` capability
  on the role path

Signed certificates are stored as certs/<alias>-cert.pub in the data
directory (~/.purple by default) and `CertificateFile` is wired into the
SSH config automatically.

Distinct from the Vault KV secrets engine used as a password source (`vault:`
askpass prefix); see `purple password` for that.
```

| Option | What it does |
| --- | --- |
| `[ALIAS]` | Host alias to sign (omit for `--all`) |
| `--all` | Sign all hosts with a Vault SSH role configured |
| `--vault-addr <URL>` | Override VAULT_ADDR for this invocation only. Highest precedence: flag > per-host comment > provider default > shell env |

## `purple logs`

View or manage log file

| Option | What it does |
| --- | --- |
| `--tail` | Follow log output in real time |
| `--clear` | Delete the log file |

## `purple whats-new`

Print release notes since a prior version

| Option | What it does |
| --- | --- |
| `--since <SINCE>` | Only include entries newer than this version (e.g. 2.40.0) |
