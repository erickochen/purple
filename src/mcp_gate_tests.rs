use super::*;
use serde_json::json;

fn fixture() -> std::path::PathBuf {
    std::path::PathBuf::from("tests/fixtures/mcp_test_config")
}

#[test]
fn read_tools_are_read_only() {
    for tool in ["list_hosts", "get_host", "list_containers"] {
        let verdict = verdict_for(tool, &json!({})).unwrap();
        assert_eq!(verdict.severity, Severity::ReadOnly);
        assert_eq!(verdict.category, None);
    }
}

#[test]
fn container_action_writes_state() {
    let verdict = verdict_for("container_action", &json!({})).unwrap();
    assert_eq!(verdict.severity, Severity::WritesState);
    assert_eq!(verdict.category, Some(Category::Service));
    assert_eq!(verdict.text, crate::messages::ai::VERDICT_CONTAINER_ACTION);
}

#[test]
fn a_reading_command_is_read_only() {
    for tool in ["run_command", "inspect"] {
        let verdict = verdict_for(tool, &json!({"command": "df -h"})).unwrap();
        assert_eq!(verdict.severity, Severity::ReadOnly);
        assert!(verdict.text.is_empty());
    }
}

#[test]
fn a_changing_command_carries_its_worst_finding() {
    let args = json!({"command": "sudo systemctl restart nginx"});
    let verdict = verdict_for("run_command", &args).unwrap();
    assert!(verdict.severity >= Severity::Elevated);
    assert!(verdict.category.is_some());
    assert!(!verdict.text.is_empty());
}

#[test]
fn an_unknown_command_is_never_read_only() {
    let args = json!({"command": "frobnicate --all"});
    let verdict = verdict_for("run_command", &args).unwrap();
    assert!(verdict.severity > Severity::ReadOnly);
}

#[test]
fn no_verdict_without_a_command_or_for_an_unknown_tool() {
    assert!(verdict_for("run_command", &json!({})).is_none());
    assert!(verdict_for("run_command", &json!({"command": 5})).is_none());
    assert!(verdict_for("no_such_tool", &json!({})).is_none());
}

#[test]
fn host_tags_joins_user_and_provider_tags() {
    let env = crate::runtime::env::Env::empty();
    let config = std::path::PathBuf::from("tests/fixtures/mcp_provider_tags_config");
    let tags = host_tags("tagged-1", &config, &env).unwrap();
    assert!(tags.contains(&"prod".to_string()));
    assert!(tags.contains(&"team:backend".to_string()));
}

#[test]
fn host_tags_is_none_for_an_unknown_host_or_config() {
    let env = crate::runtime::env::Env::empty();
    assert!(host_tags("nope", &fixture(), &env).is_none());
    let missing = std::path::PathBuf::from("/no/such/config");
    assert!(host_tags("web-1", &missing, &env).is_none());
}

#[test]
fn ask_state_is_stable_for_the_same_call() {
    let args = json!({"alias": "web-1", "command": "reboot"});
    assert_eq!(
        ask_state(b"key", "run_command", &args),
        ask_state(b"key", "run_command", &args)
    );
}

#[test]
fn ask_state_changes_with_tool_arguments_or_key() {
    let args = json!({"alias": "web-1", "command": "reboot"});
    let base = ask_state(b"key", "run_command", &args);
    let other_args = json!({"alias": "web-1", "command": "reboot -f"});
    assert_ne!(base, ask_state(b"key", "run_command", &other_args));
    assert_ne!(base, ask_state(b"key", "inspect", &args));
    assert_ne!(base, ask_state(b"other", "run_command", &args));
}

#[test]
fn ask_state_is_lowercase_hex_of_a_sha256() {
    let state = ask_state(b"key", "run_command", &json!({}));
    assert_eq!(state.len(), 64);
    let lower_hex = |c: char| c.is_ascii_hexdigit() && !c.is_uppercase();
    assert!(state.chars().all(lower_hex));
}

#[test]
fn a_command_that_is_not_a_known_read_counts_as_a_change() {
    for (tool, command) in [("run_command", "git checkout ."), ("inspect", "ls\nrm x")] {
        let args = serde_json::json!({"alias": "web-1", "command": command});
        let verdict = verdict_for(tool, &args).unwrap();
        assert!(verdict.severity > Severity::ReadOnly, "{command}");
    }
    let args = serde_json::json!({"alias": "web-1", "command": "git push"});
    let verdict = verdict_for("run_command", &args).unwrap();
    assert_eq!(verdict.severity, Severity::WritesState);
    assert_eq!(verdict.category, Some(Category::Unknown));
    let reason = messages::ai::not_read_form("git");
    assert_eq!(verdict.text, messages::ai::not_a_known_read(&[reason]));
}

#[test]
fn the_verdict_text_names_what_the_read_test_refused() {
    let text_for = |command: &str| {
        let args = serde_json::json!({"alias": "web-1", "command": command});
        verdict_for("inspect", &args).unwrap().text
    };
    let base = "purple cannot confirm that this only reads: ";
    assert_eq!(
        text_for("printf x"),
        format!("{base}printf is not on its list of reading commands")
    );
    assert_eq!(
        text_for("df -h 2>&1"),
        format!("{base}it uses a redirect other than > /dev/null or < file")
    );
    assert_eq!(
        text_for("ls $HOME"),
        format!("{base}it uses a $ or backtick expansion")
    );
    assert_eq!(
        text_for("df -h 2>&1 && test -f x && printf y"),
        format!(
            "{base}it uses a redirect other than > /dev/null or < file; \
             test is not on its list of reading commands; \
             printf is not on its list of reading commands"
        )
    );
    let texts = [
        text_for("ls\tx\u{7}"),
        text_for("ls a\\b"),
        text_for("ls {a,b}"),
        text_for("ls & df"),
        text_for("ls # x"),
        text_for("ls 'open"),
        text_for("ls |"),
    ];
    for text in texts {
        assert!(text.starts_with(base), "{text}");
        assert!(text.contains("it uses "), "{text}");
    }
}

#[test]
fn a_known_read_stays_read_only() {
    let args = serde_json::json!({"alias": "web-1", "command": "df -h | sort"});
    assert_eq!(
        verdict_for("inspect", &args).unwrap().severity,
        Severity::ReadOnly
    );
}
