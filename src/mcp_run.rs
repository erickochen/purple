//! Starts `ssh` for the MCP server and waits for it.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::{Child, Command, ExitStatus};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard, OnceLock};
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

/// Time for the rest of the group once ssh has ended. A helper that cleans up
/// on TERM ends well inside it. Every stop of a group takes this long.
const GROUP_GRACE: Duration = Duration::from_millis(200);

/// KILL ends a process at once, unless the system itself holds it. Then the
/// call goes on after this long.
const KILL_GRACE: Duration = Duration::from_secs(2);

/// Time for a program that is being started when every child got KILL. A start
/// takes a moment, unless the program is on a mount that does not answer.
#[cfg(unix)]
const START_GRACE: Duration = Duration::from_secs(1);

/// Time for the pipes to close after ssh is gone.
const DRAIN_GRACE: Duration = Duration::from_secs(1);

/// What a stop takes besides its graces: a loaded machine and the audit line.
const STOP_MARGIN: Duration = Duration::from_secs(1);

/// The longest a stop of every running ssh takes: each of the four graces
/// above in full plus a margin.
pub(crate) const STOP_MAX: Duration = TERM_GRACE
    .saturating_add(GROUP_GRACE)
    .saturating_add(KILL_GRACE)
    .saturating_add(DRAIN_GRACE)
    .saturating_add(STOP_MARGIN);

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

/// The children that run, so the end of the server can reach each of them.
/// A child is added, reaped and signaled from here under one lock. So a
/// signal never goes to an id that belongs to another process.
struct Registry(Mutex<Children>);

struct Children {
    /// The process id of each child and whom its stop signals.
    running: Vec<(u32, Target)>,
    /// How many programs are being started and are not in `running` yet.
    starting: usize,
    /// True once every child got KILL. None starts after that.
    closed: bool,
}

static STARTED: Registry = Registry::new();

impl Registry {
    const fn new() -> Self {
        Self(Mutex::new(Children {
            running: Vec::new(),
            starting: 0,
            closed: false,
        }))
    }

    fn children(&self) -> MutexGuard<'_, Children> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Starts `command` and keeps the child until it is reaped. `None` once
    /// the registry is closed.
    fn start(&self, command: &mut Command, target: Target) -> Option<std::io::Result<Child>> {
        #[cfg(unix)]
        if target == Target::Group {
            // Zero makes the child the leader of a group with its own id.
            std::os::unix::process::CommandExt::process_group(command, 0);
        }
        self.start_by(target, || command.spawn())
    }

    /// [`Self::start`] with the start itself given by the caller. It runs
    /// without the lock: a program on a mount that does not answer can hold
    /// it for good.
    fn start_by(
        &self,
        target: Target,
        spawn: impl FnOnce() -> std::io::Result<Child>,
    ) -> Option<std::io::Result<Child>> {
        {
            let mut children = self.children();
            if children.closed {
                return None;
            }
            children.starting += 1;
        }
        let mut started = spawn();
        let mut children = self.children();
        children.starting -= 1;
        if let Ok(child) = &mut started {
            // The registry closed during the start and did not know this
            // child. It waits until `starting` is zero, so KILL goes out first.
            if children.closed {
                signal(child, target, Signal::Kill);
                return None;
            }
            children.running.push((child.id(), target));
        }
        Some(started)
    }

    /// Takes the exit status of `child` once it has ended.
    fn reap(&self, child: &mut Child) -> std::io::Result<Option<ExitStatus>> {
        match ended_unreaped(child) {
            Ok(false) => return Ok(None),
            Ok(true) => {}
            Err(e) => {
                self.forget(child);
                return Err(e);
            }
        }
        let mut children = self.children();
        children.running.retain(|(id, _)| *id != child.id());
        child.try_wait()
    }

    /// Drops a child whose id may belong to another process.
    fn forget(&self, child: &Child) {
        let mut children = self.children();
        children.running.retain(|(id, _)| *id != child.id());
    }

    fn count(&self) -> usize {
        self.children().running.len()
    }

    /// Sends KILL to every child and lets none start after it. One that is
    /// being started gets KILL from its runner, for which this waits at most
    /// `grace`.
    #[cfg(unix)]
    fn kill_all(&self, grace: Duration) {
        {
            let mut children = self.children();
            children.closed = true;
            for (id, target) in &children.running {
                send(*id, *target, Signal::Kill);
            }
        }
        let _ = ended_within(grace, || Ok(self.children().starting == 0));
    }
}

/// How many programs this process started for a call and has not reaped.
#[cfg(unix)]
pub(crate) fn running_ssh() -> usize {
    STARTED.count()
}

/// Ends every running ssh at once. Meant for a server that ends itself next.
#[cfg(unix)]
pub(crate) fn kill_running_ssh() {
    STARTED.kill_all(START_GRACE);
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
    let mut probe = Command::new(program);
    probe
        .arg("-V")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    // The probe starts no other program, so it gets no group of its own.
    let (shown, target) = ("ssh -V", Target::Child);
    // No program starts once the server ends, which is a stop.
    let mut child = STARTED
        .start(&mut probe, target)
        .ok_or_else(|| format!("{:?}", Cut::Stopped))?
        .map_err(|e| e.to_string())?;
    let streams =
        start_readers(&mut child, shown, target, start_thread).map_err(|e| e.to_string())?;
    match wait_for_end(&mut child, &streams, limits) {
        Ok((_, _, stderr)) => Ok(stderr),
        // The process id may belong to another process, so no signal is sent.
        Err(Cut::WaitFailed(e)) => Err(e.to_string()),
        Err(cut) => {
            let stopped = stop_child(&mut child, shown, target);
            if stopped.is_err() {
                log_stop(shown, target, "probe not done", &stopped);
            }
            Err(format!("{cut:?}"))
        }
    }
}

/// Runs an SSH command until it ends, its time is up or the call is stopped.
#[cfg_attr(test, allow(dead_code))]
fn ssh_exec(alias: &str, config_path: &Path, command: &str, limits: &RunLimits) -> RunOutput {
    static INSTALLED: ReleaseCache = ReleaseCache::new();
    let program = OsStr::new(SSH_PROGRAM);
    ssh_exec_with(
        program,
        &INSTALLED,
        stop_target(),
        alias,
        config_path,
        command,
        limits,
    )
}

/// Decides at the start of the server whether ssh gets a group of its own.
pub(crate) fn choose_group() {
    stop_target();
}

/// Whom a stop signals in this process. It stays as it was first decided.
fn stop_target() -> Target {
    static CHOSEN: OnceLock<Target> = OnceLock::new();
    *CHOSEN.get_or_init(|| target_for(has_terminal()))
}

/// Whom a stop signals in a server with or without a controlling terminal.
/// With one ssh stays in the group of purple: the system suspends a program
/// of another group that asks a question there.
fn target_for(has_terminal: bool) -> Target {
    if has_terminal {
        debug!("[purple] MCP server has a terminal, ssh stays in its group");
        Target::Child
    } else {
        debug!("[purple] MCP server has no terminal, ssh gets a group of its own");
        Target::Group
    }
}

/// How a look opens a terminal. It does not take one that is free and does not
/// wait for one whose window is closed.
#[cfg(unix)]
const LOOK_FLAGS: libc::c_int = libc::O_NOCTTY | libc::O_NONBLOCK;

/// True when this process has a controlling terminal, whatever its input is.
#[cfg(unix)]
fn has_terminal() -> bool {
    open_to_look(Path::new("/dev/tty")).is_ok()
}

#[cfg(unix)]
fn open_to_look(terminal: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut look = std::fs::OpenOptions::new();
    look.read(true).write(true).custom_flags(LOOK_FLAGS);
    look.open(terminal)
}

#[cfg(not(unix))]
fn has_terminal() -> bool {
    std::io::IsTerminal::is_terminal(&std::io::stdin())
}

fn not_started(alias: &str) -> RunOutput {
    debug!("[purple] MCP ssh not started, the call was stopped: alias={alias}");
    Err(RunFailure::Stopped { started: false })
}

/// [`ssh_exec`] with the program to start, the place its release is kept and
/// whom a stop signals given by the caller.
fn ssh_exec_with(
    program: &OsStr,
    releases: &ReleaseCache,
    target: Target,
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
    let mut ssh = Command::new(program);
    ssh.args(ssh_args(version, config_path, alias, command))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let child = match STARTED.start(&mut ssh, target) {
        Some(Ok(child)) => child,
        Some(Err(e)) => return Err(RunFailure::Start(messages::ai::ssh_not_started(&e))),
        None => return not_started(alias),
    };

    watch(child, alias, target, limits, start_thread)
}

/// Waits for `child` within `limits` and stops `target` when they are reached.
fn watch(
    mut child: Child,
    alias: &str,
    target: Target,
    limits: &RunLimits,
    start: StartThread,
) -> RunOutput {
    let streams = match start_readers(&mut child, alias, target, start) {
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
    let stopped = stop_child(&mut child, alias, target);
    log_stop(alias, target, reason, &stopped);
    if !streams.drain() {
        debug!("[purple] MCP ssh output still held open by another process: alias={alias}");
    }
    Err(failure)
}

/// Logs how a stop went and who got KILL in it.
fn log_stop(alias: &str, target: Target, reason: &str, stopped: &std::io::Result<StopReport>) {
    let kill_needed = match stopped {
        Ok(report) => report.kill_needed,
        Err(e) => {
            error!(
                "[external] MCP ssh got TERM and no KILL, the wait for it failed: alias={alias} reason={reason} error={e}"
            );
            return;
        }
    };
    if kill_needed {
        warn!("[external] MCP ssh did not end on TERM and got KILL: alias={alias}");
    }
    let group = match target {
        Target::Group => " and its group got KILL",
        Target::Child => "",
    };
    debug!(
        "[purple] MCP ssh stopped{group}: alias={alias} reason={reason} kill_needed={kill_needed}"
    );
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
        if let Some(status) = STARTED.reap(child).map_err(Cut::WaitFailed)? {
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

/// Whom a stop signals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// The child alone. It shares the group of purple.
    Child,
    /// The group the child leads.
    Group,
}

/// Asks `target` to end and kills what does not. The child is reaped last, so
/// its id and that of its group belong to no other process before that. An
/// error means that the wait failed: then the ids may belong to another
/// process, so no KILL is sent.
fn stop_child(child: &mut Child, alias: &str, target: Target) -> std::io::Result<StopReport> {
    stop_child_with(child, alias, target, TERM_GRACE, || {
        std::thread::sleep(GROUP_GRACE);
    })
}

/// [`stop_child`] with the time TERM gets and the wait for the rest of the
/// group given by the caller.
fn stop_child_with(
    child: &mut Child,
    alias: &str,
    target: Target,
    term_grace: Duration,
    wait_for_group: impl FnOnce(),
) -> std::io::Result<StopReport> {
    signal(child, target, Signal::Term);
    let ended = ended_within(term_grace, || ended_unreaped(child))
        .inspect_err(|_| STARTED.forget(child))?;
    if ended && target == Target::Group {
        wait_for_group();
    }
    end_child(child, alias, target);
    Ok(StopReport {
        kill_needed: !ended,
    })
}

/// Looks with `poll` whether a child has ended, for at most `grace`. It looks
/// at least once.
fn ended_within(
    grace: Duration,
    mut poll: impl FnMut() -> std::io::Result<bool>,
) -> std::io::Result<bool> {
    let asked = Instant::now();
    loop {
        if poll()? {
            return Ok(true);
        }
        if asked.elapsed() >= grace {
            return Ok(false);
        }
        std::thread::sleep(EXIT_POLL);
    }
}

/// Tells whether `child` has ended and leaves its exit status in place, so its
/// process id stays taken.
#[cfg(unix)]
fn ended_unreaped(child: &mut Child) -> std::io::Result<bool> {
    // SAFETY: siginfo_t holds plain data, for which all zeros is a valid value.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let options = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
    // SAFETY: waitid() writes to `info` alone, which lives through the call.
    let result = unsafe { libc::waitid(libc::P_PID, child.id(), &mut info, options) };
    if result != 0 {
        let error = std::io::Error::last_os_error();
        // A signal cut the look short. The caller looks again.
        return match error.kind() {
            std::io::ErrorKind::Interrupted => Ok(false),
            _ => Err(error),
        };
    }
    // macOS also answers for a child that is suspended. Zero means no answer.
    let ended = [libc::CLD_EXITED, libc::CLD_KILLED, libc::CLD_DUMPED];
    Ok(ended.contains(&info.si_code))
}

#[cfg(not(unix))]
fn ended_unreaped(child: &mut Child) -> std::io::Result<bool> {
    child.try_wait().map(|status| status.is_some())
}

/// What a stop sends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Signal {
    Term,
    Kill,
}

/// Sends `what` to `child` or to the group it leads.
#[cfg(unix)]
fn signal(child: &mut Child, target: Target, what: Signal) {
    send(child.id(), target, what);
}

/// Sends `what` to the child `id` or to the group it leads. The caller knows
/// that the child is not reaped yet, so neither id can belong to another
/// process. A target with nobody left gives an error that needs no answer.
#[cfg(unix)]
fn send(id: u32, target: Target, what: Signal) {
    let Ok(pid) = libc::pid_t::try_from(id) else {
        return;
    };
    let receiver = match target {
        Target::Child => pid,
        Target::Group => -pid,
    };
    // A suspended program acts on TERM once it continues.
    let numbers: &[libc::c_int] = match what {
        Signal::Term => &[libc::SIGTERM, libc::SIGCONT],
        Signal::Kill => &[libc::SIGKILL],
    };
    for number in numbers {
        // SAFETY: kill() takes plain integers and touches no memory. The group
        // id is taken for as long as the child is not reaped.
        unsafe {
            libc::kill(receiver, *number);
        }
    }
}

#[cfg(not(unix))]
fn signal(child: &mut Child, _target: Target, what: Signal) {
    if what == Signal::Kill {
        let _ = child.kill();
    }
}

/// Kills `target` and waits for the child, so no process is left behind.
fn end_child(child: &mut Child, alias: &str, target: Target) {
    signal(child, target, Signal::Kill);
    wait_for_killed(alias, KILL_GRACE, || STARTED.reap(child));
}

/// Waits for a child that got KILL. One that stays longer than `grace` is
/// left to the system, so it does not hold the call.
fn wait_for_killed(
    alias: &str,
    grace: Duration,
    mut poll: impl FnMut() -> std::io::Result<Option<ExitStatus>>,
) {
    match ended_within(grace, || poll().map(|status| status.is_some())) {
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
/// the child up. Without a thread for both `target` is ended.
fn start_readers(
    child: &mut Child,
    alias: &str,
    target: Target,
    start: StartThread,
) -> std::io::Result<Streams> {
    let streams = read_on_thread(child.stdout.take(), start).and_then(|stdout| {
        let stderr = read_on_thread(child.stderr.take(), start)?;
        Ok(Streams { stdout, stderr })
    });
    if streams.is_err() {
        end_child(child, alias, target);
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
