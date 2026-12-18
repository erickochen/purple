# purple. Privacy Policy

Last updated: 2026-12-18

purple is an open-source SSH manager published by Eric Kochen as an individual. This policy covers the binary, the MCP server (`purple mcp`) and the Claude Desktop Extension (`.mcpb`).

## Collection

None. No backend, no telemetry, no analytics, no third-party processors.

## Usage

purple processes data only on your machine to serve the function you invoked.

## Storage

Everything stays local under `~/.ssh/config` and `~/.purple/`. Provider API tokens live in the file `~/.purple/providers` as plaintext. The MCP audit log `~/.purple/mcp-audit.log` is created with mode `0o600` and records `ts`, `tool`, `args`, `outcome`, `reason` per call. The `args` of `run_command` are replaced with `<redacted>`.

## Sharing

purple does not share data with anyone. When invoked through an MCP client (for example Claude Desktop), tool results purple returns are passed back to that client and then handled under its policy. purple itself sees only the structured tool calls, not your prompts.

## Network

Outbound connections only in these cases:

- TUI startup: background version check to `api.github.com` (or `github.com/erickochen/purple/releases/latest` when the API refuses), cached 1h in `~/.purple/last_version_check`. Turn it off with `update_check=false` in `~/.purple/preferences` or by setting `PURPLE_NO_UPDATE_CHECK=1`. The MCP server and `.mcpb` bundle skip this check.
- TUI health status: a TCP connection to the SSH port of each host without a ProxyJump or ProxyCommand, on startup and when you select or save a host. Turn it off with `auto_ping=false` in `~/.purple/preferences`.
- TUI startup and `purple sync`: cloud APIs you configured (18 providers including AWS, GCP, Azure, Hetzner, Proxmox, OCI, NetBox). The startup sync runs for each provider with auto-sync on. Turn it off with `auto_sync=false` for that provider in `~/.purple/providers`.
- `purple update`: `api.github.com` (or `github.com/erickochen/purple/releases/latest` when the API refuses) and `github.com/erickochen/purple/releases/download/`.
- `purple vault sign`: your HashiCorp Vault server.
- SSH connections you trigger from the TUI or via `run_command` and `list_containers`.

No phone home, no crash reports, no feature flags.

## Retention

You control retention. `~/.purple/purple.log` is auto-rotated at 5 MB. The version check cache is overwritten on refresh. All other files are never auto-deleted by purple.

## Contact

<https://github.com/erickochen/purple/issues> or <hello@getpurple.sh>.
