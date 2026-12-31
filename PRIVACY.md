# purple. Privacy Policy

Last updated: 2026-12-31

purple is an open-source SSH manager published by Eric Kochen as an individual. This policy covers the binary, the MCP server (`purple mcp`) and the Claude Desktop Extension (`.mcpb`).

## Collection

None. No backend, no telemetry, no analytics, no third-party processors.

## Usage

purple processes data only on your machine to serve the function you invoked.

## Storage

Everything stays on your machine. Your hosts are in your SSH config, `~/.ssh/config` unless you name another file, with up to five backups beside it. The files of purple are in `~/.purple/`. When you set a `PURPLE_*_DIR` or `XDG_*_HOME` variable, purple keeps a group of them in the folder it names, for XDG in the folder `purple` inside it. purple copies the files there. The old copies stay in `~/.purple/` until you delete them. Passwords that you let purple remember are in the keychain of your operating system. Provider API tokens live in the file `~/.purple/providers` as plaintext. The MCP audit log `~/.purple/mcp-audit.log` is created with mode `0o600` and records `ts`, `tool`, `args`, `outcome`, `reason`, `decision`, `client`, `severity`, `category`, `limit` and `tag` per call, plus `exit` and `ms` (the exit code and the duration) for a call that ran on a host. A call of `inspect_hosts` writes one record per host. The output of a command is never logged. Once the log passes 5 MB, the next start of the MCP server moves it to `mcp-audit.log.1` and begins a new file. One older file is kept. Commands are logged with known secret shapes masked, on a best-effort basis. `log_commands = false` in `~/.purple/mcp-policy.toml` writes `<redacted>` instead.

Three more local files belong to the MCP server. `~/.purple/mcp-policy.toml` holds the limits you set. `~/.purple/mcp-clients.json` lists the AI clients purple connected. `~/.purple/mcp-approvals/` (mode `0o700`, files `0o600`) holds the calls that wait for your yes or no, each with its command.

purple changes the configuration of an AI client only when you ask for it, through `purple mcp install` or the connect list on the AI tab. For Claude Desktop and Cursor it writes their config file and keeps a backup beside it.

## Sharing

purple does not share data with anyone. When invoked through an MCP client (for example Claude Desktop), tool results purple returns are passed back to that client and then handled under its policy. purple itself sees only the structured tool calls, not your prompts.

## Network

Outbound connections only in these cases:

- TUI startup: background version check to `api.github.com` (or `github.com/erickochen/purple/releases/latest` when the API refuses), cached 1h in `~/.purple/last_version_check`. Turn it off with `update_check=false` in `~/.purple/preferences` or by setting `PURPLE_NO_UPDATE_CHECK=1`. The MCP server and `.mcpb` bundle skip this check.
- TUI health status: a TCP connection to the SSH port of a host, without a login. On startup this covers each host without a ProxyJump or ProxyCommand. When you select or save a host behind a ProxyJump, the check goes to its jump host. Turn it off with `auto_ping=false` in `~/.purple/preferences`.
- Provider sync: cloud APIs you configured (18 providers including AWS, GCP, Azure, Hetzner, Proxmox, OCI, NetBox). A sync runs on TUI startup, when you sync or save a provider in the TUI and on `purple sync`. The startup sync runs for each provider with auto-sync on. Turn it off with `auto_sync=false` for that provider in `~/.purple/providers`.
- `purple update`: `api.github.com` (or `github.com/erickochen/purple/releases/latest` when the API refuses) and `github.com/erickochen/purple/releases/download/`.
- Vault SSH secrets engine: your HashiCorp Vault server, when you run `purple vault sign` or press `V` in the TUI. A connection, snippet run, file copy or container action contacts it too, when the host or a jump host on the way has a Vault SSH role and needs a new certificate.
- SSH connections you trigger from the TUI, from the command line or via `inspect`, `inspect_hosts`, `run_command`, `list_containers` and `container_action`.
- Container lists: purple logs in over SSH to list the containers of a host and to read the settings of each one. It does this by itself for a new host whose containers it does not know: a host you save in the form, bring back with undo, get from a sync or add to your SSH config while the TUI is open. On the Containers tab, a shortcut makes purple read the containers, their settings and their logs of the selected host again when they are older than 30 seconds. There is no setting that turns this off.
- Programs purple starts for you. Each can contact its own server. A host that needs its password starts the program of your password source, such as `op`, `bw`, `pass` or `vault` for the Vault KV secrets engine. A Teleport sync starts `tsh`. A Tailscale sync without a token starts `tailscale`. Opening the AI tab starts `claude` and `codex`.

No phone home, no crash reports, no feature flags.

## Retention

purple deletes these things by itself. Everything else stays until you delete it.

- `purple.log` and `mcp-audit.log`: over 5 MB, the file becomes the `.1` file at the next start of purple, for the audit log the next start of the MCP server. The `.1` file before it is gone.
- Backups of your SSH config: the five newest stay.
- `history.tsv`: connection times older than one year, and all but the newest 10,000 for each host.
- `key_activity.json`: times older than 90 days.
- Runs of a snippet: the newest 30 stay. All go when you delete the snippet.
- Things you opened with Jump: the newest 50 stay.
- The container list of a host: when the host is gone from your SSH config.
- A request in `mcp-approvals/`: when it is used, otherwise one hour after the request or 10 minutes after your answer.
- A signed certificate: when you delete its host with `d` in the TUI and the host has a `Host` line of its own.
- Small marker files of a password or PIN prompt, in the state folder: when purple reads them or cleans up after a connection.
- Files that an interrupted update left beside the purple binary: on the next `purple update`.
- The version check cache: overwritten on refresh.

## Contact

<https://github.com/erickochen/purple/issues> or <hello@getpurple.sh>.
