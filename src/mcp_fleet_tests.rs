use super::*;
use serde_json::json;

fn known() -> Vec<KnownHost<'static>> {
    vec![
        KnownHost {
            alias: "web-1",
            tags: vec!["prod", "web"],
        },
        KnownHost {
            alias: "web-2",
            tags: vec!["prod", "web"],
        },
        KnownHost {
            alias: "db-1",
            tags: vec!["prod", "database"],
        },
        KnownHost {
            alias: "dev-1",
            tags: vec!["preprod"],
        },
    ]
}

fn picked(args: serde_json::Value) -> Result<Vec<String>, SelectError> {
    resolve(&selection_of(&args)?, &known())
}

#[test]
fn a_list_keeps_its_order_and_counts_a_repeat_once() {
    let hosts = picked(json!({"aliases": ["db-1", "web-1", "db-1"]}));
    assert_eq!(hosts.unwrap(), ["db-1", "web-1"]);
}

#[test]
fn a_tag_selects_the_hosts_that_carry_exactly_that_tag() {
    let hosts = picked(json!({"tag": "prod"})).unwrap();
    assert_eq!(hosts, ["web-1", "web-2", "db-1"]);
}

#[test]
fn a_tag_that_is_only_part_of_another_selects_nothing() {
    let none = picked(json!({"tag": "prod"})).unwrap();
    assert!(!none.contains(&"dev-1".to_string()));
    let missed = picked(json!({"tag": "pro"}));
    assert_eq!(missed, Err(SelectError::TagWithoutHosts("pro".into())));
    let cased = picked(json!({"tag": "Prod"}));
    assert_eq!(cased, Err(SelectError::TagWithoutHosts("Prod".into())));
}

#[test]
fn both_or_neither_is_refused() {
    let both = picked(json!({"aliases": ["web-1"], "tag": "prod"}));
    assert_eq!(both, Err(SelectError::PickOne));
    assert_eq!(picked(json!({})), Err(SelectError::PickOne));
    assert_eq!(picked(json!({"tag": ""})), Err(SelectError::PickOne));
}

#[test]
fn a_list_must_hold_names() {
    for bad in [json!([]), json!("web-1"), json!([1]), json!([""])] {
        let got = picked(json!({"aliases": bad}));
        assert_eq!(got, Err(SelectError::EmptyAliases));
    }
}

#[test]
fn an_unknown_alias_refuses_the_whole_list() {
    let got = picked(json!({"aliases": ["web-1", "nope"]}));
    assert_eq!(got, Err(SelectError::UnknownAlias("nope".into())));
}

#[test]
fn a_set_over_the_maximum_is_refused_with_its_size() {
    let names: Vec<String> = (0..=MAX_HOSTS_PER_CALL).map(|n| format!("h{n}")).collect();
    let many: Vec<KnownHost> = names
        .iter()
        .map(|name| KnownHost {
            alias: name,
            tags: vec!["all"],
        })
        .collect();
    let got = resolve(&Selection::Tag("all".into()), &many);
    assert_eq!(got, Err(SelectError::TooMany(MAX_HOSTS_PER_CALL + 1)));
    let fits = resolve(&Selection::Tag("all".into()), &many[1..]);
    assert_eq!(fits.unwrap().len(), MAX_HOSTS_PER_CALL);
}

fn ran(alias: &str, exit: i32, stdout: &str) -> HostResult {
    HostResult {
        alias: alias.to_string(),
        outcome: HostOutcome::Ran {
            exit,
            stdout: stdout.to_string(),
            stderr: String::new(),
        },
        ms: 5,
    }
}

fn with(alias: &str, outcome: HostOutcome) -> HostResult {
    HostResult {
        alias: alias.to_string(),
        outcome,
        ms: 0,
    }
}

#[test]
fn hosts_with_the_same_answer_share_a_group() {
    let results = [
        ran("a", 3, "inactive\n"),
        ran("b", 0, "active\n"),
        ran("c", 0, "active\n"),
    ];
    let got = answer(&results);
    assert_eq!(got["hosts"], 3);
    assert_eq!(got["ran"], 3);
    let groups = got["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    // The largest group leads.
    assert_eq!(groups[0]["aliases"], json!(["b", "c"]));
    assert_eq!(groups[0]["exit_code"], 0);
    assert_eq!(groups[0]["stdout"], "active\n");
    assert_eq!(groups[0]["stdout_truncated"], false);
    assert_eq!(groups[1]["aliases"], json!(["a"]));
}

#[test]
fn groups_of_one_size_keep_the_order_of_the_set() {
    let results = [ran("a", 0, "1"), ran("b", 0, "2"), ran("c", 0, "3")];
    let got = answer(&results);
    let firsts: Vec<&str> = got["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|group| group["aliases"][0].as_str().unwrap())
        .collect();
    assert_eq!(firsts, ["a", "b", "c"]);
}

#[test]
fn nothing_is_trimmed_before_the_comparison() {
    let got = answer(&[ran("a", 0, "up"), ran("b", 0, "up\n")]);
    assert_eq!(got["groups"].as_array().unwrap().len(), 2);
}

#[test]
fn a_host_that_was_not_reached_stands_apart() {
    let transport = HostOutcome::Ran {
        exit: 255,
        stdout: String::new(),
        stderr: "ssh: connect to host a port 22: Connection refused\n".into(),
    };
    let dropped = HostOutcome::Ran {
        exit: 255,
        stdout: "the output so far\n".into(),
        stderr: "Connection to 127.0.0.1 closed by remote host.\r\n".into(),
    };
    let results = [
        with("a", transport),
        with("b", HostOutcome::Failed("SSH command timed out".into())),
        with("c", HostOutcome::NotRun),
        with("d", dropped),
        ran("e", 0, "ok"),
    ];
    let got = answer(&results);
    assert_eq!(got["hosts"], 5);
    assert_eq!(got["ran"], 1);
    let unreachable = got["unreachable"].as_array().unwrap();
    assert_eq!(unreachable[0]["alias"], "a");
    assert!(
        unreachable[0]["error"]
            .as_str()
            .unwrap()
            .contains("refused")
    );
    assert_eq!(unreachable[1]["error"], "SSH command timed out");
    let lost = crate::messages::ai::FLEET_CONNECTION_LOST;
    assert_eq!(unreachable[2], json!({"alias": "d", "error": lost}));
    assert_eq!(got["not_run"], json!(["c"]));
}

#[test]
fn a_long_stream_is_cut_as_in_inspect() {
    let long = "x".repeat(crate::mcp_output::RESULT_MAX_BYTES + 1);
    let got = answer(&[ran("a", 0, &long)]);
    assert_eq!(got["groups"][0]["stdout_truncated"], true);
}

#[test]
fn groups_past_the_answer_size_keep_their_hosts_and_lose_their_output() {
    let stream = crate::mcp_output::RESULT_MAX_BYTES;
    let fitting = FLEET_RESULT_MAX_BYTES / stream;
    let results: Vec<HostResult> = (0..=fitting)
        .map(|n| ran(&format!("h{n}"), 0, &n.to_string().repeat(stream)[..stream]))
        .collect();
    let got = answer(&results);
    let groups = got["groups"].as_array().unwrap();
    assert_eq!(groups.len(), fitting + 1);
    assert!(groups[fitting - 1].get("stdout").is_some());
    let last = &groups[fitting];
    assert_eq!(last["output_omitted"], true);
    assert_eq!(last["exit_code"], 0);
    assert!(last.get("stdout").is_none());
    assert_eq!(got["ran"], fitting + 1);
}

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::mcp_run::{RunFailure, RunOutput};

/// A stop flag nobody sets.
static NEVER_STOPPED: AtomicBool = AtomicBool::new(false);

fn limits(timeout_secs: u64) -> RunLimits<'static> {
    RunLimits {
        timeout_secs,
        stop: &NEVER_STOPPED,
    }
}

/// A run of `uptime` that ends at `budget` from now.
fn run_for(budget: Duration, runner: Runner) -> FleetRun<'static> {
    FleetRun {
        config_path: Path::new("/cfg"),
        command: "uptime",
        deadline: Instant::now() + budget,
        stop: &NEVER_STOPPED,
        runner,
    }
}

fn names(count: usize) -> Vec<String> {
    (0..count).map(|n| format!("h{n}")).collect()
}

/// A run whose results are only read at the end.
fn run_quietly(hosts: &[String], secs: u64, runner: Runner) -> Vec<HostResult> {
    let config = Path::new("/cfg");
    run_all(hosts, config, "uptime", &limits(secs), runner, |_| ())
}

/// [`run_quietly`] with all workers and a budget that is no whole number of
/// seconds.
fn run_briefly(hosts: &[String], budget: Duration, runner: Runner) -> Vec<HostResult> {
    run_on(MAX_PARALLEL_HOSTS, hosts, &run_for(budget, runner), |_| ())
}

fn echo_alias(alias: &str, _: &Path, command: &str, _: &RunLimits) -> RunOutput {
    Ok((0, format!("{alias}: {command}"), String::new()))
}

#[test]
fn every_host_runs_and_the_results_keep_the_order_of_the_set() {
    let hosts = names(45);
    let results = run_quietly(&hosts, 30, echo_alias);
    let order: Vec<&str> = results.iter().map(|r| r.alias.as_str()).collect();
    assert_eq!(order, hosts.iter().map(String::as_str).collect::<Vec<_>>());
    let third = HostOutcome::Ran {
        exit: 0,
        stdout: "h2: uptime".into(),
        stderr: String::new(),
    };
    assert_eq!(results[2].outcome, third);
}

static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

/// How long a host waits for a second one. Far more than a loaded machine
/// needs to start a thread.
const PEER_WAIT: Duration = Duration::from_secs(10);

/// How often a waiting host looks for the second one.
const PEER_POLL: Duration = Duration::from_millis(1);

/// Keeps hosts active long enough for a missing cap to show.
const HOLD: Duration = Duration::from_millis(20);

fn counting(_: &str, _: &Path, _: &str, _: &RunLimits) -> RunOutput {
    let now = ACTIVE.fetch_add(1, Ordering::SeqCst) + 1;
    PEAK.fetch_max(now, Ordering::SeqCst);
    let started = Instant::now();
    while PEAK.load(Ordering::SeqCst) < 2 && started.elapsed() < PEER_WAIT {
        std::thread::sleep(PEER_POLL);
    }
    std::thread::sleep(HOLD);
    ACTIVE.fetch_sub(1, Ordering::SeqCst);
    Ok((0, String::new(), String::new()))
}

#[test]
fn no_more_hosts_run_at_once_than_the_parallel_maximum() {
    let hosts = names(MAX_PARALLEL_HOSTS * 3);
    run_quietly(&hosts, 30, counting);
    let peak = PEAK.load(Ordering::SeqCst);
    assert!(peak > 1, "hosts ran one by one");
    assert!(peak <= MAX_PARALLEL_HOSTS, "{peak} at once");
}

fn slow(_: &str, _: &Path, _: &str, _: &RunLimits) -> RunOutput {
    std::thread::sleep(Duration::from_millis(150));
    Ok((0, String::new(), String::new()))
}

#[test]
fn a_host_the_time_did_not_reach_is_not_run() {
    let hosts = names(MAX_PARALLEL_HOSTS + 5);
    let budget = Duration::from_millis(50);
    let results = run_briefly(&hosts, budget, slow);
    assert!(results.iter().all(|r| matches!(
        r.outcome,
        HostOutcome::NotRun | HostOutcome::Ran { exit: 0, .. }
    )));
    let not_run = results
        .iter()
        .filter(|r| r.outcome == HostOutcome::NotRun)
        .count();
    // At least: a worker that starts late leaves more hosts not run.
    assert!(not_run >= 5, "{not_run} not run");
    assert_eq!(results.last().unwrap().outcome, HostOutcome::NotRun);
}

fn unreachable_runner(alias: &str, _: &Path, _: &str, _: &RunLimits) -> RunOutput {
    panic!("{alias} ran after the time was up")
}

#[test]
fn no_host_runs_when_the_time_is_already_up() {
    let hosts = names(3);
    let results = run_quietly(&hosts, 0, unreachable_runner);
    let order: Vec<&str> = results.iter().map(|r| r.alias.as_str()).collect();
    assert_eq!(order, ["h0", "h1", "h2"]);
    assert!(results.iter().all(|r| r.outcome == HostOutcome::NotRun));
}

#[test]
fn a_host_gets_the_seconds_that_are_left_rounded_up() {
    assert_eq!(host_timeout_secs(Duration::from_millis(300)), 1);
    assert_eq!(host_timeout_secs(Duration::from_millis(29_900)), 30);
    assert_eq!(host_timeout_secs(Duration::from_secs(300)), 300);
    assert_eq!(host_timeout_secs(Duration::from_secs(2)), 2);
}

fn using_its_timeout(_: &str, _: &Path, _: &str, limits: &RunLimits) -> RunOutput {
    let secs = limits.timeout_secs;
    std::thread::sleep(Duration::from_secs(secs));
    Err(RunFailure::Timeout { secs })
}

#[test]
fn a_host_after_one_that_used_its_whole_timeout_is_not_run() {
    let hosts = names(MAX_PARALLEL_HOSTS + 5);
    // Not a whole number of seconds, so the timeout has to be rounded.
    let budget = Duration::from_millis(1500);
    let results = run_briefly(&hosts, budget, using_its_timeout);
    let second_wave = &results[MAX_PARALLEL_HOSTS..];
    assert!(
        second_wave.iter().all(|r| r.outcome == HostOutcome::NotRun),
        "{second_wave:?}"
    );
}

fn giving_up(_: &str, _: &Path, _: &str, _: &RunLimits) -> RunOutput {
    Err(RunFailure::Start("SSH command timed out".into()))
}

#[test]
fn a_runner_that_gives_up_leaves_its_text() {
    let hosts = names(1);
    let results = run_quietly(&hosts, 5, giving_up);
    let expected = HostOutcome::Failed("SSH command timed out".into());
    assert_eq!(results[0].outcome, expected);
}

/// Hosts over the number that runs at once, for the tests of a stop.
const WAITING_HOSTS: usize = 5;

static STOPPED_HALFWAY: AtomicBool = AtomicBool::new(false);
static RUNNING_AT_THE_STOP: AtomicUsize = AtomicUsize::new(0);

/// Each host runs until the call is stopped. The last one that fits at once
/// stops it, so every worker holds a host by then.
fn stopped_once_all_run(_: &str, _: &Path, _: &str, limits: &RunLimits) -> RunOutput {
    if RUNNING_AT_THE_STOP.fetch_add(1, Ordering::SeqCst) + 1 == MAX_PARALLEL_HOSTS {
        STOPPED_HALFWAY.store(true, Ordering::SeqCst);
    }
    let started = Instant::now();
    while !limits.stop.load(Ordering::SeqCst) {
        if started.elapsed() > PEER_WAIT {
            let secs = PEER_WAIT.as_secs();
            return Err(RunFailure::Timeout { secs });
        }
        std::thread::sleep(PEER_POLL);
    }
    Err(RunFailure::Stopped { started: true })
}

#[test]
fn a_stop_ends_the_running_hosts_and_starts_no_other() {
    let hosts = names(MAX_PARALLEL_HOSTS + WAITING_HOSTS);
    let limits = RunLimits {
        timeout_secs: PEER_WAIT.as_secs() * 3,
        stop: &STOPPED_HALFWAY,
    };
    let mut seen: Vec<String> = Vec::new();
    let results = run_all(
        &hosts,
        Path::new("/cfg"),
        "uptime",
        &limits,
        stopped_once_all_run,
        |result| seen.push(result.alias.clone()),
    );
    let (running, waiting) = results.split_at(MAX_PARALLEL_HOSTS);
    assert!(
        running.iter().all(|r| r.outcome == HostOutcome::Stopped),
        "{running:?}"
    );
    assert_eq!(waiting.len(), WAITING_HOSTS);
    assert!(
        waiting.iter().all(|r| r.outcome == HostOutcome::NotStarted),
        "{waiting:?}"
    );
    assert_eq!(
        RUNNING_AT_THE_STOP.load(Ordering::SeqCst),
        MAX_PARALLEL_HOSTS
    );
    seen.sort();
    let mut expected = hosts;
    expected.sort();
    assert_eq!(seen, expected);
}

#[test]
fn no_host_starts_when_the_call_is_stopped_already() {
    static STOPPED: AtomicBool = AtomicBool::new(true);
    // A stop goes before the time, so a budget of nothing changes no outcome.
    for timeout_secs in [0, 30] {
        let limits = RunLimits {
            timeout_secs,
            stop: &STOPPED,
        };
        let config = Path::new("/cfg");
        let results = run_all(
            &names(3),
            config,
            "uptime",
            &limits,
            unreachable_runner,
            |_| (),
        );
        assert_eq!(results.len(), 3);
        for result in &results {
            assert_eq!(result.outcome, HostOutcome::NotStarted, "{timeout_secs}");
        }
    }
}

fn stopped_before_ssh(_: &str, _: &Path, _: &str, _: &RunLimits) -> RunOutput {
    Err(RunFailure::Stopped { started: false })
}

#[test]
fn a_host_whose_ssh_did_not_start_counts_as_not_started() {
    let results = run_quietly(&names(1), 30, stopped_before_ssh);
    assert_eq!(results[0].outcome, HostOutcome::NotStarted);
}

#[test]
fn hosts_of_a_stopped_call_stand_under_not_run() {
    let got = answer(&[
        ran("a", 0, "up"),
        with("b", HostOutcome::Stopped),
        with("c", HostOutcome::NotStarted),
        with("d", HostOutcome::NotRun),
    ]);
    assert_eq!(got["hosts"], 4);
    assert_eq!(got["ran"], 1);
    assert_eq!(got["not_run"], json!(["b", "c", "d"]));
    assert_eq!(got["unreachable"], json!([]));
}

fn panics_on_h1(alias: &str, config: &Path, command: &str, limits: &RunLimits) -> RunOutput {
    assert_ne!(alias, "h1", "this host panics");
    echo_alias(alias, config, command, limits)
}

#[test]
fn a_runner_that_panics_costs_only_its_own_host() {
    // More hosts than workers, so the worker that caught the panic goes on.
    let hosts = names(MAX_PARALLEL_HOSTS * 2);
    let results = run_quietly(&hosts, 30, panics_on_h1);
    assert_eq!(results.len(), hosts.len());
    for (result, host) in results.iter().zip(&hosts) {
        assert_eq!(&result.alias, host);
        if host == "h1" {
            let text = crate::messages::ai::FLEET_HOST_PANICKED;
            assert_eq!(result.outcome, HostOutcome::Failed(text.into()));
        } else {
            assert!(matches!(result.outcome, HostOutcome::Ran { exit: 0, .. }));
        }
    }
}

#[test]
fn the_callback_gets_every_host_once() {
    let hosts = names(45);
    let mut seen: Vec<String> = Vec::new();
    run_all(
        &hosts,
        Path::new("/cfg"),
        "uptime",
        &limits(30),
        echo_alias,
        |result| seen.push(result.alias.clone()),
    );
    seen.sort();
    let mut expected = hosts;
    expected.sort();
    assert_eq!(seen, expected);
}

/// Set once the callback has seen `h0`.
static H0_SEEN: AtomicUsize = AtomicUsize::new(0);

/// `h1` exits with 0 only when the callback saw `h0` while `h1` still ran.
fn h1_waits_for_the_callback(alias: &str, _: &Path, _: &str, _: &RunLimits) -> RunOutput {
    let started = Instant::now();
    while alias == "h1" && H0_SEEN.load(Ordering::SeqCst) == 0 {
        if started.elapsed() > PEER_WAIT {
            return Ok((1, String::new(), String::new()));
        }
        std::thread::sleep(PEER_POLL);
    }
    Ok((0, String::new(), String::new()))
}

#[test]
fn the_callback_gets_a_host_while_others_still_run() {
    let results = run_all(
        &names(2),
        Path::new("/cfg"),
        "uptime",
        &limits(PEER_WAIT.as_secs() * 3),
        h1_waits_for_the_callback,
        |result| {
            if result.alias == "h0" {
                H0_SEEN.store(1, Ordering::SeqCst);
            }
        },
    );
    assert!(matches!(
        results[1].outcome,
        HostOutcome::Ran { exit: 0, .. }
    ));
}

#[test]
fn a_run_without_one_worker_reports_every_host() {
    let hosts = names(3);
    let mut seen: Vec<String> = Vec::new();
    let no_workers = 0;
    let run = run_for(Duration::from_secs(5), unreachable_runner);
    let results = run_on(no_workers, &hosts, &run, |result| {
        seen.push(result.alias.clone());
    });
    assert_eq!(seen, hosts);
    assert_eq!(results.len(), hosts.len());
    assert!(results.iter().all(|r| r.outcome == HostOutcome::NoWorker));
}

#[test]
fn a_255_without_a_connection_error_is_a_group() {
    // A command with output, one a signal ended and one with its own error.
    for host in [
        ran("a", 255, "said this"),
        ran("a", 255, ""),
        refused("a", "own error text\n"),
    ] {
        let got = answer(&[host]);
        assert_eq!(got["ran"], 1);
        assert_eq!(got["groups"][0]["exit_code"], 255);
        assert_eq!(got["unreachable"], json!([]));
    }
}

#[test]
fn a_tag_counts_an_alias_the_config_holds_twice_once() {
    let host = || KnownHost {
        alias: "web-1",
        tags: vec!["prod"],
    };
    let got = resolve(&Selection::Tag("prod".into()), &[host(), host()]);
    assert_eq!(got.unwrap(), ["web-1"]);
}

/// A result of a command that filled `stdout` and `stderr`.
fn with_streams(alias: &str, stdout: String, stderr: String) -> HostResult {
    with(
        alias,
        HostOutcome::Ran {
            exit: 0,
            stdout,
            stderr,
        },
    )
}

#[test]
fn a_cut_stream_takes_its_marker_from_the_answer_size_too() {
    let max = crate::mcp_output::RESULT_MAX_BYTES;
    let fitting = FLEET_RESULT_MAX_BYTES / max;
    let results: Vec<HostResult> = (0..fitting)
        .map(|n| ran(&format!("h{n}"), 0, &n.to_string().repeat(max + 1)))
        .collect();
    let got = answer(&results);
    let groups = got["groups"].as_array().unwrap();
    assert_eq!(groups[fitting - 2]["stdout_truncated"], true);
    assert_eq!(groups[fitting - 1]["output_omitted"], true);
}

#[test]
fn no_group_keeps_output_after_one_that_did_not_fit() {
    let max = crate::mcp_output::RESULT_MAX_BYTES;
    let full = |letter: &str| letter.repeat(max);
    let results = [
        ran("a", 0, &full("a")),
        ran("b", 0, &full("b")),
        ran("c", 0, &full("c")),
        with_streams("d", full("d"), full("d")),
        ran("e", 0, "ok"),
    ];
    let got = answer(&results);
    let groups = got["groups"].as_array().unwrap();
    assert!(groups[2].get("stdout").is_some());
    assert_eq!(groups[3]["output_omitted"], true);
    assert_eq!(groups[4]["output_omitted"], true);
}

fn refused(alias: &str, stderr: &str) -> HostResult {
    with(
        alias,
        HostOutcome::Ran {
            exit: 255,
            stdout: String::new(),
            stderr: stderr.to_string(),
        },
    )
}

#[test]
fn an_unreachable_host_gets_the_advice_of_inspect() {
    let got = answer(&[refused(
        "a",
        "ssh: connect to host a port 22: Connection refused\n",
    )]);
    let hint = got["unreachable"][0]["hint"].as_str().unwrap();
    assert!(hint.starts_with(crate::messages::ai::HINT_CONNECTION_REFUSED));
    assert!(hint.ends_with(crate::messages::ai::HINT_NESTED_SSH));
}

#[test]
fn a_long_ssh_error_is_cut() {
    let rest = "x".repeat(UNREACHABLE_ERROR_MAX_BYTES * 4);
    let long = format!("Unable to negotiate with {rest}");
    let got = answer(&[refused("a", &long)]);
    let error = got["unreachable"][0]["error"].as_str().unwrap();
    assert!(error.len() < long.len());
    let cut = crate::mcp_output::cap(&long, UNREACHABLE_ERROR_MAX_BYTES).0;
    assert_eq!(error, cut);
}

#[test]
fn hosts_that_differ_only_in_stderr_are_two_groups() {
    let got = answer(&[
        with_streams("a", "up".into(), String::new()),
        with_streams("b", "up".into(), "warning".into()),
    ]);
    assert_eq!(got["groups"].as_array().unwrap().len(), 2);
}

#[test]
fn hosts_that_differ_only_in_exit_code_are_two_groups() {
    let got = answer(&[ran("a", 0, "up"), ran("b", 1, "up")]);
    assert_eq!(got["groups"].as_array().unwrap().len(), 2);
}

#[test]
fn hosts_without_a_worker_fail_with_the_reason_in_order() {
    let results = without_workers(&names(2));
    let order: Vec<&str> = results.iter().map(|r| r.alias.as_str()).collect();
    assert_eq!(order, ["h0", "h1"]);
    assert!(results.iter().all(|r| r.outcome == HostOutcome::NoWorker));
    let got = answer(&results);
    assert_eq!(got["ran"], 0);
    let error = crate::messages::ai::FLEET_NO_WORKER;
    assert_eq!(
        got["unreachable"],
        json!([{"alias": "h0", "error": error}, {"alias": "h1", "error": error}])
    );
}
