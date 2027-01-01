//! One read on many hosts: picks the hosts, runs them side by side and
//! groups what they answered.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use log::{debug, error, warn};
use serde_json::{Value, json};

use crate::connection::{SshExitClass, classify_ssh_exit};
use crate::mcp_output;
use crate::mcp_run::{RunFailure, RunLimits, Runner};

/// The most hosts one call takes. It fits inside the burst of the rate
/// limit.
pub(crate) const MAX_HOSTS_PER_CALL: usize = 100;

/// The longest command one call takes, counted as the JSON an audit line
/// holds. Each host gets such a line, and 100 hosts times 2 KB stays under the
/// 256 KB the AI tab reads.
pub(crate) const MAX_FLEET_COMMAND_BYTES: usize = 2 * 1024;

/// A host a client can name, with the tags it sees for it.
#[derive(Debug)]
pub(crate) struct KnownHost<'a> {
    pub(crate) alias: &'a str,
    pub(crate) tags: Vec<&'a str>,
}

/// How a call names its hosts.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Selection {
    Aliases(Vec<String>),
    Tag(String),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SelectError {
    /// Not exactly one of `aliases` and `tag` is given.
    PickOne,
    /// `aliases` is not a list of names.
    EmptyAliases,
    UnknownAlias(String),
    TagWithoutHosts(String),
    /// The size of a set over the maximum.
    TooMany(usize),
}

/// Reads `aliases` or `tag` from the arguments of a call.
pub(crate) fn selection_of(args: &Value) -> Result<Selection, SelectError> {
    let given = |key: &str| args.get(key).filter(|value| !value.is_null());
    match (given("aliases"), given("tag")) {
        (Some(aliases), None) => {
            let names: Option<Vec<String>> = aliases.as_array().and_then(|list| {
                list.iter()
                    .map(|name| name.as_str().filter(|name| !name.is_empty()))
                    .map(|name| name.map(str::to_string))
                    .collect()
            });
            match names {
                Some(names) if !names.is_empty() => Ok(Selection::Aliases(names)),
                _ => Err(SelectError::EmptyAliases),
            }
        }
        (None, Some(tag)) => match tag.as_str() {
            Some(tag) if !tag.is_empty() => Ok(Selection::Tag(tag.to_string())),
            _ => Err(SelectError::PickOne),
        },
        _ => Err(SelectError::PickOne),
    }
}

/// The aliases a selection stands for, each once, in the order given. A
/// tag keeps the order of the config.
pub(crate) fn resolve(
    selection: &Selection,
    known: &[KnownHost],
) -> Result<Vec<String>, SelectError> {
    let mut hosts: Vec<String> = Vec::new();
    match selection {
        Selection::Aliases(names) => {
            for name in names {
                if !known.iter().any(|host| host.alias == name) {
                    return Err(SelectError::UnknownAlias(name.clone()));
                }
                if !hosts.contains(name) {
                    hosts.push(name.clone());
                }
            }
        }
        Selection::Tag(tag) => {
            for host in known {
                if host.tags.contains(&tag.as_str()) && !hosts.iter().any(|h| h == host.alias) {
                    hosts.push(host.alias.to_string());
                }
            }
            if hosts.is_empty() {
                return Err(SelectError::TagWithoutHosts(tag.clone()));
            }
        }
    }
    if hosts.len() > MAX_HOSTS_PER_CALL {
        return Err(SelectError::TooMany(hosts.len()));
    }
    Ok(hosts)
}

/// Bytes of output one answer carries over all its groups, so a large fleet
/// stays one readable tool result. It holds four full streams. A cut stream
/// also carries a marker, so it holds three of those.
pub(crate) const FLEET_RESULT_MAX_BYTES: usize = 128 * 1024;

/// Bytes of the ssh error an unreachable host carries. A few lines.
const UNREACHABLE_ERROR_MAX_BYTES: usize = 1024;

/// What one host did with the command.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HostOutcome {
    Ran {
        exit: i32,
        stdout: String,
        stderr: String,
    },
    /// The runner gave up: a timeout or an ssh that did not start.
    Failed(String),
    /// The system gave no thread, so nothing contacted this host.
    NoWorker,
    /// The time of the call ran out before this host started.
    NotRun,
    /// The client ended the call while the command ran.
    Stopped,
    /// The client ended the call before this host started.
    NotStarted,
}

#[derive(Debug)]
pub(crate) struct HostResult {
    pub(crate) alias: String,
    pub(crate) outcome: HostOutcome,
    /// How long the host took, in milliseconds.
    pub(crate) ms: u64,
}

/// Hosts that answered the same.
struct Group<'a> {
    aliases: Vec<&'a str>,
    exit: i32,
    stdout: &'a str,
    stderr: &'a str,
}

/// True when ssh itself failed. Output on stdout means the command started,
/// so its exit code is its own.
pub(crate) fn ssh_did_not_reach(exit: i32, stdout: &str) -> bool {
    matches!(classify_ssh_exit(exit), SshExitClass::TransportFailure) && stdout.is_empty()
}

/// The answer of one call: equal results joined, largest group first.
pub(crate) fn answer(results: &[HostResult]) -> Value {
    let mut groups: Vec<Group> = Vec::new();
    let mut unreachable: Vec<Value> = Vec::new();
    let mut not_run: Vec<&str> = Vec::new();
    for result in results {
        let alias = result.alias.as_str();
        match &result.outcome {
            HostOutcome::NotRun | HostOutcome::Stopped | HostOutcome::NotStarted => {
                not_run.push(alias);
            }
            HostOutcome::Failed(error) => {
                unreachable.push(json!({"alias": alias, "error": error}));
            }
            HostOutcome::NoWorker => {
                let error = crate::messages::ai::FLEET_NO_WORKER;
                unreachable.push(json!({"alias": alias, "error": error}));
            }
            HostOutcome::Ran {
                exit,
                stdout,
                stderr,
            } if ssh_did_not_reach(*exit, stdout) => {
                unreachable.push(unreachable_entry(alias, *exit, stdout, stderr));
            }
            HostOutcome::Ran {
                exit,
                stdout,
                stderr,
            } => {
                let same = groups.iter_mut().find(|group| {
                    group.exit == *exit && group.stdout == stdout && group.stderr == stderr
                });
                match same {
                    Some(group) => group.aliases.push(alias),
                    None => groups.push(Group {
                        aliases: vec![alias],
                        exit: *exit,
                        stdout,
                        stderr,
                    }),
                }
            }
        }
    }
    let ran: usize = groups.iter().map(|group| group.aliases.len()).sum();
    // The sort is stable, so groups of one size keep the order of the set.
    groups.sort_by_key(|group| std::cmp::Reverse(group.aliases.len()));
    let mut room = Room::default();
    let groups: Vec<Value> = groups
        .iter()
        .map(|group| group_json(group, &mut room))
        .collect();
    json!({
        "hosts": results.len(),
        "ran": ran,
        "groups": groups,
        "unreachable": unreachable,
        "not_run": not_run,
    })
}

fn unreachable_entry(alias: &str, exit: i32, stdout: &str, stderr: &str) -> Value {
    let said = stderr.trim();
    let error = if said.is_empty() {
        crate::messages::ai::FLEET_NO_REASON.to_string()
    } else {
        mcp_output::cap(said, UNREACHABLE_ERROR_MAX_BYTES).0
    };
    let mut entry = json!({"alias": alias, "error": error});
    if let Some(hint) = crate::mcp_hint::for_exit(exit, stdout, stderr) {
        let nested = crate::messages::ai::HINT_NESTED_SSH;
        entry["hint"] = Value::from(format!("{hint} {nested}"));
    }
    entry
}

/// How much output an answer has given out.
#[derive(Default)]
struct Room {
    used: usize,
    /// Set by the first group that does not fit. No later one gets output.
    full: bool,
}

/// One group as JSON.
fn group_json(group: &Group, room: &mut Room) -> Value {
    let max = mcp_output::RESULT_MAX_BYTES;
    let (stdout, stdout_cut) = mcp_output::cap(group.stdout, max);
    let (stderr, stderr_cut) = mcp_output::cap(group.stderr, max);
    let size = stdout.len() + stderr.len();
    room.full |= room.used + size > FLEET_RESULT_MAX_BYTES;
    if room.full {
        return json!({
            "aliases": group.aliases,
            "exit_code": group.exit,
            "output_omitted": true,
        });
    }
    room.used += size;
    json!({
        "aliases": group.aliases,
        "exit_code": group.exit,
        "stdout": stdout,
        "stderr": stderr,
        "stdout_truncated": stdout_cut,
        "stderr_truncated": stderr_cut,
    })
}

/// Hosts that run at the same time, the number Snippets use.
pub(crate) const MAX_PARALLEL_HOSTS: usize = 20;

/// What every host of one call runs.
struct FleetRun<'a> {
    config_path: &'a Path,
    command: &'a str,
    /// A host whose turn comes after this is not run.
    deadline: Instant,
    /// Each runner gets this flag. No host starts once it is set.
    stop: &'a AtomicBool,
    runner: Runner,
}

/// Runs `command` on every alias and returns the results in the order of
/// `aliases`. The limits hold for all hosts together: one whose turn comes
/// after the timeout or a stop is not run. `on_result` gets each result once,
/// at the moment its host is done.
pub(crate) fn run_all(
    aliases: &[String],
    config_path: &Path,
    command: &str,
    limits: &RunLimits,
    runner: Runner,
    on_result: impl FnMut(&HostResult),
) -> Vec<HostResult> {
    let workers = aliases.len().min(MAX_PARALLEL_HOSTS);
    let run = FleetRun {
        config_path,
        command,
        deadline: Instant::now() + Duration::from_secs(limits.timeout_secs),
        stop: limits.stop,
        runner,
    };
    run_on(workers, aliases, &run, on_result)
}

/// [`run_all`] with the number of workers and the deadline given by the
/// caller.
fn run_on(
    workers: usize,
    aliases: &[String],
    run: &FleetRun,
    mut on_result: impl FnMut(&HostResult),
) -> Vec<HostResult> {
    let next = AtomicUsize::new(0);
    let mut results: Vec<(usize, HostResult)> = Vec::new();
    let mut started = 0;
    std::thread::scope(|scope| {
        let (tx, rx) = mpsc::channel::<(usize, HostResult)>();
        for _ in 0..workers {
            let tx = tx.clone();
            let next = &next;
            let spawned = std::thread::Builder::new().spawn_scoped(scope, move || {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(alias) = aliases.get(index) else {
                        break;
                    };
                    let result = run_one(alias, run);
                    if tx.send((index, result)).is_err() {
                        break;
                    }
                }
            });
            match spawned {
                Ok(_) => started += 1,
                Err(error) => warn!("[purple] MCP fleet worker not started: {error}"),
            }
        }
        // Only the workers hold a sender now, so the loop ends with them.
        drop(tx);
        for (index, result) in rx {
            on_result(&result);
            results.push((index, result));
        }
    });
    if started == 0 {
        let results = without_workers(aliases);
        results.iter().for_each(on_result);
        return results;
    }
    results.sort_by_key(|(index, _)| *index);
    debug!(
        "[purple] MCP fleet run ended: hosts={} workers={started}",
        results.len()
    );
    results.into_iter().map(|(_, result)| result).collect()
}

/// The results of a run for which no worker started.
fn without_workers(aliases: &[String]) -> Vec<HostResult> {
    aliases
        .iter()
        .map(|alias| HostResult {
            alias: alias.clone(),
            outcome: HostOutcome::NoWorker,
            ms: 0,
        })
        .collect()
}

fn run_one(alias: &str, run: &FleetRun) -> HostResult {
    // A stop goes before the time when both hold, as in the runner.
    if run.stop.load(Ordering::Relaxed) {
        debug!("[purple] MCP fleet host not run, the call was stopped: alias={alias}");
        return HostResult {
            alias: alias.to_string(),
            outcome: HostOutcome::NotStarted,
            ms: 0,
        };
    }
    let left = run.deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        debug!("[purple] MCP fleet host not run, time is up: alias={alias}");
        return HostResult {
            alias: alias.to_string(),
            outcome: HostOutcome::NotRun,
            ms: 0,
        };
    }
    let limits = RunLimits {
        timeout_secs: host_timeout_secs(left),
        stop: run.stop,
    };
    let started = Instant::now();
    // A panic stays with its host, so the other hosts keep their results.
    let ran = catch_unwind(AssertUnwindSafe(|| {
        (run.runner)(alias, run.config_path, run.command, &limits)
    }));
    let outcome = match ran {
        Ok(Ok((exit, stdout, stderr))) => HostOutcome::Ran {
            exit,
            stdout,
            stderr,
        },
        Ok(Err(RunFailure::Stopped { started: true })) => HostOutcome::Stopped,
        Ok(Err(RunFailure::Stopped { started: false })) => HostOutcome::NotStarted,
        Ok(Err(failure)) => HostOutcome::Failed(failure.text()),
        Err(_) => {
            error!("[purple] MCP fleet runner panicked: alias={alias}");
            HostOutcome::Failed(crate::messages::ai::FLEET_HOST_PANICKED.to_string())
        }
    };
    let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    HostResult {
        alias: alias.to_string(),
        outcome,
        ms,
    }
}

/// The timeout of a host: the time that is left, rounded up to the whole
/// seconds the runner counts in.
fn host_timeout_secs(left: Duration) -> u64 {
    left.as_secs() + u64::from(left.subsec_nanos() > 0)
}

#[cfg(test)]
#[path = "mcp_fleet_tests.rs"]
mod tests;
