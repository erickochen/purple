---
title: "Keyboard shortcuts"
description: "Look up every keyboard shortcut of purple, with one table for each tab, screen, list and form."
pageType: reference
sidebar:
  label: Keyboard shortcuts
  order: 1
---

Upper and lower case are two shortcuts. <kbd>K</kbd> means that you hold Shift and press <kbd>k</kbd>. In the app, press <kbd>?</kbd> to see the main shortcuts of the screen you are on.

## On every tab

These shortcuts work on all six tabs, as long as you do not search:

| Shortcut | What it does |
| --- | --- |
| <kbd>Tab</kbd> | Go to the next tab. The first order is Hosts, Tunnels, Containers, Snippets, Keys, AI |
| <kbd>Shift+Tab</kbd> | Go to the previous tab |
| <kbd>1</kbd> to <kbd>6</kbd> | Go to the tab at that place, counted from the left |
| <kbd>&lt;</kbd> | Move the tab you are on one place to the left. purple saves the order |
| <kbd>&gt;</kbd> | Move the tab you are on one place to the right. purple saves the order |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>/</kbd> | Search on this tab |
| <kbd>:</kbd> | Open [Jump](/docs/hosts/jump/), the search that looks in all tabs |
| <kbd>W</kbd> | Answer an AI client that waits for your approval |
| <kbd>n</kbd> | Show what is new in purple |
| <kbd>?</kbd> | Open help |
| <kbd>q</kbd> | Quit purple |

<kbd>Ctrl+C</kbd> also quits purple, on every screen except the output of a snippet. <kbd>Esc</kbd> never quits purple.

## Hosts tab

These shortcuts work on the Hosts tab, in addition to the shortcuts for every tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>Enter</kbd> | Connect to the host |
| <kbd>a</kbd> | Add a host |
| <kbd>A</kbd> | Add a host pattern |
| <kbd>e</kbd> | Edit the host or pattern |
| <kbd>c</kbd> | Copy to a new host or pattern |
| <kbd>d</kbd> | Delete the host or pattern. purple asks first |
| <kbd>u</kbd> | Undo a delete or a tag change on marked hosts |
| <kbd>t</kbd> | Change the tags of the host or the marked hosts |
| <kbd>#</kbd> | Pick a tag to filter the list |
| <kbd>s</kbd> | Change the order |
| <kbd>g</kbd> | Change the groups |
| <kbd>v</kbd> | Hide or show the panel with details |
| <kbd>[</kbd> and <kbd>]</kbd> | Scroll the panel with details up or down |
| <kbd>i</kbd> | Show the SSH settings of the host |
| <kbd>p</kbd> | Check if the host is online. If there are results, clear them |
| <kbd>P</kbd> | Check all hosts. If there are results, clear them |
| <kbd>!</kbd> | Show only hosts that are offline. Press again to show all hosts |
| <kbd>Space</kbd> or <kbd>Ctrl+Space</kbd> | Mark the host. Press again to remove the mark |
| <kbd>Ctrl+A</kbd> | Mark all hosts in the list. If all are marked, remove the marks |
| <kbd>Esc</kbd> | Remove all marks |
| <kbd>r</kbd> | Run a snippet on the host or the marked hosts |
| <kbd>R</kbd> | Run a snippet on all hosts in the list |
| <kbd>y</kbd> | Copy the SSH command |
| <kbd>x</kbd> | Copy the lines of the host from your SSH config |
| <kbd>F</kbd> | Open the file explorer |
| <kbd>T</kbd> | Open the tunnels of the host |
| <kbd>C</kbd> | Open the containers of the host |
| <kbd>K</kbd> | List your SSH keys |
| <kbd>S</kbd> | Open the providers |
| <kbd>X</kbd> | Delete the stale hosts of all providers. purple asks first |
| <kbd>I</kbd> | Import hosts from `known_hosts`. purple asks first |
| <kbd>V</kbd> | Sign Vault SSH certificates for all hosts with a role. Press again to stop |
| <kbd>m</kbd> | Pick a theme |

A stale host is a host whose server is gone at its provider. You cannot edit, copy or delete a Match block in purple.

### Search on the Hosts tab

These shortcuts work while you search on the Hosts tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>Enter</kbd> | Connect to the host |
| <kbd>Tab</kbd> or <kbd>↓</kbd> | Go to the next result |
| <kbd>Shift+Tab</kbd> or <kbd>↑</kbd> | Go to the previous result |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>Ctrl+E</kbd> | Edit the host |
| <kbd>Ctrl+F</kbd> | Open the file explorer. When you close it, you see the same results |
| <kbd>Ctrl+P</kbd> | Check if the host is online. If there are results, clear them |
| <kbd>Ctrl+Space</kbd> | Mark the host. Press again to remove the mark |
| <kbd>Ctrl+A</kbd> | Mark all results. If all are marked, remove the marks |
| <kbd>!</kbd> | Show all hosts again. Only works if you see only offline hosts |
| <kbd>Backspace</kbd> | Remove the last letter |
| <kbd>Esc</kbd> | Stop the search |

### Tags of one host

These shortcuts work after you press <kbd>t</kbd> on the Hosts tab without marked hosts:

| Shortcut | What it does |
| --- | --- |
| <kbd>←</kbd> and <kbd>→</kbd> | Move the cursor |
| <kbd>Home</kbd> and <kbd>End</kbd> | Go to the start or the end of the text |
| <kbd>Backspace</kbd> | Remove the letter before the cursor |
| <kbd>Enter</kbd> | Save the tags. Put a comma between two tags |
| <kbd>Esc</kbd> | Close without saving |

## Tunnels tab

These shortcuts work on the Tunnels tab, in addition to the shortcuts for every tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>g</kbd> and <kbd>G</kbd> | Go to the first or last tunnel |
| <kbd>Enter</kbd> | Start all tunnels of the host. If they run, stop them |
| <kbd>a</kbd> | Add a tunnel. First, you choose the host |
| <kbd>e</kbd> | Edit the tunnel |
| <kbd>d</kbd> | Delete the tunnel. purple asks first |
| <kbd>s</kbd> | Change the order: last used first or by name of the host |

### Search on the Tunnels tab

These shortcuts work while you search on the Tunnels tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>Tab</kbd> or <kbd>↓</kbd> | Go to the next result |
| <kbd>Shift+Tab</kbd> or <kbd>↑</kbd> | Go to the previous result |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>Enter</kbd> | Stop the search and start the tunnels of the host. If they run, stop them |
| <kbd>Backspace</kbd> | Remove the last letter |
| <kbd>Esc</kbd> | Stop the search |

## Containers tab

These shortcuts work on the Containers tab, in addition to the shortcuts for every tab. The line of a host is the row with the name of the host, above its containers.

| Shortcut | On a container | On the line of a host |
| --- | --- | --- |
| <kbd>Enter</kbd> | Open a shell in the container | Not used |
| <kbd>e</kbd> | Run one command in the container | Not used |
| <kbd>l</kbd> | Read the last 200 lines of the logs | Not used |
| <kbd>K</kbd> | Restart the container | Restart all running containers of the host |
| <kbd>S</kbd> | Stop the container | Stop all running containers of the host |
| <kbd>Ctrl-K</kbd> | Restart all running containers of its project | Not used |
| <kbd>Space</kbd> | Not used | Hide or show the containers of the host |
| <kbd>r</kbd> | Update the containers of this host | Update the containers of this host |

purple asks first when you restart or stop. It starts all restarts right after each other and does not wait for each one.

These shortcuts do the same on every row of the Containers tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>g</kbd> and <kbd>G</kbd> | Go to the top or bottom |
| <kbd>a</kbd> | Add the containers of a host. You choose the host from a list |
| <kbd>R</kbd> | Update all hosts, four at a time |
| <kbd>s</kbd> | Change the order: by host or by container |
| <kbd>v</kbd> | Hide or show the panel with details |

### Search on the Containers tab

These shortcuts work while you search on the Containers tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>Tab</kbd> or <kbd>↓</kbd> | Go to the next result |
| <kbd>Shift+Tab</kbd> or <kbd>↑</kbd> | Go to the previous result |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>Enter</kbd> | Stop the search and open a shell in the container |
| <kbd>Backspace</kbd> | Remove the last letter |
| <kbd>Esc</kbd> | Stop the search |

## Snippets tab

These shortcuts work on the Snippets tab, in addition to the shortcuts for every tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>g</kbd> or <kbd>Home</kbd> | Go to the first snippet |
| <kbd>G</kbd> or <kbd>End</kbd> | Go to the last snippet |
| <kbd>Enter</kbd> or <kbd>r</kbd> | Choose the hosts and run the snippet |
| <kbd>!</kbd> | Choose the hosts and run the snippet in your terminal |
| <kbd>a</kbd> | Add a snippet |
| <kbd>e</kbd> | Edit the snippet |
| <kbd>d</kbd> | Delete the snippet. purple asks first |
| <kbd>v</kbd> | Hide or show the panel with details |

### Search on the Snippets tab

These shortcuts work while you search on the Snippets tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>Tab</kbd> or <kbd>↓</kbd> | Go to the next result |
| <kbd>Shift+Tab</kbd> or <kbd>↑</kbd> | Go to the previous result |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>Enter</kbd> | Stop the search and choose the hosts for the snippet |
| <kbd>Backspace</kbd> | Remove the last letter |
| <kbd>Esc</kbd> | Stop the search |

## Keys tab

These shortcuts work on the Keys tab, in addition to the shortcuts for every tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>→</kbd> and <kbd>←</kbd> | Go down or up |
| <kbd>g</kbd> or <kbd>Home</kbd> | Go to the first SSH key |
| <kbd>G</kbd> or <kbd>End</kbd> | Go to the last SSH key |
| <kbd>Enter</kbd> or <kbd>c</kbd> | Copy the public key to your clipboard |
| <kbd>p</kbd> | Put the public key on servers. First, you choose the hosts |
| <kbd>V</kbd> | Sign Vault SSH certificates for all hosts with a role. Press again to stop |
| <kbd>Esc</kbd> | Stop putting a key on servers |

### Search on the Keys tab

These shortcuts work while you search on the Keys tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>↓</kbd> or <kbd>→</kbd> | Go to the next result |
| <kbd>↑</kbd> or <kbd>←</kbd> | Go to the previous result |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>Enter</kbd> | Copy the public key and stop the search |
| <kbd>Tab</kbd> and <kbd>Shift+Tab</kbd> | Stop the search and go to the next or previous tab |
| <kbd>Backspace</kbd> | Remove the last letter |
| <kbd>Esc</kbd> | Stop the search |

## AI tab

These shortcuts work on the AI tab, in addition to the shortcuts for every tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>g</kbd> or <kbd>Home</kbd> | Go to the newest request |
| <kbd>G</kbd> or <kbd>End</kbd> | Go to the oldest request |
| <kbd>Enter</kbd> | Show everything about the request |
| <kbd>b</kbd> | Show only the problems. Press again to show all requests |
| <kbd>e</kbd> | Open the list of limits |
| <kbd>p</kbd> | Pause all changes or allow them again |
| <kbd>c</kbd> | Connect an AI client |
| <kbd>H</kbd> | Hide or show commands in the audit log |

Help on the AI tab also lists the symbols in front of the requests:

| Symbol | How the request ended |
| --- | --- |
| `✓` | It ran without an error |
| `✖` | It ran with an error, or the host did not answer |
| `⚠` | purple refused it |
| `○` | You refused it, or it stopped before it reached the host |
| `◐` | It waited for your answer, or all changes were paused |
| `·` | It only read your SSH config |

### Search on the AI tab

These shortcuts work while you search on the AI tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>↓</kbd> and <kbd>↑</kbd> | Go to the next or previous result |
| <kbd>Enter</kbd> | Show everything about the request |
| <kbd>Tab</kbd> and <kbd>Shift+Tab</kbd> | Stop the search and go to the next or previous tab |
| <kbd>Backspace</kbd> | Remove the last letter |
| <kbd>Esc</kbd> | Stop the search |

## Screens you open from the Hosts tab

Each heading below names the shortcut that opens the screen from the Hosts tab.

### SSH settings of a host

These shortcuts work on the screen that <kbd>i</kbd> opens:

| Shortcut | What it does |
| --- | --- |
| <kbd>e</kbd> | Edit the host |
| <kbd>T</kbd> | Open the tunnels of the host |
| <kbd>r</kbd> | Run a snippet on the host |
| <kbd>?</kbd> | Open help |
| <kbd>Esc</kbd>, <kbd>q</kbd> or <kbd>i</kbd> | Go back to the Hosts tab |

### Tags of marked hosts

These shortcuts work on the screen that <kbd>t</kbd> opens when hosts are marked:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>Space</kbd> | Change what happens to the tag: `[~]` no change, `[x]` add, `[ ]` remove |
| <kbd>+</kbd> | Add a new tag. Type the name and press <kbd>Enter</kbd> |
| <kbd>Enter</kbd> | Save the changes |
| <kbd>?</kbd> | Open help |
| <kbd>Esc</kbd> or <kbd>q</kbd> | Close without saving. After a change, purple asks first |

### List of tags

These shortcuts work in the list that <kbd>#</kbd> opens:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>Enter</kbd> | Show only the hosts with this tag |
| <kbd>?</kbd> | Open help |
| <kbd>Esc</kbd>, <kbd>q</kbd> or <kbd>#</kbd> | Close the list |

### Tunnels of one host

These shortcuts work in the list that <kbd>T</kbd> opens:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>Enter</kbd> | Start all tunnels of the host. If they run, stop them |
| <kbd>a</kbd> | Add a tunnel |
| <kbd>e</kbd> | Edit the tunnel |
| <kbd>d</kbd> | Delete the tunnel. purple asks first |
| <kbd>?</kbd> | Open help |
| <kbd>Esc</kbd> or <kbd>q</kbd> | Close the list |

### Containers of one host

These shortcuts work in the list that <kbd>C</kbd> opens:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>s</kbd> | Start the container, without a question |
| <kbd>x</kbd> | Stop the container. purple asks first |
| <kbd>r</kbd> | Restart the container. purple asks first |
| <kbd>R</kbd> | Update the list |
| <kbd>?</kbd> | Open help |
| <kbd>Esc</kbd> or <kbd>q</kbd> | Close the list |

### Snippets for the hosts you selected

These shortcuts work in the list that <kbd>r</kbd> and <kbd>R</kbd> open:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>Enter</kbd> | Run the snippet, without a question. The output appears in purple |
| <kbd>!</kbd> | Run the snippet, without a question. It runs in your terminal |
| <kbd>/</kbd> | Search. <kbd>Enter</kbd> then runs the snippet you select |
| <kbd>a</kbd> | Add a snippet |
| <kbd>e</kbd> | Edit the snippet |
| <kbd>d</kbd> | Delete the snippet. purple asks first |
| <kbd>?</kbd> | Open help |
| <kbd>Esc</kbd> or <kbd>q</kbd> | Close the list. In a search, <kbd>Esc</kbd> stops the search |

### File explorer

These shortcuts work on the screen that <kbd>F</kbd> opens:

| Shortcut | What it does |
| --- | --- |
| <kbd>Tab</kbd> | Go to the other side: your computer or the host |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>Enter</kbd> | Open the folder or copy the file. If files are marked, copy those. purple asks before it copies |
| <kbd>Backspace</kbd> | Go up one folder |
| <kbd>Space</kbd> | Mark a file or folder. Press again to remove the mark |
| <kbd>a</kbd> or <kbd>A</kbd> | Mark everything. Press again to remove all marks |
| <kbd>.</kbd> | Show or hide hidden files |
| <kbd>s</kbd> | Change the order: by name, newest first or oldest first |
| <kbd>R</kbd> | List the files on both sides again |
| <kbd>?</kbd> | Open help |
| <kbd>Esc</kbd> or <kbd>q</kbd> | Close the file explorer. If you see an error, close the error |

### SSH keys and their hosts

These shortcuts work in the list that <kbd>K</kbd> opens. The [Keys tab](/docs/keys/) can do more with your SSH keys.

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>Enter</kbd> | See the hosts of the SSH key. <kbd>Esc</kbd> or <kbd>q</kbd> goes back to the list |
| <kbd>?</kbd> | Open help |
| <kbd>Esc</kbd>, <kbd>q</kbd> or <kbd>K</kbd> | Close the list |

### Providers

These shortcuts work in the list that <kbd>S</kbd> opens:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>Enter</kbd> | Open the form. On a provider with several accounts: show or hide them |
| <kbd>Space</kbd> | Show or hide the accounts of a provider with several accounts |
| <kbd>a</kbd> | Add an account |
| <kbd>s</kbd> | Sync the account. On a provider with several accounts: sync them all |
| <kbd>d</kbd> | Remove the account. purple asks first |
| <kbd>X</kbd> | Delete the stale hosts of the selected provider or account. purple asks first |
| <kbd>?</kbd> | Open help |
| <kbd>Esc</kbd> or <kbd>q</kbd> | Close the list and stop all syncs |

### Themes

These shortcuts work in the list that <kbd>m</kbd> opens:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down. purple shows the theme at once |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up. purple shows the theme at once |
| <kbd>Enter</kbd> | Use the theme |
| <kbd>?</kbd> | Open help |
| <kbd>Esc</kbd> or <kbd>q</kbd> | Close the list and keep your old theme |

## Screens you open from the other tabs

The headings below follow the order of the tabs.

### Choose a host for a tunnel or its containers

These shortcuts work in the list that <kbd>a</kbd> opens on the Tunnels tab and the Containers tab:

| Shortcut | What it does |
| --- | --- |
| Letters and digits | Search for a host by name or address |
| <kbd>↓</kbd> and <kbd>↑</kbd> | Go down or up |
| <kbd>Enter</kbd> | Use the host |
| <kbd>Backspace</kbd> | Remove the last letter. If there is no text, close the list |
| <kbd>Esc</kbd> | Close the list |

### Container logs

These shortcuts work on the screen that <kbd>l</kbd> opens on the Containers tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>g</kbd> and <kbd>G</kbd> | Go to the top or bottom |
| <kbd>/</kbd> | Search in the logs |
| <kbd>r</kbd> | Read the logs again |
| <kbd>?</kbd> | Open help |
| <kbd>Esc</kbd> or <kbd>q</kbd> | Close the logs |

These shortcuts work while you search in the logs:

| Shortcut | What it does |
| --- | --- |
| <kbd>Tab</kbd> and <kbd>Shift+Tab</kbd> | Go to the next or previous result |
| <kbd>←</kbd> and <kbd>→</kbd> | Move the cursor in the search text |
| <kbd>Home</kbd> and <kbd>End</kbd> | Go to the start or the end of the search text |
| <kbd>Backspace</kbd> and <kbd>Delete</kbd> | Remove the letter before or after the cursor |
| <kbd>Esc</kbd> | Stop the search |

### One command in a container

These shortcuts work on the screen that <kbd>e</kbd> opens on the Containers tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>Enter</kbd> | Run the command |
| <kbd>Backspace</kbd> | Remove the last letter |
| <kbd>Esc</kbd> | Close without running it |

### Choose the hosts for a snippet

These shortcuts work in the list with hosts that opens from the Snippets tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>g</kbd> or <kbd>Home</kbd> | Go to the first row |
| <kbd>G</kbd> or <kbd>End</kbd> | Go to the last row |
| <kbd>Space</kbd> | Mark the host. On the name of a group: mark the whole group |
| <kbd>a</kbd> or <kbd>A</kbd> | Mark all hosts you see. If all are marked, remove the marks |
| <kbd>/</kbd> | Search. <kbd>Enter</kbd> goes back to the list with only the results |
| <kbd>Enter</kbd> | Go on. The output appears in purple, or in your terminal after <kbd>!</kbd> on the Snippets tab |
| <kbd>!</kbd> | Go on. The snippet runs in your terminal |
| <kbd>Esc</kbd> | Clear the search. Without a search, close the list |

### Output of a snippet

These shortcuts work on the screen with the output of a snippet:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>g</kbd> and <kbd>G</kbd> | Go to the top or bottom |
| <kbd>n</kbd> and <kbd>N</kbd> | Go to the next or previous host |
| <kbd>c</kbd> | Copy all output |
| <kbd>Ctrl+C</kbd> | Stop the run. Press again to close the output |
| <kbd>?</kbd> | Open help |
| <kbd>Esc</kbd> or <kbd>q</kbd> | Close the output and stop a run that is not done |

### Choose the hosts for an SSH key

These shortcuts work in the list that <kbd>p</kbd> opens on the Keys tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>g</kbd> or <kbd>Home</kbd> | Go to the first host |
| <kbd>G</kbd> or <kbd>End</kbd> | Go to the last host |
| <kbd>Space</kbd> | Mark the host. Hosts that use Vault SSH certificates cannot be marked |
| <kbd>a</kbd> or <kbd>A</kbd> | Mark all hosts. If all are marked, remove the marks |
| <kbd>Enter</kbd> | Go on with the marked hosts. purple asks first |
| <kbd>Esc</kbd> | Close the list |

### One request of an AI client

These shortcuts work after you press <kbd>Enter</kbd> on a request on the AI tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Show the request below |
| <kbd>k</kbd> or <kbd>↑</kbd> | Show the request above |
| <kbd>W</kbd> | Answer this request. Only works while it waits for your answer |
| <kbd>y</kbd> | Copy the command |
| <kbd>e</kbd> | Choose another limit. Only works for a request that purple refused |
| <kbd>Esc</kbd>, <kbd>q</kbd> or <kbd>Enter</kbd> | Close |

### List of limits

These shortcuts work in the list that <kbd>e</kbd> opens on the AI tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>g</kbd> or <kbd>Home</kbd> | Go to the first row |
| <kbd>G</kbd> or <kbd>End</kbd> | Go to the last row |
| <kbd>Enter</kbd> or <kbd>e</kbd> | Choose another limit |
| <kbd>a</kbd> | Add a limit for a tag |
| <kbd>d</kbd> | Remove the limit. purple asks first |
| <kbd>/</kbd> | Search for a tag. <kbd>Esc</kbd> stops the search |
| <kbd>Esc</kbd> or <kbd>q</kbd> | Close the list |

These shortcuts work in the two lists where you choose a limit or a tag:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>Enter</kbd> | Use the limit or the tag |
| <kbd>Esc</kbd> or <kbd>q</kbd> | Close without a change |

### Connect an AI client

These shortcuts work in the list that <kbd>c</kbd> opens on the AI tab:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>Space</kbd> | Mark the client. Press again to remove the mark |
| <kbd>a</kbd> | Mark every client on your computer |
| <kbd>Enter</kbd> | Connect the marked clients |
| <kbd>y</kbd> | Copy the settings for another AI client |
| <kbd>Esc</kbd> or <kbd>q</kbd> | Close the list |

## Screens you open from every tab

You can open these screens from each of the six tabs.

### Jump

These shortcuts work in [Jump](/docs/hosts/jump/), which <kbd>:</kbd> opens:

| Shortcut | What it does |
| --- | --- |
| <kbd>↓</kbd> and <kbd>↑</kbd> | Go to the next or previous result |
| <kbd>Tab</kbd> | Go to the next group of results |
| <kbd>Enter</kbd> | Open the result |
| <kbd>Backspace</kbd> | Remove the last letter. If there is no text, close Jump |
| <kbd>Esc</kbd> | Close Jump |

### Answer an AI client

These shortcuts work in the question that <kbd>W</kbd> opens:

| Shortcut | What it does |
| --- | --- |
| <kbd>y</kbd> or <kbd>Y</kbd> | Run the command |
| <kbd>n</kbd> or <kbd>N</kbd> | Refuse it |
| <kbd>Esc</kbd> | Close the question and leave it open for later |

### Help and what is new

These shortcuts work on the screens that <kbd>?</kbd> and <kbd>n</kbd> open:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>PgDn</kbd> and <kbd>PgUp</kbd> | Go down or up faster |
| <kbd>g</kbd> or <kbd>Home</kbd> | Go to the top. Only works on the screen with what is new |
| <kbd>G</kbd> or <kbd>End</kbd> | Go to the bottom. Only works on the screen with what is new |
| <kbd>Esc</kbd> or <kbd>q</kbd> | Close the screen |

The shortcut that opened the screen also closes it.

### Welcome screen

These shortcuts work on the screen you see when you first start purple:

| Shortcut | What it does |
| --- | --- |
| <kbd>I</kbd> | Import hosts from `known_hosts`. Only works if purple found hosts there |
| <kbd>?</kbd> | Open help |
| Anything else | Go to the Hosts tab |

## Forms and questions

You see these screens when you add or change something.

### Forms

These shortcuts work in the forms for hosts, patterns, tunnels, snippets and providers:

| Shortcut | What it does |
| --- | --- |
| <kbd>Tab</kbd> or <kbd>↓</kbd> | Go to the next field. In a short form, this also shows the other fields |
| <kbd>Shift+Tab</kbd> or <kbd>↑</kbd> | Go to the previous field |
| <kbd>←</kbd> and <kbd>→</kbd> | Move the cursor in the field |
| <kbd>Home</kbd> and <kbd>End</kbd> | Go to the start or the end of the field |
| <kbd>Backspace</kbd> | Remove the letter before the cursor |
| <kbd>Space</kbd> | Open a list or change the choice. See the next table |
| <kbd>Enter</kbd> | Save the form, from every field |
| <kbd>Esc</kbd> | Close the form. After a change, purple asks first |

The form for the values of a snippet has the same shortcuts, except <kbd>Home</kbd> and <kbd>End</kbd>. There, <kbd>Enter</kbd> runs the snippet.

This table shows what <kbd>Space</kbd> does in each field. In all other fields, it types a space.

| Field | What <kbd>Space</kbd> does |
| --- | --- |
| **Identity File**, **ProxyJump**, **Password Source**, **Vault SSH Role** of a host | Opens a list, if the field is empty |
| **Identity File**, **Profile** and the field for regions of a provider | Opens a list, if the field is empty |
| **Default hosts** of a snippet | Opens the list with hosts |
| **Type** of a tunnel | Goes to the next type |
| **Interactive shell** of a snippet | Turns it on or off |
| **Verify TLS**, **Auto Sync** and **Session Manager** of a provider | Goes to the next choice |

### Lists in a form

These shortcuts work in a list that <kbd>Space</kbd> opens in a form:

| Shortcut | What it does |
| --- | --- |
| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |
| <kbd>k</kbd> or <kbd>↑</kbd> | Go up |
| <kbd>Enter</kbd> | Use the row |
| <kbd>Ctrl+D</kbd> | Make it the default for all hosts. Only works in the list with password sources |
| <kbd>Space</kbd> | Mark the region or the whole group. Only works in the list with regions |
| <kbd>Esc</kbd> | Close the list. The list with regions keeps your marks |

### Names for two accounts

These shortcuts work when you add a second account and purple asks for two names:

| Shortcut | What it does |
| --- | --- |
| <kbd>Tab</kbd> or <kbd>↓</kbd> | Go to the other field |
| <kbd>Shift+Tab</kbd> or <kbd>↑</kbd> | Go to the other field |
| <kbd>←</kbd> and <kbd>→</kbd> | Move the cursor in the field |
| <kbd>Home</kbd> and <kbd>End</kbd> | Go to the start or the end of the field |
| <kbd>Backspace</kbd> and <kbd>Delete</kbd> | Remove the letter before or after the cursor |
| <kbd>Enter</kbd> | Go on to the form for the new account |
| <kbd>Esc</kbd> | Go back to the list with providers |

### Password and Security Key

These shortcuts work on the screens **Password** and **Security Key**, which open when a host needs an answer:

| Shortcut | What it does |
| --- | --- |
| <kbd>Enter</kbd> | Continue with the password or the PIN |
| <kbd>Tab</kbd>, <kbd>Shift+Tab</kbd>, <kbd>↓</kbd> or <kbd>↑</kbd> | Go to the other field. Only works on the screen **Password** |
| <kbd>Space</kbd> | On **remember**: change where the password goes |
| <kbd>Backspace</kbd> | Remove the last letter |
| <kbd>Esc</kbd> | Skip the host |

### Questions

These shortcuts work in every question where purple asks you to confirm something:

| Shortcut | What it does |
| --- | --- |
| <kbd>y</kbd> or <kbd>Y</kbd> | Do it |
| <kbd>n</kbd>, <kbd>N</kbd> or <kbd>Esc</kbd> | Do not do it |

Nothing else works in a question, so you cannot answer by accident.
