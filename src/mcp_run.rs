//! Starts `ssh` for the MCP server and waits for it.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::{Child, ExitStatus};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use log::{debug, error, warn};
use serde_json::Value;

use crate::askpass_env::BATCH_MODE_OPT;
use crate::mcp::mcp_tool_error;
use crate::mcp_output;
use crate::messages;
use crate::security_key::openssh_release;

/// What bounds one run of a command.
pub(crate) struct RunLimits<'a> {
    pub(crate) timeout_secs: u64,
    /// True once the command has to end before its time.
    pub(crate) stop: &'a AtomicBool,
}

/// Why a runner has no exit code to give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RunFailure {
    /// ssh did not start or could not be watched. The text is for the client.
    Start(String),
    Timeout {
        secs: u64,
    },
    /// The client canceled the call or its input ended.
    Stopped {
        /// True when ssh ran, so the command can have begun on the host.
        started: bool,
    },
}

impl RunFailure {
    /// The text the client reads. A canceled call gets no answer, so the text
    /// of a stop is always about the input that ended.
    pub(crate) fn text(&self) -> String {
        match self {
            Self::Start(text) => text.clone(),
            Self::Timeout { secs } => messages::ai::ssh_timed_out(*secs),
            Self::Stopped { started: true } => messages::ai::SSH_STOPPED_INPUT_ENDED.to_string(),
            Self::Stopped { started: false } => {
                messages::ai::SSH_NOT_STARTED_INPUT_ENDED.to_string()
            }
        }
    }

    /// The tool error the client gets.
    pub(crate) fn tool_error(&self) -> Value {
        mcp_tool_error(&self.text())
    }
}

/// Exit code, stdout and stderr of a command.
pub(crate) type RunOutput = Result<(i32, String, String), RunFailure>;

/// Runs one command on a host: alias, ssh config, command and limits.
pub(crate) type Runner = fn(&str, &Path, &str, &RunLimits) -> RunOutput;

/// The runner a new context starts with.
#[cfg(not(test))]
pub(crate) const DEFAULT_RUNNER: Runner = ssh_exec;

/// In tests a new context starts with a runner that fails, so a test only
/// reaches a host through a runner it sets itself.
#[cfg(test)]
pub(crate) const DEFAULT_RUNNER: Runner = no_runner_set;

#[cfg(test)]
fn no_runner_set(
    alias: &str,
    _config_path: &Path,
    command: &str,
    _limits: &RunLimits,
) -> RunOutput {
    panic!("a test reached the runner without setting one: {alias}: {command}");
}

/// The program that reaches a host.
const SSH_PROGRAM: &str = "ssh";

/// How fast a stop is noticed while ssh runs.
const WAIT_STEP: Duration = Duration::from_millis(100);

/// ssh ends on TERM almost at once, so only one that ignores it gets this long.
const TERM_GRACE: Duration = Duration::from_secs(2);

/// KILL ends a process at once, unless the system itself holds it. Then the
/// call goes on after this long.
const KILL_GRACE: Duration = Duration::from_secs(2);

/// Time for the pipes to close after ssh is gone.
const DRAIN_GRACE: Duration = Duration::from_secs(1);

/// An ssh that is about to end does so within a few of these.
const EXIT_POLL: Duration = Duration::from_millis(10);

/// Time for `ssh -V`, which reaches no host. Long enough for a loaded machine
/// and never more than the call itself gets.
const VERSION_TIMEOUT_SECS: u64 = 5;

/// Major and minor release of an OpenSSH client.
type SshVersion = (u32, u32);

/// The first release that knows `RemoteCommand`.
const KNOWS_REMOTE_COMMAND: SshVersion = (7, 6);

/// The first release that knows `ForkAfterAuthentication` and `SessionType`.
const KNOWS_SESSION_TYPE: SshVersion = (8, 7);

/// Options for every client. They keep a call apart from the user's shared
/// connections and port forwards.
const BASE_OPTIONS: [&str; 5] = [
    "ConnectTimeout=10",
    BATCH_MODE_OPT,
    "ControlMaster=no",
    "ControlPath=none",
    "ClearAllForwardings=yes",
];

/// Options that keep other commands from the config out of a call.
const COMMAND_OPTIONS: [&str; 2] = ["RemoteCommand=none", "PermitLocalCommand=no"];

/// Options that make ssh wait for the command and give its exit code.
const SESSION_OPTIONS: [&str; 2] = ["ForkAfterAuthentication=no", "SessionType=default"];

/// The arguments of one call. An ssh refuses to start on an option it does not
/// know, so `version` decides which ones it gets. Without a version only the
/// options every client knows are passed.
fn ssh_args(
    version: Option<SshVersion>,
    config_path: &Path,
    alias: &str,
    command: &str,
) -> Vec<OsString> {
    let knows = |since: SshVersion| version.is_some_and(|version| version >= since);
    let mut options = BASE_OPTIONS.to_vec();
    if knows(KNOWS_REMOTE_COMMAND) {
        options.extend(COMMAND_OPTIONS);
    }
    if knows(KNOWS_SESSION_TYPE) {
        options.extend(SESSION_OPTIONS);
    }
    let mut args: Vec<OsString> = vec!["-F".into(), config_path.into(), "-T".into()];
    for option in options {
        args.extend(["-o".into(), option.into()]);
    }
    args.extend(["--".into(), alias.into(), command.into()]);
    args
}

/// The release of the installed ssh. A release that was read stays for the
/// life of the process. Without one the next call asks again.
struct ReleaseCache {
    release: Mutex<Option<SshVersion>>,
    /// Probes that ended.
    probes: AtomicUsize,
}

impl ReleaseCache {
    const fn new() -> Self {
        Self {
            release: Mutex::new(None),
            probes: AtomicUsize::new(0),
        }
    }

    /// The kept release, else what `probe` gives. One caller probes at a time.
    fn get(&self, probe: impl FnOnce() -> Option<SshVersion>) -> Option<SshVersion> {
        self.get_since(self.probes.load(Ordering::SeqCst), probe)
    }

    /// [`Self::get`] for a caller that came when `seen` probes had ended. One
    /// that waited while another probed takes the result of that probe, so
    /// the hosts of a fleet never probe one after the other.
    fn get_since(
        &self,
        seen: usize,
        probe: impl FnOnce() -> Option<SshVersion>,
    ) -> Option<SshVersion> {
        let mut release = self.release.lock().unwrap_or_else(|e| e.into_inner());
        if release.is_none() && self.probes.load(Ordering::SeqCst) == seen {
            *release = probe();
            self.probes.fetch_add(1, Ordering::SeqCst);
        }
        *release
    }
}

/// Asks `program` for its release. `None` when it gives none within `limits`.
fn ssh_version(program: &OsStr, limits: &RunLimits) -> Option<SshVersion> {
    let version = version_text(program, limits).and_then(|text| {
        openssh_release(&text).ok_or_else(|| "it names no OpenSSH release".to_string())
    });
    match version {
        Ok(version) => {
            debug!("[purple] MCP ssh version read: {version:?}");
            Some(version)
        }
        Err(_) if limits.stop.load(Ordering::Relaxed) => {
            debug!("[purple] MCP ssh version not read, the call was stopped");
            None
        }
        Err(e) => {
            warn!("[external] MCP ssh version not read, newer options are left out: {e}");
            None
        }
    }
}

/// What `program -V` writes to stderr. An error is for the log.
fn version_text(program: &OsStr, limits: &RunLimits) -> Result<String, String> {
    let mut child = std::process::Command::new(program)
        .arg("-V")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let shown = "ssh -V";
    let streams = start_readers(&mut child, shown, start_thread).map_err(|e| e.to_string())?;
    match wait_for_end(&mut child, &streams, limits) {
        Ok((_, _, stderr)) => Ok(stderr),
        // The process id may belong to another process, so no signal is sent.
        Err(Cut::WaitFailed(e)) => Err(e.to_string()),
        Err(cut) => {
            stop_child(&mut child, shown);
            Err(format!("{cut:?}"))
        }
    }
}

/// Runs an SSH command until it ends, its time is up or the call is stopped.
#[cfg_attr(test, allow(dead_code))]
fn ssh_exec(alias: &str, config_path: &Path, command: &str, limits: &RunLimits) -> RunOutput {
    static INSTALLED: ReleaseCache = ReleaseCache::new();
    let program = OsStr::new(SSH_PROGRAM);
    ssh_exec_with(program, &INSTALLED, alias, config_path, command, limits)
}

fn not_started(alias: &str) -> RunOutput {
    debug!("[purple] MCP ssh not started, the call was stopped: alias={alias}");
    Err(RunFailure::Stopped { started: false })
}

/// [`ssh_exec`] with the program to start and the place its release is kept
/// given by the caller.
fn ssh_exec_with(
    program: &OsStr,
    releases: &ReleaseCache,
    alias: &str,
    config_path: &Path,
    command: &str,
    limits: &RunLimits,
) -> RunOutput {
    if limits.stop.load(Ordering::Relaxed) {
        return not_started(alias);
    }
    let probe_limits = RunLimits {
        timeout_secs: VERSION_TIMEOUT_SECS.min(limits.timeout_secs),
        stop: limits.stop,
    };
    let version = releases.get(|| ssh_version(program, &probe_limits));
    // A stop can come while the release is read.
    if limits.stop.load(Ordering::Relaxed) {
        return not_started(alias);
    }
    let child = match std::process::Command::new(program)
        .args(ssh_args(version, config_path, alias, command))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return Err(RunFailure::Start(messages::ai::ssh_not_started(&e))),
    };

    watch(child, alias, limits, start_thread)
}

/// Waits for `child` within `limits` and stops it when they are reached.
fn watch(mut child: Child, alias: &str, limits: &RunLimits, start: StartThread) -> RunOutput {
    let streams = match start_readers(&mut child, alias, start) {
        Ok(streams) => streams,
        Err(e) => {
            error!("[purple] MCP ssh reader not started: alias={alias} error={e}");
            return Err(RunFailure::Start(messages::ai::ssh_not_watched(&e)));
        }
    };
    let (failure, reason) = match wait_for_end(&mut child, &streams, limits) {
        Ok((status, stdout, stderr)) => return Ok((status.code().unwrap_or(-1), stdout, stderr)),
        Err(Cut::WaitFailed(e)) => {
            // The process id may belong to another process, so no signal is sent.
            error!("[external] MCP wait for ssh failed: alias={alias} error={e}");
            return Err(RunFailure::Start(messages::ai::ssh_wait_failed(&e)));
        }
        Err(Cut::ReaderGone) => {
            error!("[purple] MCP ssh reader ended without a result: alias={alias}");
            let text = messages::ai::SSH_WAITER_GONE.to_string();
            (RunFailure::Start(text), "reader gone")
        }
        Err(Cut::TimeUp) => {
            let secs = limits.timeout_secs;
            warn!("[external] MCP SSH command timed out after {secs}s: alias={alias}");
            (RunFailure::Timeout { secs }, "timeout")
        }
        Err(Cut::Stopped) => (RunFailure::Stopped { started: true }, "call stopped"),
    };
    let StopReport { kill_needed } = stop_child(&mut child, alias);
    if kill_needed {
        warn!("[external] MCP ssh did not end on TERM and got KILL: alias={alias}");
    }
    debug!("[purple] MCP ssh stopped: alias={alias} reason={reason} kill_needed={kill_needed}");
    if !streams.drain() {
        debug!("[purple] MCP ssh output still held open by another process: alias={alias}");
    }
    Err(failure)
}

/// Why the wait ended before the child did.
#[derive(Debug)]
enum Cut {
    Stopped,
    TimeUp,
    /// A reader thread ended without handing over its stream.
    ReaderGone,
    WaitFailed(std::io::Error),
}

/// What is left of the limits of one run.
struct Clock<'a> {
    started: Instant,
    limits: &'a RunLimits<'a>,
}

impl Clock<'_> {
    /// A stop goes before a timeout when both hold.
    fn check(&self) -> Result<(), Cut> {
        if self.limits.stop.load(Ordering::Relaxed) {
            return Err(Cut::Stopped);
        }
        if self.left().is_zero() {
            return Err(Cut::TimeUp);
        }
        Ok(())
    }

    fn left(&self) -> Duration {
        Duration::from_secs(self.limits.timeout_secs).saturating_sub(self.started.elapsed())
    }
}

/// Waits until both streams and then the child have ended.
fn wait_for_end(
    child: &mut Child,
    streams: &Streams,
    limits: &RunLimits,
) -> Result<(ExitStatus, String, String), Cut> {
    let clock = Clock {
        started: Instant::now(),
        limits,
    };
    let stdout = wait_for_stream(&streams.stdout, &clock)?;
    let stderr = wait_for_stream(&streams.stderr, &clock)?;
    let status = wait_for_exit(child, &clock)?;
    Ok((status, stdout, stderr))
}

fn wait_for_stream(stream: &Receiver<String>, clock: &Clock) -> Result<String, Cut> {
    loop {
        match stream.recv_timeout(WAIT_STEP.min(clock.left())) {
            Ok(text) => return Ok(text),
            Err(RecvTimeoutError::Timeout) => clock.check()?,
            Err(RecvTimeoutError::Disconnected) => return Err(Cut::ReaderGone),
        }
    }
}

/// A child can close its streams and keep running, so this wait has the same
/// limits.
fn wait_for_exit(child: &mut Child, clock: &Clock) -> Result<ExitStatus, Cut> {
    loop {
        if let Some(status) = child.try_wait().map_err(Cut::WaitFailed)? {
            return Ok(status);
        }
        clock.check()?;
        std::thread::sleep(EXIT_POLL);
    }
}

/// How a child was stopped.
#[derive(Debug, PartialEq, Eq)]
struct StopReport {
    /// True when the child was still there after TERM.
    kill_needed: bool,
}

/// Asks `child` to end and kills it when it does not.
fn stop_child(child: &mut Child, alias: &str) -> StopReport {
    send_term(child);
    match ended_within(TERM_GRACE, || child.try_wait()) {
        Ok(true) => StopReport { kill_needed: false },
        Ok(false) => {
            end_child(child, alias);
            StopReport { kill_needed: true }
        }
        Err(e) => {
            // The process id may belong to another process, so no KILL is sent.
            error!("[external] MCP wait for a stopped ssh failed: alias={alias} error={e}");
            StopReport { kill_needed: false }
        }
    }
}

/// Looks with `poll` whether a child has ended, for at most `grace`. It looks
/// at least once.
fn ended_within(
    grace: Duration,
    mut poll: impl FnMut() -> std::io::Result<Option<ExitStatus>>,
) -> std::io::Result<bool> {
    let asked = Instant::now();
    loop {
        if poll()?.is_some() {
            return Ok(true);
        }
        if asked.elapsed() >= grace {
            return Ok(false);
        }
        std::thread::sleep(EXIT_POLL);
    }
}

/// Sends TERM to `child` alone. The caller has not waited for the child to
/// its end yet, so the process id cannot belong to another process.
#[cfg(unix)]
fn send_term(child: &Child) {
    if let Ok(pid) = libc::pid_t::try_from(child.id()) {
        // SAFETY: kill() takes plain integers and touches no memory. The pid
        // is that of a child that is not reaped.
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
    }
}

#[cfg(not(unix))]
fn send_term(_child: &Child) {}

/// Kills `child` and waits for it, so no process is left behind.
fn end_child(child: &mut Child, alias: &str) {
    let _ = child.kill();
    wait_for_killed(alias, KILL_GRACE, || child.try_wait());
}

/// Waits for a child that got KILL. One that stays longer than `grace` is
/// left to the system, so it does not hold the call.
fn wait_for_killed(
    alias: &str,
    grace: Duration,
    poll: impl FnMut() -> std::io::Result<Option<ExitStatus>>,
) {
    match ended_within(grace, poll) {
        Ok(true) => {}
        Ok(false) => warn!("[external] MCP ssh did not end on KILL and is left: alias={alias}"),
        Err(e) => error!("[external] MCP wait for a killed ssh failed: alias={alias} error={e}"),
    }
}

/// Work that runs on a thread of its own.
type Job = Box<dyn FnOnce() + Send>;

/// Starts a thread for a job. An error means the system gave no thread and
/// the job did not run.
type StartThread = fn(Job) -> std::io::Result<()>;

fn start_thread(job: Job) -> std::io::Result<()> {
    std::thread::Builder::new().spawn(job).map(drop)
}

/// Gives what a child wrote to each stream, once that stream has ended.
#[derive(Debug)]
struct Streams {
    stdout: Receiver<String>,
    stderr: Receiver<String>,
}

impl Streams {
    /// Waits up to [`DRAIN_GRACE`] for both readers to end. False when one is
    /// still reading: it ends by itself once its pipe closes.
    fn drain(&self) -> bool {
        let asked = Instant::now();
        [&self.stdout, &self.stderr].into_iter().all(|stream| {
            let left = DRAIN_GRACE.saturating_sub(asked.elapsed());
            stream.recv_timeout(left) != Err(RecvTimeoutError::Timeout)
        })
    }
}

/// Reads each stream of `child` on its own thread, so a full pipe never holds
/// the child up. Without a thread for both the child is ended.
fn start_readers(child: &mut Child, alias: &str, start: StartThread) -> std::io::Result<Streams> {
    let streams = read_on_thread(child.stdout.take(), start).and_then(|stdout| {
        let stderr = read_on_thread(child.stderr.take(), start)?;
        Ok(Streams { stdout, stderr })
    });
    if streams.is_err() {
        end_child(child, alias);
    }
    streams
}

fn read_on_thread(
    source: Option<impl std::io::Read + Send + 'static>,
    start: StartThread,
) -> std::io::Result<Receiver<String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    start(Box::new(move || {
        let text = source.map(|s| mcp_output::read_capped(s, mcp_output::CAPTURE_MAX_BYTES));
        let _ = tx.send(text.unwrap_or_default());
    }))?;
    Ok(rx)
}

#[cfg(test)]
#[path = "mcp_run_tests.rs"]
mod tests;
