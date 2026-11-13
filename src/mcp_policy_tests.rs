use super::*;
use crate::snippet_impact::Severity;

const SEVERITIES: [Severity; 4] = [
    Severity::ReadOnly,
    Severity::WritesState,
    Severity::Elevated,
    Severity::Critical,
];

fn tags(pairs: &[(&str, Stand)]) -> Policy {
    let mut policy = Policy::default();
    for (tag, stand) in pairs {
        policy.tags.insert((*tag).to_string(), *stand);
    }
    policy
}

fn owned(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn stands_order_from_strictest() {
    assert!(Stand::Locked < Stand::Look);
    assert!(Stand::Look < Stand::Change);
    assert!(Stand::Change < Stand::Sudo);
    assert!(Stand::Sudo < Stand::All);
}

#[test]
fn stand_round_trips_through_its_file_value() {
    for stand in Stand::ALL {
        assert_eq!(Stand::parse(stand.as_str()), Some(stand));
    }
    assert_eq!(Stand::parse("LOOK"), None);
    assert_eq!(Stand::parse(""), None);
}

#[test]
fn free_range_per_stand() {
    assert_eq!(Stand::Locked.free_up_to(), Severity::ReadOnly);
    assert_eq!(Stand::Look.free_up_to(), Severity::ReadOnly);
    assert_eq!(Stand::Change.free_up_to(), Severity::WritesState);
    assert_eq!(Stand::Sudo.free_up_to(), Severity::Elevated);
    assert_eq!(Stand::All.free_up_to(), Severity::Critical);
}

#[test]
fn default_policy_is_look_unpaused_with_commands_logged() {
    let policy = Policy::default();
    assert_eq!(policy.default, Stand::Look);
    assert!(!policy.paused);
    assert!(policy.log_commands);
    assert!(policy.tags.is_empty());
}

#[test]
fn host_without_matching_tag_takes_the_default() {
    let policy = tags(&[("prod", Stand::Locked)]);
    assert_eq!(policy.stand_for(&owned(&["staging"])), (Stand::Look, None));
    assert_eq!(policy.stand_for(&[]), (Stand::Look, None));
}

#[test]
fn strictest_tag_wins() {
    let policy = tags(&[("prod", Stand::Locked), ("web", Stand::All)]);
    assert_eq!(
        policy.stand_for(&owned(&["web", "prod"])),
        (Stand::Locked, Some("prod".to_string()))
    );
}

#[test]
fn tag_match_is_exact() {
    let policy = tags(&[("prod", Stand::Locked)]);
    assert_eq!(
        policy.stand_for(&owned(&["production"])),
        (Stand::Look, None)
    );
    assert_eq!(policy.stand_for(&owned(&["Prod"])), (Stand::Look, None));
}

#[test]
fn reading_always_runs() {
    for stand in Stand::ALL {
        for paused in [false, true] {
            for flag in [false, true] {
                assert_eq!(
                    decide(stand, Severity::ReadOnly, paused, flag, false),
                    Outcome::Run
                );
            }
        }
    }
}

#[test]
fn every_stand_against_every_severity() {
    for stand in Stand::ALL {
        for severity in SEVERITIES {
            let got = decide(stand, severity, false, false, true);
            let want = if severity <= stand.free_up_to() {
                Outcome::Run
            } else if stand == Stand::Locked {
                Outcome::Deny(DenyReason::Locked)
            } else {
                Outcome::Ask
            };
            assert_eq!(got, want, "{stand:?} against {severity:?}");
        }
    }
}

#[test]
fn a_client_that_cannot_ask_is_denied() {
    assert_eq!(
        decide(Stand::Look, Severity::WritesState, false, false, false),
        Outcome::Deny(DenyReason::CannotAsk)
    );
}

#[test]
fn pause_denies_every_change() {
    assert_eq!(
        decide(Stand::All, Severity::WritesState, true, false, true),
        Outcome::Deny(DenyReason::Paused)
    );
}

#[test]
fn read_only_flag_denies_every_change() {
    assert_eq!(
        decide(Stand::All, Severity::Critical, false, true, true),
        Outcome::Deny(DenyReason::ReadOnlyFlag)
    );
}

#[test]
fn deny_reasons_have_stable_audit_values() {
    assert_eq!(DenyReason::Locked.as_str(), "locked");
    assert_eq!(DenyReason::Paused.as_str(), "paused");
    assert_eq!(DenyReason::ReadOnlyFlag.as_str(), "read-only mode");
    assert_eq!(DenyReason::CannotAsk.as_str(), "cannot ask");
}

#[test]
fn parses_a_full_file() {
    let content = "# comment\n\
        default = \"change\"\n\
        paused = true\n\
        log_commands = false\n\
        \n\
        [tags]\n\
        prod = \"locked\"\n\
        \"my tag\" = \"all\"  # trailing comment\n";
    let policy = parse(content).unwrap();
    assert_eq!(policy.default, Stand::Change);
    assert!(policy.paused);
    assert!(!policy.log_commands);
    assert_eq!(policy.tags.get("prod"), Some(&Stand::Locked));
    assert_eq!(policy.tags.get("my tag"), Some(&Stand::All));
}

#[test]
fn missing_keys_take_their_defaults() {
    assert_eq!(parse("").unwrap(), Policy::default());
    assert_eq!(parse("paused = true\n").unwrap().default, Stand::Look);
}

#[test]
fn rejects_what_it_does_not_understand() {
    assert!(parse("default = \"maybe\"\n").is_err());
    assert!(parse("paused = \"true\"\n").is_err());
    assert!(parse("default = look\n").is_err());
    assert!(parse("color = \"red\"\n").is_err());
    assert!(parse("[rules]\n").is_err());
    assert!(parse("just words\n").is_err());
    assert!(parse("[tags]\nprod = \"locked\" extra\n").is_err());
}

#[test]
fn serialize_then_parse_is_identity() {
    let mut policy = tags(&[("prod", Stand::Locked), ("a \"b\" \\c", Stand::Sudo)]);
    policy.default = Stand::All;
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
        "default = \"all\"\nnonsense\n",
        "[tags]\nprod = locked\n",
        "paused = \"true\"\n",
        "\u{feff}default = \"all\"\n",
    ];
    for content in broken {
        std::fs::write(&path, content).unwrap();
        let loaded = load(&path);
        assert!(loaded.unreadable, "{content:?}");
        assert_eq!(loaded.policy.default, Stand::Locked);
        assert!(loaded.policy.tags.is_empty());
    }
}

#[test]
fn a_path_that_is_not_a_file_locks_every_host() {
    let dir = tempfile::tempdir().unwrap();
    let loaded = load(dir.path());
    assert!(loaded.unreadable);
    assert_eq!(loaded.policy.default, Stand::Locked);
}

#[test]
fn save_then_load_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join("mcp-policy.toml");
    let policy = tags(&[("staging", Stand::Change)]);
    save(&path, &policy).unwrap();
    let loaded = load(&path);
    assert_eq!(loaded.policy, policy);
    assert!(!loaded.unreadable);
}

#[test]
fn a_tag_listed_twice_keeps_its_strictest_stand() {
    let policy = parse("[tags]\nprod = \"locked\"\nprod = \"all\"\n").unwrap();
    assert_eq!(policy.tags["prod"], Stand::Locked);
    let policy = parse("[tags]\nprod = \"all\"\nprod = \"look\"\n").unwrap();
    assert_eq!(policy.tags["prod"], Stand::Look);
}

#[test]
fn top_level_keys_listed_twice_keep_the_strictest_value() {
    let policy = parse("default = \"locked\"\ndefault = \"all\"\n").unwrap();
    assert_eq!(policy.default, Stand::Locked);
    let policy = parse("default = \"all\"\ndefault = \"change\"\n").unwrap();
    assert_eq!(policy.default, Stand::Change);
    let policy = parse("paused = true\npaused = false\n").unwrap();
    assert!(policy.paused);
}
