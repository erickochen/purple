//! File helpers: atomic writes, lock files, backups and private permissions.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use log::{debug, error};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Advisory file lock using a `.lock` file.
/// The lock is released when the `FileLock` is dropped.
pub struct FileLock {
    lock_path: PathBuf,
    #[cfg(unix)]
    _file: fs::File,
}

impl FileLock {
    /// Acquire an advisory lock for the given path.
    /// Creates a `.purple_lock` file alongside the target and holds an `flock` on it.
    /// Blocks until the lock is acquired (or returns an error on failure).
    pub fn acquire(path: &Path) -> io::Result<Self> {
        create_private_parent(path)?;
        let mut lock_name = path.file_name().unwrap_or_default().to_os_string();
        lock_name.push(".purple_lock");
        let lock_path = path.with_file_name(lock_name);

        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let file = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(&lock_path)?;

            // SAFETY: flock() is safe to call on any valid file descriptor.
            // The fd comes from a File we just opened and own. LOCK_EX
            // requests an exclusive advisory lock, blocking until acquired.
            let ret =
                unsafe { libc::flock(std::os::unix::io::AsRawFd::as_raw_fd(&file), libc::LOCK_EX) };
            if ret != 0 {
                return Err(io::Error::last_os_error());
            }

            Ok(FileLock {
                lock_path,
                _file: file,
            })
        }

        #[cfg(not(unix))]
        {
            // On non-Unix, use a simple lock file (best-effort)
            let file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
                .or_else(|_| {
                    // If it already exists, wait briefly and retry
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    fs::remove_file(&lock_path).ok();
                    fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&lock_path)
                })?;
            Ok(FileLock {
                lock_path,
                _file: file,
            })
        }
    }

    /// [`FileLock::acquire`] that gives up after `wait`, with the error
    /// `TimedOut`.
    #[cfg(unix)]
    pub fn acquire_within(path: &Path, wait: Duration) -> io::Result<Self> {
        use std::os::unix::fs::OpenOptionsExt;
        use std::os::unix::io::AsRawFd;

        create_private_parent(path)?;
        let mut lock_name = path.file_name().unwrap_or_default().to_os_string();
        lock_name.push(".purple_lock");
        let lock_path = path.with_file_name(lock_name);
        let file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&lock_path)?;
        let began = Instant::now();
        loop {
            // SAFETY: the descriptor comes from a File this function owns.
            // LOCK_NB makes the call return at once when another holds it.
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
                return Ok(FileLock {
                    lock_path,
                    _file: file,
                });
            }
            let error = io::Error::last_os_error();
            let held = matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            );
            if !held {
                return Err(error);
            }
            if began.elapsed() >= wait {
                let text = format!("still held elsewhere after {wait:?}");
                return Err(io::Error::new(io::ErrorKind::TimedOut, text));
            }
            std::thread::sleep(LOCK_RETRY_PAUSE);
        }
    }

    /// Without `flock` the lock waits for a fixed short time by itself.
    #[cfg(not(unix))]
    pub fn acquire_within(path: &Path, _wait: Duration) -> io::Result<Self> {
        Self::acquire(path)
    }
}

/// How often a bounded wait tries the lock. Short next to the write of about
/// 10 ms that a lock covers.
#[cfg(unix)]
const LOCK_RETRY_PAUSE: Duration = Duration::from_millis(5);

/// Create the missing parent directories of `path`, private to the user
/// (0700 on unix). Existing directories keep their mode.
fn create_private_parent(path: &Path) -> io::Result<()> {
    let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return Ok(());
    };
    if parent.exists() {
        return Ok(());
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(parent)?;
    debug!("[purple] Created directory {}", parent.display());
    Ok(())
}

/// A log file is set aside once it is larger than this, in bytes. One rule
/// for every log purple keeps.
pub const LOG_MAX_BYTES: u64 = 5 * 1024 * 1024;

/// Where a log goes when it is set aside: the same name with `.1`. One
/// older file is kept, the one before it is dropped.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".1");
    path.with_file_name(name)
}

/// Opens a log to append to, for the user alone (0600 on unix). A log that
/// is already there gets that mode too, unless it is a link.
pub fn open_private_log(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(PRIVATE_FILE_MODE);
    }
    let file = options.open(path)?;
    make_private_if_present(path);
    Ok(file)
}

/// The mode of a file that only its owner may read and write.
#[cfg(unix)]
const PRIVATE_FILE_MODE: u32 = 0o600;

/// Makes the plain file at `path` private to the user. A link keeps the
/// mode of its target, which the user chose. Best effort: a file that
/// cannot change mode is used as it is.
pub fn make_private_if_present(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let plain = fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file());
        if plain {
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(PRIVATE_FILE_MODE));
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Moves a log over `max_bytes` to its backup name and says how many bytes
/// it held. `None` when it is small enough, missing or no plain file. The
/// backup is for the user alone, like the log.
///
/// Two processes that start together take turns, so only one of them moves
/// the file.
pub fn set_aside_when_over(path: &Path, max_bytes: u64) -> io::Result<Option<u64>> {
    let over = |path: &Path| {
        // A log behind a link counts by the size of the file it points at.
        fs::metadata(path)
            .ok()
            .filter(|meta| meta.is_file() && meta.len() > max_bytes)
    };
    // Most starts find a small log and take no turn at all.
    if over(path).is_none() {
        return Ok(None);
    }
    let _turn = FileLock::acquire(path)?;
    // Another process may have moved it while this one waited.
    let Some(meta) = over(path) else {
        return Ok(None);
    };
    make_private_if_present(path);
    fs::rename(path, backup_path(path))?;
    Ok(Some(meta.len()))
}

impl Drop for FileLock {
    fn drop(&mut self) {
        // On Unix, flock is released when the file descriptor is closed (automatic).
        // The lockfile itself is intentionally left on disk: unlinking it here
        // creates a race where a second process opens a fresh inode at the
        // same path and obtains an independent flock, so both processes
        // think they hold the lock. Leaving the file (1 byte at chmod 600)
        // matches the standard advisory-lock pattern.
        // The `lock_path` field is kept for diagnostics (Debug, logging).
        let _ = &self.lock_path;
    }
}

/// Atomic write: write content to a PID-suffixed temp file with chmod 600, then rename.
/// Uses O_EXCL (create_new) to prevent symlink attacks on the temp file path.
/// Cleans up the temp file on failure.
///
/// When the target file already exists, its mode is preserved across the
/// rename — clamped to a minimum of 0o600 so a write never widens the
/// permission set of an SSH config file. A target with mode 0o644 stays
/// 0o644; a target with mode 0o400 is tightened from 0o600 (the temp file's
/// initial mode) up to 0o600 — i.e. the more restrictive of the two wins
/// only when it's still at least 0o600.
///
/// Logs a warning when the target is a hard link with more than one name:
/// `rename(2)` substitutes the inode atomically, so any sibling hard link
/// silently keeps the OLD content. Common dotfiles managers (chezmoi, stow)
/// use symlinks rather than hard links so this is rare, but worth surfacing.
pub fn atomic_write(path: &Path, content: &[u8]) -> io::Result<()> {
    debug!("[purple] Atomic write: {}", path.display());
    // Ensure parent directory exists
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    // Capture the target's existing mode (if it exists) so the rename does
    // not silently flip e.g. 0o644 to 0o600. `symlink_metadata` here would
    // miss the case where the target is a symlink we just resolved; use
    // `metadata` which follows.
    #[cfg(unix)]
    let target_mode: Option<u32> = {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(path).ok().map(|m| m.mode() & 0o777)
    };

    // Detect hard-linked targets and emit a one-time warning so a user with
    // a dotfiles repo hard-linked into ~/.ssh sees why their other name
    // diverges after a save.
    #[cfg(unix)]
    if let Ok(meta) = fs::symlink_metadata(path) {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() > 1 {
            log::warn!(
                "[purple] {} has {} hard links; atomic write will keep this name's content but leave siblings pointing at the previous inode",
                path.display(),
                meta.nlink()
            );
        }
    }

    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(format!(".purple_tmp.{}", std::process::id()));
    let tmp_path = path.with_file_name(tmp_name);

    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        // Try O_EXCL first. If a stale tmp file exists from a crashed run, remove
        // it and retry once. This avoids a TOCTOU gap from removing before creating.
        let open = || {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp_path)
        };
        let mut file = match open() {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&tmp_path);
                open().map_err(|e| {
                    io::Error::new(
                        e.kind(),
                        format!("Failed to create temp file {}: {}", tmp_path.display(), e),
                    )
                })?
            }
            Err(e) => {
                return Err(io::Error::new(
                    e.kind(),
                    format!("Failed to create temp file {}: {}", tmp_path.display(), e),
                ));
            }
        };
        if let Err(e) = file.write_all(content) {
            drop(file);
            let _ = fs::remove_file(&tmp_path);
            return Err(e);
        }
        if let Err(e) = file.sync_all() {
            drop(file);
            let _ = fs::remove_file(&tmp_path);
            return Err(e);
        }
        // Preserve the target's mode if it existed. Clamp to a minimum of
        // 0o600 so an SSH config file is never silently widened by this
        // write; 0o400 or 0o600 stays as-is, 0o644 stays 0o644, anything
        // wider keeps its original perms. Best-effort: a chmod failure
        // shouldn't abort the write (the temp file is already at 0o600).
        if let Some(mode) = target_mode {
            use std::os::unix::fs::PermissionsExt;
            let preserved = if mode < 0o600 { 0o600 } else { mode };
            if let Err(e) = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(preserved)) {
                debug!(
                    "[purple] could not preserve target mode {:o} on {}: {e}",
                    preserved,
                    tmp_path.display()
                );
            }
        }
    }

    #[cfg(not(unix))]
    {
        if let Err(e) = fs::write(&tmp_path, content) {
            let _ = fs::remove_file(&tmp_path);
            return Err(e);
        }
        // sync_all via reopen since fs::write doesn't return a File handle
        match fs::File::open(&tmp_path) {
            Ok(f) => {
                if let Err(e) = f.sync_all() {
                    let _ = fs::remove_file(&tmp_path);
                    return Err(e);
                }
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(e);
            }
        }
    }

    let result = fs::rename(&tmp_path, path);
    if let Err(ref err) = result {
        let _ = fs::remove_file(&tmp_path);
        error!("[purple] Atomic write failed: {}: {err}", path.display());
        return result;
    }

    // Durable rename: the temp file's data was synced before rename, but the
    // directory entry change produced by `rename` lives in the page cache
    // until the parent directory itself is synced. Without this, a crash
    // within seconds of save can leave the directory pointing at the old
    // inode (= silently dropped edit). Best-effort: log but don't fail the
    // write if the parent sync itself fails — the rename already succeeded.
    #[cfg(unix)]
    if let Some(parent) = path.parent()
        && let Err(err) = fs::File::open(parent).and_then(|d| d.sync_all())
    {
        debug!(
            "[purple] parent dir sync after rename failed (rename succeeded): {}: {err}",
            parent.display()
        );
    }

    result
}

/// Read and parse a JSON file. On a parse error the corrupt file is preserved
/// aside as `<path>.corrupt-<now>` (best-effort) before returning `None`, so a
/// future debugger can recover it. Missing files and other read errors also
/// return `None`. `now` (epoch seconds) stamps the corrupt-backup name. Shared
/// by the on-disk JSON ledgers (key activity, snippet runs).
pub fn read_json_recovering<T: DeserializeOwned>(path: &Path, now: u64) -> Option<T> {
    match fs::read_to_string(path) {
        Ok(s) => match serde_json::from_str::<T>(&s) {
            Ok(value) => Some(value),
            Err(e) => {
                let backup = path.with_extension(format!("json.corrupt-{now}"));
                if let Err(rename_err) = fs::rename(path, &backup) {
                    debug!(
                        "[purple] json read: parse failed and could not preserve corrupt file: parse={e} rename={rename_err}",
                    );
                } else {
                    debug!(
                        "[purple] json read: parse failed, preserved corrupt file at {}: {e}",
                        backup.display(),
                    );
                }
                None
            }
        },
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                debug!("[purple] json read failed for {}: {e}", path.display());
            }
            None
        }
    }
}

/// Serialize `value` as pretty JSON and write it atomically via [`atomic_write`].
pub fn write_json_pretty<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let body = serde_json::to_vec_pretty(value)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    atomic_write(path, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_lock_does_not_remove_lockfile_on_drop() {
        // Regression for the lockfile-unlink race: a second process can open
        // a new inode at the same path between fd-close and remove_file,
        // and then both processes hold flock on independent inodes.
        // Leaving the lockfile in place after drop prevents this entirely.
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("config");
        let lockfile = dir.path().join("config.purple_lock");

        {
            let _lock = FileLock::acquire(&target).expect("acquire");
            assert!(lockfile.exists(), "lockfile must be created on acquire");
        }
        assert!(
            lockfile.exists(),
            "lockfile must remain after drop (not unlinked)"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_bounded_lock_gives_up_while_it_is_held_and_works_once_it_is_free() {
        const WAIT: Duration = Duration::from_millis(50);
        // Far over the wait and what a loaded machine adds to it.
        const PATIENCE: Duration = Duration::from_secs(60);
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("requests");
        let held = FileLock::acquire(&target).expect("acquire");
        let (done, outcome) = std::sync::mpsc::channel();
        let wanted = target.clone();
        // A thread of its own, so a wait without an end fails the test.
        std::thread::spawn(move || {
            let error = FileLock::acquire_within(&wanted, WAIT).err();
            done.send(error.map(|e| e.kind())).ok();
        });
        let outcome = outcome.recv_timeout(PATIENCE).expect("an end to the wait");
        assert_eq!(outcome, Some(io::ErrorKind::TimedOut));
        drop(held);
        let taken = FileLock::acquire_within(&target, PATIENCE).expect("free");
        // It holds the same lock file the unbounded one does.
        assert!(FileLock::acquire_within(&target, Duration::ZERO).is_err());
        drop(taken);
        assert!(FileLock::acquire_within(&target, PATIENCE).is_ok());
    }

    // A config path in a directory that does not exist yet still locks, so
    // the first save can create both.
    #[test]
    fn file_lock_creates_missing_parent_directories_privately() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("new").join("sub").join("config");
        {
            let _lock = FileLock::acquire(&target).expect("acquire");
        }
        assert!(dir.path().join("new/sub/config.purple_lock").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for created in ["new", "new/sub"] {
                let mode = std::fs::metadata(dir.path().join(created))
                    .expect("created dir")
                    .permissions()
                    .mode()
                    & 0o777;
                assert_eq!(mode, 0o700, "{created} must be private");
            }
        }
    }

    #[test]
    fn atomic_write_creates_file_with_content() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("file");
        atomic_write(&target, b"hello\n").expect("write");
        let content = std::fs::read_to_string(&target).expect("read");
        assert_eq!(content, "hello\n");
    }

    #[test]
    fn atomic_write_replaces_existing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("file");
        std::fs::write(&target, b"old").expect("write old");
        atomic_write(&target, b"new").expect("write new");
        let content = std::fs::read_to_string(&target).expect("read");
        assert_eq!(content, "new");
    }

    #[test]
    fn atomic_write_leaves_no_temp_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("file");
        atomic_write(&target, b"content").expect("write");
        let stem = target.file_name().unwrap().to_string_lossy().to_string();
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                let n = e.file_name().to_string_lossy().to_string();
                n.starts_with(&format!("{}.purple_tmp.", stem))
            })
            .collect();
        assert!(
            leftovers.is_empty(),
            "temp file leaked after successful write: {:?}",
            leftovers.iter().map(|e| e.path()).collect::<Vec<_>>()
        );
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[cfg(unix)]
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn open_private_log_makes_a_new_log_private() {
        let dir = tempfile::tempdir().expect("tempdir");
        let log = dir.path().join("app.log");
        open_private_log(&log).expect("open");
        assert_eq!(mode_of(&log), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn open_private_log_makes_an_existing_log_private() {
        let dir = tempfile::tempdir().expect("tempdir");
        let log = dir.path().join("app.log");
        std::fs::write(&log, "old line\n").expect("write");
        set_mode(&log, 0o644);
        open_private_log(&log).expect("open");
        assert_eq!(mode_of(&log), 0o600);
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "old line\n");
    }

    #[cfg(unix)]
    #[test]
    fn open_private_log_leaves_the_target_of_a_link_alone() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("elsewhere.log");
        let log = dir.path().join("app.log");
        std::fs::write(&target, "").expect("write");
        set_mode(&target, 0o644);
        std::os::unix::fs::symlink(&target, &log).expect("link");
        open_private_log(&log).expect("open");
        assert_eq!(mode_of(&target), 0o644);
    }

    #[cfg(unix)]
    #[test]
    fn make_private_if_present_works_on_a_file_it_cannot_read() {
        let dir = tempfile::tempdir().expect("tempdir");
        let log = dir.path().join("app.log.1");
        std::fs::write(&log, "").expect("write");
        set_mode(&log, 0o244);
        make_private_if_present(&log);
        assert_eq!(mode_of(&log), 0o600);
    }

    #[test]
    fn make_private_if_present_accepts_a_missing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        make_private_if_present(&dir.path().join("none.log"));
    }

    #[cfg(unix)]
    #[test]
    fn set_aside_when_over_leaves_the_target_of_a_link_alone() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("elsewhere.log");
        let log = dir.path().join("app.log");
        std::fs::write(&target, "four").expect("write");
        set_mode(&target, 0o644);
        std::os::unix::fs::symlink(&target, &log).expect("link");
        assert_eq!(set_aside_when_over(&log, 1).expect("set aside"), Some(4));
        assert_eq!(mode_of(&target), 0o644);
    }
}
