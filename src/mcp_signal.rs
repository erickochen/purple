//! Stops every running ssh before a signal ends the MCP server. A signal for
//! purple alone does not reach ssh, nor does one for the group of purple when
//! ssh runs in a group of its own.
//!
//! A handler does the work and not a blocked signal that a thread waits for:
//! ssh would inherit the blocked signal and ignore the TERM of a stop. A
//! handler is back to its default in a program that is started.

use std::io::{PipeReader, Read};
use std::os::fd::{AsRawFd, IntoRawFd};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use libc::c_int;
use log::{debug, info, warn};

use crate::mcp_requests::{SharedRequests, lock};
use crate::mcp_run::{STOP_MAX, kill_running_ssh, running_ssh};

/// The signals that end a server from outside.
const HANDLED: [c_int; 4] = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGQUIT];

/// How often the end of the running call is looked for. A second signal ends
/// the wait at once.
const LOOK_AGAIN: Duration = Duration::from_millis(10);

/// Time for a call that went to no host. It writes its audit line at once,
/// unless it waits for a person, who can take minutes.
const NO_HOST_GRACE: Duration = Duration::from_millis(500);

/// Time for the log line about a signal. A client that does not read stderr
/// holds that line up for good.
const LOG_GRACE: Duration = Duration::from_millis(200);

/// What a shell adds to the number of a signal that ended a program.
const ENDED_BY_SIGNAL: c_int = 128;

/// The end of the pipe the handler writes to.
static PIPE: AtomicI32 = AtomicI32::new(-1);

/// Passes the number of a signal on. It takes no lock and no memory, so it is
/// safe at any point of the program.
extern "C" fn pass_on(signal: c_int) {
    let number = signal as u8;
    // SAFETY: write() may run in a signal handler. It reads one byte that
    // lives through the call.
    unsafe {
        libc::write(PIPE.load(Ordering::Relaxed), (&raw const number).cast(), 1);
    }
}

/// Makes a signal stop the running calls in `requests` before it ends this
/// process. Meant for the process of the MCP server alone.
pub(crate) fn stop_calls_on_signal(requests: SharedRequests) {
    match set_up(requests) {
        Ok(()) => debug!("[purple] MCP signal handlers set"),
        Err(e) => warn!("[purple] MCP signal handlers not set, a signal can leave ssh behind: {e}"),
    }
}

fn set_up(requests: SharedRequests) -> std::io::Result<()> {
    let (signals, writer) = std::io::pipe()?;
    // The handler needs this end for as long as the process lives.
    PIPE.store(writer.into_raw_fd(), Ordering::SeqCst);
    std::thread::Builder::new().spawn(move || end_on_signal(signals, &requests))?;
    HANDLED.into_iter().try_for_each(handle)
}

/// Sets the handler for `signal`. One that is ignored from the start, as HUP
/// is under `nohup`, stays ignored.
fn handle(signal: c_int) -> std::io::Result<()> {
    // SAFETY: sigaction holds plain data, for which all zeros is a valid value.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    // SAFETY: with no new action the call only fills `action`.
    if unsafe { libc::sigaction(signal, std::ptr::null(), &mut action) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    if action.sa_sigaction == libc::SIG_IGN {
        return Ok(());
    }
    action.sa_sigaction = pass_on as *const () as libc::sighandler_t;
    action.sa_flags = libc::SA_RESTART;
    // SAFETY: both calls touch `action` alone. The handler takes the signal
    // number, as SA_SIGINFO is not set.
    let set = unsafe {
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(signal, &action, std::ptr::null_mut())
    };
    if set != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Waits for a signal, stops what runs and then lets the signal end the
/// process. Nothing on this thread writes, and the locks it takes are never
/// held during a write, so a client that reads nothing cannot hold it up.
fn end_on_signal(mut signals: PipeReader, requests: &SharedRequests) {
    let Some(signal) = next_signal(&mut signals) else {
        return;
    };
    let last = stop_calls(&mut signals, signal, requests);
    // Nothing runs after a stop that went to its end.
    kill_running_ssh();
    end_with(last);
}

/// Stops the running call and waits until it is finished. Its audit line is
/// there by then. Gives the signal to end with.
fn stop_calls(signals: &mut PipeReader, first: c_int, requests: &SharedRequests) -> c_int {
    let at_host = {
        let mut requests = lock(requests);
        requests.end_input();
        requests.is_at_host()
    };
    let running = running_ssh();
    let asked = Instant::now();
    // Without a thread the line is left out.
    let line = std::thread::Builder::new().spawn(move || {
        info!("[purple] MCP server ends on a signal: signal={first} running_ssh={running}");
    });
    let logged = || {
        let written = line.as_ref().map_or(true, |line| line.is_finished());
        written || asked.elapsed() >= LOG_GRACE
    };
    let longest = if at_host { STOP_MAX } else { NO_HOST_GRACE };
    wait_for_calls(signals, first, longest, || {
        lock(requests).is_idle() && logged()
    })
}

/// Waits until `done` or for at most `longest`. Gives the signal to end with:
/// `first`, or a second one, which ends the wait at once.
fn wait_for_calls(
    signals: &mut PipeReader,
    first: c_int,
    longest: Duration,
    mut done: impl FnMut() -> bool,
) -> c_int {
    let asked = Instant::now();
    while !done() && asked.elapsed() < longest {
        if has_signal(signals) {
            return next_signal(signals).unwrap_or(first);
        }
    }
    first
}

fn next_signal(signals: &mut PipeReader) -> Option<c_int> {
    let mut number = [0u8];
    signals.read_exact(&mut number).ok()?;
    Some(c_int::from(number[0]))
}

/// Waits up to [`LOOK_AGAIN`] for another signal.
fn has_signal(signals: &PipeReader) -> bool {
    let mut look = libc::pollfd {
        fd: signals.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let pause = c_int::try_from(LOOK_AGAIN.as_millis()).unwrap_or(c_int::MAX);
    // SAFETY: poll() gets one entry that lives through the call.
    unsafe { libc::poll(&mut look, 1, pause) > 0 }
}

/// Ends this process with `signal`, so its exit status names that signal.
fn end_with(signal: c_int) -> ! {
    // SAFETY: both calls take plain integers. The default action of each
    // handled signal ends the process.
    unsafe {
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
    // Only a signal that is blocked gets here.
    std::process::exit(ENDED_BY_SIGNAL + signal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Far over what any step here takes.
    const GENEROUS: Duration = Duration::from_secs(60);

    #[test]
    fn a_signal_stops_the_call_and_waits_until_it_is_finished() {
        /// What the audit line takes here. A server that does not wait for it
        /// ends well before.
        const SLOW_LINE: Duration = Duration::from_millis(200);
        let (mut signals, _writer) = std::io::pipe().unwrap();
        let requests = SharedRequests::default();
        let id = serde_json::json!(1);
        lock(&requests).read(&id);
        lock(&requests).begin(&id);
        lock(&requests).go_to_host();
        let stop = lock(&requests).stop_flag();
        let (steps, seen) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let line_written = steps.clone();
            let (requests, stop, id) = (&requests, &stop, &id);
            scope.spawn(move || {
                let deadline = Instant::now() + GENEROUS;
                while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
                    std::thread::sleep(LOOK_AGAIN);
                }
                // No ssh runs here, as between the end of ssh and this line.
                std::thread::sleep(SLOW_LINE);
                line_written.send("audit line").unwrap();
                lock(requests).finish(id);
            });
            let last = stop_calls(&mut signals, libc::SIGTERM, requests);
            steps.send("server ends").unwrap();
            assert_eq!(last, libc::SIGTERM);
        });
        drop(steps);
        assert_eq!(
            seen.iter().collect::<Vec<_>>(),
            ["audit line", "server ends"]
        );
    }

    #[test]
    fn a_call_that_waits_for_a_person_holds_the_server_for_a_moment_only() {
        let (mut signals, _writer) = std::io::pipe().unwrap();
        let requests = SharedRequests::default();
        let id = serde_json::json!(1);
        lock(&requests).read(&id);
        lock(&requests).begin(&id);
        // Nobody finishes this call.
        let asked = Instant::now();
        let last = stop_calls(&mut signals, libc::SIGTERM, &requests);
        assert_eq!(last, libc::SIGTERM);
        assert!(asked.elapsed() >= NO_HOST_GRACE);
        assert!(asked.elapsed() < GENEROUS);
    }

    #[test]
    fn a_second_signal_ends_the_wait_at_once() {
        let (mut signals, mut writer) = std::io::pipe().unwrap();
        writer.write_all(&[libc::SIGINT as u8]).unwrap();
        let asked = Instant::now();
        let last = wait_for_calls(&mut signals, libc::SIGTERM, GENEROUS, || false);
        assert_eq!(last, libc::SIGINT);
        assert!(asked.elapsed() < GENEROUS);
    }

    #[test]
    fn the_wait_ends_with_the_calls_and_at_its_bound() {
        let (mut signals, _writer) = std::io::pipe().unwrap();
        let mut looks = 0;
        let last = wait_for_calls(&mut signals, libc::SIGTERM, GENEROUS, || {
            looks += 1;
            looks == 3
        });
        assert_eq!((last, looks), (libc::SIGTERM, 3));
        let last = wait_for_calls(&mut signals, libc::SIGHUP, Duration::ZERO, || false);
        assert_eq!(last, libc::SIGHUP);
    }
}
