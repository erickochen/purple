<h1><img src="site/purple-logo.svg" alt="purple: terminal SSH manager and SSH config editor" width="192" height="60"></h1>

**Your ssh config, synced with your cloud.**

purple is a free, open-source terminal SSH manager and SSH config editor for macOS and Linux. It keeps `~/.ssh/config` in sync with 18 cloud providers, monitors live SSH tunnels, manages Docker and Podman containers over SSH and has an MCP server for AI agents. Keyboard-driven TUI, single Rust binary, MIT licensed, no account.

[![purple host list with the detail panel: connection info, jump route, activity, tags, tunnels and containers](assets/png/hosts.png)](https://getpurple.sh)

Try it in your browser at [getpurple.sh](https://getpurple.sh).

## Install

```
curl -fsSL getpurple.sh | sh
```

<details>
<summary>specific version, brew, cargo, nix, AUR or from source</summary>

Pin a specific version with `PURPLE_VERSION`:
```
curl -fsSL getpurple.sh | PURPLE_VERSION=1.2.3 sh
```
```
brew install erickochen/purple/purple
```
```
cargo install purple-ssh
```
```
nix profile install github:erickochen/purple
```
```
paru -S purple-bin
```
```
yay -S purple-bin
```
```
git clone https://github.com/erickochen/purple.git
cd purple && cargo build --release
```
</details>

Run `purple`. Press `?` on any screen for help. On Windows it runs inside WSL.

<a href="https://crates.io/crates/purple-ssh"><img src="https://img.shields.io/crates/v/purple-ssh?color=555555&labelColor=333333" alt="crates.io version"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-555555?labelColor=333333" alt="MIT license"></a>

**Syncs with 18 providers.** AWS, Azure, DigitalOcean, Google Cloud, Hetzner, i3D.net, Leaseweb, Linode, NetBox, Oracle Cloud, OVHcloud, Proxmox VE, Scaleway, Tailscale, Teleport, TransIP, UpCloud and Vultr.

**Works with your AI client.** Claude Code, Claude Desktop, Codex CLI, Cursor and VS Code connect through an MCP server and can run commands on your hosts. You set what they may do per tag, and purple asks you before a change.

## Six pages, one terminal

| Page | What you get |
|---|---|
| Hosts | Every host in your ssh config, with how you reach it. Search by name, address or tag and connect with Enter. Works as an SSH bookmark manager. |
| Tunnels | Every SSH tunnel you have open, with the app behind each connection. |
| Containers | Docker and Podman containers on all your hosts. No agent on the remote. |
| Snippets | Save a command once and run it on many hosts. |
| Keys | Every key in ~/.ssh, with its strength and the hosts it unlocks. |
| AI | Connect an AI client, set a limit per tag and see every command it ran. |

## Also in purple

| Feature | What it does |
|---|---|
| Config | purple edits `~/.ssh/config` in place and keeps your comments and formatting. |
| Files | Copy files between your machine and a host, side by side. |
| Passwords | Read from your keychain, 1Password, Bitwarden, pass, Proton Pass or the HashiCorp Vault KV secrets engine. |
| Certificates | The HashiCorp Vault SSH secrets engine signs short-lived certificates. |

## purple vs Termius, lazyssh, sshs and Lazydocker

purple is a free, open-source alternative to Termius, lazyssh and sshs. It runs in the terminal and needs no account.

| | purple | Termius | lazyssh | sshs | Lazydocker |
|---|---|---|---|---|---|
| Open source | MIT | No | Yes | Yes | Yes |
| Edits `~/.ssh/config` | Yes | No | Yes | No | No |
| Cloud sync | 18 providers | Limited | No | No | No |
| Containers over SSH | Yes | No | No | No | One host at a time |
| Live tunnel monitor | Yes | No | No | No | No |
| Account required | No | Optional | No | No | No |

Checked in December 2026. The [full comparison](https://getpurple.sh/docs/start/compare/) has more rows and tells you when another tool fits better.

## Why I built this

My SSH config was fine. Proper aliases, ProxyJump chains, organized by provider. Not the problem.

The problem was everything around it. Need to check a container? `ssh host docker ps`. Copy a file? `scp` with the right flags. Run the same command on ten hosts? Write a loop or boot up Ansible for a one-liner. Spin up a VM on Hetzner? Open the console, grab the IP, edit config, save. Someone asks which box runs what? Good luck.

I wanted one place for all of that. So I built it.

## Links

[Docs](https://getpurple.sh/docs/) · [Providers](https://getpurple.sh/docs/providers/) · [MCP Server](https://getpurple.sh/docs/ai/connect-a-client/) · [FAQ](https://getpurple.sh/docs/start/faq/) · [Troubleshooting](https://getpurple.sh/docs/troubleshooting/) · [Security](SECURITY.md) · [Privacy](PRIVACY.md) · [llms.txt](https://getpurple.sh/llms.txt) · [llms-full.txt](https://getpurple.sh/llms-full.txt)

## Sponsors

purple is free and open source. These people chip in to keep it that way. Thank you!

<a href="https://github.com/alex2chivas"><img src="https://github.com/alex2chivas.png?size=120" width="60" height="60" alt="Alexis Flores"></a>

[Alexis Flores](https://github.com/alex2chivas)

Want to join them? [Sponsor purple on GitHub](https://github.com/sponsors/erickochen).

## Credits

Screenshots and the demo are generated from the live TUI and set in [Berkeley Mono](https://usgraphics.com/products/berkeley-mono) by [U.S. Graphics Company](https://usgraphics.com/). They regenerate whenever the UI changes on master.

## Feedback

Bug or feature request? [Open an issue](https://github.com/erickochen/purple/issues).
