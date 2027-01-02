use super::*;
use crate::logging::capture;
use log::Level;
use std::sync::OnceLock;

/// Far over what a call without waiting takes.
const AT_ONCE: Duration = Duration::from_secs(5);

/// Far over what any wait here takes on a loaded machine and far under the
/// life of a process that stays.
const GENEROUS: Duration = Duration::from_secs(60);

/// How often a waiting test looks again.
const POLL_PAUSE: Duration = Duration::from_millis(10);

/// A stop flag nobody sets.
static NEVER_STOPPED: AtomicBool = AtomicBool::new(false);

fn limits(timeout_secs: u64) -> RunLimits<'static> {
    RunLimits {
        timeout_secs,
        stop: &NEVER_STOPPED,
    }
}

fn text_of(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap()
}

/// Writes `text` as a program into a directory of its own. Each is written
/// once for all tests, since a script run right after it is written can be
/// busy on Linux. The program ends at once when it gets no arguments.
#[cfg(unix)]
fn write_program(text: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("ssh");
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let deadline = std::time::Instant::now() + GENEROUS;
    while std::process::Command::new(&script).output().is_err() {
        assert!(std::time::Instant::now() < deadline, "the program starts");
        std::thread::sleep(POLL_PAUSE);
    }
    (dir, script)
}

/// Stands in for ssh. With the alias `script` it becomes a shell that runs
/// the command. Otherwise it prints each argument on its own line and ends
/// with status 3. The alias and the command are its last two arguments.
#[cfg(unix)]
fn ssh_stand_in() -> &'static std::path::Path {
    static SCRIPT: OnceLock<(tempfile::TempDir, std::path::PathBuf)> = OnceLock::new();
    let (_dir, script) = SCRIPT.get_or_init(|| {
        write_program(
            "#!/bin/sh\n\
             for last in \"$@\"; do alias=$before; before=$last; done\n\
             if [ \"$alias\" = script ]; then exec sh -c \"$last\"; fi\n\
             printf '%s\\n' \"$@\"\n\
             echo 'no route' >&2\n\
             exit 3\n",
        )
    });
    script
}

/// The arguments for `version` up to the `--` in front of the alias.
fn options_for(version: Option<SshVersion>) -> Vec<String> {
    let command = "df -h; echo 'a b'";
    let args = ssh_args(version, Path::new("/some/dir/ssh config"), "web-1", command);
    let mut args: Vec<String> = args.into_iter().map(|a| a.into_string().unwrap()).collect();
    let end = args.split_off(args.len() - 3);
    assert_eq!(end, ["--", "web-1", command], "{version:?}");
    args
}

/// What every client gets.
const BASE_TIER: [&str; 13] = [
    "-F",
    "/some/dir/ssh config",
    "-T",
    "-o",
    "ConnectTimeout=10",
    "-o",
    "BatchMode=yes",
    "-o",
    "ControlMaster=no",
    "-o",
    "ControlPath=none",
    "-o",
    "ClearAllForwardings=yes",
];
const TIER_7_6: [&str; 4] = ["-o", "RemoteCommand=none", "-o", "PermitLocalCommand=no"];
const TIER_8_7: [&str; 4] = [
    "-o",
    "ForkAfterAuthentication=no",
    "-o",
    "SessionType=default",
];

#[test]
fn an_ssh_gets_only_the_options_its_release_knows() {
    let middle = [&BASE_TIER[..], &TIER_7_6].concat();
    let all = [&middle[..], &TIER_8_7].concat();
    for version in [None, Some((6, 9)), Some((7, 5))] {
        assert_eq!(options_for(version), BASE_TIER, "{version:?}");
    }
    for version in [(7, 6), (8, 0), (8, 6)] {
        assert_eq!(options_for(Some(version)), middle, "{version:?}");
    }
    for version in [(8, 7), (9, 0), (10, 6)] {
        assert_eq!(options_for(Some(version)), all, "{version:?}");
    }
}

#[test]
fn the_release_is_read_from_what_ssh_prints() {
    for (text, version) in [
        ("OpenSSH_10.6p1, LibreSSL 3.3.6\n", Some((10, 6))),
        (
            "OpenSSH_8.0p1, OpenSSL 1.1.1k  FIPS 25 Mar 2021\n",
            Some((8, 0)),
        ),
        ("OpenSSH_7.4p1", Some((7, 4))),
        ("a warning first\r\nOpenSSH_9.9p2, x\r\n", Some((9, 9))),
        ("", None),
        ("dropbear 2024.86\n", None),
        ("OpenSSH_next\n", None),
        ("OpenSSH_9.\n", None),
    ] {
        assert_eq!(openssh_release(text), version, "{text:?}");
    }
}

#[cfg(unix)]
#[test]
fn the_release_comes_from_the_program_itself() {
    let (_dir, program) = write_program(
        "#!/bin/sh\n\
         [ \"$*\" = -V ] && echo 'OpenSSH_8.7p1, OpenSSL 3.0' >&2\n",
    );
    let version = ssh_version(program.as_os_str(), &limits(GENEROUS.as_secs()));
    assert_eq!(version, Some((8, 7)));
}

/// A cache that holds `version`, so no call probes.
fn kept(version: SshVersion) -> ReleaseCache {
    let releases = ReleaseCache::new();
    assert_eq!(releases.get(|| Some(version)), Some(version));
    releases
}

/// A release that knows none of the newer options.
const OLD_RELEASE: SshVersion = (7, 0);

fn no_probe() -> Option<SshVersion> {
    panic!("nothing has to probe here")
}

#[test]
fn a_release_is_kept_once_it_is_read_and_asked_again_until_then() {
    let releases = ReleaseCache::new();
    assert_eq!(releases.get(|| None), None);
    assert_eq!(releases.get(|| Some((9, 9))), Some((9, 9)));
    assert_eq!(releases.get(no_probe), Some((9, 9)));
}

#[test]
fn a_call_that_waited_for_a_probe_takes_its_result() {
    let releases = ReleaseCache::new();
    let came_at = releases.probes.load(Ordering::SeqCst);
    assert_eq!(releases.get(|| None), None);
    assert_eq!(releases.get_since(came_at, no_probe), None);
}

#[test]
fn the_hosts_of_a_fleet_share_one_probe() {
    let releases = ReleaseCache::new();
    let probes = AtomicUsize::new(0);
    let all_here = std::sync::Barrier::new(crate::mcp_fleet::MAX_PARALLEL_HOSTS);
    std::thread::scope(|scope| {
        for _ in 0..crate::mcp_fleet::MAX_PARALLEL_HOSTS {
            scope.spawn(|| {
                all_here.wait();
                let version = releases.get(|| {
                    probes.fetch_add(1, Ordering::SeqCst);
                    Some((9, 9))
                });
                assert_eq!(version, Some((9, 9)));
            });
        }
    });
    assert_eq!(probes.load(Ordering::SeqCst), 1);
}

#[cfg(unix)]
#[test]
fn a_stop_ends_the_probe_without_a_warning() {
    let note = Note::new();
    let text = format!(
        "#!/bin/sh\n[ \"$1\" = -V ] || exit 0\n{}\n",
        ends_on_term(&note)
    );
    let (_dir, program) = write_program(&text);
    let stop = AtomicBool::new(false);
    let mut version = Some(OLD_RELEASE);
    let (records, pid) = std::thread::scope(|scope| {
        let client = scope.spawn(|| {
            let pid = note.wait();
            stop.store(true, Ordering::Relaxed);
            pid
        });
        let limits = RunLimits {
            timeout_secs: GENEROUS.as_secs() * 2,
            stop: &stop,
        };
        let records = capture::capture(|| version = ssh_version(program.as_os_str(), &limits));
        (records, client.join().unwrap())
    });
    assert_eq!(version, None);
    assert!(!is_alive(&pid.expect("the probe ran")));
    assert!(!capture::has(&records, Level::Warn, ""), "{records:?}");
}

/// The release of `program`, which has to fail with one warning.
fn failed_version(program: &OsStr, timeout_secs: u64) -> Vec<(Level, String)> {
    let mut version = Some((0, 0));
    let limits = limits(timeout_secs);
    let records = capture::capture(|| version = ssh_version(program, &limits));
    assert_eq!(version, None);
    let warning = "[external] MCP ssh version not read, newer options are left out";
    assert!(capture::has(&records, Level::Warn, warning), "{records:?}");
    assert_eq!(records.len(), 1, "{records:?}");
    records
}

#[test]
fn an_ssh_without_a_release_is_logged_once() {
    failed_version(OsStr::new("/nonexistent/purple/ssh"), GENEROUS.as_secs());
    #[cfg(unix)]
    {
        let (_dir, program) = write_program("#!/bin/sh\necho 'some other ssh' >&2\n");
        failed_version(program.as_os_str(), GENEROUS.as_secs());
    }
}

#[cfg(unix)]
#[test]
fn an_ssh_that_hangs_on_its_release_is_ended() {
    let (_dir, program) = write_program("#!/bin/sh\n[ \"$1\" = -V ] && exec sleep 600\n");
    // The time is up from the start, so the wait ends without a clock.
    let started = Instant::now();
    let records = failed_version(program.as_os_str(), 0);
    assert!(started.elapsed() < GENEROUS);
    assert!(records[0].1.contains("TimeUp"), "{records:?}");
}

#[cfg(unix)]
#[test]
fn ssh_exec_passes_the_config_and_returns_what_ssh_gave() {
    let config = std::path::Path::new("/some/dir/ssh config");
    let (exit, stdout, stderr) = ssh_exec_with(
        ssh_stand_in().as_os_str(),
        &kept((10, 6)),
        Target::Group,
        "web-1",
        config,
        "df -h; echo 'a b'",
        &limits(AT_ONCE.as_secs()),
    )
    .unwrap();
    assert_eq!(exit, 3);
    assert_eq!(stderr, "no route\n");
    let args: Vec<&str> = stdout.lines().collect();
    let end = ["--", "web-1", "df -h; echo 'a b'"];
    let expected = [&BASE_TIER[..], &TIER_7_6, &TIER_8_7, &end].concat();
    assert_eq!(args, expected);
}

/// Stands in for an ssh that answers `-V` with `release`. It notes the
/// arguments of every start, one on each line, in the file `starts` beside it.
#[cfg(unix)]
fn ssh_that_notes_its_starts(release: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    write_program(&format!(
        "#!/bin/sh\n\
         [ $# = 0 ] && exit 0\n\
         printf '%s\\n' start \"$@\" >> \"${{0%/*}}/starts\"\n\
         [ \"$1\" != -V ] || echo '{release}' >&2\n"
    ))
}

#[cfg(unix)]
#[test]
fn a_call_starts_ssh_once_after_one_look_at_its_release() {
    let base = BASE_TIER.to_vec();
    let middle = [&BASE_TIER[..], &TIER_7_6].concat();
    let all = [&middle[..], &TIER_8_7].concat();
    for (release, options) in [
        ("OpenSSH_7.2p2", &base),
        ("OpenSSH_7.4p1", &base),
        ("OpenSSH_8.0p1", &middle),
        ("OpenSSH_10.6p1", &all),
    ] {
        let (dir, program) = ssh_that_notes_its_starts(release);
        let releases = ReleaseCache::new();
        let call = || {
            let (program, config) = (program.as_os_str(), Path::new("/some/dir/ssh config"));
            let (group, limits) = (Target::Group, limits(GENEROUS.as_secs()));
            let result = ssh_exec_with(
                program, &releases, group, "web-1", config, "uptime", &limits,
            );
            assert_eq!(result, Ok((0, String::new(), String::new())));
        };
        let starts = || {
            let noted = std::fs::read_to_string(dir.path().join("starts")).unwrap();
            noted.lines().map(String::from).collect::<Vec<_>>()
        };
        let one_call = [&["start"], &options[..], &["--", "web-1", "uptime"]].concat();
        let first = [&["start", "-V"], &one_call[..]].concat();
        call();
        assert_eq!(starts(), first, "{release}");
        call();
        assert_eq!(starts(), [first, one_call].concat(), "{release}");
    }
}

/// A shell script as a command that is not started yet.
#[cfg(unix)]
fn shell_command(script: &str) -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", script]);
    // A script that outlives a failed test holds no stream of it.
    command.stdin(std::process::Stdio::null());
    command.stdout(std::process::Stdio::null());
    command.stderr(std::process::Stdio::null());
    command
}

#[cfg(unix)]
#[test]
fn the_registry_keeps_a_child_until_it_is_reaped() {
    let registry = Registry::new();
    let start = |script: &str| {
        let started = registry.start(&mut shell_command(script), Target::Group);
        started.expect("the registry is open").unwrap()
    };
    let mut first = start("exit 7");
    let mut second = start("exec sleep 600");
    let _ends = EndsOnDrop(second.id().to_string());
    assert_eq!(registry.count(), 2);
    let mut status = None;
    let reaped = ended_within(GENEROUS, || {
        status = registry.reap(&mut first)?;
        Ok(status.is_some())
    });
    assert!(reaped.unwrap());
    assert_eq!(status.unwrap().code(), Some(7));
    assert_eq!(registry.count(), 1);
    assert!(registry.reap(&mut second).unwrap().is_none());
    assert_eq!(registry.count(), 1);
    // The id is free once the child is reaped, so the child is dropped.
    second.kill().unwrap();
    second.wait().unwrap();
    assert!(registry.reap(&mut second).is_err());
    assert_eq!(registry.count(), 0);
}

#[cfg(unix)]
#[test]
fn a_kill_through_the_registry_reaches_each_group_and_nothing_starts_after_it() {
    let registry = Registry::new();
    let notes = [Note::new(), Note::new()];
    let mut children: Vec<Child> = notes
        .iter()
        .map(|note| {
            let script = format!("sleep 600 & {}; wait", note.write("$!"));
            let started = registry.start(&mut shell_command(&script), Target::Group);
            started.expect("the registry is open").unwrap()
        })
        .collect();
    let helpers = notes
        .each_ref()
        .map(|note| EndsOnDrop(note.wait().unwrap()));
    registry.kill_all(GENEROUS);
    for (child, helper) in children.iter_mut().zip(&helpers) {
        let reaped = ended_within(GENEROUS, || Ok(registry.reap(child)?.is_some()));
        assert!(reaped.unwrap());
        assert!(is_gone_soon(&helper.0));
    }
    let late = registry.start(&mut shell_command("exit 0"), Target::Group);
    assert!(late.is_none());
}

#[cfg(unix)]
#[test]
fn a_program_that_is_being_started_holds_no_lock() {
    let registry = Registry::new();
    let mut free = false;
    let started = registry.start_by(Target::Group, || {
        free = registry.0.try_lock().is_ok();
        shell_command("exit 0").spawn()
    });
    let mut child = started.expect("the registry is open").unwrap();
    assert!(free, "other calls and a signal wait for this start");
    let reaped = ended_within(GENEROUS, || Ok(registry.reap(&mut child)?.is_some()));
    assert!(reaped.unwrap());
}

#[cfg(unix)]
#[test]
fn a_child_whose_start_ends_after_the_kill_is_killed_by_its_runner() {
    let registry = Registry::new();
    let mut pid = None;
    let started = registry.start_by(Target::Child, || {
        // This start takes longer than the kill waits for it.
        registry.kill_all(Duration::ZERO);
        let child = shell_command("exec sleep 600").spawn()?;
        pid = Some(EndsOnDrop(child.id().to_string()));
        Ok(child)
    });
    assert!(started.is_none());
    assert_eq!(registry.count(), 0);
    assert!(has_no_life_soon(&pid.unwrap().0));
}

#[cfg(unix)]
#[test]
fn a_kill_through_the_registry_waits_for_a_program_that_is_being_started() {
    let registry = Registry::new();
    let (steps, seen) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let started = registry.start_by(Target::Group, || {
            let (registry, steps) = (&registry, steps.clone());
            scope.spawn(move || {
                registry.kill_all(GENEROUS);
                let starting = registry.children().starting;
                steps.send(("killed", starting)).unwrap();
            });
            let closed = ended_within(GENEROUS, || Ok(registry.children().closed));
            assert!(closed.unwrap());
            // A kill that waits for nothing is done within this pause.
            std::thread::sleep(POLL_PAUSE * 10);
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        });
        assert!(started.expect("it was open at first").is_err());
    });
    drop(steps);
    assert_eq!(seen.iter().collect::<Vec<_>>(), [("killed", 0)]);
}

/// Waits until a process is gone or ended, also when nobody reaps it.
#[cfg(unix)]
fn has_no_life_soon(pid: &str) -> bool {
    let ended = ended_within(GENEROUS, || {
        let state = Command::new("ps")
            .args(["-o", "stat=", "-p", pid])
            .output()?;
        Ok(state.stdout.is_empty() || state.stdout.starts_with(b"Z"))
    });
    ended.unwrap()
}

#[cfg(unix)]
#[test]
fn a_look_at_a_terminal_takes_none_and_waits_for_none() {
    use std::os::fd::AsRawFd;
    assert_eq!(LOOK_FLAGS & libc::O_NOCTTY, libc::O_NOCTTY);
    assert_eq!(LOOK_FLAGS & libc::O_NONBLOCK, libc::O_NONBLOCK);
    // The system keeps the second flag with the open file.
    let looked = open_to_look(Path::new("/dev/null")).unwrap();
    // SAFETY: this request takes plain integers.
    let kept = unsafe { libc::fcntl(looked.as_raw_fd(), libc::F_GETFL) };
    assert_eq!(kept & libc::O_NONBLOCK, libc::O_NONBLOCK);
}

#[cfg(unix)]
fn is_suspended(pid: &str) -> bool {
    let state = Command::new("ps").args(["-o", "stat=", "-p", pid]).output();
    state.unwrap().stdout.starts_with(b"T")
}

#[cfg(unix)]
#[test]
fn a_suspended_child_is_told_from_an_ended_one_and_acts_on_term() {
    let note = Note::new();
    // A trap only runs in a program that is not suspended.
    let script = format!(
        "trap 'exit 0' TERM; {}; kill -STOP $$; while :; do sleep 0.01; done",
        note.write("$$")
    );
    let mut child = shell(&script);
    let pid = note.wait().expect("the script runs");
    let suspended = ended_within(GENEROUS, || Ok(is_suspended(&pid)));
    assert!(suspended.unwrap());
    assert!(!ended_unreaped(&mut child).unwrap());
    let report = stop_patiently(&mut child).unwrap();
    assert_eq!(report, StopReport { kill_needed: false });
    assert!(!is_alive(&pid));
}

#[test]
fn the_log_of_a_stop_says_who_got_kill() {
    let log = |target, stopped: std::io::Result<StopReport>| {
        capture::capture(|| log_stop("web-1", target, "timeout", &stopped))
    };
    let killed = |kill_needed| Ok(StopReport { kill_needed });
    let group = "[purple] MCP ssh stopped and its group got KILL: \
                 alias=web-1 reason=timeout kill_needed=false";
    assert_eq!(
        log(Target::Group, killed(false)),
        [(Level::Debug, group.to_string())]
    );
    let child = "[purple] MCP ssh stopped: alias=web-1 reason=timeout kill_needed=false";
    assert_eq!(
        log(Target::Child, killed(false)),
        [(Level::Debug, child.to_string())]
    );
    let refused = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    let failed = format!(
        "[external] MCP ssh got TERM and no KILL, the wait for it failed: \
         alias=web-1 reason=timeout error={refused}"
    );
    assert_eq!(log(Target::Group, Err(refused)), [(Level::Error, failed)]);
}

#[cfg(unix)]
#[test]
fn a_call_counts_as_a_running_ssh() {
    let note = Note::new();
    let stop = AtomicBool::new(false);
    let limits = RunLimits {
        stop: &stop,
        ..limits(GENEROUS.as_secs() * 2)
    };
    std::thread::scope(|scope| {
        let call = scope.spawn(|| run_script(&ends_on_term(&note), &limits));
        let ran = note.wait();
        // Other tests start runs of their own, so the count is at least this.
        let running = running_ssh();
        stop.store(true, Ordering::Relaxed);
        assert!(call.join().unwrap().is_err());
        assert!(ran.is_some() && running >= 1, "{running}");
    });
}

#[cfg(unix)]
#[test]
fn ssh_exec_ends_a_command_that_outlasts_its_timeout() {
    // The time is up from the start, so the wait ends without a clock.
    let note = Note::new();
    let failure = run_script(&ends_on_term(&note), &limits(0)).unwrap_err();
    assert_eq!(failure, RunFailure::Timeout { secs: 0 });

    // A command that runs for sure is gone once the wait is over.
    let note = Note::new();
    let child = shell(&ends_on_term(&note));
    let pid = note.wait().expect("the script runs");
    let failure = watch(child, "web-1", Target::Child, &limits(0), start_thread).unwrap_err();
    assert!(!is_alive(&pid));
    let error = failure.tool_error();
    assert_eq!(error["isError"], true);
    assert_eq!(
        text_of(&error),
        "SSH command timed out after 0 seconds. The command may still run on the host."
    );
}

#[test]
fn ssh_exec_reports_a_program_that_does_not_start() {
    let failure = ssh_exec_with(
        OsStr::new("/nonexistent/purple/ssh"),
        &kept(OLD_RELEASE),
        Target::Group,
        "web-1",
        std::path::Path::new("/dev/null"),
        "uptime",
        &limits(1),
    )
    .unwrap_err();
    assert!(matches!(failure, RunFailure::Start(_)));
    assert!(text_of(&failure.tool_error()).starts_with("Failed to spawn ssh: "));
}

#[test]
fn every_failure_is_a_tool_error_with_its_text() {
    let cases = [
        (RunFailure::Start("no ssh here".into()), "no ssh here"),
        (
            RunFailure::Timeout { secs: 30 },
            "SSH command timed out after 30 seconds. The command may still run on the host.",
        ),
        (
            RunFailure::Stopped { started: true },
            messages::ai::SSH_STOPPED_INPUT_ENDED,
        ),
        (
            RunFailure::Stopped { started: false },
            messages::ai::SSH_NOT_STARTED_INPUT_ENDED,
        ),
    ];
    for (failure, text) in cases {
        let error = failure.tool_error();
        assert_eq!(error["isError"], true, "{failure:?}");
        assert_eq!(text_of(&error), text);
    }
}

/// A system that gives no thread.
fn no_thread(_job: Job) -> std::io::Result<()> {
    Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
}

/// Gives the first thread and refuses the ones after it.
fn one_thread(job: Job) -> std::io::Result<()> {
    thread_local! {
        static GIVEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if GIVEN.replace(true) {
        return no_thread(job);
    }
    start_thread(job)
}

#[cfg(unix)]
fn is_alive(pid: &str) -> bool {
    std::process::Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

/// A directory in which a script notes a process id, which says it runs.
#[cfg(unix)]
struct Note(tempfile::TempDir);

#[cfg(unix)]
impl Note {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self) -> std::path::PathBuf {
        self.0.path().join("pid")
    }

    /// Shell code that notes `pid`, such as `$$`. The move makes sure a
    /// reader never sees half a note.
    fn write(&self, pid: &str) -> String {
        let path = self.path();
        let path = path.display();
        format!("echo {pid} > '{path}.new' && mv '{path}.new' '{path}'")
    }

    /// Waits for the note. `None` when it does not come.
    fn wait(&self) -> Option<String> {
        let deadline = Instant::now() + GENEROUS;
        while Instant::now() < deadline {
            if let Ok(pid) = std::fs::read_to_string(self.path()) {
                return Some(pid.trim().to_string());
            }
            std::thread::sleep(POLL_PAUSE);
        }
        None
    }
}

/// Starts a shell script with both streams on a pipe.
#[cfg(unix)]
fn shell(script: &str) -> Child {
    std::process::Command::new("sh")
        .args(["-c", script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

/// Runs a shell script as if it were ssh, in a group of its own.
#[cfg(unix)]
fn run_script(script: &str, limits: &RunLimits) -> RunOutput {
    run_script_as(Target::Group, script, limits)
}

/// Runs a shell script as if it were ssh in a server whose stop signals
/// `target`.
#[cfg(unix)]
fn run_script_as(target: Target, script: &str, limits: &RunLimits) -> RunOutput {
    ssh_exec_with(
        ssh_stand_in().as_os_str(),
        &kept(OLD_RELEASE),
        target,
        "script",
        Path::new("/dev/null"),
        script,
        limits,
    )
}

/// A script that notes its process id and ends on TERM.
#[cfg(unix)]
fn ends_on_term(note: &Note) -> String {
    format!("{}; exec sleep 600", note.write("$$"))
}

/// A script that notes its process id once it ignores TERM.
#[cfg(unix)]
fn ignores_term(note: &Note) -> String {
    format!("trap '' TERM; {}; exec sleep 600", note.write("$$"))
}

/// Stops `child` with enough time to act on TERM on a stalled machine.
#[cfg(unix)]
fn stop_patiently(child: &mut Child) -> std::io::Result<StopReport> {
    stop_child_with(child, "web-1", Target::Child, GENEROUS, || {})
}

#[cfg(unix)]
#[test]
fn a_child_that_ends_on_term_needs_no_kill() {
    let note = Note::new();
    let mut child = shell(&ends_on_term(&note));
    let pid = note.wait().expect("the script runs");
    let report = stop_patiently(&mut child);
    assert_eq!(report.unwrap(), StopReport { kill_needed: false });
    assert!(!is_alive(&pid));
}

#[cfg(unix)]
#[test]
fn a_timeout_ends_the_child_and_logs_the_stop() {
    let note = Note::new();
    let child = shell(&ends_on_term(&note));
    let pid = note.wait().expect("the script runs");
    let mut result = None;
    let records = capture::capture(|| {
        result = Some(watch(
            child,
            "web-1",
            Target::Child,
            &limits(0),
            start_thread,
        ));
    });
    assert_eq!(result, Some(Err(RunFailure::Timeout { secs: 0 })));
    assert!(!is_alive(&pid));
    let stop = "[purple] MCP ssh stopped: alias=web-1 reason=timeout kill_needed=false";
    assert!(capture::has(&records, Level::Debug, stop), "{records:?}");
    assert!(!capture::has(&records, Level::Warn, "KILL"), "{records:?}");
}

#[cfg(unix)]
#[test]
fn a_child_that_ignores_term_is_killed() {
    let note = Note::new();
    let child = shell(&ignores_term(&note));
    let pid = note.wait().expect("the script runs");
    let mut result = None;
    let records = capture::capture(|| {
        result = Some(watch(
            child,
            "web-1",
            Target::Child,
            &limits(0),
            start_thread,
        ));
    });
    assert_eq!(result, Some(Err(RunFailure::Timeout { secs: 0 })));
    assert!(!is_alive(&pid));
    let kill = "[external] MCP ssh did not end on TERM and got KILL: alias=web-1";
    assert!(capture::has(&records, Level::Warn, kill), "{records:?}");
    let stop = "[purple] MCP ssh stopped: alias=web-1 reason=timeout kill_needed=true";
    assert!(capture::has(&records, Level::Debug, stop), "{records:?}");
}

/// Ends a process a script left behind, also when the test fails.
#[cfg(unix)]
struct EndsOnDrop(String);

#[cfg(unix)]
impl Drop for EndsOnDrop {
    fn drop(&mut self) {
        // KILL also ends one that ignores TERM. One that is gone is no news.
        let _ = std::process::Command::new("kill")
            .args(["-9", &self.0])
            .stderr(std::process::Stdio::null())
            .status();
    }
}

#[cfg(unix)]
#[test]
fn a_process_that_holds_the_pipes_does_not_hold_the_runner() {
    let note = Note::new();
    let child = shell(&format!("sleep 600 & {}", note.write("$!")));
    let holder = EndsOnDrop(note.wait().expect("the script runs"));
    let started = Instant::now();
    let mut result = None;
    let records = capture::capture(|| {
        result = Some(watch(
            child,
            "web-1",
            Target::Child,
            &limits(0),
            start_thread,
        ));
    });
    assert!(started.elapsed() < DRAIN_GRACE + GENEROUS);
    assert_eq!(result, Some(Err(RunFailure::Timeout { secs: 0 })));
    assert!(is_alive(&holder.0), "the pipes were held all along");
    let held = "[purple] MCP ssh output still held open by another process: alias=web-1";
    assert!(capture::has(&records, Level::Debug, held), "{records:?}");
}

#[cfg(unix)]
#[test]
fn a_stop_during_the_run_ends_ssh_and_hides_its_exit_code() {
    let note = Note::new();
    // Ends with 255 on TERM, as ssh does.
    let script = format!(
        "sleep 600 & trap \"kill $!; exit 255\" TERM; {}; wait",
        note.write("$$")
    );
    let stop = AtomicBool::new(false);
    let (result, pid) = std::thread::scope(|scope| {
        let client = scope.spawn(|| {
            let pid = note.wait();
            stop.store(true, Ordering::Relaxed);
            pid
        });
        let limits = RunLimits {
            timeout_secs: GENEROUS.as_secs() * 2,
            stop: &stop,
        };
        let result = run_script(&script, &limits);
        (result, client.join().unwrap())
    });
    assert_eq!(result, Err(RunFailure::Stopped { started: true }));
    assert!(!is_alive(&pid.expect("the script ran")));
}

/// Starts `helper` in the background of a script that ends on TERM. Stops the
/// run once the helper has noted its process id. Gives that id, the log and
/// whether the script itself is gone.
#[cfg(unix)]
fn stop_with_helper(target: Target, helper: &str, helper_note: &Note) -> (EndsOnDrop, String) {
    let own = Note::new();
    let script = format!("{helper} & {}", ends_on_term(&own));
    let stop = AtomicBool::new(false);
    let mut result = None;
    let mut pids = None;
    let records = capture::capture(|| {
        pids = std::thread::scope(|scope| {
            let client = scope.spawn(|| {
                let pids = (own.wait(), helper_note.wait());
                stop.store(true, Ordering::Relaxed);
                pids
            });
            let limits = RunLimits {
                timeout_secs: GENEROUS.as_secs() * 3,
                stop: &stop,
            };
            result = Some(run_script_as(target, &script, &limits));
            Some(client.join().unwrap())
        });
    });
    let (own, helper) = pids.unwrap();
    let helper = EndsOnDrop(helper.expect("the helper ran"));
    assert_eq!(result, Some(Err(RunFailure::Stopped { started: true })));
    assert!(!is_alive(&own.expect("the script ran")));
    assert!(!capture::has(&records, Level::Warn, ""), "{records:?}");
    let stopped = records.iter().find(|(_, text)| text.contains(" stopped"));
    (helper, stopped.expect("the stop is logged").1.clone())
}

/// True for a process that is gone or ended without being reaped. In a
/// container nobody may reap a process whose parent ended.
#[cfg(unix)]
fn has_ended(pid: &str) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        // The state follows the name, which stands between brackets.
        Ok(stat) => stat.rsplit(')').next().is_some_and(|s| s.starts_with(" Z")),
        Err(_) => !is_alive(pid),
    }
}

/// Waits until a process has ended. The system can take a moment for it.
#[cfg(unix)]
fn is_gone_soon(pid: &str) -> bool {
    let deadline = Instant::now() + GENEROUS;
    while !has_ended(pid) {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(POLL_PAUSE);
    }
    true
}

#[cfg(unix)]
#[test]
fn a_stop_ends_a_helper_that_ignores_term() {
    // The second one holds neither stream, so nothing tells that it is there.
    for streams in ["", ">/dev/null 2>&1"] {
        let note = Note::new();
        let helper = format!("sh -c \"{}\" {streams}", ignores_term_quoted(&note));
        let (helper, log) = stop_with_helper(Target::Group, &helper, &note);
        assert!(is_gone_soon(&helper.0), "{streams:?}");
        let stop = "[purple] MCP ssh stopped and its group got KILL: alias=script \
                    reason=call stopped kill_needed=false";
        assert_eq!(log, stop);
    }
}

/// [`ignores_term`] for use between double quotes.
#[cfg(unix)]
fn ignores_term_quoted(note: &Note) -> String {
    ignores_term(note).replace('$', "\\$")
}

#[cfg(unix)]
#[test]
fn a_helper_that_cleans_up_on_term_gets_to_do_so() {
    let (note, cleaned) = (Note::new(), Note::new());
    let helper = format!(
        "sh -c \"trap '{}; exit 0' TERM; {}; while :; do sleep 0.01; done\"",
        cleaned.write("done").replace('\'', ""),
        note.write("\\$\\$")
    );
    let own = Note::new();
    let script = format!("{helper} & {}", ends_on_term(&own));
    let mut command = std::process::Command::new("sh");
    command.args(["-c", &script]);
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().unwrap();
    own.wait().expect("the script runs");
    let helper = EndsOnDrop(note.wait().expect("the helper runs"));
    // The wait for the group lasts until the helper is done, so a slow machine
    // changes nothing. KILL before it would leave no note.
    let mut done = None;
    let report = stop_child_with(&mut child, "web-1", Target::Group, GENEROUS, || {
        done = cleaned.wait();
    });
    assert_eq!(report.unwrap(), StopReport { kill_needed: false });
    assert_eq!(done.as_deref(), Some("done"));
    assert!(is_gone_soon(&helper.0));
}

#[cfg(unix)]
#[test]
fn a_helper_that_left_the_group_survives() {
    let note = Note::new();
    let helper = format!(
        "perl -e 'use POSIX; POSIX::setsid(); exec @ARGV' sh -c \"{}\"",
        ends_on_term(&note).replace('$', "\\$")
    );
    let (helper, _) = stop_with_helper(Target::Group, &helper, &note);
    assert!(is_alive(&helper.0));
}

#[cfg(unix)]
#[test]
fn a_server_on_a_terminal_signals_the_child_alone() {
    for (has_terminal, target, text) in [
        (
            true,
            Target::Child,
            "has a terminal, ssh stays in its group",
        ),
        (
            false,
            Target::Group,
            "has no terminal, ssh gets a group of its own",
        ),
    ] {
        let records = capture::capture(|| assert_eq!(target_for(has_terminal), target));
        let choice = format!("[purple] MCP server {text}");
        assert_eq!(records, [(Level::Debug, choice)]);
    }
    let note = Note::new();
    let helper = format!("sleep 600 & {}; :", note.write("$!"));
    let (helper, log) = stop_with_helper(Target::Child, &helper, &note);
    assert!(is_alive(&helper.0));
    let stop = "[purple] MCP ssh stopped: alias=script reason=call stopped kill_needed=false";
    assert_eq!(log, stop);
}

#[cfg(unix)]
#[test]
fn a_command_that_ends_by_itself_signals_nothing() {
    let note = Note::new();
    let script = format!("sleep 600 >/dev/null 2>&1 & {}", note.write("$!"));
    let result = run_script(&script, &limits(GENEROUS.as_secs()));
    let helper = EndsOnDrop(note.wait().expect("the script ran"));
    assert_eq!(result, Ok((0, String::new(), String::new())));
    assert!(is_alive(&helper.0));
}

#[cfg(unix)]
#[test]
fn a_look_at_an_ended_child_leaves_its_exit_status() {
    let mut child = shell("exit 7");
    assert!(ended_within(GENEROUS, || ended_unreaped(&mut child)).unwrap());
    assert!(ended_unreaped(&mut child).unwrap());
    assert_eq!(child.wait().unwrap().code(), Some(7));
    // Nobody holds the id now, so the look fails and no signal follows.
    assert!(ended_unreaped(&mut child).is_err());

    let mut child = long_child();
    assert!(!ended_unreaped(&mut child).unwrap());
    end_child(&mut child, "web-1", Target::Child);
}

#[cfg(unix)]
#[test]
fn a_stop_before_the_call_starts_no_ssh() {
    let note = Note::new();
    let stop = AtomicBool::new(true);
    let limits = RunLimits {
        timeout_secs: GENEROUS.as_secs(),
        stop: &stop,
    };
    // The script ends by itself, so one that ran would have left its note.
    let result = run_script(&note.write("$$"), &limits);
    assert_eq!(result, Err(RunFailure::Stopped { started: false }));
    assert!(!note.path().exists());
    // Nor is the release asked for: the program notes every start.
    let text = format!("#!/bin/sh\n[ $# = 0 ] || {{ {}; }}\n", note.write("$$"));
    let (_dir, program) = write_program(&text);
    let releases = ReleaseCache::new();
    let config = Path::new("/dev/null");
    let program = program.as_os_str();
    let group = Target::Group;
    let result = ssh_exec_with(
        program, &releases, group, "web-1", config, "uptime", &limits,
    );
    assert_eq!(result, Err(RunFailure::Stopped { started: false }));
    assert!(!note.path().exists());
    assert_eq!(releases.probes.load(Ordering::SeqCst), 0);
}

#[cfg(unix)]
#[test]
fn a_stop_goes_before_a_timeout() {
    let stop = AtomicBool::new(true);
    let limits = RunLimits {
        timeout_secs: 0,
        stop: &stop,
    };
    let result = watch(long_child(), "web-1", Target::Child, &limits, start_thread);
    assert_eq!(result, Err(RunFailure::Stopped { started: true }));
}

#[test]
fn a_killed_child_that_stays_is_left_with_a_warning() {
    // Stands in for a process the system itself holds.
    let mut looks = 0;
    let records = capture::capture(|| {
        wait_for_killed("web-1", Duration::ZERO, || {
            looks += 1;
            Ok(None)
        });
    });
    assert_eq!(looks, 1);
    let left = "[external] MCP ssh did not end on KILL and is left: alias=web-1";
    assert!(capture::has(&records, Level::Warn, left), "{records:?}");
    assert_eq!(records.len(), 1, "{records:?}");
}

#[test]
fn a_killed_child_that_cannot_be_waited_for_is_logged() {
    let records = capture::capture(|| {
        wait_for_killed("web-1", GENEROUS, || {
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
        });
    });
    let failed = "[external] MCP wait for a killed ssh failed: alias=web-1";
    assert!(capture::has(&records, Level::Error, failed), "{records:?}");
}

#[cfg(unix)]
#[test]
fn a_child_that_closed_its_streams_is_still_bound_by_the_timeout() {
    let mut child = shell("exec sleep 600 >/dev/null 2>&1");
    let streams = start_readers(&mut child, "web-1", Target::Child, start_thread).unwrap();
    // Both streams have ended while the child runs on.
    assert_eq!(streams.stdout.recv_timeout(GENEROUS).unwrap(), "");
    assert_eq!(streams.stderr.recv_timeout(GENEROUS).unwrap(), "");
    let limits = limits(0);
    let clock = Clock {
        started: Instant::now(),
        limits: &limits,
    };
    let cut = wait_for_exit(&mut child, &clock).unwrap_err();
    end_child(&mut child, "web-1", Target::Child);
    assert!(matches!(cut, Cut::TimeUp), "{cut:?}");
}

#[cfg(unix)]
#[test]
fn a_reader_that_gives_nothing_ends_the_child_with_an_error() {
    let child = long_child();
    let pid = child.id().to_string();
    // Drops each job, as a reader that fails halfway does.
    let result = watch(
        child,
        "web-1",
        Target::Child,
        &limits(GENEROUS.as_secs()),
        |_| Ok(()),
    );
    let text = messages::ai::SSH_WAITER_GONE.to_string();
    assert_eq!(result, Err(RunFailure::Start(text)));
    assert!(!is_alive(&pid));
}

#[cfg(unix)]
#[test]
fn a_script_that_ends_by_itself_gives_its_exit_code_and_both_streams() {
    let script = "echo out; echo err >&2; exit 7";
    let result = run_script(script, &limits(GENEROUS.as_secs()));
    assert_eq!(result, Ok((7, "out\n".into(), "err\n".into())));
}

#[test]
fn the_text_for_an_ended_input_says_what_to_do() {
    let text = messages::ai::SSH_STOPPED_INPUT_ENDED;
    assert!(text.contains("The input of purple closed"));
    assert!(text.contains("Keep the input open until the answer is read."));
    assert!(text.ends_with("The command may still run on the host."));
}

/// A child that outlives every test unless it is ended.
#[cfg(unix)]
fn long_child() -> std::process::Child {
    std::process::Command::new("sleep")
        .arg("600")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn a_child_without_a_reader_thread_is_ended_and_the_client_told() {
    let refused = std::io::Error::from(std::io::ErrorKind::WouldBlock);
    let text = messages::ai::ssh_not_watched(&refused);
    for start in [no_thread as StartThread, one_thread] {
        let child = long_child();
        let pid = child.id().to_string();
        let result = watch(
            child,
            "web-1",
            Target::Child,
            &limits(GENEROUS.as_secs()),
            start,
        );
        assert_eq!(result, Err(RunFailure::Start(text.clone())));
        // A child that was killed and not waited for would still answer.
        assert!(!is_alive(&pid));
    }
}

#[cfg(unix)]
#[test]
fn a_child_without_a_reader_thread_is_ended_and_reported() {
    let mut child = long_child();
    let error = start_readers(&mut child, "web-1", Target::Child, no_thread).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    let status = child.try_wait().unwrap().expect("the child has ended");
    assert!(!status.success());
}

#[cfg(unix)]
#[test]
fn a_command_that_floods_both_streams_is_held_to_the_capture_limit() {
    let flood = mcp_output::CAPTURE_MAX_BYTES * 3;
    let script = format!(
        "head -c {flood} /dev/zero | tr '\\0' e >&2 & head -c {flood} /dev/zero | tr '\\0' o; wait"
    );
    let (exit, stdout, stderr) = run_script(&script, &limits(GENEROUS.as_secs())).unwrap();
    let held = mcp_output::CAPTURE_MAX_BYTES + mcp_output::CUT_MARKER.len();
    assert_eq!(exit, 0);
    assert_eq!(stdout.len(), held);
    assert_eq!(stderr.len(), held);
    assert!(stdout.starts_with('o') && stdout.ends_with('o'));
    assert!(stderr.starts_with('e') && stderr.ends_with('e'));
}
