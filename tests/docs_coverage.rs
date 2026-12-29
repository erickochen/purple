//! The docs name everything the code can list: password sources, themes, AI
//! tools, files, environment variables and config comments. A test here fails
//! when the code holds one that no page mentions.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const PAGES: &str = "site/docs/src/content/docs";
const PASSWORDS_PAGE: &str = "sign-in/passwords.mdx";
const THEMES_PAGE: &str = "reference/themes.md";
const TOOLS_PAGE: &str = "ai/tools-and-limits.mdx";
const FILES_PAGE: &str = "reference/files-and-paths.mdx";
/// What marks the next item as test code.
const TEST_ATTRIBUTE: &str = "#[cfg(test)]";
const VARIABLE_PREFIX: &str = "PURPLE_";
/// A variable name as the code spells it: at the start of a string.
const QUOTED_VARIABLE_PREFIX: &str = "\"PURPLE_";
/// How the code opens a file name that it builds from parts.
const BUILT_NAME_OPEN: &str = "_dir.join(format!(";
/// The shortest name on a page that may stand for a built file name.
const BUILT_NAME_MIN_CHARS: usize = 5;
const COMMENT_PREFIX: &str = "purple:";

/// Variables that purple sets for its own helper process or reads at build
/// time. A user never sets them, so no page lists them.
const INTERNAL_VARIABLES: &[&str] = &[
    "PURPLE_ASKPASS_MODE",
    "PURPLE_ASKPASS_ONESHOT",
    "PURPLE_ASKPASS_ONESHOT_ALIAS",
    "PURPLE_ASKPASS_SINGLE_ATTEMPT",
    "PURPLE_ASKPASS_SK_FLOW",
    "PURPLE_ASKPASS_SK_KEY_",
    "PURPLE_ASKPASS_SK_PIN_",
    "PURPLE_BUILD_DATE",
    "PURPLE_BW_MASTER",
    "PURPLE_CONFIG_PATH",
    "PURPLE_HOST_ALIAS",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn page(name: &str) -> String {
    let path = root().join(PAGES).join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn files_below(dir: &Path, extensions: &[&str], found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            files_below(&path, extensions, found);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| extensions.contains(&e))
        {
            found.push(path);
        }
    }
}

fn every_page() -> String {
    let mut files = Vec::new();
    files_below(&root().join(PAGES), &["md", "mdx"], &mut files);
    files
        .iter()
        .map(|path| std::fs::read_to_string(path).expect("read page"))
        .collect()
}

/// `code` without its inline test modules. A module ends at the closing
/// brace with the indent of its `mod` line.
fn without_test_modules(code: &str) -> String {
    let mut kept = String::new();
    let mut rest = code;
    while let Some(at) = rest.find(TEST_ATTRIBUTE) {
        let after = &rest[at + TEST_ATTRIBUTE.len()..];
        let item = after.trim_start();
        let line_end = item.find('\n').unwrap_or(item.len());
        let first_line = &item[..line_end];
        let is_module = first_line.trim_end().ends_with('{')
            && first_line
                .trim_start_matches("pub(crate) ")
                .trim_start_matches("pub ")
                .starts_with("mod ");
        if !is_module {
            // An attribute on one item: keep the item.
            kept.push_str(&rest[..at + TEST_ATTRIBUTE.len()]);
            rest = after;
            continue;
        }
        let line_start = rest[..at].rfind('\n').map_or(0, |n| n + 1);
        let indent = &rest[line_start..at];
        let closing = format!("\n{indent}}}");
        kept.push_str(&rest[..line_start]);
        rest = match item.find(&closing) {
            Some(end) => &item[end + closing.len()..],
            None => "",
        };
    }
    kept.push_str(rest);
    kept
}

/// A source file without its test modules.
fn production_code(path: &Path) -> String {
    without_test_modules(&std::fs::read_to_string(path).expect("read source"))
}

/// The production code of every source file below `dir`, test files left out.
fn production_code_below(dir: &str) -> String {
    let mut files = Vec::new();
    files_below(&root().join(dir), &["rs"], &mut files);
    files
        .iter()
        .filter(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            !name.ends_with("tests.rs")
        })
        .map(|path| production_code(path))
        .collect()
}

/// Every run of `allowed` characters that follows `prefix` in `text`, with the
/// prefix kept.
fn names_after(text: &str, prefix: &str, allowed: fn(char) -> bool) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut rest = text;
    while let Some(at) = rest.find(prefix) {
        let tail = &rest[at + prefix.len()..];
        let end = tail.find(|c| !allowed(c)).unwrap_or(tail.len());
        if end > 0 {
            names.insert(format!("{prefix}{}", &tail[..end]));
        }
        rest = &tail[end..];
    }
    names
}

/// The text between each `open` and the next `"` in `text`.
fn quoted_after(text: &str, open: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut rest = text;
    while let Some(at) = rest.find(open) {
        let tail = &rest[at + open.len()..];
        let Some(end) = tail.find('"') else { break };
        found.insert(tail[..end].to_string());
        rest = &tail[end..];
    }
    found
}

/// Every code span of a page, without its backticks.
fn code_spans(text: &str) -> BTreeSet<String> {
    text.split('`')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// The names that are not in `known`.
fn missing<'a>(
    names: impl IntoIterator<Item = &'a String>,
    known: &BTreeSet<String>,
) -> Vec<&'a str> {
    names
        .into_iter()
        .filter(|name| !known.contains(name.as_str()))
        .map(String::as_str)
        .collect()
}

fn is_variable_char(c: char) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'
}

fn is_comment_char(c: char) -> bool {
    c.is_ascii_lowercase() || c == '_' || c == '-'
}

#[test]
fn the_passwords_page_names_every_password_source() {
    let text = page(PASSWORDS_PAGE);
    for source in purple_ssh::askpass::PASSWORD_SOURCES {
        assert!(
            text.contains(source.label),
            "{PASSWORDS_PAGE} does not name the password source {}",
            source.label
        );
    }
}

#[test]
fn the_themes_page_names_every_built_in_theme() {
    let text = page(THEMES_PAGE);
    for theme in purple_ssh::ui::theme::ThemeDef::builtins() {
        assert!(
            text.contains(&theme.name),
            "{THEMES_PAGE} does not name the theme {}",
            theme.name
        );
    }
}

#[test]
fn the_tools_page_names_every_tool_of_the_mcp_server() {
    let code = production_code(&root().join("src/mcp.rs"));
    let tools = quoted_after(&code, "\"name\": \"");
    assert!(!tools.is_empty(), "no tool found in src/mcp.rs");
    let lacking = missing(&tools, &code_spans(&page(TOOLS_PAGE)));
    assert!(
        lacking.is_empty(),
        "{TOOLS_PAGE} does not name these tools: {lacking:?}"
    );
}

#[test]
fn the_files_page_names_every_file_purple_keeps() {
    let code = production_code(&root().join("src/runtime/env.rs"));
    let files = quoted_after(&code, "_dir.join(\"");
    assert!(!files.is_empty(), "no file found in src/runtime/env.rs");
    // A folder is written with a slash after its name.
    let spans: BTreeSet<String> = code_spans(&page(FILES_PAGE))
        .iter()
        .map(|span| span.trim_end_matches('/').to_string())
        .collect();
    let lacking = missing(&files, &spans);
    assert!(
        lacking.is_empty(),
        "{FILES_PAGE} does not name these files in a code span: {lacking:?}"
    );
}

#[test]
fn the_files_page_names_every_file_with_a_built_name() {
    let paths = purple_ssh::runtime::env::Paths::new("/home/user");
    let built = [
        paths.askpass_marker("a"),
        paths.askpass_withheld_marker("a"),
        paths.askpass_pin_request_marker("f", "a"),
        paths.askpass_pin_used_marker("a"),
        paths.askpass_pin_refused_marker("d"),
        paths.askpass_pin_last_marker("d"),
        paths.askpass_pin_lock_marker("d"),
    ];
    let code = production_code(&root().join("src/runtime/env.rs"));
    assert_eq!(
        code.matches(BUILT_NAME_OPEN).count(),
        built.len(),
        "src/runtime/env.rs builds a file name that this test does not list"
    );
    let spans = code_spans(&page(FILES_PAGE));
    for path in built {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .expect("file name");
        assert!(
            spans
                .iter()
                .any(|span| span.len() >= BUILT_NAME_MIN_CHARS && name.starts_with(span.as_str())),
            "{FILES_PAGE} names no file that starts like {name}"
        );
    }
}

#[test]
fn the_docs_name_every_variable_a_user_can_set() {
    let code = production_code_below("src");
    let variables: BTreeSet<String> = names_after(&code, QUOTED_VARIABLE_PREFIX, is_variable_char)
        .iter()
        .map(|name| name.trim_start_matches('"').to_string())
        .collect();
    let on_pages = names_after(&every_page(), VARIABLE_PREFIX, is_variable_char);
    let lacking: Vec<&str> = missing(&variables, &on_pages)
        .into_iter()
        .filter(|name| !INTERNAL_VARIABLES.contains(name))
        .collect();
    assert!(
        lacking.is_empty(),
        "no docs page names these variables: {lacking:?}. \
         Add each to a page, or to INTERNAL_VARIABLES when a user never sets it"
    );
}

#[test]
fn every_internal_variable_is_in_the_code() {
    let code = production_code_below("src");
    for name in INTERNAL_VARIABLES {
        assert!(code.contains(name), "{name} is not in the code");
    }
}

#[test]
fn the_docs_name_every_comment_purple_writes_to_the_ssh_config() {
    let code = production_code_below("src/ssh_config");
    let comments = names_after(&code, COMMENT_PREFIX, is_comment_char);
    assert!(!comments.is_empty(), "no comment found in src/ssh_config");
    let on_pages = names_after(&every_page(), COMMENT_PREFIX, is_comment_char);
    let lacking = missing(&comments, &on_pages);
    assert!(
        lacking.is_empty(),
        "no docs page names these config comments: {lacking:?}"
    );
}

#[test]
fn names_after_keeps_the_prefix_and_stops_at_other_characters() {
    let names = names_after("a purple:tags x b purple: c", COMMENT_PREFIX, |c| {
        c.is_ascii_lowercase()
    });
    assert_eq!(names.into_iter().collect::<Vec<_>>(), ["purple:tags"]);
}

#[test]
fn quoted_after_reads_up_to_the_closing_quote() {
    let found = quoted_after(r#"x.join("a.log") y.join("b")"#, "join(\"");
    assert_eq!(found.into_iter().collect::<Vec<_>>(), ["a.log", "b"]);
}

#[test]
fn production_code_drops_the_test_module() {
    let code = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn t() {}\n}\nfn b() {}\n";
    assert_eq!(without_test_modules(code), "fn a() {}\n\nfn b() {}\n");
}

#[test]
fn production_code_drops_every_test_module_and_keeps_single_items() {
    let code = concat!(
        "#[cfg(test)]\nconst ONLY: u8 = 1;\n",
        "mod outer {\n    #[cfg(test)]\n    pub(crate) mod helpers {\n        fn h() {}\n    }\n",
        "    fn kept() {}\n}\n",
        "#[cfg(test)]\nmod other_tests {\n}\n",
    );
    let kept = without_test_modules(code);
    assert!(kept.contains("const ONLY") && kept.contains("fn kept"));
    assert!(!kept.contains("fn h()") && !kept.contains("other_tests"));
}

#[test]
fn code_spans_are_the_text_between_backticks() {
    let spans = code_spans("Set `a` or `b/` here.");
    assert_eq!(spans.into_iter().collect::<Vec<_>>(), ["a", "b/"]);
}

/// The front page of the crate docs lists each public module with the first
/// line of its docs. A module without one shows up there as a bare name.
#[test]
fn every_public_module_file_opens_with_docs() {
    const MODULE: &str = "pub mod ";
    let src = root().join("src");
    let mut bare = Vec::new();
    let mut seen = 0;
    for (parent, folder) in [
        ("lib.rs", ""),
        ("messages.rs", "messages"),
        ("providers/mod.rs", "providers"),
        ("runtime/mod.rs", "runtime"),
        ("ssh_config/mod.rs", "ssh_config"),
    ] {
        let text = std::fs::read_to_string(src.join(parent)).expect("module list");
        // A module with its body in the same file ends in a brace, not in `;`.
        let names = text
            .lines()
            .filter_map(|line| line.strip_prefix(MODULE)?.strip_suffix(';'));
        for name in names {
            let folder = src.join(folder);
            let file = [
                folder.join(format!("{name}.rs")),
                folder.join(name).join("mod.rs"),
            ]
            .into_iter()
            .find(|path| path.exists())
            .unwrap_or_else(|| panic!("no file for module {name}"));
            seen += 1;
            if !std::fs::read_to_string(&file)
                .expect("module file")
                .starts_with("//!")
            {
                bare.push(file);
            }
        }
    }
    assert!(seen > 0, "no public modules found");
    assert!(bare.is_empty(), "modules without a doc line: {bare:?}");
}
