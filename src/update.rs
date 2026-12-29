//! Looks for a new release on GitHub and replaces the program with it.

use std::io::Read;
use std::path::Path;
use std::sync::mpsc;

use anyhow::{Context, Result};
use log::{debug, info, warn};

use crate::event::AppEvent;

/// Current compiled-in version from Cargo.toml.
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Max bytes kept from a release-notes headline before caching.
/// Bounds attacker-controlled input written to ~/.purple/last_version_check.
const HEADLINE_MAX_BYTES: usize = 200;

/// Extract a one-line headline from release notes for the TUI update badge.
/// Takes the first non-empty content line and strips the `- ` bullet marker
/// plus the changelog `feat:`/`change:`/`fix:` prefix. Truncates to
/// `HEADLINE_MAX_BYTES` on a char boundary.
fn extract_headline(notes: &str) -> Option<String> {
    let line = notes
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty() && !l.starts_with('#'))?;
    let bullet = line.strip_prefix("- ").unwrap_or(line);
    let (_, text) = crate::changelog::classify(bullet);
    let trimmed = text.as_str();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.len() <= HEADLINE_MAX_BYTES {
        return Some(trimmed.to_string());
    }
    let mut cut = HEADLINE_MAX_BYTES;
    while cut > 0 && !trimmed.is_char_boundary(cut) {
        cut -= 1;
    }
    Some(trimmed[..cut].to_string())
}

/// Parse a semver string "X.Y.Z" into a tuple.
fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let mut parts = v.splitn(3, '.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

/// Returns true if `latest` is strictly newer than `current`.
fn is_newer(current: &str, latest: &str) -> bool {
    match (parse_version(current), parse_version(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// Release info extracted from GitHub API response.
#[derive(Debug)]
struct ReleaseInfo {
    version: String,
    /// Release notes body (markdown). May be empty.
    notes: String,
}

/// Extract version string and release notes from GitHub release JSON.
fn extract_release_info(json: &serde_json::Value) -> Result<ReleaseInfo> {
    let tag = json["tag_name"]
        .as_str()
        .context("Missing tag_name in release")?;

    let version = tag.strip_prefix('v').unwrap_or(tag);

    if parse_version(version).is_none() {
        anyhow::bail!("Invalid version format: {}", version);
    }

    let notes = json["body"].as_str().unwrap_or("").to_string();

    Ok(ReleaseInfo {
        version: version.to_string(),
        notes,
    })
}

/// GitHub API endpoint for the latest release: version plus release notes.
/// Unauthenticated calls share a limit of 60 per hour per IP address.
const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/erickochen/purple/releases/latest";

/// Web page that redirects to the latest release tag. It is not an API call,
/// so it still answers when the API limit is used up, but it has no notes.
const LATEST_RELEASE_PAGE_URL: &str = "https://github.com/erickochen/purple/releases/latest";

/// Max bytes read from the release API response.
const RELEASE_JSON_MAX_BYTES: u64 = 1_048_576;

/// Fetch the latest release info from GitHub.
fn check_latest_release(agent: &ureq::Agent) -> Result<ReleaseInfo> {
    check_latest_release_at(agent, LATEST_RELEASE_API_URL, LATEST_RELEASE_PAGE_URL)
}

/// Ask the API first. When it answers with an error or an unusable body, read
/// the version from the release page redirect instead, without notes.
fn check_latest_release_at(
    agent: &ureq::Agent,
    api_url: &str,
    page_url: &str,
) -> Result<ReleaseInfo> {
    let api_err = match fetch_release_from_api(agent, api_url) {
        Ok(info) => return Ok(info),
        Err(err) => err,
    };
    if is_network_failure(&api_err) {
        return Err(api_err);
    }
    debug!("[external] Release API unavailable, using the release page redirect: {api_err:#}");
    let version = fetch_version_from_release_page(agent, page_url)
        .context("Failed to fetch latest release. GitHub may be rate-limited.")?;
    debug!("[external] Release page redirect points to {version}");
    Ok(ReleaseInfo {
        version,
        notes: String::new(),
    })
}

fn fetch_release_from_api(agent: &ureq::Agent, api_url: &str) -> Result<ReleaseInfo> {
    let mut resp = agent
        .get(api_url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", &format!("purple-ssh/{}", current_version()))
        .call()
        .context("Failed to fetch latest release. GitHub may be rate-limited.")?;

    let mut body = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(RELEASE_JSON_MAX_BYTES)
        .read_to_end(&mut body)
        .context("Failed to read release JSON")?;

    let json: serde_json::Value =
        serde_json::from_slice(&body).context("Failed to parse release JSON")?;

    extract_release_info(&json)
}

/// True when the request got no answer or the answer broke off, so a second
/// request to GitHub would fail the same way.
fn is_network_failure(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        if let Some(ureq_err) = cause.downcast_ref::<ureq::Error>() {
            return is_network_ureq_error(ureq_err);
        }
        // Body reads report through std::io, with ureq errors wrapped inside.
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io_err| {
                matches!(
                    io_err.kind(),
                    std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::ConnectionAborted
                        | std::io::ErrorKind::UnexpectedEof
                ) || io_err
                    .get_ref()
                    .and_then(|inner| inner.downcast_ref::<ureq::Error>())
                    .is_some_and(is_network_ureq_error)
            })
    })
}

fn is_network_ureq_error(err: &ureq::Error) -> bool {
    matches!(
        err,
        ureq::Error::Io(_)
            | ureq::Error::Timeout(_)
            | ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed
    )
}

/// Read the version from the release page redirect without following it.
fn fetch_version_from_release_page(agent: &ureq::Agent, page_url: &str) -> Result<String> {
    let resp = agent
        .get(page_url)
        .header("User-Agent", &format!("purple-ssh/{}", current_version()))
        .config()
        .max_redirects(0)
        .build()
        .call()
        .context("Failed to fetch the latest release page")?;
    let location = resp
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .context("Latest release page did not redirect to a release")?;
    version_from_release_url(location)
        .with_context(|| format!("No release version in redirect to {location}"))
}

/// Version from a release tag URL such as `.../releases/tag/v1.2.3`.
fn version_from_release_url(url: &str) -> Option<String> {
    let (_, tag) = url.rsplit_once("/releases/tag/")?;
    let (major, minor, patch) = parse_version(tag.strip_prefix('v').unwrap_or(tag))?;
    Some(format!("{major}.{minor}.{patch}"))
}

/// TTL for version check cache (1 hour).
const VERSION_CHECK_TTL: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Cached version info: version string and optional headline.
#[derive(Debug, PartialEq)]
struct CachedVersion {
    version: String,
    headline: Option<String>,
}

/// Parse cache file content and determine if a newer version is available.
/// Cache format: `timestamp\nversion\nheadline\n` (headline may be empty).
/// Returns `Some(Some(cached))` if cache is fresh and a newer version exists,
/// `Some(None)` if cache is fresh and we are up-to-date,
/// `None` if cache content is corrupt, expired or unparseable.
fn parse_version_cache(
    content: &str,
    now_secs: u64,
    current: &str,
) -> Option<Option<CachedVersion>> {
    let mut lines = content.lines();
    let timestamp: u64 = lines.next()?.parse().ok()?;
    let version = lines.next()?.to_string();
    let headline = lines
        .next()
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());

    if version.is_empty() || parse_version(&version).is_none() {
        return None; // Corrupt version string
    }

    if now_secs.saturating_sub(timestamp) > VERSION_CHECK_TTL.as_secs() {
        return None; // Cache expired
    }

    if is_newer(current, &version) {
        Some(Some(CachedVersion { version, headline }))
    } else {
        Some(None) // Up-to-date, no API call needed
    }
}

/// Read cached version check result from ~/.purple/last_version_check.
/// Returns `Some(Some(cached))` if cache is fresh and a newer version exists,
/// `Some(None)` if cache is fresh and we are up-to-date,
/// `None` if cache is missing, corrupt or expired.
fn read_cached_version(
    paths: Option<&crate::runtime::env::Paths>,
) -> Option<Option<CachedVersion>> {
    let path = paths?.last_version_check();
    let content = std::fs::read_to_string(&path).ok()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    parse_version_cache(&content, now, current_version())
}

/// Write version check result to ~/.purple/last_version_check.
fn write_version_cache(
    version: &str,
    headline: Option<&str>,
    paths: Option<&crate::runtime::env::Paths>,
) {
    let Some(paths) = paths else {
        return;
    };
    let dir = paths.cache_dir();
    if let Err(e) = std::fs::create_dir_all(dir) {
        debug!("[config] Failed to create version cache directory: {e}");
        return;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let hl = headline.unwrap_or("");
    let content = format!("{}\n{}\n{}\n", now, version, hl);
    if let Err(e) = crate::fs_util::atomic_write(&paths.last_version_check(), content.as_bytes()) {
        debug!("[config] Failed to write version cache: {e}");
    }
}

/// Environment variable that turns the startup version check off.
const NO_UPDATE_CHECK_VAR: &str = "PURPLE_NO_UPDATE_CHECK";

/// What turned the startup version check off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckDisabledBy {
    EnvVar,
    Preference,
}

impl CheckDisabledBy {
    fn label(self) -> &'static str {
        match self {
            CheckDisabledBy::EnvVar => NO_UPDATE_CHECK_VAR,
            CheckDisabledBy::Preference => "update_check=false in preferences",
        }
    }
}

/// What turned the startup version check off. `None` means the check runs.
/// The variable wins over the preference. A blank variable reads as absent.
pub fn version_check_disabled_by(env: &crate::runtime::env::Env) -> Option<CheckDisabledBy> {
    if env
        .var(NO_UPDATE_CHECK_VAR)
        .is_some_and(|value| !value.trim().is_empty())
    {
        return Some(CheckDisabledBy::EnvVar);
    }
    if !crate::preferences::load_update_check(env.paths()) {
        return Some(CheckDisabledBy::Preference);
    }
    None
}

/// Spawn a background thread to check for updates. Sends an event if a newer version exists.
/// Uses a local cache (~/.purple/last_version_check) with a 1h TTL to avoid unnecessary
/// GitHub API calls on frequent startup. Silently does nothing on any error.
/// Does nothing when the check is turned off.
pub fn spawn_version_check(
    tx: mpsc::Sender<AppEvent>,
    env: std::sync::Arc<crate::runtime::env::Env>,
) {
    if let Some(source) = version_check_disabled_by(&env) {
        debug!(
            "[purple] Version check skipped: turned off by {}",
            source.label()
        );
        return;
    }
    let _ = std::thread::Builder::new()
        .name("version-check".to_string())
        .spawn(move || {
            debug!("[external] Version check started");
            // Check cache first — skip API call if fresh result exists
            match read_cached_version(env.paths()) {
                Some(Some(cached)) => {
                    debug!(
                        "[external] Version check: current={} latest={}",
                        current_version(),
                        cached.version
                    );
                    let _ = tx.send(AppEvent::UpdateAvailable {
                        version: cached.version,
                        headline: cached.headline,
                    });
                    return;
                }
                Some(None) => return, // Up-to-date, cache still fresh
                None => {}            // Cache missing or expired, fetch
            }

            // Short timeout: fire-and-forget background check,
            // don't tie up thread resources for 30s like the provider agent
            let agent = ureq::Agent::config_builder()
                .timeout_global(Some(std::time::Duration::from_secs(5)))
                .build()
                .new_agent();

            match check_latest_release(&agent) {
                Ok(info) => {
                    let current = current_version();
                    debug!(
                        "[external] Version check: current={current} latest={}",
                        info.version
                    );
                    let headline = extract_headline(&info.notes);
                    write_version_cache(&info.version, headline.as_deref(), env.paths());
                    if is_newer(current, &info.version) {
                        let _ = tx.send(AppEvent::UpdateAvailable {
                            version: info.version,
                            headline,
                        });
                    }
                }
                Err(err) => {
                    warn!("[external] Version check failed: {err:#}");
                }
            }
        });
}

/// Format text as bold, respecting NO_COLOR (resolved from the injected env).
fn bold(text: &str, no_color: bool) -> String {
    if no_color {
        text.to_string()
    } else {
        format!("\x1b[1m{}\x1b[0m", text)
    }
}

/// Format text as bold purple, respecting NO_COLOR (resolved from the env).
fn bold_purple(text: &str, no_color: bool) -> String {
    if no_color {
        text.to_string()
    } else {
        format!("\x1b[1;35m{}\x1b[0m", text)
    }
}

/// How purple was installed.
#[derive(Debug, PartialEq, Eq)]
enum InstallMethod {
    Homebrew,
    Cargo,
    Nix,
    /// A package ships the binary. Holds the update command the package
    /// names, when it names a usable one.
    Package(Option<String>),
    CurlOrManual,
}

/// Where a package names the command that updates it, relative to the
/// folder that holds `bin/`. `/usr/bin/purple` reads
/// `/usr/lib/purple/update-command`.
const PACKAGE_COMMAND_FILE: &str = "lib/purple/update-command";

/// Longest update command taken from that file, in bytes. With it the
/// update badge still fits a terminal of 80 columns.
const PACKAGE_COMMAND_MAX_BYTES: usize = 48;

/// The first line of the package file as an update command. `None` when it
/// is empty, too long or holds anything but printable ASCII and spaces.
fn parse_package_command(content: &[u8]) -> Option<String> {
    let first = content.split(|byte| *byte == b'\n').next()?;
    if first.len() > PACKAGE_COMMAND_MAX_BYTES {
        return None;
    }
    let line = std::str::from_utf8(first).ok()?.trim();
    let usable = !line.is_empty() && line.chars().all(|c| c.is_ascii_graphic() || c == ' ');
    usable.then(|| line.to_string())
}

/// Check whether a package ships the binary at `exe_path`. A package says so
/// with a regular file next to its `bin/` folder. `None` when there is none.
fn detect_package_install(exe_path: &Path) -> Option<InstallMethod> {
    let bin_dir = exe_path.parent()?;
    if bin_dir.file_name().and_then(|n| n.to_str()) != Some("bin") {
        return None;
    }
    let path = bin_dir.parent()?.join(PACKAGE_COMMAND_FILE);
    // Anything but a regular file is no statement from a package.
    if !std::fs::metadata(&path).is_ok_and(|meta| meta.is_file()) {
        return None;
    }
    let file = match std::fs::File::open(&path) {
        Ok(file) => file,
        Err(e) => {
            debug!("[config] Cannot read {}: {e}", path.display());
            return Some(InstallMethod::Package(None));
        }
    };
    // One byte past the limit shows that the line is too long.
    let mut content = Vec::new();
    let command = match file
        .take(PACKAGE_COMMAND_MAX_BYTES as u64 + 1)
        .read_to_end(&mut content)
    {
        Ok(_) => parse_package_command(&content),
        Err(e) => {
            debug!("[config] Cannot read {}: {e}", path.display());
            None
        }
    };
    debug!(
        "[purple] Package install found at {}: update command {command:?}",
        path.display()
    );
    Some(InstallMethod::Package(command))
}

/// Check if exe_path is under a Homebrew Cellar directory.
/// Validates that the Cellar path ends with a "Cellar" component and
/// that the binary sits in the expected `.../Cellar/<formula>/.../` structure.
fn is_homebrew_path(exe_path: &Path, cellar: &Path) -> bool {
    // Cellar dir must end with "Cellar" component
    if cellar.file_name().and_then(|n| n.to_str()) != Some("Cellar") {
        return false;
    }
    // Path::starts_with is component-aware: /usr/local won't match /usr/local-bin
    if !exe_path.starts_with(cellar) {
        return false;
    }
    // Must have at least one component after Cellar (the formula name)
    exe_path
        .strip_prefix(cellar)
        .is_ok_and(|rest| rest.components().count() >= 1)
}

/// Check if exe_path's parent is exactly <cargo_home>/bin.
fn is_cargo_path(exe_path: &Path, cargo_home: &Path) -> bool {
    let cargo_bin = cargo_home.join("bin");
    exe_path.parent() == Some(cargo_bin.as_path())
}

/// Check if exe_path is a Nix store binary, e.g.
/// `/nix/store/<hash>-purple-ssh-3.34.2/bin/purple`. Profiles, NixOS and
/// home-manager installs all symlink into the store, so a canonicalized
/// binary path ends up here. The store may sit below another root, such as
/// a `/nix` symlink that resolves into a data volume on macOS.
fn is_nix_store_path(exe_path: &Path) -> bool {
    // The path ends in nix/store/<package>/bin/<binary>
    let mut tail = exe_path.components().rev().map(|c| c.as_os_str());
    let _binary = tail.next();
    tail.next().is_some_and(|c| c == "bin")
        && tail.next().is_some()
        && tail.next().is_some_and(|c| c == "store")
        && tail.next().is_some_and(|c| c == "nix")
}

/// Detect how purple was installed by checking the binary path against
/// known package manager directories. Uses Path::starts_with for
/// component-aware comparison (prevents /usr/local matching /usr/local-bin).
/// Env vars (HOMEBREW_CELLAR, HOMEBREW_PREFIX, CARGO_HOME) are treated
/// as hints and validated structurally before trusting. Falls back to
/// well-known default paths. Fails open to CurlOrManual when uncertain.
fn detect_install_method(exe_path: &Path, env: &crate::runtime::env::Env) -> InstallMethod {
    // Homebrew: check HOMEBREW_CELLAR env var first (most specific),
    // then derive Cellar from HOMEBREW_PREFIX, then fall back to
    // well-known default Cellar locations
    if let Some(cellar) = env.var("HOMEBREW_CELLAR")
        && is_homebrew_path(exe_path, Path::new(cellar))
    {
        return InstallMethod::Homebrew;
    }
    if let Some(prefix) = env.var("HOMEBREW_PREFIX") {
        let cellar = std::path::PathBuf::from(prefix).join("Cellar");
        if is_homebrew_path(exe_path, &cellar) {
            return InstallMethod::Homebrew;
        }
    }
    // Default Cellar locations (Apple Silicon + Intel + Linuxbrew)
    for cellar in [
        "/opt/homebrew/Cellar",
        "/usr/local/Cellar",
        "/home/linuxbrew/.linuxbrew/Cellar",
    ] {
        if is_homebrew_path(exe_path, Path::new(cellar)) {
            return InstallMethod::Homebrew;
        }
    }

    // Cargo: check CARGO_HOME env var first, then check if parent
    // is a "bin" dir inside a ".cargo" dir (component-aware fallback)
    if let Some(cargo_home) = env.var("CARGO_HOME")
        && is_cargo_path(exe_path, Path::new(cargo_home))
    {
        return InstallMethod::Cargo;
    }
    if let Some(parent) = exe_path.parent()
        && parent.file_name().and_then(|n| n.to_str()) == Some("bin")
        && let Some(grandparent) = parent.parent()
        && grandparent.file_name().and_then(|n| n.to_str()) == Some(".cargo")
    {
        return InstallMethod::Cargo;
    }

    // Nix: the canonicalized path is always inside the store
    if is_nix_store_path(exe_path) {
        return InstallMethod::Nix;
    }

    InstallMethod::CurlOrManual
}

/// How the binary at `exe_path` was installed. A package that names itself
/// wins over the path checks.
fn install_method(exe_path: &Path, env: &crate::runtime::env::Env) -> InstallMethod {
    detect_package_install(exe_path).unwrap_or_else(|| detect_install_method(exe_path, env))
}

/// The update badge phrase for an install method.
fn hint_for(method: &InstallMethod) -> String {
    use crate::messages::update as msg;
    match method {
        InstallMethod::Homebrew => msg::HINT_HOMEBREW.to_string(),
        InstallMethod::Cargo => msg::HINT_CARGO.to_string(),
        InstallMethod::Nix => msg::HINT_NIX.to_string(),
        InstallMethod::Package(Some(command)) => msg::hint_package(command),
        InstallMethod::Package(None) => msg::HINT_PACKAGE.to_string(),
        InstallMethod::CurlOrManual => msg::HINT_SELF_UPDATE.to_string(),
    }
}

/// Why `purple update` leaves this install alone. `None` when purple
/// updates itself.
fn self_update_refusal(method: &InstallMethod) -> Option<String> {
    use crate::messages::update as msg;
    match method {
        InstallMethod::Homebrew => Some(msg::HOMEBREW_INSTALL.to_string()),
        InstallMethod::Cargo => Some(msg::CARGO_INSTALL.to_string()),
        InstallMethod::Nix => Some(msg::NIX_INSTALL.to_string()),
        InstallMethod::Package(command) => Some(msg::package_install(command.as_deref())),
        InstallMethod::CurlOrManual => None,
    }
}

/// Detect the update phrase appropriate for how purple was installed.
pub fn update_hint(env: &crate::runtime::env::Env) -> String {
    if !matches!(std::env::consts::OS, "macos" | "linux") {
        return hint_for(&InstallMethod::Cargo);
    }
    if let Ok(exe) = std::env::current_exe() {
        let path = std::fs::canonicalize(&exe).unwrap_or(exe);
        return hint_for(&install_method(&path, env));
    }
    hint_for(&InstallMethod::CurlOrManual)
}

/// Self-update the purple binary to the latest release.
pub fn self_update(env: &crate::runtime::env::Env) -> Result<()> {
    // macOS and Linux only
    if !matches!(std::env::consts::OS, "macos" | "linux") {
        anyhow::bail!(
            "Self-update is available on macOS and Linux only.\n  \
             Update via: cargo install purple-ssh"
        );
    }

    let no_color = env.no_color();
    println!(
        "{}",
        crate::messages::update::header(&bold("purple.", no_color))
    );

    // Resolve current binary path
    let started_as = std::env::current_exe().context("Failed to detect binary path")?;
    let exe_path = std::fs::canonicalize(&started_as).unwrap_or_else(|_| started_as.clone());
    println!("{}", crate::messages::update::binary_path(&exe_path));

    // Detect package manager installations
    let method = install_method(&exe_path, env);
    if let Some(reason) = self_update_refusal(&method) {
        info!("[purple] Self-update refused, install method: {method:?}");
        anyhow::bail!(reason);
    }

    // Fetch latest version (needs redirects for GitHub release asset downloads)
    print!("{}", crate::messages::update::STEP_CHECKING);
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .build()
        .new_agent();
    let info = check_latest_release(&agent)?;
    let latest = info.version;
    let current = current_version();

    if !is_newer(current, &latest) {
        println!("{}", crate::messages::update::already_on(current));
        offer_desktop_update(env, &started_as, current);
        return Ok(());
    }

    println!("{}", crate::messages::update::available(&latest, current));
    info!("[purple] Update started: {current} -> {latest}");

    // Detect target
    let target = match (std::env::consts::ARCH, std::env::consts::OS) {
        ("aarch64", "macos") => "aarch64-apple-darwin",
        ("x86_64", "macos") => "x86_64-apple-darwin",
        ("aarch64", "linux") => "aarch64-unknown-linux-gnu",
        ("x86_64", "linux") => "x86_64-unknown-linux-gnu",
        (arch, os) => anyhow::bail!("Unsupported platform: {}-{}", arch, os),
    };

    // Check we can write to the binary location
    let parent = exe_path
        .parent()
        .context("Binary has no parent directory")?;

    // Warn when running via sudo — creates root-owned cache files
    if env.var("SUDO_USER").is_some() {
        eprintln!(
            "{}",
            crate::messages::update::sudo_warning_line(&bold("!", no_color))
        );
    }

    if !is_writable(parent) {
        anyhow::bail!(
            "No write permission to {}.\n  Check directory permissions or run with elevated privileges.",
            parent.display()
        );
    }

    // Clean up stale staged binaries from interrupted previous updates
    clean_stale_staged(parent);

    // Set up temp directory (create_dir fails if path exists, preventing symlink attacks)
    let tmp_dir = std::env::temp_dir().join(format!(
        "purple_update_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir(&tmp_dir).context("Failed to create temp directory")?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp_dir, std::fs::Permissions::from_mode(0o700))
            .context("Failed to set temp directory permissions")?;
    }

    // Ensure cleanup on any exit path
    let _cleanup = TempCleanup(&tmp_dir);

    let tarball_name = format!("purple-{}-{}.tar.gz", latest, target);
    let base_url = format!(
        "https://github.com/erickochen/purple/releases/download/v{}",
        latest
    );

    // Download tarball
    print!("{}", crate::messages::update::step_downloading(&latest));
    let tarball_path = tmp_dir.join(&tarball_name);
    download_file(
        &agent,
        &format!("{}/{}", base_url, tarball_name),
        &tarball_path,
    )?;

    // Download checksum
    let sha_path = tmp_dir.join(format!("{}.sha256", tarball_name));
    download_file(
        &agent,
        &format!("{}/{}.sha256", base_url, tarball_name),
        &sha_path,
    )?;
    println!("{}", crate::messages::update::DONE);

    // Verify checksum
    print!("{}", crate::messages::update::STEP_VERIFYING_CHECKSUM);
    verify_checksum(&tarball_path, &sha_path)?;
    println!("{}", crate::messages::update::CHECKSUM_OK);

    // Extract
    print!("{}", crate::messages::update::STEP_INSTALLING);
    let status = std::process::Command::new("tar")
        .arg("-xzf")
        .arg(&tarball_path)
        .arg("-C")
        .arg(&tmp_dir)
        .status()
        .context("Failed to run tar")?;
    if !status.success() {
        anyhow::bail!("tar extraction failed");
    }

    let new_binary = tmp_dir.join("purple");
    if !new_binary.exists() {
        anyhow::bail!("Binary not found in archive");
    }

    // Atomic replacement: stage new binary in the same directory via O_EXCL
    // (prevents symlink attacks), then rename over the target (atomic within
    // the same filesystem)
    let staged_path = parent.join(format!(".purple_new_{}", std::process::id()));
    {
        use std::io::Write;
        let source = std::fs::read(&new_binary).context("Failed to read new binary")?;
        let mut dest = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true) // O_EXCL: fails if path exists (prevents symlink following)
            .open(&staged_path)
            .context("Failed to create staged binary")?;
        dest.write_all(&source)
            .context("Failed to write staged binary")?;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&staged_path, std::fs::Permissions::from_mode(0o755))
            .context("Failed to set permissions")?;
    }

    if let Err(e) = std::fs::rename(&staged_path, &exe_path) {
        // Clean up staged file on failure
        let _ = std::fs::remove_file(&staged_path);
        return Err(e).context("Failed to replace binary");
    }

    println!("{}", crate::messages::update::DONE);
    info!("[purple] Update completed: {latest}");
    println!(
        "{}",
        crate::messages::update::installed_at(
            &bold_purple(&format!("purple v{}", latest), no_color),
            &exe_path,
        )
    );

    println!("{}", crate::messages::update::whats_new_hint_indented());
    if let Some(hint) = restart_hint(env) {
        println!("{hint}");
    }
    // Last, because it can wait for the user in the app.
    offer_desktop_update(env, &started_as, &latest);
    println!();

    Ok(())
}

/// Offers to update purple in the desktop app when that shows another version.
/// Only asks a person at a terminal. Under sudo the app belongs to another user.
/// `started_as` is the path as the clients know it, links included.
fn offer_desktop_update(env: &crate::runtime::env::Env, started_as: &Path, version: &str) {
    use std::io::IsTerminal;
    let ctx = crate::mcp_install::Context::new(env, started_as);
    let asks = std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && env.var("SUDO_USER").is_none();
    let mut stdin = std::io::stdin().lock();
    let input = asks.then_some(&mut stdin as &mut dyn std::io::BufRead);
    offer_desktop_update_from(&ctx, version, input);
}

/// Returns whether the new purple was started to connect the desktop app.
fn offer_desktop_update_from(
    ctx: &crate::mcp_install::Context,
    version: &str,
    input: Option<&mut dyn std::io::BufRead>,
) -> bool {
    use crate::messages::update as text;
    use std::io::Write;
    let Some(shown) = crate::mcp_install::outdated_desktop_version(ctx, version) else {
        return false;
    };
    debug!("[purple] Desktop app shows purple {shown}, installed is {version}");
    println!("\n{}", text::indented(&text::desktop_shows(&shown)));
    let accepted = input.is_some_and(|input| {
        print!("{}", text::DESKTOP_UPDATE_QUESTION);
        let _ = std::io::stdout().flush();
        let mut answer = String::new();
        input.read_line(&mut answer).is_ok_and(|read| read > 0) && is_yes(&answer)
    });
    debug!("[purple] Desktop app update accepted: {accepted}");
    if !accepted {
        println!("{}", text::indented(text::DESKTOP_UPDATE_HOW));
        return false;
    }
    // This process can still be the replaced version. The binary on disk
    // offers its own.
    let client = crate::mcp_install::ClientId::ClaudeDesktop.as_str();
    let ran = std::process::Command::new(ctx.running)
        .args(["mcp", "install", client])
        .status();
    if !ran.as_ref().is_ok_and(|status| status.success()) {
        warn!("[external] Desktop app update did not finish: {ran:?}");
        println!("{}", text::indented(text::DESKTOP_UPDATE_HOW));
    }
    true
}

/// Enter counts as yes.
fn is_yes(answer: &str) -> bool {
    matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "" | "y" | "yes"
    )
}

/// Names the AI clients that still run the replaced binary. `None` when
/// purple connected no client.
fn restart_hint(env: &crate::runtime::env::Env) -> Option<String> {
    let labels: Vec<&str> = crate::mcp_install::ledger_clients(env)
        .into_iter()
        .map(|id| id.label())
        .collect();
    debug!("[purple] AI clients to restart after the update: {labels:?}");
    (!labels.is_empty()).then(|| crate::messages::update::restart_clients(&labels))
}

/// Download a file from a URL.
fn download_file(agent: &ureq::Agent, url: &str, dest: &Path) -> Result<()> {
    let mut resp = agent
        .get(url)
        .call()
        .with_context(|| format!("Failed to download {}", url))?;

    let mut bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(100 * 1024 * 1024) // 100 MB limit
        .read_to_end(&mut bytes)
        .context("Failed to read download")?;

    if bytes.is_empty() {
        anyhow::bail!("Empty response from {}", url);
    }

    crate::fs_util::atomic_write(dest, &bytes).context("Failed to write file")?;
    Ok(())
}

/// Verify SHA256 checksum of a file using the sha2 crate (no external tools).
fn verify_checksum(file: &Path, sha_file: &Path) -> Result<()> {
    let expected = std::fs::read_to_string(sha_file).context("Failed to read checksum file")?;
    let expected = expected
        .split_whitespace()
        .next()
        .context("Empty checksum file")?;

    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(file).context("Failed to read file for checksum")?;
    let actual = format!("{:x}", Sha256::digest(&bytes));

    if expected != actual {
        anyhow::bail!(
            "Checksum mismatch.\n    Expected: {}\n    Got:      {}",
            expected,
            actual
        );
    }

    Ok(())
}

/// Remove stale `.purple_new_*` files from previous interrupted updates.
fn clean_stale_staged(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str()
                && name.starts_with(".purple_new_")
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// Check if a directory is writable.
fn is_writable(path: &Path) -> bool {
    let probe = path.join(format!(".purple_write_test_{}", std::process::id()));
    if std::fs::File::create(&probe).is_ok() {
        let _ = std::fs::remove_file(&probe);
        true
    } else {
        false
    }
}

/// RAII guard that removes a temp directory on drop.
struct TempCleanup<'a>(&'a Path);

impl Drop for TempCleanup<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0);
    }
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
