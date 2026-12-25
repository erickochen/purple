use super::*;

const HOSTS: [(&str, [&str; 2]); 2] = [
    ("web-1", ["web-1", "10.0.1.5"]),
    ("db-1", ["db-1", "10.0.2.10"]),
];

fn near(wanted: &str) -> Vec<String> {
    closest(wanted, HOSTS)
}

/// The aliases closest to `wanted` among hosts that have no address.
fn among(wanted: &str, aliases: &[&str]) -> Vec<String> {
    closest(wanted, aliases.iter().map(|a| (*a, [*a, ""])))
}

fn none_among(wanted: &str, aliases: &[&str]) -> bool {
    among(wanted, aliases).is_empty()
}

#[test]
fn one_wrong_missing_or_extra_character_finds_the_host() {
    for wanted in ["web-2", "web1", "web-11", "web_1", "wbe-1"] {
        assert_eq!(near(wanted), ["web-1"], "{wanted}");
    }
    assert_eq!(near("db1"), ["db-1"]);
}

#[test]
fn two_characters_swapped_count_as_one_edit() {
    assert_eq!(near("bd-1"), ["db-1"]);
    let chars = |s: &str| s.chars().collect::<Vec<char>>();
    assert_eq!(edit_distance(&chars("ab"), &chars("ba")), 1);
    assert_eq!(edit_distance(&chars("abcd"), &chars("badc")), 2);
}

#[test]
fn case_plays_no_part_on_either_side() {
    assert_eq!(near("WEB-1"), ["web-1"]);
    assert_eq!(near("Db-1"), ["db-1"]);
    assert_eq!(among("web-1", &["Web-1"]), ["Web-1"]);
    assert_eq!(among("web-2", &["WEB-1"]), ["WEB-1"]);
}

#[test]
fn a_longer_name_that_opens_or_closes_with_the_alias_finds_the_host() {
    assert_eq!(near("web-1.example.com"), ["web-1"]);
    assert_eq!(near("prod-web-1"), ["web-1"]);
}

#[test]
fn an_alias_inside_a_word_of_the_name_does_not_count() {
    assert_eq!(among("wrapper-1", &["app", "wrapper-2"]), ["wrapper-2"]);
    assert!(none_among("webserver", &["web", "ser", "ver"]));
    assert_eq!(among("app-1x", &["app"]), ["app"]);
}

#[test]
fn a_part_of_three_characters_finds_the_host_that_holds_it() {
    assert_eq!(near("web"), ["web-1"]);
    assert_eq!(among("rod", &["prod-1"]), ["prod-1"]);
    assert!(near("we").is_empty());
}

#[test]
fn an_address_finds_only_the_host_with_that_address() {
    assert_eq!(near("10.0.2.10"), ["db-1"]);
    assert!(near("10.0.2.11").is_empty());
    assert!(near("10.0.1.50").is_empty());
    assert!(near("10.0.2.1").is_empty());
    let hosts = [
        ("a", ["a", "10.0.1.50"]),
        ("b", ["b", "10.0.1.51"]),
        ("c", ["c", "10.0.1.52"]),
        ("target", ["target", "10.0.1.5"]),
    ];
    assert_eq!(closest("10.0.1.5", hosts), ["target"]);
}

#[test]
fn an_address_written_another_way_finds_its_host() {
    let six = [("six", ["six", "FE80:0:0:0:0:0:0:1"])];
    assert_eq!(closest("fe80::1", six), ["six"]);
    assert!(closest("fe80::2", six).is_empty());
    assert!(closest("fe80::11", six).is_empty());
}

#[test]
fn the_start_of_an_address_finds_the_hosts_in_that_range() {
    assert_eq!(near("10.0.1"), ["web-1"]);
    assert_eq!(near("10.0"), ["web-1", "db-1"]);
    assert!(near("0.1").is_empty());
}

#[test]
fn numbers_that_are_no_address_find_no_host_a_digit_away() {
    for wanted in ["10.0.2.300", "010.0.2.11", "10.0.2.100", "10"] {
        assert!(near(wanted).is_empty(), "{wanted}");
    }
}

#[test]
fn a_name_like_no_host_finds_nothing() {
    for wanted in ["zzz", "dev", "mailserver", "e", "1", "-", ""] {
        assert!(near(wanted).is_empty(), "{wanted}");
    }
    assert!(closest("", [("x", ["x", ""])]).is_empty());
}

#[test]
fn the_nearest_host_comes_first() {
    let hosts = ["server-10", "server-1", "server-2"];
    assert_eq!(
        among("servr-1", &hosts),
        ["server-1", "server-10", "server-2"]
    );
}

#[test]
fn a_host_one_edit_off_comes_before_the_hosts_that_hold_the_name() {
    let hosts = ["prod", "prod-web-11", "prod-web-2"];
    assert_eq!(
        among("prod-web-1", &hosts),
        ["prod-web-2", "prod-web-11", "prod"]
    );
}

#[test]
fn the_host_that_holds_the_name_most_closely_comes_first() {
    let hosts = ["app-12", "app-1", "app-2"];
    assert_eq!(among("app-", &hosts), ["app-1", "app-2", "app-12"]);
    let parts = ["web", "ser", "pro", "webserver-prod-1"];
    assert_eq!(among("webserver-prod", &parts), ["webserver-prod-1"]);
}

#[test]
fn a_host_with_that_very_name_comes_back_alone() {
    let hosts = ["web-10", "web-11", "web-2", "web-1"];
    assert_eq!(among("Web-1", &hosts), ["web-1"]);
}

#[test]
fn the_closer_of_the_two_names_of_a_host_counts() {
    let hosts = [("x", ["server-1", "server-12"]), ("y", ["server-2", ""])];
    assert_eq!(closest("server-1", hosts), ["x"]);
}

#[test]
fn an_alias_in_several_blocks_comes_back_once() {
    assert_eq!(
        among("web-2", &["web-1", "web-1", "web-3"]),
        ["web-1", "web-3"]
    );
}

#[test]
fn no_more_than_three_names_come_back() {
    let hosts = ["node-1", "node-2", "node-3", "node-4", "node-5"];
    assert_eq!(among("node-9", &hosts), ["node-1", "node-2", "node-3"]);
}

#[test]
fn a_name_of_one_or_two_characters_must_be_equal() {
    assert!(none_among("b", &["a"]));
    assert!(none_among("db", &["ab", "d1"]));
    assert_eq!(among("DB", &["db"]), ["db"]);
    assert!(none_among("a", &["zzzz"]));
}

#[test]
fn a_name_of_three_to_five_characters_may_be_one_edit_off() {
    assert_eq!(among("db1", &["db2"]), ["db2"]);
    assert_eq!(among("app1", &["app2"]), ["app2"]);
    assert_eq!(among("web-1", &["web-2"]), ["web-2"]);
    assert!(none_among("dev1", &["db-1"]));
    assert!(none_among("app1", &["api2"]));
    assert!(none_among("lb-02", &["db-01"]));
    assert!(none_among("app-1", &["api-2"]));
    assert!(none_among("web-1", &["dev-1"]));
}

#[test]
fn a_name_from_six_characters_may_be_two_edits_off_and_no_more() {
    assert_eq!(among("abcdef", &["abcdxy"]), ["abcdxy"]);
    assert!(none_among("abcdef", &["abcxyz"]));
    // Eight characters still allow two edits, not three.
    assert_eq!(among("abcdefgh", &["abcdefxy"]), ["abcdefxy"]);
    assert!(none_among("abcdefgh", &["abcdexyz"]));
}

#[test]
fn a_long_name_gets_one_more_edit_per_four_characters_up_to_four() {
    assert_eq!(among("abcdefghijkl", &["abcdefghixyz"]), ["abcdefghixyz"]);
    assert!(none_among("abcdefghijkl", &["abcdefghwxyz"]));
    let twenty = "abcdefghijklmnopqrst";
    assert_eq!(
        among(twenty, &["abcdefghijklmnopwxyz"]),
        ["abcdefghijklmnopwxyz"]
    );
    assert!(none_among(twenty, &["abcdefghijklmnovwxyz"]));
}

#[test]
fn the_shorter_of_two_names_sets_how_far_off_they_may_be() {
    // Two edits apart. Four characters allow one, six allow two.
    assert!(none_among("abcdef", &["abef"]));
    assert!(none_among("abef", &["abcdef"]));
}

#[test]
fn only_the_part_before_the_first_dot_may_differ() {
    let web = [("w", ["w", "web-1.example.com"])];
    assert_eq!(closest("web-2.example.com", web), ["w"]);
    assert!(closest("web-1.example.org", web).is_empty());
    let db = [("db-1", ["db-1", "db-1.example.com"])];
    assert!(closest("web-1.example.com", db).is_empty());
    let corp = [
        ("db1", ["db1", "db1.internal.corp.net"]),
        ("mq", ["mq", "mq.internal.corp.net"]),
    ];
    assert!(closest("api.internal.corp.net", corp).is_empty());
}

#[test]
fn a_name_of_128_characters_is_compared_and_a_longer_one_is_not() {
    let at_limit = "a".repeat(128);
    let over_limit = "a".repeat(129);
    assert_eq!(among(&at_limit, &[&at_limit.to_uppercase()]).len(), 1);
    assert!(none_among(&over_limit, &[&over_limit.to_uppercase()]));
    let holds_at_limit = format!("web{}", "a".repeat(125));
    let holds_over_limit = format!("web{}", "a".repeat(126));
    assert_eq!(among("web", &[&holds_at_limit]).len(), 1);
    assert!(none_among("web", &[&holds_over_limit]));
}

#[test]
fn odd_characters_do_no_harm() {
    for wanted in [
        "!web",
        "^$",
        "a\\ b",
        "\0",
        "\u{20AC}\u{20AC}\u{20AC}",
        "...",
        "a.",
    ] {
        let _ = near(wanted);
    }
    assert!(near("'web-1'").is_empty());
}

#[test]
fn the_distance_counts_single_character_edits() {
    let chars = |s: &str| s.chars().collect::<Vec<char>>();
    assert_eq!(edit_distance(&chars("kitten"), &chars("sitting")), 3);
    assert_eq!(edit_distance(&chars(""), &chars("abc")), 3);
    assert_eq!(edit_distance(&chars("abc"), &chars("")), 3);
    assert_eq!(edit_distance(&chars("abc"), &chars("abc")), 0);
}
