//! SSH_ASKPASS environment wiring shared by `connection`, `tunnel`, `file_browser`
//! and `snippet`. Lives in the library crate so every ssh/scp call site can route
//! through a single configuration point and a single regression test covers them all.

use std::path::Path;
use std::process::Command;

/// Alias a one-shot password belongs to. Set on a retry run together with
/// `ONESHOT_SECRET_VAR`, never in argv. The askpass subprocess hands the
/// secret out only when the hop it authenticates resolves to this alias, so
/// a ProxyJump bastion never receives the target's password.
pub(crate) const ONESHOT_ALIAS_VAR: &str = "PURPLE_ASKPASS_ONESHOT_ALIAS";

/// The one-shot password itself. Lives only in the environment of the ssh
/// child for one run, following the `PURPLE_BW_MASTER` precedent.
pub(crate) const ONESHOT_SECRET_VAR: &str = "PURPLE_ASKPASS_ONESHOT";

/// Set on every background ssh, which also carries
/// `SINGLE_PASSWORD_PROMPT_OPT`. ssh then asks once per hop, so the retry
/// marker has no loop left to break and arming one would only refuse the
/// second ssh of a two-step operation, such as the remote home lookup
/// followed by its listing. The interactive terminal path sets nothing and
/// keeps the marker.
pub(crate) const SINGLE_ATTEMPT_VAR: &str = "PURPLE_ASKPASS_SINGLE_ATTEMPT";

/// `-o` value that makes ssh fail at once instead of asking on the tty.
/// Disables the `password` and `keyboard-interactive` methods, so it is
/// only set when no password source and no session password is available.
pub(crate) const BATCH_MODE_OPT: &str = "BatchMode=yes";

/// `-o` value that limits ssh to one password attempt. A background run has
/// exactly one answer to give: a vault returns the same value each time, and
/// a password typed in the TUI is handed out once. Asking again only sends
/// an empty attempt and burns another failed login on a server that counts
/// them. The interactive terminal path keeps ssh's default of three, where
/// a person really can type a different password.
pub(crate) const SINGLE_PASSWORD_PROMPT_OPT: &str = "NumberOfPasswordPrompts=1";

/// First OpenSSH release that reads `SSH_ASKPASS_REQUIRE`. An older ssh asks
/// on the terminal when no `DISPLAY` is set, whatever askpass says.
const ASKPASS_REQUIRE_OPENSSH: (u32, u32) = (8, 4);

/// True when `ssh -V` names an OpenSSH that honors `SSH_ASKPASS_REQUIRE`.
/// Unknown versions count as too old.
pub(crate) fn ssh_forces_askpass(version: &str) -> bool {
    crate::security_key::openssh_release(version)
        .is_some_and(|release| release >= ASKPASS_REQUIRE_OPENSSH)
}

/// Ask the local ssh whether it honors `SSH_ASKPASS_REQUIRE`.
pub(crate) fn probe_askpass_require() -> bool {
    let version = crate::logging::query_ssh_version().unwrap_or_default();
    let forced = ssh_forces_askpass(&version);
    log::debug!("[purple] askpass require honored={forced} ssh={version}");
    forced
}

/// Decides per host whether a background ssh leaves out `BATCH_MODE_OPT`.
/// A host that may load a PKCS#11 token runs without it, because BatchMode
/// makes ssh skip the token's keys. That needs an ssh that honors
/// `SSH_ASKPASS_REQUIRE`, which keeps every prompt off the terminal. The
/// version is asked once, and only when a host may load a token.
#[derive(Clone, Copy)]
pub(crate) struct BatchModeGate<'a> {
    config: &'a crate::ssh_config::model::SshConfigFile,
    askpass_forced: &'a std::cell::OnceCell<bool>,
}

impl<'a> BatchModeGate<'a> {
    pub(crate) fn new(
        config: &'a crate::ssh_config::model::SshConfigFile,
        askpass_forced: &'a std::cell::OnceCell<bool>,
    ) -> Self {
        Self {
            config,
            askpass_forced,
        }
    }

    /// True when a background ssh for `alias` runs without BatchMode.
    pub(crate) fn skips(&self, alias: &str) -> bool {
        self.config.uses_pkcs11(alias) && self.askpass_forced()
    }

    /// The aliases that run without BatchMode, reading the config once.
    pub(crate) fn skipping<'s>(
        &self,
        aliases: impl IntoIterator<Item = &'s str>,
    ) -> std::collections::HashSet<String> {
        let index = self.config.section_index();
        let tokens: std::collections::HashSet<String> = aliases
            .into_iter()
            .filter(|alias| index.uses_pkcs11(alias))
            .map(str::to_string)
            .collect();
        if tokens.is_empty() || !self.askpass_forced() {
            return std::collections::HashSet::new();
        }
        tokens
    }

    fn askpass_forced(&self) -> bool {
        *self.askpass_forced.get_or_init(probe_askpass_require)
    }
}

/// True in an askpass helper started by a background run. Only those runs
/// carry `SINGLE_ATTEMPT_VAR`; a terminal run has a tty to ask on.
pub(crate) fn runs_in_background(env: &crate::runtime::env::Env) -> bool {
    env.var(SINGLE_ATTEMPT_VAR) == Some("1")
}

/// True when a background ssh child has no way to answer a password prompt:
/// no configured source and no password typed earlier this session. The
/// caller then passes `BATCH_MODE_OPT` so ssh exits with `Permission denied`
/// instead of blocking on a hidden prompt. `skip_batch_mode` comes from
/// `BatchModeGate`.
pub(crate) fn needs_batch_mode(
    askpass: Option<&str>,
    session_password: Option<&str>,
    skip_batch_mode: bool,
) -> bool {
    askpass.is_none() && session_password.is_none() && !skip_batch_mode
}

/// Wire every authentication input an ssh child can use: the askpass
/// program, the one-shot variables for a session password and the Bitwarden
/// session token. Args and stdio stay with the caller.
///
/// A background run always gets the askpass program, even with no source and
/// no session password to hand out. `SSH_ASKPASS_REQUIRE=force` is what keeps
/// a password prompt off the terminal, and it is the only lever that reaches
/// a `ProxyJump` hop: ssh builds that hop's command with `-l`, `-p`, `-J`,
/// `-F` and `-v` only, so none of the `-o` options below travel with it, while
/// the environment does. purple in askpass mode with nothing to answer prints
/// nothing and exits non-zero, so the hop fails the way `BATCH_MODE_OPT` makes
/// the target fail instead of writing a prompt over the TUI.
///
/// The terminal path wires askpass only when there is something to answer
/// with, and never sets the single-attempt flag, so ssh keeps its own prompt
/// and the retry marker keeps breaking a wrong-password loop.
pub(crate) fn configure_auth(
    cmd: &mut Command,
    alias: &str,
    config_path: &Path,
    askpass: Option<&str>,
    session_password: Option<&str>,
    bw_session: Option<&str>,
    background: bool,
) {
    if background || askpass.is_some() || session_password.is_some() {
        configure_ssh_command(cmd, alias, config_path);
    }
    if background {
        cmd.env(SINGLE_ATTEMPT_VAR, "1");
    }
    if let Some(secret) = session_password {
        cmd.env(ONESHOT_ALIAS_VAR, alias)
            .env(ONESHOT_SECRET_VAR, secret);
    }
    if let Some(token) = bw_session {
        cmd.env("BW_SESSION", token);
    }
}

/// Configure an `ssh` or `scp` [`Command`] so the child process invokes purple
/// as its SSH_ASKPASS program. Sets:
///
/// - `SSH_ASKPASS` to the current purple binary (falling back to argv\[0\]).
/// - `SSH_ASKPASS_REQUIRE=force` so OpenSSH invokes askpass regardless of whether
///   a TTY is attached or `DISPLAY`/`WAYLAND_DISPLAY` is set. OpenSSH's `prefer`
///   mode gates askpass on a non-empty `DISPLAY` or `WAYLAND_DISPLAY` (see
///   `readpass.c` in openssh-portable); inside a headless ssh session on Linux
///   both are empty, so `prefer` would silently no-op and ssh would fall back to
///   the TTY prompt, bypassing purple's vault lookup entirely.
/// - `PURPLE_ASKPASS_MODE`, `PURPLE_HOST_ALIAS`, `PURPLE_CONFIG_PATH` so the
///   askpass subprocess (re-entering purple) can look up the right host config.
///
/// Only the env vars are set; stdio, args and working directory are left to the
/// caller. `BW_SESSION` is also the caller's concern since not every call site
/// forwards it explicitly.
pub(crate) fn configure_ssh_command(cmd: &mut Command, alias: &str, config_path: &Path) {
    let exe = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
        .or_else(|| std::env::args().next())
        .unwrap_or_else(|| "purple".to_string());
    cmd.env("SSH_ASKPASS", &exe)
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env("PURPLE_ASKPASS_MODE", "1")
        .env("PURPLE_HOST_ALIAS", alias)
        .env("PURPLE_CONFIG_PATH", config_path.as_os_str());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::path::PathBuf;

    /// Snapshot the env vars configured on a Command into a HashMap for inspection.
    /// Skips entries whose value is `None` (those are env removals, not additions).
    fn snapshot_envs(cmd: &Command) -> HashMap<OsString, OsString> {
        cmd.get_envs()
            .filter_map(|(k, v)| v.map(|val| (k.to_os_string(), val.to_os_string())))
            .collect()
    }

    #[test]
    fn sets_ssh_askpass_require_to_force() {
        // Regression test for GitHub issue #19: purple previously used `prefer`,
        // which silently no-ops when DISPLAY and WAYLAND_DISPLAY are empty. `force`
        // bypasses that gate. This test locks the value so a future change back to
        // `prefer` (or any other value) fails CI.
        let mut cmd = Command::new("ssh");
        configure_ssh_command(&mut cmd, "myhost", &PathBuf::from("/tmp/cfg"));
        let envs = snapshot_envs(&cmd);
        assert_eq!(
            envs.get(&OsString::from("SSH_ASKPASS_REQUIRE")),
            Some(&OsString::from("force")),
            "SSH_ASKPASS_REQUIRE must be 'force' to work in headless ssh sessions"
        );
    }

    #[test]
    fn sets_ssh_askpass_to_current_exe() {
        let mut cmd = Command::new("ssh");
        configure_ssh_command(&mut cmd, "myhost", &PathBuf::from("/tmp/cfg"));
        let envs = snapshot_envs(&cmd);
        let askpass = envs
            .get(&OsString::from("SSH_ASKPASS"))
            .expect("SSH_ASKPASS must be set");
        assert!(
            !askpass.is_empty(),
            "SSH_ASKPASS must point at a non-empty path"
        );
    }

    #[test]
    fn sets_purple_context_vars() {
        let mut cmd = Command::new("ssh");
        configure_ssh_command(&mut cmd, "myhost", &PathBuf::from("/tmp/my/ssh_config"));
        let envs = snapshot_envs(&cmd);
        assert_eq!(
            envs.get(&OsString::from("PURPLE_ASKPASS_MODE")),
            Some(&OsString::from("1"))
        );
        assert_eq!(
            envs.get(&OsString::from("PURPLE_HOST_ALIAS")),
            Some(&OsString::from("myhost"))
        );
        assert_eq!(
            envs.get(&OsString::from("PURPLE_CONFIG_PATH")),
            Some(&OsString::from("/tmp/my/ssh_config"))
        );
    }

    #[test]
    fn passes_alias_with_spaces_and_slashes_unmodified() {
        let mut cmd = Command::new("ssh");
        configure_ssh_command(&mut cmd, "my host/with slash", &PathBuf::from("/tmp/cfg"));
        let envs = snapshot_envs(&cmd);
        assert_eq!(
            envs.get(&OsString::from("PURPLE_HOST_ALIAS")),
            Some(&OsString::from("my host/with slash"))
        );
    }

    #[test]
    fn does_not_set_bw_session() {
        // BW_SESSION forwarding is the caller's responsibility (connection.rs
        // forwards it explicitly; tunnel.rs relies on inheritance). The helper
        // must not touch it.
        let mut cmd = Command::new("ssh");
        configure_ssh_command(&mut cmd, "myhost", &PathBuf::from("/tmp/cfg"));
        let envs = snapshot_envs(&cmd);
        assert!(!envs.contains_key(&OsString::from("BW_SESSION")));
    }

    #[test]
    fn needs_batch_mode_only_without_source_and_session_password() {
        assert!(needs_batch_mode(None, None, false));
        assert!(!needs_batch_mode(Some("keychain"), None, false));
        assert!(!needs_batch_mode(None, Some("hunter2"), false));
        assert!(!needs_batch_mode(Some("bw:item"), Some("hunter2"), false));
    }

    #[test]
    fn needs_batch_mode_never_when_the_gate_skips_it() {
        // BatchMode makes ssh skip a PKCS#11 token's keys, so IdentitiesOnly
        // leaves nothing to offer and the run fails.
        assert!(!needs_batch_mode(None, None, true));
    }

    #[test]
    fn only_an_openssh_that_reads_askpass_require_forces_askpass() {
        assert!(ssh_forces_askpass(
            "OpenSSH_10.2p1, OpenSSL 3.5.9 29 Sep 2026"
        ));
        assert!(ssh_forces_askpass("OpenSSH_8.4p1 Debian-5+deb11u3"));
        assert!(!ssh_forces_askpass("OpenSSH_8.3p1"));
        assert!(!ssh_forces_askpass(
            "OpenSSH_8.0p1, OpenSSL 1.1.1k  FIPS 25 Mar 2021"
        ));
        assert!(!ssh_forces_askpass("unknown"));
    }

    fn pkcs11_config() -> crate::ssh_config::model::SshConfigFile {
        crate::ssh_config::model::SshConfigFile {
            elements: crate::ssh_config::model::SshConfigFile::parse_content(
                "Host yk\n  PKCS11Provider /usr/lib64/libykcs11.so.2\n\n\
                 Host plain\n  HostName 1.1.1.1\n",
            ),
            path: PathBuf::from("/tmp/cfg"),
            crlf: false,
            bom: false,
        }
    }

    #[test]
    fn batch_mode_gate_skips_a_pkcs11_host_on_a_new_enough_ssh() {
        let config = pkcs11_config();
        let forced = std::cell::OnceCell::from(true);
        let gate = BatchModeGate::new(&config, &forced);
        assert!(gate.skips("yk"));
        assert!(!gate.skips("plain"));
        // An older ssh would ask on the terminal without BatchMode.
        let old = std::cell::OnceCell::from(false);
        assert!(!BatchModeGate::new(&config, &old).skips("yk"));
    }

    #[test]
    fn batch_mode_gate_lists_the_hosts_that_skip_it() {
        let config = pkcs11_config();
        let forced = std::cell::OnceCell::from(true);
        let skipping = BatchModeGate::new(&config, &forced).skipping(["yk", "plain"]);
        assert_eq!(
            skipping,
            std::collections::HashSet::from(["yk".to_string()])
        );
        let old = std::cell::OnceCell::from(false);
        assert!(
            BatchModeGate::new(&config, &old)
                .skipping(["yk"])
                .is_empty()
        );
    }

    #[test]
    fn batch_mode_gate_asks_ssh_only_for_a_host_with_a_token() {
        // Asking runs `ssh -V`, which the UI thread should not pay for a
        // config without PKCS#11.
        let config = pkcs11_config();
        let unasked = std::cell::OnceCell::new();
        let gate = BatchModeGate::new(&config, &unasked);
        assert!(!gate.skips("plain"));
        assert!(gate.skipping(["plain"]).is_empty());
        assert!(unasked.get().is_none());
    }

    #[test]
    fn a_terminal_run_without_inputs_sets_nothing() {
        let mut cmd = Command::new("ssh");
        configure_auth(
            &mut cmd,
            "h",
            &PathBuf::from("/tmp/cfg"),
            None,
            None,
            None,
            false,
        );
        assert!(snapshot_envs(&cmd).is_empty());
    }

    #[test]
    fn a_background_run_wires_askpass_even_with_nothing_to_answer_with() {
        // ssh builds a ProxyJump hop's command without any of the `-o`
        // options, so BatchMode never reaches it and only the environment
        // does. Without the askpass program wired here, that hop asks for a
        // password on the terminal the TUI is drawing on.
        let mut cmd = Command::new("ssh");
        configure_auth(
            &mut cmd,
            "h",
            &PathBuf::from("/tmp/cfg"),
            None,
            None,
            None,
            true,
        );
        let envs = snapshot_envs(&cmd);
        assert_eq!(
            envs.get(&OsString::from("SSH_ASKPASS_REQUIRE")),
            Some(&OsString::from("force")),
            "force is what keeps the prompt off the terminal on every hop"
        );
        assert_eq!(
            envs.get(&OsString::from(SINGLE_ATTEMPT_VAR)),
            Some(&OsString::from("1"))
        );
    }

    #[test]
    fn a_terminal_run_with_a_source_keeps_the_retry_marker() {
        // The marker is what stops a wrong stored password from looping on
        // the terminal path, where ssh keeps its own three attempts.
        let mut cmd = Command::new("ssh");
        configure_auth(
            &mut cmd,
            "h",
            &PathBuf::from("/tmp/cfg"),
            Some("keychain"),
            None,
            None,
            false,
        );
        let envs = snapshot_envs(&cmd);
        assert_eq!(
            envs.get(&OsString::from("SSH_ASKPASS_REQUIRE")),
            Some(&OsString::from("force")),
            "a configured source still reaches ssh"
        );
        assert!(
            !envs.contains_key(&OsString::from(SINGLE_ATTEMPT_VAR)),
            "the single-attempt flag belongs to background runs only"
        );
    }

    #[test]
    fn configure_auth_with_source_wires_askpass_only() {
        let mut cmd = Command::new("ssh");
        configure_auth(
            &mut cmd,
            "h",
            &PathBuf::from("/tmp/cfg"),
            Some("keychain"),
            None,
            None,
            true,
        );
        let envs = snapshot_envs(&cmd);
        assert_eq!(
            envs.get(&OsString::from("SSH_ASKPASS_REQUIRE")),
            Some(&OsString::from("force"))
        );
        assert!(!envs.contains_key(&OsString::from(ONESHOT_SECRET_VAR)));
        assert!(!envs.contains_key(&OsString::from(ONESHOT_ALIAS_VAR)));
    }

    #[test]
    fn configure_auth_with_session_password_wires_askpass_and_oneshot() {
        // A session password travels through askpass too, so the askpass
        // program must be wired even when the host has no source.
        let mut cmd = Command::new("ssh");
        configure_auth(
            &mut cmd,
            "web1",
            &PathBuf::from("/tmp/cfg"),
            None,
            Some("hunter2"),
            None,
            true,
        );
        let envs = snapshot_envs(&cmd);
        assert_eq!(
            envs.get(&OsString::from("SSH_ASKPASS_REQUIRE")),
            Some(&OsString::from("force"))
        );
        assert_eq!(
            envs.get(&OsString::from(ONESHOT_ALIAS_VAR)),
            Some(&OsString::from("web1"))
        );
        assert_eq!(
            envs.get(&OsString::from(ONESHOT_SECRET_VAR)),
            Some(&OsString::from("hunter2"))
        );
    }

    #[test]
    fn configure_auth_forwards_bw_session() {
        let mut cmd = Command::new("ssh");
        configure_auth(
            &mut cmd,
            "h",
            &PathBuf::from("/tmp/cfg"),
            Some("bw:item"),
            None,
            Some("tok"),
            true,
        );
        let envs = snapshot_envs(&cmd);
        assert_eq!(
            envs.get(&OsString::from("BW_SESSION")),
            Some(&OsString::from("tok"))
        );
    }

    #[test]
    fn oneshot_secret_never_lands_in_argv() {
        let mut cmd = Command::new("ssh");
        configure_auth(
            &mut cmd,
            "h",
            &PathBuf::from("/tmp/cfg"),
            None,
            Some("hunter2"),
            None,
            true,
        );
        assert!(cmd.get_args().all(|a| a != "hunter2"));
    }
}
