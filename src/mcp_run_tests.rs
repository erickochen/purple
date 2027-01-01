use super::*;
use crate::logging::capture;
use log::Level;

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

/// Stands in for ssh. With the alias `script` it becomes a shell that runs
/// the command. Otherwise it prints each argument on its own line and ends
/// with status 3. Written once for all tests, since a script run right after
/// it is written can be busy on Linux.
#[cfg(unix)]
fn ssh_stand_in() -> &'static std::path::Path {
    use std::os::unix::fs::PermissionsExt;
    static SCRIPT: std::sync::OnceLock<(tempfile::TempDir, std::path::PathBuf)> =
        std::sync::OnceLock::new();
    let (_dir, script) = SCRIPT.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("ssh");
        std::fs::write(
            &script,
            "#!/bin/sh\n\
             if [ \"$8\" = script ]; then exec sh -c \"$9\"; fi\n\
             printf '%s\\n' \"$@\"\n\
             echo 'no route' >&2\n\
             exit 3\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let deadline = std::time::Instant::now() + AT_ONCE;
        while std::process::Command::new(&script).output().is_err() {
            assert!(std::time::Instant::now() < deadline, "the stand-in starts");
            std::thread::sleep(POLL_PAUSE);
        }
        (dir, script)
    });
    script
}

#[cfg(unix)]
#[test]
fn ssh_exec_passes_the_config_and_returns_what_ssh_gave() {
    let config = std::path::Path::new("/some/dir/ssh config");
    let (exit, stdout, stderr) = ssh_exec_with(
        ssh_stand_in().as_os_str(),
        "web-1",
        config,
        "df -h; echo 'a b'",
        &limits(AT_ONCE.as_secs()),
    )
    .unwrap();
    assert_eq!(exit, 3);
    assert_eq!(stderr, "no route\n");
    let args: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        args,
        [
            "-F",
            "/some/dir/ssh config",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "BatchMode=yes",
            "--",
            "web-1",
            "df -h; echo 'a b'",
        ]
    );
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
    let failure = watch(child, "web-1", &limits(0), start_thread).unwrap_err();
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
        std::ffi::OsStr::new("/nonexistent/purple/ssh"),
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

/// Runs a shell script as if it were ssh.
#[cfg(unix)]
fn run_script(script: &str, limits: &RunLimits) -> RunOutput {
    ssh_exec_with(
        ssh_stand_in().as_os_str(),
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

#[cfg(unix)]
#[test]
fn a_child_that_ends_on_term_needs_no_kill() {
    let note = Note::new();
    let mut child = shell(&ends_on_term(&note));
    let pid = note.wait().expect("the script runs");
    let report = stop_child(&mut child, "web-1");
    assert_eq!(report, StopReport { kill_needed: false });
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
        result = Some(watch(child, "web-1", &limits(0), start_thread));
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
        result = Some(watch(child, "web-1", &limits(0), start_thread));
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
        let _ = std::process::Command::new("kill").arg(&self.0).status();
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
        result = Some(watch(child, "web-1", &limits(0), start_thread));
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
    // A program that does not exist is not even tried.
    let nothing = std::ffi::OsStr::new("/nonexistent/purple/ssh");
    let result = ssh_exec_with(nothing, "web-1", Path::new("/dev/null"), "uptime", &limits);
    assert_eq!(result, Err(RunFailure::Stopped { started: false }));
}

#[cfg(unix)]
#[test]
fn a_stop_goes_before_a_timeout() {
    let stop = AtomicBool::new(true);
    let limits = RunLimits {
        timeout_secs: 0,
        stop: &stop,
    };
    let result = watch(long_child(), "web-1", &limits, start_thread);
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
    let streams = start_readers(&mut child, "web-1", start_thread).unwrap();
    // Both streams have ended while the child runs on.
    assert_eq!(streams.stdout.recv_timeout(GENEROUS).unwrap(), "");
    assert_eq!(streams.stderr.recv_timeout(GENEROUS).unwrap(), "");
    let limits = limits(0);
    let clock = Clock {
        started: Instant::now(),
        limits: &limits,
    };
    let cut = wait_for_exit(&mut child, &clock).unwrap_err();
    end_child(&mut child, "web-1");
    assert!(matches!(cut, Cut::TimeUp), "{cut:?}");
}

#[cfg(unix)]
#[test]
fn a_reader_that_gives_nothing_ends_the_child_with_an_error() {
    let child = long_child();
    let pid = child.id().to_string();
    // Drops each job, as a reader that fails halfway does.
    let result = watch(child, "web-1", &limits(GENEROUS.as_secs()), |_| Ok(()));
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
        let result = watch(child, "web-1", &limits(GENEROUS.as_secs()), start);
        assert_eq!(result, Err(RunFailure::Start(text.clone())));
        // A child that was killed and not waited for would still answer.
        assert!(!is_alive(&pid));
    }
}

#[cfg(unix)]
#[test]
fn a_child_without_a_reader_thread_is_ended_and_reported() {
    let mut child = long_child();
    let error = start_readers(&mut child, "web-1", no_thread).unwrap_err();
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
