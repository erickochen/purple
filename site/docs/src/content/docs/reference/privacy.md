---
title: "Privacy"
description: "Look up every connection that purple makes by itself, how to turn it off and what it stores."
pageType: reference
sidebar:
  label: Privacy
  order: 6
---

purple collects nothing. It has no server of its own, no usage statistics and no crash reports. You do not need an account.

This page explains the [privacy policy](https://github.com/erickochen/purple/blob/master/PRIVACY.md), which is in the source code on GitHub.

## Connections purple makes by itself

This table lists every connection that the app makes without a command from you:

| When | Connection | How to turn it off |
| --- | --- | --- |
| You start the app | Asks GitHub for the latest release. After an answer, purple does not ask again for one hour. After a failed check, it asks again at the next start. It uses `api.github.com`. If that gives an error, it uses `github.com` | `update_check=false` in `~/.purple/preferences`. The variable `PURPLE_NO_UPDATE_CHECK=1` does the same |
| You start the app | Checks if your hosts answer on their SSH port. It does not log in. It skips hosts behind a jump host or a `ProxyCommand` | `auto_ping=false` in `~/.purple/preferences` |
| You select or save a host | Checks that host if it has no result or if the result is two minutes old. For a host behind a jump host, it checks the jump host | `auto_ping=false` in `~/.purple/preferences` |
| You start the app | Syncs each provider with **Auto Sync** on | Set **Auto Sync** to `no` in the form of the provider |
| A host is new. You save a host whose containers purple does not know | Logs in to the host over SSH. It lists the containers and reads the settings of each one | You cannot turn this off |
| You press a shortcut on the Containers tab | Logs in to the host of the selected row over SSH. It reads the containers, their settings and their logs again if they are older than 30 seconds | You cannot turn this off |

A host is new when you save it in the form, undo its deletion or get it from a sync. A host that you add to your SSH config outside the app also counts, while the app is open. Hosts that you import with <kbd>I</kbd> do not count.

To log in to a host, purple may need a certificate or a password. purple then asks your HashiCorp Vault server for the certificate. For a password, it runs the program of your password manager.

The demo, `purple --demo`, makes none of these connections. purple also makes none of them when an AI client starts it.

## Connections after something you do

This table lists what purple connects to when you use a feature:

| What you do | Connection |
| --- | --- |
| Connect to a host, start a tunnel or run a snippet | The host, over SSH |
| Copy files, use a container or put an SSH key on a server | The host, over SSH |
| Sync a provider or save its form | The provider. For Teleport, purple runs the program `tsh`. For Tailscale without a token, it runs `tailscale` |
| Connect, run a snippet, copy files or use containers on a host with a role for Vault | Your HashiCorp Vault server, if the host needs a new certificate from the Vault SSH secrets engine. The same goes for a jump host with a role |
| Press <kbd>V</kbd> or run `purple vault sign` | Your HashiCorp Vault server, to sign certificates |
| Use a host whose password is in a password manager or in the Vault KV secrets engine | purple runs the program that has the password. That program can contact its own server |
| Open the AI tab | purple runs `claude` and `codex`, if you have them, to ask if they are connected to purple |
| Run `purple update` | `api.github.com` and `github.com`, to download the new version |
| Let an AI client use purple | The hosts that the AI client asks for, over SSH |

## What stays on your computer

This table lists where purple keeps data that can be sensitive. With a [variable that moves the files](/docs/reference/files-and-paths/#variables-that-move-the-files), purple copies them to the new folder. The old copies stay in `~/.purple` until you delete them. [Files and paths](/docs/reference/files-and-paths/) lists every file and [who can read it](/docs/reference/files-and-paths/#who-can-read-the-files).

| Data | Where it is |
| --- | --- |
| Your hosts | Your SSH config in `~/.ssh/config`. The backups are in the same folder |
| Your SSH config from the first time you opened the app | `~/.purple/config.original` |
| Tokens of providers | `~/.purple/providers`, as plain text |
| Passwords that you let purple remember | The keychain of your operating system |
| Which hosts you connected to and when | `~/.purple/history.tsv` and `~/.purple/key_activity.json` |
| Names and images of your containers | `~/.purple/container_cache.jsonl` |
| Your saved commands | `~/.purple/snippets` |
| What AI clients did | `~/.purple/mcp-audit.log` and `~/.purple/mcp-audit.log.1` |
| Requests of AI clients that wait for your answer | `~/.purple/mcp-approvals/` |
| Problems and steps | [The log](/docs/reference/logging/), in `~/.purple/purple.log` |

The audit log has the commands of AI clients, but never their output. purple hides passwords in these commands if it recognizes them. You can also [keep all commands out of the audit log](/docs/ai/approval-and-audit-log/#keep-passwords-out-of-the-audit-log).

## What an AI client receives

purple sends results only to an AI client that you connected yourself. This table lists what goes where:

| Data | Who can see it |
| --- | --- |
| What you type in the AI client | The AI client. purple only gets the requests for your hosts |
| The list of your hosts, with name, address, user, port, tags and provider | The AI client, when it asks for it |
| More about one host: the path of its SSH key, its jump host and its password source. Also what the provider says about it. Never the password | The AI client, when it asks for it |
| The output of a command and the list of containers | The AI client. Its maker may store it. Read the privacy policy of that AI client |

## How long purple keeps data

This table lists what purple deletes by itself. Everything else stays until you delete it.

| Data | When purple deletes it |
| --- | --- |
| The log | When purple starts and the log is over 5 MB, it becomes the old log. The old log before it is gone |
| The audit log | The same as the log, when an AI client starts purple |
| Backups of your SSH config | purple keeps the five newest |
| The list of times that you connected to a host, in `history.tsv` | After one year. purple also keeps at most 10,000 times for each host. The name of the host, the last time and the number of times stay |
| Times that you used a host, in `key_activity.json` | After 90 days |
| Runs of a snippet | purple keeps the last 30. It deletes all of them when you delete the snippet |
| Things that you opened with Jump | purple keeps the last 50 |
| The list of containers of a host | When the host is gone from your SSH config |
| Notes about a password or PIN, in files that start with `.askpass_` | When purple reads them or cleans up after a connection |
| Files that a stopped update left next to the program | At the next `purple update` |
| A request of an AI client | When it is used. Otherwise one hour after the request or 10 minutes after your answer |
| A signed certificate | When you delete its host with <kbd>d</kbd> and the host has a `Host` line of its own. It stays when you delete stale hosts. It also stays when `purple sync --remove` deletes the host |

To delete everything, see [how to remove purple](/docs/start/faq/#how-do-i-remove-purple).

## Questions

Ask a question in an [issue on GitHub](https://github.com/erickochen/purple/issues) or mail to `hello@getpurple.sh`.
