//! Vault SSH signing events and certificate expiry check events. Bulk
//! signing accumulates per-host outcomes and may write the SSH config
//! atomically on completion; the cert-check cache is keyed by alias and
//! survives single-host failures by storing them as `Invalid(message)`.

use crate::app::App;
use crate::ssh_config;
use crate::vault_ssh;

/// Handle `AppEvent::VaultSignResult`.
pub(crate) fn handle_vault_sign_result(
    app: &mut App,
    alias: String,
    existing_cert_file: String,
    success: bool,
    message: String,
) {
    if success {
        // The CertificateFile snapshot is carried in the event so
        // we never re-look up the host (which would be O(n) and
        // racy under concurrent renames).
        let mut host_missing = false;
        if crate::should_write_certificate_file(app.env(), &alias, &existing_cert_file)
            && let Ok(cert_path) = vault_ssh::cert_path_for(app.env().paths(), &alias)
        {
            let paths = app.env().paths().cloned();
            let updated = vault_ssh::set_purple_certificate_file(
                paths.as_ref(),
                app.hosts_state.ssh_config_mut(),
                &alias,
                &cert_path.to_string_lossy(),
            );
            if updated {
                log::debug!(
                    "[purple] CertificateFile set after signing: alias={alias} path={} previous={existing_cert_file:?}",
                    cert_path.display()
                );
            } else {
                host_missing = true;
            }
        }
        app.refresh_cert_cache(&alias);
        if host_missing {
            app.notify_error(crate::messages::vault_cert_saved_host_gone(&alias));
        } else {
            app.notify(crate::messages::vault_signed(&alias));
        }
    } else {
        app.notify_error(crate::messages::vault_sign_failed(&alias, &message));
    }
}

/// Handle `AppEvent::VaultSignProgress`.
pub(crate) fn handle_vault_sign_progress(
    app: &mut App,
    alias: String,
    done: usize,
    total: usize,
    spinner_tick: u64,
) {
    // Truncate long aliases so the status line fits even on
    // narrow terminals; the full alias is recoverable from the
    // host list.
    const ALIAS_BUDGET: usize = 40;
    let display_alias: String = if alias.chars().count() > ALIAS_BUDGET {
        let cut: String = alias.chars().take(ALIAS_BUDGET - 1).collect();
        format!("{}\u{2026}", cut)
    } else {
        alias.clone()
    };
    let spinner = crate::animation::SPINNER_FRAMES
        [spinner_tick as usize % crate::animation::SPINNER_FRAMES.len()];
    app.notify_progress(crate::messages::vault_signing_progress(
        spinner,
        done,
        total,
        &display_alias,
    ));
}

/// Handle `AppEvent::VaultSignAllDone`. Returns `ControlFlow::Break(())` when
/// the caller should `continue` the event loop (skip the rest of the iteration),
/// or `ControlFlow::Continue(())` for normal processing.
pub(crate) fn handle_vault_sign_all_done(
    app: &mut App,
    signed_aliases: &[String],
    failed: u32,
    skipped: u32,
    cancelled: bool,
    aborted_message: Option<String>,
    first_error: Option<String>,
) -> std::ops::ControlFlow<()> {
    let signed = u32::try_from(signed_aliases.len()).unwrap_or(u32::MAX);
    // Join the background thread now that it has finished. Use the
    // finalize variant: the worker already emitted VaultSignAllDone,
    // so re-signalling cancel here could hit a newer run's Arc if the
    // user pressed V→V→V during the dispatch window.
    if let Some(handle) = app.vault.finalize_signing_run() {
        log::debug!("[purple] vault sign thread: joining");
        let _ = handle.join();
        log::info!(
            "[purple] vault sign thread: joined (signed={} failed={} skipped={} cancelled={})",
            signed,
            failed,
            skipped,
            cancelled
        );
    }
    if let Some(msg) = aborted_message {
        app.notify_sticky_error(msg);
        return std::ops::ControlFlow::Break(()); // caller should `continue`
    }
    if cancelled {
        let msg = crate::messages::vault_signing_cancelled_summary(
            signed,
            failed,
            first_error.as_deref(),
        );
        if failed > 0 {
            app.notify_sticky_error(msg);
        } else {
            app.notify_info(msg);
        }
        return std::ops::ControlFlow::Break(()); // caller should `continue`
    }
    let summary_msg =
        crate::format_vault_sign_summary(signed, failed, skipped, first_error.as_deref());
    let repointed = repoint_valid_certs(app);
    if signed > 0 || repointed > 0 {
        if app.is_form_open() {
            // Defer config write to avoid mtime conflict with open forms
            app.vault.set_pending_config_write(true);
            if failed > 0 {
                app.notify_sticky_error(summary_msg);
            } else {
                app.notify_info(summary_msg);
            }
        } else if app.external_config_changed() {
            // The on-disk ssh config (or an include) was modified
            // by an external editor while the bulk-sign worker was
            // running. Writing now would overwrite those edits, so the
            // lines go onto a fresh read instead, for hosts whose own
            // cert is valid.
            match ssh_config::model::SshConfigFile::parse_with_env(
                app.reload.config_path(),
                app.env(),
            ) {
                Ok(fresh) => {
                    app.hosts_state.set_ssh_config(fresh);
                    let reapplied = repoint_valid_certs(app);
                    if reapplied > 0 {
                        if let Err(e) = app.hosts_state.ssh_config().write() {
                            app.notify_sticky_error(crate::messages::vault_config_reapply_failed(
                                signed as usize,
                                &e,
                            ));
                        } else {
                            app.update_last_modified();
                            app.reload_hosts();
                            if failed > 0 {
                                app.notify_sticky_error(
                                    crate::messages::vault_external_edits_merged(
                                        &summary_msg,
                                        reapplied,
                                    ),
                                );
                            } else {
                                app.notify_info(crate::messages::vault_external_edits_merged(
                                    &summary_msg,
                                    reapplied,
                                ));
                            }
                        }
                    } else {
                        let unlinked = unlinked_signed_hosts(app, signed_aliases);
                        app.reload_hosts();
                        if unlinked > 0 {
                            log::debug!(
                                "[purple] bulk sign: {unlinked} signed hosts have no CertificateFile after external edits"
                            );
                            app.notify_sticky_error(
                                crate::messages::vault_external_edits_no_write(&summary_msg),
                            );
                        } else {
                            log::debug!(
                                "[purple] bulk sign: external edits already point every signed host at its cert"
                            );
                            if failed > 0 {
                                app.notify_sticky_error(summary_msg);
                            } else {
                                app.notify_info(summary_msg);
                            }
                        }
                    }
                }
                Err(e) => {
                    app.notify_sticky_error(crate::messages::vault_reparse_failed(
                        signed as usize,
                        &e,
                    ));
                }
            }
        } else if let Err(e) = app.hosts_state.ssh_config().write() {
            app.notify_sticky_error(crate::messages::vault_config_update_failed(
                signed as usize,
                &e,
            ));
        } else {
            app.update_last_modified();
            app.reload_hosts();
            if failed > 0 {
                app.notify_sticky_error(summary_msg);
            } else {
                app.notify_info(summary_msg);
            }
        }
    } else if failed > 0 {
        app.notify_sticky_error(summary_msg);
    } else {
        app.notify_info(summary_msg);
    }
    std::ops::ControlFlow::Continue(()) // normal flow
}

/// Count the signed hosts that are gone from the config or whose
/// CertificateFile is still empty or stale.
fn unlinked_signed_hosts(app: &App, signed_aliases: &[String]) -> usize {
    let hosts = app.hosts_state.ssh_config().host_entries();
    signed_aliases
        .iter()
        .filter(|alias| {
            hosts.iter().find(|h| &h.alias == *alias).is_none_or(|h| {
                crate::should_write_certificate_file(app.env(), alias, &h.certificate_file)
            })
        })
        .count()
}

/// True when the host has a Vault SSH role of its own or from its provider.
fn has_vault_role(app: &App, host: &ssh_config::model::HostEntry) -> bool {
    vault_ssh::resolve_vault_role(
        host.vault_ssh.as_deref(),
        host.provider.as_deref(),
        host.provider_label.as_deref(),
        app.providers.config(),
    )
    .is_some()
}

/// Point CertificateFile at the host's own cert for every host with a
/// Vault SSH role whose own cert is valid while its directive is empty or
/// stale. A bulk sign skips such a host, so this is where it heals. Changes
/// the in-memory config only; returns how many lines changed.
fn repoint_valid_certs(app: &mut App) -> usize {
    let env = std::sync::Arc::clone(&app.env);
    let paths = env.paths();
    let targets: Vec<(String, std::path::PathBuf)> = app
        .hosts_state
        .ssh_config()
        .host_entries()
        .into_iter()
        .filter(|h| has_vault_role(app, h))
        .filter(|h| crate::should_write_certificate_file(&env, &h.alias, &h.certificate_file))
        .filter_map(|h| {
            let own = vault_ssh::cert_path_for(paths, &h.alias).ok()?;
            let valid = !vault_ssh::needs_renewal(&vault_ssh::check_cert_validity(&env, &own));
            valid.then_some((h.alias, own))
        })
        .collect();
    let mut repointed = 0;
    for (alias, own) in targets {
        let own_str = own.to_string_lossy();
        if vault_ssh::set_purple_certificate_file(
            paths,
            app.hosts_state.ssh_config_mut(),
            &alias,
            &own_str,
        ) && vault_ssh::certificate_file_points_at(
            paths,
            app.hosts_state.ssh_config(),
            &alias,
            &own,
        ) {
            repointed += 1;
            log::debug!(
                "[purple] bulk sign set CertificateFile on valid cert: alias={alias} path={own_str}"
            );
        }
    }
    repointed
}

/// Handle `AppEvent::CertCheckResult`.
pub(crate) fn handle_cert_check_result(
    app: &mut App,
    alias: String,
    status: vault_ssh::CertStatus,
) {
    let mtime = crate::tui_loop::current_cert_mtime(&alias, app);
    app.vault.record_cert_check(alias, status, mtime);
}

/// Handle `AppEvent::CertCheckError`.
pub(crate) fn handle_cert_check_error(app: &mut App, alias: String, message: String) {
    // Cache the error as Invalid so the lazy-check loop doesn't
    // re-spawn a background thread on every poll tick.
    app.vault.record_cert_check(
        alias.clone(),
        vault_ssh::CertStatus::Invalid(message.clone()),
        None,
    );
    app.notify_background_error(crate::messages::vault_cert_check_failed(&alias, &message));
}
