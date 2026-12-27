---
title: "Themes"
description: "Look up the 11 themes of purple, how to choose one and every color for your own theme."
pageType: reference
sidebar:
  label: Themes
  order: 3
---

A theme is a set of colors for the app. You can use a built-in theme or write your own.

## Ways to choose a theme

This table lists every way to see or choose a theme:

| Way | What it does |
| --- | --- |
| <kbd>m</kbd> on the Hosts tab | Opens a list. purple shows a theme as soon as you select it. <kbd>Enter</kbd> keeps it, <kbd>Esc</kbd> brings the old one back |
| `purple theme list` | Lists the built-in themes and your own. A `*` marks the current one |
| `purple theme set "Tokyo Night"` | Saves the theme as your choice |
| `purple --theme "Tokyo Night"` | Starts purple with the theme, one time only |
| `theme=Tokyo Night` in `~/.purple/preferences` | Holds the theme that you chose |

Upper and lower case do not matter in the name of a theme. If the name does not exist, the commands show `Unknown theme:` and the name.

## Built-in themes

This table lists the built-in themes in the order of the app. The main color is the setting `accent`, for example for tags and the field you are in.

| Name | Made for | Main color |
| --- | --- | --- |
| `Purple` | A dark terminal. purple starts with this theme | `#9333EA` |
| `Purple Purple` | A dark terminal. The borders are purple too | `#9333EA` |
| `Catppuccin Mocha` | A dark terminal | `#89B4FA` |
| `Dracula` | A dark terminal | `#BD93F9` |
| `Gruvbox Dark` | A dark terminal | `#D79921` |
| `Nord` | A dark terminal | `#88C0D0` |
| `Tokyo Night` | A dark terminal | `#7AA2F7` |
| `One Dark` | A dark terminal | `#61AFEF` |
| `Catppuccin Latte` | A light terminal | `#1E66F5` |
| `Solarized Light` | A light terminal | `#268BD2` |
| `No Color` | Every terminal. It uses bold, dim and reversed text | None |

## How many colors purple uses

This table lists how purple decides which colors it uses. The first row that fits counts.

| Your terminal | What purple uses |
| --- | --- |
| The variable `NO_COLOR` is set, with any value | No colors. purple starts with the theme `No Color`, not with your saved theme. If you choose another theme with `--theme` or in the app, only its bold, dim and reversed text shows |
| The variable `COLORTERM` is `truecolor` or `24bit` | The exact colors of the theme |
| Everything else | The 16 standard colors, which your terminal program defines |

To see what your terminal reports, run `echo $COLORTERM`.

## The theme file

Your own themes are files in the folder `~/.purple/themes`. Each file holds one theme and its name ends in `.toml`. purple lists your themes below the built-in ones, sorted by name. If you [moved the settings files](/docs/reference/files-and-paths/#variables-that-move-the-files), the folder `themes` is in the new place.

This example sets every color:

```toml title="~/.purple/themes/night-shift.toml"
name = "Night Shift"

accent = "#89b4fa"
accent_bg = "#1e66f5"
success = "#a6e3a1"
success_dim = "#a6e3a1"
warning = "#f9e2af"
error = "#f38ba8"
border = "#585b70"
border_active = "#89b4fa"
fg_muted = "#6c7086"
selected_fg = "#ffffff"
footer_key_fg = "#1e1e2e"
footer_key_bg = "#89b4fa"
badge_bg = "#89b4fa"
logo_dot = "#00f0ff"

# For terminals with 16 colors
accent_ansi = "blue"
```

This table lists every setting in a theme file, with the main places where you see the color. Only `name` is required. A color that you leave out gets the value of the theme `Purple`. In a terminal with 16 colors, it can look different from `Purple`.

| Setting | What it colors | Value in `Purple` |
| --- | --- | --- |
| `name` | The name in the list. If a built-in theme has the same name, purple uses the built-in one | `Purple` |
| `accent` | Tags, the field you are in, marked rows and the line under the current tab. Also the shortcuts on the help screen and the symbol `⇄` of a running tunnel on the Hosts tab. In the macOS program Terminal, the line has the color of the text | `#9333EA` |
| `accent_bg` | The background of the selected row and of the current search result in container logs | `#9333EA` |
| `selected_fg` | The text on `accent_bg` and on `badge_bg` | White |
| `success` | The symbol of an online host, a running container and a running tunnel. Also good results and the line around most messages | `#22C55E` |
| `success_dim` | Other values that are fine, such as a strong SSH key, a healthy container and the count of online hosts. With 16 colors, the symbol of an online host switches between this color and `success` | `#22C55E` |
| `warning` | Warnings, slow hosts, paused containers and commands that failed for an AI client | `#EAB308` |
| `error` | Errors, offline hosts and the title and lines of questions before you delete something | `#EF4444` |
| `border` | The lines around lists, screens and parts of a panel, with the titles of those parts | No color of its own, only dim |
| `border_active` | The line around a list while you search, and the name purple on the welcome screen | `#9333EA` |
| `fg_muted` | Text that matters less, such as hints | No color of its own, only dim |
| `footer_key_fg` | The text of the shortcuts at the bottom of the screen and on the welcome screen | White |
| `footer_key_bg` | The background of the shortcuts at the bottom of the screen and on the welcome screen | `#585858` |
| `badge_bg` | The background of labels: `purple` at the top, a new version and the `/` in a search. Also `TAGGING` and the number of marked hosts | `#9333EA` |
| `logo_dot` | The dot behind the name purple on the help screen, the welcome screen and the screen with what is new | `#00F0FF` |

You can put `_ansi` behind the name of every color, for example `border_ansi`. That color is for terminals with 16 colors. If you leave it out, purple picks one that looks like your color.

## Values in a theme file

This table lists what you can write in a theme file:

| Part | What purple accepts |
| --- | --- |
| A color | `#` and six digits or letters from `a` to `f`, such as `#89b4fa`. The short form `#fff` does not work |
| A color with `_ansi` | `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white`, `gray`, `darkgray`, `lightred`, `lightgreen`, `lightyellow`, `lightblue`, `lightmagenta` or `lightcyan` |
| A name of two words | `lightred` and `light_red` both work |
| Quotes | You can use double quotes or none. Single quotes do not work |
| A comment | A line that starts with `#`, or text behind a space and a `#` |
| A setting that is there twice | The last one counts |
| A setting that purple does not know | purple ignores it |

If a color is wrong, purple uses the color of the theme `Purple` and writes a warning to [the log](/docs/reference/logging/). For a wrong `_ansi` color, purple picks one that looks like the exact color. A file without a `name` does not show in the list. The log then has `Invalid theme file:` and the path.
