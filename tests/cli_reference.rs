//! The CLI reference page is rendered from the clap definition. This test
//! fails when the committed page differs from what the binary defines.

use std::fmt::Write as _;
use std::path::PathBuf;

use clap::CommandFactory;
use purple_ssh::cli_args::Cli;

const PAGE: &str = "site/docs/src/content/docs/reference/cli.md";
/// Set to rewrite the page instead of comparing it.
const UPDATE_ENV: &str = "UPDATE_CLI_REFERENCE";
const FRONT_MATTER: &str = concat!(
    "---\n",
    "title: CLI reference\n",
    "description: Every purple command, subcommand and option, ",
    "generated from the binary so it always matches.\n",
    "sidebar:\n",
    "  label: CLI\n",
    "  order: 2\n",
    "editUrl: false\n",
    "pageType: reference\n",
    "---\n\n",
    "This page is generated from the `purple` binary.\n\n",
    "Run `purple` without a command to open the TUI. Every command accepts ",
    "`--help` and `purple --version` prints the version.\n",
);

/// Help text as markdown. Flags become code spans, or the typography pass of
/// the site joins their two hyphens into a dash. Quoted examples become code too,
/// so their quotes stay straight. `~` and `<` stay literal.
fn prose(text: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    let mut in_flag = false;
    let mut in_quote = false;
    let mut previous = ' ';
    for (at, c) in text.char_indices() {
        if in_flag && !(c.is_ascii_alphanumeric() || c == '-') {
            out.push('`');
            in_flag = false;
        }
        let starts_flag = !(in_code || in_flag || previous.is_alphanumeric() || previous == '-')
            && text[at..]
                .strip_prefix("--")
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_lowercase()));
        previous = c;
        if c == '"' && in_quote {
            out.push_str("\"`");
            (in_quote, in_code) = (false, false);
            continue;
        }
        if c == '"' && !in_code && text[at + 1..].contains('"') {
            out.push_str("`\"");
            (in_quote, in_code) = (true, true);
            continue;
        }
        if starts_flag {
            out.push('`');
            in_flag = true;
        }
        match c {
            '`' => in_code = !in_code,
            '~' | '<' if !in_code => out.push('\\'),
            '\n' => {
                out.push(' ');
                continue;
            }
            _ => {}
        }
        out.push(c);
    }
    if in_flag {
        out.push('`');
    }
    out
}

/// Table cells are one line and must not hold a column separator.
fn cell(text: &str) -> String {
    prose(text).replace('|', "\\|")
}

fn takes_value(arg: &clap::Arg) -> bool {
    arg.get_action().takes_values()
}

fn value_name(arg: &clap::Arg) -> String {
    arg.get_value_names()
        .and_then(|names| names.first())
        .map_or_else(|| arg.get_id().as_str().to_uppercase(), ToString::to_string)
}

/// Written the way `--help` writes it: `<X>` is required, `[X]` is optional and
/// `...` means it can be repeated.
fn option_label(arg: &clap::Arg) -> String {
    if arg.is_positional() {
        let name = value_name(arg);
        let repeat = if matches!(arg.get_action(), clap::ArgAction::Append) {
            "..."
        } else {
            ""
        };
        return if arg.is_required_set() {
            format!("`<{name}>{repeat}`")
        } else {
            format!("`[{name}]{repeat}`")
        };
    }
    let value = if takes_value(arg) {
        format!(" <{}>", value_name(arg))
    } else {
        String::new()
    };
    let mut label = String::new();
    if let Some(long) = arg.get_long() {
        write!(label, "`--{long}{value}`").unwrap();
    }
    if let Some(short) = arg.get_short() {
        if label.is_empty() {
            write!(label, "`-{short}{value}`").unwrap();
        } else {
            write!(label, ", `-{short}`").unwrap();
        }
    }
    label
}

fn code_list<'a>(values: impl Iterator<Item = &'a str>) -> String {
    values
        .map(|v| format!("`{v}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The help text plus what `--help` adds to it: choices and the default.
fn description(arg: &clap::Arg) -> String {
    let mut parts = Vec::new();
    if let Some(help) = arg.get_help() {
        parts.push(cell(&help.to_string()));
    }
    if takes_value(arg) {
        let choices = arg.get_possible_values();
        if !choices.is_empty() {
            let names = choices.iter().filter(|v| !v.is_hide_set());
            parts.push(format!(
                "One of: {}",
                code_list(names.map(|v| v.get_name()))
            ));
        }
        let defaults = arg.get_default_values();
        if !defaults.is_empty() {
            let values = defaults.iter().filter_map(|v| v.to_str());
            parts.push(format!("Default: {}", code_list(values)));
        }
    }
    if arg.is_global_set() {
        parts.push("Works with every command".to_string());
    }
    parts.join(". ")
}

/// `--help` and `--version` are on every command, and a global option is listed
/// once at the top.
fn is_listed(arg: &clap::Arg, top: bool) -> bool {
    !arg.is_hide_set()
        && !matches!(arg.get_id().as_str(), "help" | "version")
        && (top || !arg.is_global_set())
}

/// The longer text of `--help`, kept as it is laid out in the terminal.
fn text_block(text: &str, out: &mut String) {
    writeln!(out, "\n```text\n{}\n```", text.trim_end()).unwrap();
}

fn render(cmd: &clap::Command, parent: &str, out: &mut String) {
    let name = if parent.is_empty() {
        cmd.get_name().to_string()
    } else {
        format!("{parent} {}", cmd.get_name())
    };
    writeln!(out, "\n## `{name}`").unwrap();
    if let Some(about) = cmd.get_about() {
        writeln!(out, "\n{}", prose(&about.to_string())).unwrap();
    }
    if let Some(long) = cmd.get_long_about() {
        text_block(&long.to_string(), out);
    }
    let args: Vec<_> = cmd
        .get_arguments()
        .filter(|a| is_listed(a, parent.is_empty()))
        .collect();
    if !args.is_empty() {
        out.push_str("\n| Option | What it does |\n| --- | --- |\n");
        for arg in &args {
            writeln!(out, "| {} | {} |", option_label(arg), description(arg)).unwrap();
        }
    }
    for arg in args {
        if let Some(long) = arg.get_long_help() {
            writeln!(out, "\n{} in full:", option_label(arg)).unwrap();
            text_block(&long.to_string(), out);
        }
    }
    for sub in cmd.get_subcommands() {
        if sub.is_hide_set() || sub.get_name() == "help" {
            continue;
        }
        render(sub, &name, out);
    }
}

fn rendered_page() -> String {
    let mut cmd = Cli::command();
    cmd.build();
    let mut out = String::from(FRONT_MATTER);
    render(&cmd, "", &mut out);
    out
}

#[test]
fn cli_reference_page_matches_the_binary() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(PAGE);
    let expected = rendered_page();
    if std::env::var_os(UPDATE_ENV).is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &expected).unwrap();
        return;
    }
    let actual = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        actual == expected,
        "{PAGE} is out of date. Run ./scripts/update-cli-reference.sh"
    );
}

#[test]
fn table_cells_stay_on_one_line_without_a_separator() {
    assert_eq!(cell("a | b\nc"), "a \\| b c");
}

fn sample() -> clap::Command {
    let mut cmd = clap::Command::new("demo")
        .version("1")
        .arg(
            clap::Arg::new("config")
                .long("config")
                .value_name("PATH")
                .global(true)
                .help("Config file"),
        )
        .subcommand(
            clap::Command::new("run")
                .arg(clap::Arg::new("name").required(true))
                .arg(clap::Arg::new("extra").action(clap::ArgAction::Append))
                .arg(
                    clap::Arg::new("wait")
                        .long("wait")
                        .short('w')
                        .value_name("SECONDS")
                        .default_value("30")
                        .help("Wait time"),
                )
                .arg(
                    clap::Arg::new("mode")
                        .long("mode")
                        .value_parser(["on", "off"])
                        .help("Mode"),
                )
                .arg(
                    clap::Arg::new("all")
                        .long("all")
                        .action(clap::ArgAction::SetTrue)
                        .help("All of them"),
                ),
        );
    cmd.build();
    cmd
}

#[test]
fn labels_show_value_names_and_whether_a_value_is_required() {
    let mut out = String::new();
    render(&sample(), "", &mut out);
    assert!(out.contains("| `<NAME>` |"), "{out}");
    assert!(out.contains("| `[EXTRA]...` |"), "{out}");
    assert!(
        out.contains("| `--wait <SECONDS>`, `-w` | Wait time. Default: `30` |"),
        "{out}"
    );
    assert!(
        out.contains("| `--mode <MODE>` | Mode. One of: `on`, `off` |"),
        "{out}"
    );
    assert!(out.contains("| `--all` | All of them |"), "{out}");
}

#[test]
fn shared_options_are_listed_once() {
    let mut out = String::new();
    render(&sample(), "", &mut out);
    assert_eq!(out.matches("--config").count(), 1, "{out}");
    assert!(
        out.contains("Config file. Works with every command"),
        "{out}"
    );
    assert!(
        !out.contains("--help") && !out.contains("--version"),
        "{out}"
    );
}

#[test]
fn prose_keeps_tildes_and_angle_brackets_literal_outside_code() {
    assert_eq!(prose("~/a <b> `~/c <d>`"), "\\~/a \\<b> `~/c <d>`");
}

#[test]
fn prose_shows_flags_as_code_so_the_two_hyphens_survive() {
    assert_eq!(
        prose("use --token-stdin (or --all)"),
        "use `--token-stdin` (or `--all`)"
    );
    assert_eq!(prose("`a --b` a--b --"), "`a --b` a--b --");
}

#[test]
fn longer_help_texts_are_shown_as_preformatted_blocks() {
    let mut cmd = clap::Command::new("demo")
        .about("Short")
        .long_about("Long text for <alias>:\n  - one --flag")
        .arg(
            clap::Arg::new("loud")
                .long("loud")
                .action(clap::ArgAction::SetTrue)
                .help("Loud")
                .long_help("Loud.\n\nVery loud."),
        );
    cmd.build();
    let mut out = String::new();
    render(&cmd, "", &mut out);
    assert!(
        out.contains("Short\n\n```text\nLong text for <alias>:\n  - one --flag\n```\n"),
        "{out}"
    );
    assert!(out.contains("| `--loud` | Loud |\n"), "{out}");
    assert!(
        out.contains("\n`--loud` in full:\n\n```text\nLoud.\n\nVery loud.\n```\n"),
        "{out}"
    );
}

#[test]
fn prose_shows_quoted_examples_as_code_so_the_quotes_stay_straight() {
    assert_eq!(
        prose("filter (e.g. \"a=b&c=d\")"),
        "filter (e.g. `\"a=b&c=d\"`)"
    );
    assert_eq!(prose("\"--x ~\" --y"), "`\"--x ~\"` `--y`");
    assert_eq!(prose("`say \"a\"` 5\" wide"), "`say \"a\"` 5\" wide");
}

#[test]
fn page_says_it_is_generated_and_has_no_edit_link() {
    let page = rendered_page();
    assert!(
        page.contains("\neditUrl: false\npageType: reference\n---\n\nThis page is generated from the `purple` binary."),
        "{page}"
    );
}
