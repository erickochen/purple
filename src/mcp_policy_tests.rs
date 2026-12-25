use super::*;
use crate::snippet_impact::Severity;

const SEVERITIES: [Severity; 4] = [
    Severity::ReadOnly,
    Severity::WritesState,
    Severity::Elevated,
    Severity::Critical,
];

fn tags(pairs: &[(&str, Limit)]) -> Policy {
    let mut policy = Policy::default();
    for (tag, limit) in pairs {
        policy.tags.insert((*tag).to_string(), *limit);
    }
    policy
}

fn owned(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn limits_order_from_strictest() {
    assert!(Limit::ReadOnly < Limit::AskAlways);
    assert!(Limit::AskAlways < Limit::NeverAsk);
}

#[test]
fn a_limit_name_from_an_older_file_is_not_a_limit() {
    assert_eq!(Limit::parse("ask-if-risky"), None);
    assert_eq!(Limit::parse("ask-if-destructive"), None);
    assert!(parse("default = \"ask-if-risky\"\n").is_err());
}

#[test]
fn limit_round_trips_through_its_file_value() {
    for limit in Limit::ALL {
        assert_eq!(Limit::parse(limit.as_str()), Some(limit));
    }
    assert_eq!(Limit::parse("ASK-ALWAYS"), None);
    assert_eq!(Limit::parse("look"), None);
    assert_eq!(Limit::parse(""), None);
}

#[test]
fn default_policy_asks_always_unpaused_with_commands_logged() {
    let policy = Policy::default();
    assert_eq!(policy.default, Limit::AskAlways);
    assert!(!policy.paused);
    assert!(policy.log_commands);
    assert!(policy.tags.is_empty());
}

#[test]
fn host_without_matching_tag_takes_the_default() {
    let policy = tags(&[("prod", Limit::ReadOnly)]);
    assert_eq!(
        policy.limit_for(&owned(&["staging"])),
        (Limit::AskAlways, None)
    );
    assert_eq!(policy.limit_for(&[]), (Limit::AskAlways, None));
}

#[test]
fn a_possible_tag_counts_only_when_it_is_stricter() {
    let policy = tags(&[
        ("web", Limit::AskAlways),
        ("prod", Limit::ReadOnly),
        ("lab", Limit::NeverAsk),
    ]);
    let host = |certain: &[&str], possible: &[&str]| HostTags {
        certain: owned(certain),
        possible: owned(possible),
    };
    assert_eq!(
        policy.limit_for_host(&host(&["web"], &["prod"])),
        (Limit::ReadOnly, Some("prod".to_string()))
    );
    assert_eq!(
        policy.limit_for_host(&host(&["web"], &["lab"])),
        (Limit::AskAlways, Some("web".to_string()))
    );
    // A looser possible tag never replaces the default.
    assert_eq!(
        policy.limit_for_host(&host(&[], &["lab"])),
        (Limit::AskAlways, None)
    );
    assert!(host(&["web"], &["lab"]).carries("lab"));
    assert!(!host(&["web"], &["lab"]).carries("we"));
}

#[test]
fn strictest_tag_wins() {
    let policy = tags(&[("prod", Limit::ReadOnly), ("web", Limit::NeverAsk)]);
    assert_eq!(
        policy.limit_for(&owned(&["web", "prod"])),
        (Limit::ReadOnly, Some("prod".to_string()))
    );
}

#[test]
fn tag_match_is_exact() {
    let policy = tags(&[("prod", Limit::ReadOnly)]);
    assert_eq!(
        policy.limit_for(&owned(&["production"])),
        (Limit::AskAlways, None)
    );
    assert_eq!(
        policy.limit_for(&owned(&["Prod"])),
        (Limit::AskAlways, None)
    );
}

#[test]
fn reading_always_runs() {
    for limit in Limit::ALL {
        for paused in [false, true] {
            for flag in [false, true] {
                assert_eq!(
                    decide(limit, Severity::ReadOnly, paused, flag, false),
                    Outcome::Run
                );
            }
        }
    }
}

#[test]
fn a_change_of_any_severity_follows_the_limit_alone() {
    for limit in Limit::ALL {
        for severity in SEVERITIES {
            if severity == Severity::ReadOnly {
                continue;
            }
            let got = decide(limit, severity, false, false, true);
            let want = match limit {
                Limit::NeverAsk => Outcome::Run,
                Limit::ReadOnly => Outcome::Deny(DenyReason::ReadOnlyLimit),
                Limit::AskAlways => Outcome::Ask,
            };
            assert_eq!(got, want, "{limit:?} against {severity:?}");
            assert_eq!(
                decide(limit, severity, false, false, false),
                match want {
                    Outcome::Ask => Outcome::Deny(DenyReason::CannotAsk),
                    other => other,
                },
                "{limit:?} against {severity:?} without a client question"
            );
        }
    }
}

#[test]
fn a_client_that_cannot_ask_is_denied() {
    assert_eq!(
        decide(Limit::AskAlways, Severity::WritesState, false, false, false),
        Outcome::Deny(DenyReason::CannotAsk)
    );
}

#[test]
fn pause_denies_every_change() {
    assert_eq!(
        decide(Limit::NeverAsk, Severity::WritesState, true, false, true),
        Outcome::Deny(DenyReason::Paused)
    );
}

#[test]
fn read_only_flag_denies_every_change() {
    assert_eq!(
        decide(Limit::NeverAsk, Severity::Critical, false, true, true),
        Outcome::Deny(DenyReason::ReadOnlyFlag)
    );
}

#[test]
fn deny_reasons_have_stable_audit_values() {
    assert_eq!(DenyReason::ReadOnlyLimit.as_str(), "read-only limit");
    assert_eq!(DenyReason::Paused.as_str(), "paused");
    assert_eq!(DenyReason::ReadOnlyFlag.as_str(), "read-only mode");
    assert_eq!(DenyReason::CannotAsk.as_str(), "cannot ask");
}

#[test]
fn parses_a_full_file() {
    let content = "# comment\n\
        default = \"never-ask\"\n\
        paused = true\n\
        log_commands = false\n\
        \n\
        [tags]\n\
        prod = \"read-only\"\n\
        \"my tag\" = \"never-ask\"  # trailing comment\n";
    let policy = parse(content).unwrap();
    assert_eq!(policy.default, Limit::NeverAsk);
    assert!(policy.paused);
    assert!(!policy.log_commands);
    assert_eq!(policy.tags.get("prod"), Some(&Limit::ReadOnly));
    assert_eq!(policy.tags.get("my tag"), Some(&Limit::NeverAsk));
}

#[test]
fn missing_keys_take_their_defaults() {
    assert_eq!(parse("").unwrap(), Policy::default());
    assert_eq!(parse("paused = true\n").unwrap().default, Limit::AskAlways);
}

#[test]
fn rejects_what_it_cannot_read() {
    assert!(parse("default = \"maybe\"\n").is_err());
    assert!(parse("paused = \"true\"\n").is_err());
    assert!(parse("default = ask-always\n").is_err());
    assert!(parse("color = \"red\"\n").is_err());
    assert!(parse("[rules]\n").is_err());
    assert!(parse("just words\n").is_err());
    assert!(parse("[tags]\nprod = \"read-only\" extra\n").is_err());
}

#[test]
fn serialize_then_parse_is_identity() {
    let mut policy = tags(&[("prod", Limit::ReadOnly), ("a \"b\" \\c", Limit::AskAlways)]);
    policy.default = Limit::NeverAsk;
    policy.paused = true;
    policy.log_commands = false;
    assert_eq!(parse(&serialize(&policy)).unwrap(), policy);
}

#[test]
fn missing_file_loads_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let loaded = load(&dir.path().join("mcp-policy.toml"));
    assert_eq!(loaded.policy, Policy::default());
    assert!(!loaded.unreadable);
}

#[test]
fn a_file_that_cannot_be_used_locks_every_host() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mcp-policy.toml");
    let broken = [
        "default = \"never-ask\"\nnonsense\n",
        "[tags]\nprod = read-only\n",
        "default = \"locked\"\n",
        "paused = \"true\"\n",
        "\u{feff}default = \"never-ask\"\n",
    ];
    for content in broken {
        std::fs::write(&path, content).unwrap();
        let loaded = load(&path);
        assert!(loaded.unreadable, "{content:?}");
        assert_eq!(loaded.policy.default, Limit::ReadOnly);
        assert!(loaded.policy.tags.is_empty());
    }
}

#[test]
fn a_path_that_is_not_a_file_locks_every_host() {
    let dir = tempfile::tempdir().unwrap();
    let loaded = load(dir.path());
    assert!(loaded.unreadable);
    assert_eq!(loaded.policy.default, Limit::ReadOnly);
}

#[test]
fn save_then_load_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join("mcp-policy.toml");
    let policy = tags(&[("staging", Limit::NeverAsk)]);
    save(&path, &policy).unwrap();
    let loaded = load(&path);
    assert_eq!(loaded.policy, policy);
    assert!(!loaded.unreadable);
}

#[test]
fn a_tag_listed_twice_keeps_its_strictest_limit() {
    let policy = parse("[tags]\nprod = \"read-only\"\nprod = \"never-ask\"\n").unwrap();
    assert_eq!(policy.tags["prod"], Limit::ReadOnly);
    let policy = parse("[tags]\nprod = \"never-ask\"\nprod = \"ask-always\"\n").unwrap();
    assert_eq!(policy.tags["prod"], Limit::AskAlways);
}

#[test]
fn top_level_keys_listed_twice_keep_the_strictest_value() {
    let policy = parse("default = \"read-only\"\ndefault = \"never-ask\"\n").unwrap();
    assert_eq!(policy.default, Limit::ReadOnly);
    let policy = parse("default = \"never-ask\"\ndefault = \"ask-always\"\n").unwrap();
    assert_eq!(policy.default, Limit::AskAlways);
    let policy = parse("paused = true\npaused = false\n").unwrap();
    assert!(policy.paused);
}

#[test]
fn the_tags_of_an_alias_count_under_every_way_to_quote_it() {
    for written in ["web", "\"web\"", "'web'", "w\"e\"b"] {
        let content =
            format!("Host {written}\n  # purple:tags edge\n\nHost web\n  HostName 10.0.0.7\n");
        let config = crate::ssh_config::model::SshConfigFile {
            elements: crate::ssh_config::model::SshConfigFile::parse_content(&content),
            path: std::path::PathBuf::from("/nonexistent/purple/config"),
            crlf: false,
            bom: false,
        };
        let entries = config.host_entries();
        let tags = HostTags::of_alias(&entries, "web").expect("the host");
        assert!(tags.certain.contains(&"edge".to_string()), "{written}");
    }
}
