---
title: "See what purple does"
description: "Learn what purple does, how it uses your SSH config and when another tool fits better."
pageType: plain
sidebar:
  label: What is purple
  order: 1
---

purple is a free, open-source program to manage your SSH hosts from the terminal.
SSH is the standard way to log in to another computer over a network.
A host is an entry in your SSH config, the file `~/.ssh/config`.

purple runs on macOS and Linux. On Windows, purple runs inside WSL, the Linux system for Windows.

## What you can do in each tab

purple shows six tabs at the top of the terminal. Press <kbd>Tab</kbd> to go to the next tab.
Press <kbd>1</kbd> to <kbd>6</kbd> to go straight to the tab at that place.

You choose the order of the tabs. Press <kbd>&lt;</kbd> or <kbd>&gt;</kbd> to move the tab you are on to the left or right. purple saves the order.

| Tab | What you do there |
| --- | --- |
| Hosts | Search your hosts and connect to them. Add, edit and delete hosts. |
| Tunnels | Add, start and stop SSH tunnels. A tunnel carries network traffic through an SSH connection. |
| Containers | See the Docker and Podman containers on your hosts. Open a shell, read logs, restart or stop a container. |
| Snippets | Save a command and run it on one or more hosts. |
| Keys | See your SSH keys and copy a public key to your hosts. An SSH key lets you log in without the password of the host. |
| AI | Connect an AI client, an app that lets an AI use other programs. Set what it may do on your hosts. |

## What else purple can do

- **Sync servers from a provider.** A provider is a service that knows your servers, such as AWS or Proxmox VE. purple adds those servers to your SSH config as hosts. It supports [18 providers](/docs/providers/).
- **Copy files.** The file explorer shows your own files next to the files on a host. Press <kbd>F</kbd> on the Hosts tab to open it. Select a file, press <kbd>Enter</kbd> to copy it to the other side and confirm with <kbd>y</kbd>.
- **Fill in passwords.** purple can read an SSH password from a password source, such as your system keychain or 1Password.
- **Sign certificates.** An SSH certificate is a signed SSH key that expires. purple can request one from the HashiCorp Vault SSH secrets engine.

## How purple uses your SSH config

purple reads and edits the same SSH config that the `ssh` command uses. There is no separate list of hosts to keep up to date. A host you add in purple also works with `ssh web-1` in your terminal.

- purple keeps your comments and your indentation when it saves.
- purple stores its own details, such as tags, as comments that start with `# purple:`. The `ssh` command ignores comments.
- purple connects with the `ssh` program on your computer.
- You do not install purple on your hosts.

## When another tool fits better

purple is an alternative to Termius, lazyssh and sshs. The [comparison](/docs/start/compare/) shows what each of them does.

- **You want a desktop app or a native Windows app.** purple runs in a terminal on macOS and Linux.
- **You want to give a team access with roles.** purple works with the SSH config of one user. It has no accounts and no roles.
- **You want to create or change servers at a provider.** purple only reads the list of servers from a provider.
- **You want to create containers or manage a registry.** A registry is a store for container images. The Containers tab only works with containers that already exist.

## Project links

- [Website with a demo you can try](https://getpurple.sh)
- [Source code on GitHub](https://github.com/erickochen/purple)
- [Release notes](https://github.com/erickochen/purple/releases)
