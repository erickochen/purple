# purple. Privacy Policy

Last updated: 2026-12-18

purple is an open-source SSH manager published by Eric Kochen as an individual. This policy covers the binary, the MCP server (`purple mcp`) and the Claude Desktop Extension (`.mcpb`).

## Collection

None. No backend, no telemetry, no analytics, no third-party processors.

## Usage

purple processes data only on your machine to serve the function you invoked.

## Storage

Everything stays local under `~/.ssh/config` and `~/.purple/`. Provider API tokens live in the file `~/.purple/providers` as plaintext. The MCP audit log `~/.purple/mcp-audit.log` is created with mode `0o600` and records `ts`, `tool`, `args`, `outcome`, `reason`, `decision`, `client`, `severity`, `category`, `limit` and `tag` per call, plus `exit` and `ms` (the exit code and the duration) for a call that ran on a host. The output of a command is never logged. Once the log passes 5 MB, the next start of the MCP server moves it to `mcp-audit.log.1` and begins a new file. One older file is kept. Commands are logged with known secret shapes masked, on a best-effort basis. `log_commands = false` in `~/.purple/mcp-policy.toml` writes `<redacted>` instead.

Three more local files belong to the MCP server. `~/.purple/mcp-policy.toml` holds the limits you set. `~/.purple/mcp-clients.json` lists the AI clients purple connected. `~/.purple/mcp-approvals/` (mode `0o700`, files `0o600`) holds the calls that wait for your yes or no, each with its command.

purple changes the configuration of an AI client only when you ask for it, through `purple mcp install` or the connect list on the AI tab. For Claude Desktop and Cursor it writes their config file and keeps a backup beside it.

## Sharing

purple does not share data with anyone. When invoked through an MCP client (for example Claude Desktop), tool results purple returns are passed back to that client and then handled under its policy. purple itself sees only the structured tool calls, not your prompts.

## Network

Outbound connections only in these cases:

- TUI startup: background version check to `api.github.com` (or `github.com/erickochen/purple/releases/latest` when the API refuses), cached 1h in `~/.purple/last_version_check`. Turn it off with `update_check=false` in `~/.purple/preferences` or by setting `PURPLE_NO_UPDATE_CHECK=1`. The MCP server and `.mcpb` bundle skip this check.
- TUI health status: a TCP connection to the SSH port of each host without a ProxyJump or ProxyCommand, on startup and when you select or save a host. Turn it off with `auto_ping=false` in `~/.purple/preferences`.
- TUI startup and `purple sync`: cloud APIs you configured (18 providers including AWS, GCP, Azure, Hetzner, Proxmox, OCI, NetBox). The startup sync runs for each provider with auto-sync on. Turn it off with `auto_sync=false` for that provider in `~/.purple/providers`.
- `purple update`: `api.github.com` (or `github.com/erickochen/purple/releases/latest` when the API refuses) and `github.com/erickochen/purple/releases/download/`.
- `purple vault sign`: your HashiCorp Vault server.
- SSH connections you trigger from the TUI or via `inspect`, `run_command`, `list_containers` and `container_action`.

No phone home, no crash reports, no feature flags.

## Retention

You control retention. `~/.purple/purple.log` is auto-rotated at 5 MB. The version check cache is overwritten on refresh. A request in `~/.purple/mcp-approvals/` is removed once it is used or expires. All other files are never auto-deleted by purple.

## Contact

<https://github.com/erickochen/purple/issues> or <hello@getpurple.sh>.
