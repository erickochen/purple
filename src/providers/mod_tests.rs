use super::*;

// =========================================================================
// strip_cidr tests
// =========================================================================

#[test]
fn test_strip_cidr_ipv6_with_prefix() {
    assert_eq!(strip_cidr("2600:3c00::1/128"), "2600:3c00::1");
    assert_eq!(strip_cidr("2a01:4f8::1/64"), "2a01:4f8::1");
}

#[test]
fn test_strip_cidr_bare_ipv6() {
    assert_eq!(strip_cidr("2600:3c00::1"), "2600:3c00::1");
}

#[test]
fn test_strip_cidr_ipv4_passthrough() {
    assert_eq!(strip_cidr("1.2.3.4"), "1.2.3.4");
    assert_eq!(strip_cidr("10.0.0.1/24"), "10.0.0.1");
}

#[test]
fn test_strip_cidr_empty() {
    assert_eq!(strip_cidr(""), "");
}

#[test]
fn test_strip_cidr_slash_without_digits() {
    // Shouldn't strip if after slash there are non-digits
    assert_eq!(strip_cidr("path/to/something"), "path/to/something");
}

#[test]
fn test_strip_cidr_trailing_slash() {
    // Trailing slash with nothing after: pos+1 == ip.len(), should NOT strip
    assert_eq!(strip_cidr("1.2.3.4/"), "1.2.3.4/");
}

// =========================================================================
// percent_encode tests
// =========================================================================

#[test]
fn test_percent_encode_unreserved_passthrough() {
    assert_eq!(percent_encode("abc123-_.~"), "abc123-_.~");
}

#[test]
fn test_percent_encode_spaces_and_specials() {
    assert_eq!(percent_encode("hello world"), "hello%20world");
    assert_eq!(percent_encode("a=b&c"), "a%3Db%26c");
    assert_eq!(percent_encode("/path"), "%2Fpath");
}

#[test]
fn test_percent_encode_empty() {
    assert_eq!(percent_encode(""), "");
}

#[test]
fn test_percent_encode_plus_equals_slash() {
    assert_eq!(percent_encode("a+b=c/d"), "a%2Bb%3Dc%2Fd");
}

// =========================================================================
// epoch_to_date tests
// =========================================================================

#[test]
fn test_epoch_to_date_unix_epoch() {
    let d = epoch_to_date(0);
    assert_eq!((d.year, d.month, d.day), (1970, 1, 1));
    assert_eq!((d.hours, d.minutes, d.seconds), (0, 0, 0));
}

#[test]
fn test_epoch_to_date_known_date() {
    // 2024-01-15 12:30:45 UTC = 1705321845
    let d = epoch_to_date(1705321845);
    assert_eq!((d.year, d.month, d.day), (2024, 1, 15));
    assert_eq!((d.hours, d.minutes, d.seconds), (12, 30, 45));
}

#[test]
fn test_epoch_to_date_leap_year() {
    // 2024-02-29 00:00:00 UTC = 1709164800
    let d = epoch_to_date(1709164800);
    assert_eq!((d.year, d.month, d.day), (2024, 2, 29));
}

#[test]
fn test_epoch_to_date_end_of_year() {
    // 2023-12-31 23:59:59 UTC = 1704067199
    let d = epoch_to_date(1704067199);
    assert_eq!((d.year, d.month, d.day), (2023, 12, 31));
    assert_eq!((d.hours, d.minutes, d.seconds), (23, 59, 59));
}

// =========================================================================
// get_provider factory tests
// =========================================================================

#[test]
fn test_get_provider_digitalocean() {
    let p = get_provider("digitalocean").unwrap();
    assert_eq!(p.name(), "digitalocean");
    assert_eq!(p.short_label(), "do");
}

#[test]
fn test_get_provider_vultr() {
    let p = get_provider("vultr").unwrap();
    assert_eq!(p.name(), "vultr");
    assert_eq!(p.short_label(), "vultr");
}

#[test]
fn test_get_provider_linode() {
    let p = get_provider("linode").unwrap();
    assert_eq!(p.name(), "linode");
    assert_eq!(p.short_label(), "linode");
}

#[test]
fn test_get_provider_hetzner() {
    let p = get_provider("hetzner").unwrap();
    assert_eq!(p.name(), "hetzner");
    assert_eq!(p.short_label(), "hetzner");
}

#[test]
fn test_get_provider_upcloud() {
    let p = get_provider("upcloud").unwrap();
    assert_eq!(p.name(), "upcloud");
    assert_eq!(p.short_label(), "uc");
}

#[test]
fn test_get_provider_proxmox() {
    let p = get_provider("proxmox").unwrap();
    assert_eq!(p.name(), "proxmox");
    assert_eq!(p.short_label(), "pve");
}

#[test]
fn test_get_provider_unknown_returns_none() {
    assert!(get_provider("unknown_provider").is_none());
    assert!(get_provider("").is_none());
    assert!(get_provider("DigitalOcean").is_none()); // case-sensitive
}

#[test]
fn test_get_provider_all_names_resolve() {
    for name in PROVIDER_NAMES {
        assert!(
            get_provider(name).is_some(),
            "Provider '{}' should resolve",
            name
        );
    }
}

// =========================================================================
// get_provider_with_config tests
// =========================================================================

#[test]
fn test_get_provider_with_config_proxmox_uses_url() {
    let section = config::ProviderSection {
        filter: String::new(),
        interface: String::new(),
        ssh_port: None,
        id: crate::providers::config::ProviderConfigId::bare("proxmox"),
        token: "user@pam!token=secret".to_string(),
        alias_prefix: "pve-".to_string(),
        user: String::new(),
        identity_file: String::new(),
        url: "https://pve.example.com:8006".to_string(),
        verify_tls: false,
        auto_sync: false,
        profile: String::new(),
        regions: String::new(),
        project: String::new(),
        compartment: String::new(),
        vault_role: String::new(),
        vault_addr: String::new(),
        ssm: crate::providers::aws_ssm::SsmMode::default(),
    };
    let p = get_provider_with_config(&section).unwrap();
    assert_eq!(p.name(), "proxmox");
}

#[test]
fn test_get_provider_with_config_non_proxmox_delegates() {
    let section = config::ProviderSection {
        filter: String::new(),
        interface: String::new(),
        ssh_port: None,
        id: crate::providers::config::ProviderConfigId::bare("digitalocean"),
        token: "do-token".to_string(),
        alias_prefix: "do-".to_string(),
        user: String::new(),
        identity_file: String::new(),
        url: String::new(),
        verify_tls: true,
        auto_sync: true,
        profile: String::new(),
        regions: String::new(),
        project: String::new(),
        compartment: String::new(),
        vault_role: String::new(),
        vault_addr: String::new(),
        ssm: crate::providers::aws_ssm::SsmMode::default(),
    };
    let p = get_provider_with_config(&section).unwrap();
    assert_eq!(p.name(), "digitalocean");
}

#[test]
fn test_get_provider_with_config_gcp_uses_project_and_zones() {
    let section = config::ProviderSection {
        filter: String::new(),
        interface: String::new(),
        ssh_port: None,
        id: crate::providers::config::ProviderConfigId::bare("gcp"),
        token: "sa.json".to_string(),
        alias_prefix: "gcp".to_string(),
        user: String::new(),
        identity_file: String::new(),
        url: String::new(),
        verify_tls: true,
        auto_sync: true,
        profile: String::new(),
        regions: "us-central1-a, europe-west1-b".to_string(),
        project: "my-project".to_string(),
        compartment: String::new(),
        vault_role: String::new(),
        vault_addr: String::new(),
        ssm: crate::providers::aws_ssm::SsmMode::default(),
    };
    let p = get_provider_with_config(&section).unwrap();
    assert_eq!(p.name(), "gcp");
}

#[test]
fn test_get_provider_with_config_unknown_returns_none() {
    let section = config::ProviderSection {
        filter: String::new(),
        interface: String::new(),
        ssh_port: None,
        id: crate::providers::config::ProviderConfigId::bare("unknown_provider"),
        token: String::new(),
        alias_prefix: String::new(),
        user: String::new(),
        identity_file: String::new(),
        url: String::new(),
        verify_tls: true,
        auto_sync: true,
        profile: String::new(),
        regions: String::new(),
        project: String::new(),
        compartment: String::new(),
        vault_role: String::new(),
        vault_addr: String::new(),
        ssm: crate::providers::aws_ssm::SsmMode::default(),
    };
    assert!(get_provider_with_config(&section).is_none());
}

// =========================================================================
// Regression tests for issue #51: labeled-id lookups must not silently miss.
// `get_provider_with_config` now accepts only `&ProviderSection`, sourcing the
// bare provider name from `section.id.provider`. The label-tolerant wrappers
// `get_provider` and `provider_display_name` strip an optional `:label` suffix
// so a labeled id string from any caller resolves to the same descriptor as
// the bare form.
// =========================================================================

#[test]
fn test_get_provider_with_config_labeled_section() {
    let section = config::ProviderSection {
        filter: String::new(),
        interface: String::new(),
        ssh_port: None,
        id: crate::providers::config::ProviderConfigId::labeled("proxmox", "server1"),
        token: "user@pam!token=secret".to_string(),
        alias_prefix: "pve-server1".to_string(),
        user: String::new(),
        identity_file: String::new(),
        url: "https://pve.example.com:8006".to_string(),
        verify_tls: false,
        auto_sync: false,
        profile: String::new(),
        regions: String::new(),
        project: String::new(),
        compartment: String::new(),
        vault_role: String::new(),
        vault_addr: String::new(),
        ssm: crate::providers::aws_ssm::SsmMode::default(),
    };
    // Pre-fix this missed because the now-removed `name` parameter received
    // `section.id.to_string()` (= `"proxmox:server1"`) and the descriptor table
    // only carries bare names. The new signature forces section-derived lookup.
    let p = get_provider_with_config(&section).expect("labeled section must resolve");
    assert_eq!(p.name(), "proxmox");
    assert_eq!(section.id.to_string(), "proxmox:server1");
}

#[test]
fn test_get_provider_with_config_labeled_unknown_returns_none() {
    let section = config::ProviderSection {
        filter: String::new(),
        interface: String::new(),
        ssh_port: None,
        id: crate::providers::config::ProviderConfigId::labeled("unknown_provider", "any"),
        token: String::new(),
        alias_prefix: String::new(),
        user: String::new(),
        identity_file: String::new(),
        url: String::new(),
        verify_tls: true,
        auto_sync: true,
        profile: String::new(),
        regions: String::new(),
        project: String::new(),
        compartment: String::new(),
        vault_role: String::new(),
        vault_addr: String::new(),
        ssm: crate::providers::aws_ssm::SsmMode::default(),
    };
    assert!(get_provider_with_config(&section).is_none());
}

#[test]
fn test_get_provider_accepts_labeled_id_string() {
    // Regression: any caller that forwards a labeled id string (e.g. an event
    // payload like `"proxmox:server1"`) must still resolve the descriptor.
    let p = get_provider("proxmox:server1").expect("labeled id must resolve");
    assert_eq!(p.name(), "proxmox");
    assert!(get_provider("digitalocean:work").is_some());
    assert!(get_provider("aws:prod").is_some());
}

#[test]
fn test_get_provider_labeled_id_unknown_provider_returns_none() {
    assert!(get_provider("unknown:foo").is_none());
}

#[test]
fn test_provider_display_name_accepts_labeled_id() {
    assert_eq!(provider_display_name("proxmox:server1"), "Proxmox VE");
    assert_eq!(provider_display_name("digitalocean:work"), "DigitalOcean");
    assert_eq!(provider_display_name("aws:prod"), "AWS EC2");
}

#[test]
fn test_provider_display_name_labeled_unknown_returns_input() {
    // Falls back to the caller's input verbatim, not the stripped form,
    // so error messages can show the exact identifier the user typed.
    assert_eq!(provider_display_name("unknown:foo"), "unknown:foo");
}

// =========================================================================
// provider_display_name tests
// =========================================================================

#[test]
fn test_display_name_all_providers() {
    assert_eq!(provider_display_name("digitalocean"), "DigitalOcean");
    assert_eq!(provider_display_name("vultr"), "Vultr");
    assert_eq!(provider_display_name("linode"), "Linode");
    assert_eq!(provider_display_name("hetzner"), "Hetzner");
    assert_eq!(provider_display_name("upcloud"), "UpCloud");
    assert_eq!(provider_display_name("proxmox"), "Proxmox VE");
    assert_eq!(provider_display_name("aws"), "AWS EC2");
    assert_eq!(provider_display_name("scaleway"), "Scaleway");
    assert_eq!(provider_display_name("gcp"), "GCP");
    assert_eq!(provider_display_name("azure"), "Azure");
    assert_eq!(provider_display_name("tailscale"), "Tailscale");
    assert_eq!(provider_display_name("oracle"), "Oracle Cloud");
    assert_eq!(provider_display_name("ovh"), "OVHcloud");
    assert_eq!(provider_display_name("leaseweb"), "Leaseweb");
    assert_eq!(provider_display_name("i3d"), "i3D.net");
    assert_eq!(provider_display_name("transip"), "TransIP");
    assert_eq!(provider_display_name("netbox"), "NetBox");
}

#[test]
fn test_display_name_unknown_returns_input() {
    assert_eq!(
        provider_display_name("unknown_provider"),
        "unknown_provider"
    );
    assert_eq!(provider_display_name(""), "");
}

// =========================================================================
// PROVIDER_NAMES constant tests
// =========================================================================

#[test]
fn test_provider_names_count() {
    assert_eq!(PROVIDER_NAMES.len(), 18);
}

#[test]
fn test_provider_names_contains_all() {
    assert!(PROVIDER_NAMES.contains(&"digitalocean"));
    assert!(PROVIDER_NAMES.contains(&"vultr"));
    assert!(PROVIDER_NAMES.contains(&"linode"));
    assert!(PROVIDER_NAMES.contains(&"hetzner"));
    assert!(PROVIDER_NAMES.contains(&"upcloud"));
    assert!(PROVIDER_NAMES.contains(&"proxmox"));
    assert!(PROVIDER_NAMES.contains(&"aws"));
    assert!(PROVIDER_NAMES.contains(&"scaleway"));
    assert!(PROVIDER_NAMES.contains(&"gcp"));
    assert!(PROVIDER_NAMES.contains(&"azure"));
    assert!(PROVIDER_NAMES.contains(&"tailscale"));
    assert!(PROVIDER_NAMES.contains(&"oracle"));
    assert!(PROVIDER_NAMES.contains(&"ovh"));
    assert!(PROVIDER_NAMES.contains(&"leaseweb"));
    assert!(PROVIDER_NAMES.contains(&"i3d"));
    assert!(PROVIDER_NAMES.contains(&"transip"));
    assert!(PROVIDER_NAMES.contains(&"teleport"));
    assert!(PROVIDER_NAMES.contains(&"netbox"));
}

// =========================================================================
// ProviderError display tests
// =========================================================================

#[test]
fn test_provider_error_display_http() {
    let err = ProviderError::Http("connection refused".to_string());
    assert_eq!(format!("{}", err), "HTTP error: connection refused");
}

#[test]
fn test_provider_error_display_parse() {
    let err = ProviderError::Parse("invalid JSON".to_string());
    assert_eq!(format!("{}", err), "Failed to parse response: invalid JSON");
}

#[test]
fn test_provider_error_display_auth() {
    let err = ProviderError::AuthFailed;
    assert!(format!("{}", err).contains("Authentication failed"));
}

#[test]
fn test_provider_error_display_rate_limited() {
    let err = ProviderError::RateLimited;
    assert!(format!("{}", err).contains("Rate limited"));
}

#[test]
fn test_provider_error_display_cancelled() {
    let err = ProviderError::Cancelled;
    assert_eq!(format!("{}", err), "Cancelled.");
}

#[test]
fn test_provider_error_display_partial_result() {
    let err = ProviderError::PartialResult {
        hosts: vec![],
        failures: 3,
        total: 10,
    };
    assert!(format!("{}", err).contains("3 of 10 failed"));
}

// =========================================================================
// ProviderHost struct tests
// =========================================================================

#[test]
fn test_provider_host_construction() {
    let host = ProviderHost::new(
        "12345".to_string(),
        "web-01".to_string(),
        "1.2.3.4".to_string(),
        vec!["prod".to_string(), "web".to_string()],
    );
    assert_eq!(host.server_id, "12345");
    assert_eq!(host.name, "web-01");
    assert_eq!(host.ip, "1.2.3.4");
    assert_eq!(host.tags.len(), 2);
}

#[test]
fn test_provider_host_clone() {
    let host = ProviderHost::new(
        "1".to_string(),
        "a".to_string(),
        "1.1.1.1".to_string(),
        vec![],
    );
    let cloned = host.clone();
    assert_eq!(cloned.server_id, host.server_id);
    assert_eq!(cloned.name, host.name);
}

// =========================================================================
// strip_cidr additional edge cases
// =========================================================================

#[test]
fn test_strip_cidr_ipv6_with_64() {
    assert_eq!(strip_cidr("2a01:4f8::1/64"), "2a01:4f8::1");
}

#[test]
fn test_strip_cidr_ipv4_with_32() {
    assert_eq!(strip_cidr("1.2.3.4/32"), "1.2.3.4");
}

#[test]
fn test_strip_cidr_ipv4_with_8() {
    assert_eq!(strip_cidr("10.0.0.1/8"), "10.0.0.1");
}

#[test]
fn test_strip_cidr_just_slash() {
    // "/" alone: pos=0, pos+1=1=len -> condition fails
    assert_eq!(strip_cidr("/"), "/");
}

#[test]
fn test_strip_cidr_slash_with_letters() {
    assert_eq!(strip_cidr("10.0.0.1/abc"), "10.0.0.1/abc");
}

#[test]
fn test_strip_cidr_multiple_slashes() {
    // rfind gets last slash: "48" is digits, so it strips the last /48
    assert_eq!(strip_cidr("10.0.0.1/24/48"), "10.0.0.1/24");
}

#[test]
fn test_strip_cidr_ipv6_full_notation() {
    assert_eq!(
        strip_cidr("2001:0db8:85a3:0000:0000:8a2e:0370:7334/128"),
        "2001:0db8:85a3:0000:0000:8a2e:0370:7334"
    );
}

// =========================================================================
// ProviderError Debug
// =========================================================================

#[test]
fn test_provider_error_debug_http() {
    let err = ProviderError::Http("timeout".to_string());
    let debug = format!("{:?}", err);
    assert!(debug.contains("Http"));
    assert!(debug.contains("timeout"));
}

#[test]
fn test_provider_error_debug_partial_result() {
    let err = ProviderError::PartialResult {
        hosts: vec![ProviderHost::new(
            "1".to_string(),
            "web".to_string(),
            "1.2.3.4".to_string(),
            vec![],
        )],
        failures: 2,
        total: 5,
    };
    let debug = format!("{:?}", err);
    assert!(debug.contains("PartialResult"));
    assert!(debug.contains("failures: 2"));
}

// =========================================================================
// ProviderHost with empty fields
// =========================================================================

#[test]
fn test_provider_host_empty_fields() {
    let host = ProviderHost::new(String::new(), String::new(), String::new(), vec![]);
    assert!(host.server_id.is_empty());
    assert!(host.name.is_empty());
    assert!(host.ip.is_empty());
}

// =========================================================================
// get_provider_with_config for all non-proxmox providers
// =========================================================================

#[test]
fn test_get_provider_with_config_all_providers() {
    for &name in PROVIDER_NAMES {
        let section = config::ProviderSection {
            filter: String::new(),
            interface: String::new(),
            ssh_port: None,
            id: crate::providers::config::ProviderConfigId::bare(name),
            token: "tok".to_string(),
            alias_prefix: "test".to_string(),
            user: String::new(),
            identity_file: String::new(),
            url: if name == "proxmox" {
                "https://pve:8006".to_string()
            } else {
                String::new()
            },
            verify_tls: true,
            auto_sync: true,
            profile: String::new(),
            regions: String::new(),
            project: String::new(),
            compartment: String::new(),
            vault_role: String::new(),
            vault_addr: String::new(),
            ssm: crate::providers::aws_ssm::SsmMode::default(),
        };
        let p = get_provider_with_config(&section);
        assert!(
            p.is_some(),
            "get_provider_with_config({}) should return Some",
            name
        );
        assert_eq!(p.unwrap().name(), name);
    }
}

// =========================================================================
// Provider trait default methods
// =========================================================================

#[test]
fn test_provider_fetch_hosts_delegates_to_cancellable() {
    let provider = get_provider("digitalocean").unwrap();
    // fetch_hosts delegates to fetch_hosts_cancellable with AtomicBool(false)
    // We can't actually test this without a server, but we verify the method exists
    // by calling it (will fail with network error, which is fine for this test)
    let result = provider.fetch_hosts("fake-token", &crate::runtime::env::Env::empty());
    assert!(result.is_err()); // Expected: no network
}

// =========================================================================
// strip_cidr: suffix starts with digit but contains letters
// =========================================================================

#[test]
fn test_strip_cidr_digit_then_letters_not_stripped() {
    assert_eq!(strip_cidr("10.0.0.1/24abc"), "10.0.0.1/24abc");
}

// =========================================================================
// provider_display_name: all known providers
// =========================================================================

#[test]
fn test_provider_display_name_all() {
    assert_eq!(provider_display_name("digitalocean"), "DigitalOcean");
    assert_eq!(provider_display_name("vultr"), "Vultr");
    assert_eq!(provider_display_name("linode"), "Linode");
    assert_eq!(provider_display_name("hetzner"), "Hetzner");
    assert_eq!(provider_display_name("upcloud"), "UpCloud");
    assert_eq!(provider_display_name("proxmox"), "Proxmox VE");
    assert_eq!(provider_display_name("aws"), "AWS EC2");
    assert_eq!(provider_display_name("scaleway"), "Scaleway");
    assert_eq!(provider_display_name("gcp"), "GCP");
    assert_eq!(provider_display_name("azure"), "Azure");
    assert_eq!(provider_display_name("tailscale"), "Tailscale");
    assert_eq!(provider_display_name("oracle"), "Oracle Cloud");
    assert_eq!(provider_display_name("ovh"), "OVHcloud");
    assert_eq!(provider_display_name("leaseweb"), "Leaseweb");
    assert_eq!(provider_display_name("i3d"), "i3D.net");
    assert_eq!(provider_display_name("transip"), "TransIP");
}

#[test]
fn test_provider_display_name_unknown() {
    assert_eq!(
        provider_display_name("unknown_provider"),
        "unknown_provider"
    );
}

// =========================================================================
// get_provider: all known + unknown
// =========================================================================

#[test]
fn test_get_provider_all_known() {
    for name in PROVIDER_NAMES {
        assert!(
            get_provider(name).is_some(),
            "get_provider({}) should return Some",
            name
        );
    }
}

#[test]
fn test_get_provider_case_sensitive_and_unknown() {
    assert!(get_provider("unknown_provider").is_none());
    assert!(get_provider("DigitalOcean").is_none()); // Case-sensitive
    assert!(get_provider("VULTR").is_none());
    assert!(get_provider("").is_none());
}

// =========================================================================
// PROVIDER_NAMES constant
// =========================================================================

#[test]
fn test_provider_names_has_all_providers() {
    assert_eq!(PROVIDER_NAMES.len(), 18);
    assert!(PROVIDER_NAMES.contains(&"digitalocean"));
    assert!(PROVIDER_NAMES.contains(&"proxmox"));
    assert!(PROVIDER_NAMES.contains(&"aws"));
    assert!(PROVIDER_NAMES.contains(&"scaleway"));
    assert!(PROVIDER_NAMES.contains(&"azure"));
    assert!(PROVIDER_NAMES.contains(&"tailscale"));
    assert!(PROVIDER_NAMES.contains(&"oracle"));
    assert!(PROVIDER_NAMES.contains(&"ovh"));
    assert!(PROVIDER_NAMES.contains(&"leaseweb"));
    assert!(PROVIDER_NAMES.contains(&"i3d"));
    assert!(PROVIDER_NAMES.contains(&"transip"));
    assert!(PROVIDER_NAMES.contains(&"teleport"));
    assert!(PROVIDER_NAMES.contains(&"netbox"));
}

// =========================================================================
// Provider short_label via get_provider
// =========================================================================

#[test]
fn test_provider_short_labels() {
    let cases = [
        ("digitalocean", "do"),
        ("vultr", "vultr"),
        ("linode", "linode"),
        ("hetzner", "hetzner"),
        ("upcloud", "uc"),
        ("proxmox", "pve"),
        ("aws", "aws"),
        ("scaleway", "scw"),
        ("gcp", "gcp"),
        ("azure", "az"),
        ("tailscale", "ts"),
        ("oracle", "oci"),
        ("ovh", "ovh"),
        ("leaseweb", "lsw"),
        ("i3d", "i3d"),
        ("transip", "tip"),
        ("netbox", "nb"),
    ];
    for (name, expected_label) in &cases {
        let p = get_provider(name).unwrap();
        assert_eq!(p.short_label(), *expected_label, "short_label for {}", name);
    }
}

// =========================================================================
// http_agent construction tests
// =========================================================================

#[test]
fn test_http_agent_creates_agent() {
    // Smoke test: agent construction should not panic
    let _agent = http_agent();
}

#[test]
fn test_http_agent_insecure_creates_agent() {
    // Smoke test: insecure agent construction should succeed
    let agent = http_agent_insecure();
    assert!(agent.is_ok());
}

// =========================================================================
// TLS behavior of both agents against a local HTTPS server
// =========================================================================

pub(in crate::providers) mod tls_agents {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::JoinHandle;

    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use rustls::version::{TLS12, TLS13};

    /// Name on the test certificate. It never matches the loopback address
    /// the tests connect to.
    const CERT_NAME: &str = "wrong.example";
    const BODY: &str = "ok";
    /// Words in the error of a client that refuses the test certificate.
    pub(in crate::providers) const UNTRUSTED_CERT_ERROR: &str = "invalid peer certificate";
    const REQUEST_END: &[u8] = b"\r\n\r\n";
    /// A client that connects and sends nothing does not hold the server.
    const READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
    /// Validity window of the expired test certificate, as (year, month, day).
    const EXPIRED_FROM: (i32, u8, u8) = (2000, 1, 1);
    const EXPIRED_UNTIL: (i32, u8, u8) = (2001, 1, 1);

    enum Validity {
        Current,
        Expired,
    }

    fn server_config(
        validity: Validity,
        versions: &[&'static rustls::SupportedProtocolVersion],
    ) -> Arc<rustls::ServerConfig> {
        let key = rcgen::KeyPair::generate().unwrap();
        let mut params = rcgen::CertificateParams::new(vec![CERT_NAME.to_string()]).unwrap();
        if matches!(validity, Validity::Expired) {
            let (y, m, d) = EXPIRED_FROM;
            params.not_before = rcgen::date_time_ymd(y, m, d);
            let (y, m, d) = EXPIRED_UNTIL;
            params.not_after = rcgen::date_time_ymd(y, m, d);
        }
        let cert = params.self_signed(&key).unwrap();
        let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(versions)
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.der().clone()], key_der)
            .unwrap();
        Arc::new(config)
    }

    /// Answers one request. A client that aborts the handshake ends it early.
    fn answer(
        config: Arc<rustls::ServerConfig>,
        mut tcp: TcpStream,
        body: &str,
    ) -> std::io::Result<()> {
        tcp.set_read_timeout(Some(READ_TIMEOUT))?;
        let mut conn = rustls::ServerConnection::new(config).map_err(std::io::Error::other)?;
        let mut tls = rustls::Stream::new(&mut conn, &mut tcp);
        let mut request = Vec::new();
        let mut byte = [0u8; 1];
        while !request.ends_with(REQUEST_END) {
            if tls.read(&mut byte)? == 0 {
                break;
            }
            request.push(byte[0]);
        }
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        tls.write_all(response.as_bytes())?;
        tls.conn.send_close_notify();
        tls.flush()
    }

    /// HTTPS server on a loopback port with a self-signed certificate. It
    /// answers every request with the same body until it is dropped.
    pub(in crate::providers) struct TlsServer {
        addr: SocketAddr,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl TlsServer {
        pub(in crate::providers) fn self_signed(body: &'static str) -> Self {
            Self::start(Validity::Current, rustls::ALL_VERSIONS, body)
        }

        fn start(
            validity: Validity,
            versions: &[&'static rustls::SupportedProtocolVersion],
            body: &'static str,
        ) -> Self {
            let config = server_config(validity, versions);
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let stopped = Arc::clone(&stop);
            let handle = std::thread::spawn(move || {
                for tcp in listener.incoming() {
                    if stopped.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Ok(tcp) = tcp {
                        let _ = answer(Arc::clone(&config), tcp, body);
                    }
                }
            });
            Self {
                addr,
                stop,
                handle: Some(handle),
            }
        }

        /// Base URL without a trailing slash.
        pub(in crate::providers) fn url(&self) -> String {
            format!("https://{}", self.addr)
        }
    }

    impl Drop for TlsServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            // One more connection wakes the accept loop so it sees the flag.
            let _ = TcpStream::connect(self.addr);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn get_body(agent: &ureq::Agent, server: &TlsServer) -> Result<String, ureq::Error> {
        agent
            .get(&format!("{}/", server.url()))
            .call()?
            .into_body()
            .read_to_string()
    }

    #[test]
    fn insecure_agent_accepts_self_signed_cert_with_wrong_name() {
        let server = TlsServer::self_signed(BODY);
        let body = get_body(&http_agent_insecure().unwrap(), &server);
        assert_eq!(body.unwrap(), BODY);
    }

    #[test]
    fn insecure_agent_accepts_expired_cert() {
        let server = TlsServer::start(Validity::Expired, rustls::ALL_VERSIONS, BODY);
        let body = get_body(&http_agent_insecure().unwrap(), &server);
        assert_eq!(body.unwrap(), BODY);
    }

    #[test]
    fn insecure_agent_reaches_tls12_only_server() {
        let server = TlsServer::start(Validity::Current, &[&TLS12], BODY);
        let body = get_body(&http_agent_insecure().unwrap(), &server);
        assert_eq!(body.unwrap(), BODY);
    }

    #[test]
    fn insecure_agent_reaches_tls13_only_server() {
        let server = TlsServer::start(Validity::Current, &[&TLS13], BODY);
        let body = get_body(&http_agent_insecure().unwrap(), &server);
        assert_eq!(body.unwrap(), BODY);
    }

    #[test]
    fn insecure_agent_reuses_one_server_for_several_requests() {
        let server = TlsServer::self_signed(BODY);
        let agent = http_agent_insecure().unwrap();
        for _ in 0..3 {
            assert_eq!(get_body(&agent, &server).unwrap(), BODY);
        }
    }

    #[test]
    fn verifying_agent_rejects_self_signed_cert() {
        let server = TlsServer::self_signed(BODY);
        let err = get_body(&http_agent(), &server)
            .expect_err("a self-signed certificate must not verify");
        assert!(
            err.to_string().contains(UNTRUSTED_CERT_ERROR),
            "the certificate check must end the request, got {err:?}"
        );
    }
}

// =========================================================================
// map_ureq_error tests
// =========================================================================

#[test]
fn test_map_ureq_error_401_is_auth_failed() {
    let err = map_ureq_error(ureq::Error::StatusCode(401));
    assert!(matches!(err, ProviderError::AuthFailed));
}

#[test]
fn test_map_ureq_error_403_is_auth_failed() {
    let err = map_ureq_error(ureq::Error::StatusCode(403));
    assert!(matches!(err, ProviderError::AuthFailed));
}

#[test]
fn test_map_ureq_error_429_is_rate_limited() {
    let err = map_ureq_error(ureq::Error::StatusCode(429));
    assert!(matches!(err, ProviderError::RateLimited));
}

#[test]
fn test_map_ureq_error_500_is_http() {
    let err = map_ureq_error(ureq::Error::StatusCode(500));
    match err {
        ProviderError::Http(msg) => assert_eq!(msg, "HTTP 500"),
        other => panic!("expected Http, got {:?}", other),
    }
}

#[test]
fn test_map_ureq_error_404_is_http() {
    let err = map_ureq_error(ureq::Error::StatusCode(404));
    match err {
        ProviderError::Http(msg) => assert_eq!(msg, "HTTP 404"),
        other => panic!("expected Http, got {:?}", other),
    }
}

#[test]
fn test_map_ureq_error_502_is_http() {
    let err = map_ureq_error(ureq::Error::StatusCode(502));
    match err {
        ProviderError::Http(msg) => assert_eq!(msg, "HTTP 502"),
        other => panic!("expected Http, got {:?}", other),
    }
}

#[test]
fn test_map_ureq_error_503_is_http() {
    let err = map_ureq_error(ureq::Error::StatusCode(503));
    match err {
        ProviderError::Http(msg) => assert_eq!(msg, "HTTP 503"),
        other => panic!("expected Http, got {:?}", other),
    }
}

#[test]
fn test_map_ureq_error_200_is_http() {
    // Edge case: 200 should still map (even though it shouldn't occur in practice)
    let err = map_ureq_error(ureq::Error::StatusCode(200));
    match err {
        ProviderError::Http(msg) => assert_eq!(msg, "HTTP 200"),
        other => panic!("expected Http, got {:?}", other),
    }
}

#[test]
fn test_map_ureq_error_non_status_is_http() {
    // Transport/other errors should map to Http with a message
    let err = map_ureq_error(ureq::Error::HostNotFound);
    match err {
        ProviderError::Http(msg) => assert!(!msg.is_empty()),
        other => panic!("expected Http, got {:?}", other),
    }
}

#[test]
fn test_map_ureq_error_all_auth_codes_covered() {
    // Verify only 401 and 403 produce AuthFailed (not 400, 402, etc.)
    for code in [400, 402, 405, 406, 407, 408, 409, 410] {
        let err = map_ureq_error(ureq::Error::StatusCode(code));
        assert!(
            matches!(err, ProviderError::Http(_)),
            "status {} should be Http, not AuthFailed",
            code
        );
    }
}

#[test]
fn test_map_ureq_error_only_429_is_rate_limited() {
    // Verify only 429 produces RateLimited
    for code in [428, 430, 431] {
        let err = map_ureq_error(ureq::Error::StatusCode(code));
        assert!(
            !matches!(err, ProviderError::RateLimited),
            "status {} should not be RateLimited",
            code
        );
    }
}

#[test]
fn test_map_ureq_error_io_error() {
    let io_err = std::io::Error::new(std::io::ErrorKind::ConnectionRefused, "refused");
    let err = map_ureq_error(ureq::Error::Io(io_err));
    match err {
        ProviderError::Http(msg) => assert!(msg.contains("refused"), "got: {}", msg),
        other => panic!("expected Http, got {:?}", other),
    }
}

#[test]
fn test_map_ureq_error_timeout() {
    let err = map_ureq_error(ureq::Error::Timeout(ureq::Timeout::Global));
    match err {
        ProviderError::Http(msg) => assert!(!msg.is_empty()),
        other => panic!("expected Http, got {:?}", other),
    }
}

#[test]
fn test_map_ureq_error_connection_failed() {
    let err = map_ureq_error(ureq::Error::ConnectionFailed);
    match err {
        ProviderError::Http(msg) => assert!(!msg.is_empty()),
        other => panic!("expected Http, got {:?}", other),
    }
}

#[test]
fn test_map_ureq_error_bad_uri() {
    let err = map_ureq_error(ureq::Error::BadUri("no scheme".to_string()));
    match err {
        ProviderError::Http(msg) => assert!(msg.contains("no scheme"), "got: {}", msg),
        other => panic!("expected Http, got {:?}", other),
    }
}

#[test]
fn test_map_ureq_error_too_many_redirects() {
    let err = map_ureq_error(ureq::Error::TooManyRedirects);
    match err {
        ProviderError::Http(msg) => assert!(!msg.is_empty()),
        other => panic!("expected Http, got {:?}", other),
    }
}

#[test]
fn test_map_ureq_error_redirect_failed() {
    let err = map_ureq_error(ureq::Error::RedirectFailed);
    match err {
        ProviderError::Http(msg) => assert!(!msg.is_empty()),
        other => panic!("expected Http, got {:?}", other),
    }
}

#[test]
fn test_map_ureq_error_all_status_codes_1xx_to_5xx() {
    // Exhaustive check: every status code maps to some ProviderError
    for code in [
        100, 200, 201, 301, 302, 400, 401, 403, 404, 429, 500, 502, 503, 504,
    ] {
        let err = map_ureq_error(ureq::Error::StatusCode(code));
        match code {
            401 | 403 => assert!(
                matches!(err, ProviderError::AuthFailed),
                "status {} should be AuthFailed",
                code
            ),
            429 => assert!(
                matches!(err, ProviderError::RateLimited),
                "status {} should be RateLimited",
                code
            ),
            _ => assert!(
                matches!(err, ProviderError::Http(_)),
                "status {} should be Http",
                code
            ),
        }
    }
}

// =========================================================================
// HTTP integration tests (mockito)
// Verifies end-to-end: agent -> request -> response -> deserialization
// =========================================================================

#[test]
fn test_http_get_json_response() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/api/test")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"name": "test-server", "id": 42}"#)
        .create();

    let agent = http_agent();
    let mut resp = agent
        .get(&format!("{}/api/test", server.url()))
        .call()
        .unwrap();

    #[derive(serde::Deserialize)]
    struct TestResp {
        name: String,
        id: u32,
    }

    let body: TestResp = resp.body_mut().read_json().unwrap();
    assert_eq!(body.name, "test-server");
    assert_eq!(body.id, 42);
    mock.assert();
}

#[test]
fn test_http_get_with_bearer_header() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/api/hosts")
        .match_header("Authorization", "Bearer my-secret-token")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"hosts": []}"#)
        .create();

    let agent = http_agent();
    let resp = agent
        .get(&format!("{}/api/hosts", server.url()))
        .header("Authorization", "Bearer my-secret-token")
        .call();

    assert!(resp.is_ok());
    mock.assert();
}

#[test]
fn test_http_get_with_custom_header() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/api/servers")
        .match_header("X-Auth-Token", "scw-token-123")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"servers": []}"#)
        .create();

    let agent = http_agent();
    let resp = agent
        .get(&format!("{}/api/servers", server.url()))
        .header("X-Auth-Token", "scw-token-123")
        .call();

    assert!(resp.is_ok());
    mock.assert();
}

#[test]
fn test_http_401_maps_to_auth_failed() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/api/test")
        .with_status(401)
        .with_body("Unauthorized")
        .create();

    let agent = http_agent();
    let err = agent
        .get(&format!("{}/api/test", server.url()))
        .call()
        .unwrap_err();

    let provider_err = map_ureq_error(err);
    assert!(matches!(provider_err, ProviderError::AuthFailed));
    mock.assert();
}

#[test]
fn test_http_403_maps_to_auth_failed() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/api/test")
        .with_status(403)
        .with_body("Forbidden")
        .create();

    let agent = http_agent();
    let err = agent
        .get(&format!("{}/api/test", server.url()))
        .call()
        .unwrap_err();

    let provider_err = map_ureq_error(err);
    assert!(matches!(provider_err, ProviderError::AuthFailed));
    mock.assert();
}

#[test]
fn test_http_429_maps_to_rate_limited() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/api/test")
        .with_status(429)
        .with_body("Too Many Requests")
        .create();

    let agent = http_agent();
    let err = agent
        .get(&format!("{}/api/test", server.url()))
        .call()
        .unwrap_err();

    let provider_err = map_ureq_error(err);
    assert!(matches!(provider_err, ProviderError::RateLimited));
    mock.assert();
}

#[test]
fn test_http_500_maps_to_http_error() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/api/test")
        .with_status(500)
        .with_body("Internal Server Error")
        .create();

    let agent = http_agent();
    let err = agent
        .get(&format!("{}/api/test", server.url()))
        .call()
        .unwrap_err();

    let provider_err = map_ureq_error(err);
    match provider_err {
        ProviderError::Http(msg) => assert_eq!(msg, "HTTP 500"),
        other => panic!("expected Http, got {:?}", other),
    }
    mock.assert();
}

#[test]
fn test_http_post_form_encoding() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("POST", "/oauth/token")
        .match_header("content-type", "application/x-www-form-urlencoded")
        .match_body(
            "grant_type=client_credentials&client_id=my-app&client_secret=secret123&scope=api",
        )
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"access_token": "eyJ.abc.def"}"#)
        .create();

    let agent = http_agent();
    let client_id = "my-app".to_string();
    let client_secret = "secret123".to_string();
    let mut resp = agent
        .post(&format!("{}/oauth/token", server.url()))
        .send_form([
            ("grant_type", "client_credentials"),
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret.as_str()),
            ("scope", "api"),
        ])
        .unwrap();

    #[derive(serde::Deserialize)]
    struct TokenResp {
        access_token: String,
    }

    let body: TokenResp = resp.body_mut().read_json().unwrap();
    assert_eq!(body.access_token, "eyJ.abc.def");
    mock.assert();
}

#[test]
fn test_http_read_to_string() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/api/xml")
        .with_status(200)
        .with_header("content-type", "text/xml")
        .with_body("<root><item>hello</item></root>")
        .create();

    let agent = http_agent();
    let mut resp = agent
        .get(&format!("{}/api/xml", server.url()))
        .call()
        .unwrap();

    let body = resp.body_mut().read_to_string().unwrap();
    assert_eq!(body, "<root><item>hello</item></root>");
    mock.assert();
}

#[test]
fn test_http_body_reader_with_take() {
    // Simulates the update.rs pattern: body_mut().as_reader().take(N)
    use std::io::Read;

    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/download")
        .with_status(200)
        .with_body("binary-content-here-12345")
        .create();

    let agent = http_agent();
    let mut resp = agent
        .get(&format!("{}/download", server.url()))
        .call()
        .unwrap();

    let mut bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(1_048_576)
        .read_to_end(&mut bytes)
        .unwrap();

    assert_eq!(bytes, b"binary-content-here-12345");
    mock.assert();
}

#[test]
fn test_http_body_reader_take_truncates() {
    // Verify .take() actually limits the read
    use std::io::Read;

    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/large")
        .with_status(200)
        .with_body("abcdefghijklmnopqrstuvwxyz")
        .create();

    let agent = http_agent();
    let mut resp = agent
        .get(&format!("{}/large", server.url()))
        .call()
        .unwrap();

    let mut bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(10) // Only read 10 bytes
        .read_to_end(&mut bytes)
        .unwrap();

    assert_eq!(bytes, b"abcdefghij");
    mock.assert();
}

#[test]
fn test_http_no_redirects() {
    // Verify that our agent does NOT follow redirects (max_redirects=0).
    // In ureq v3, 3xx responses are returned as Ok (not errors) when redirects are disabled.
    // The target endpoint is never hit, proving no redirect was followed.
    let mut server = mockito::Server::new();
    let redirect_mock = server
        .mock("GET", "/redirect")
        .with_status(302)
        .with_header("Location", "/target")
        .create();
    let target_mock = server.mock("GET", "/target").with_status(200).create();

    let agent = http_agent();
    let resp = agent
        .get(&format!("{}/redirect", server.url()))
        .call()
        .unwrap();

    assert_eq!(resp.status(), 302);
    redirect_mock.assert();
    target_mock.expect(0); // Target must NOT have been hit
}

#[test]
fn test_http_invalid_json_returns_parse_error() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/api/bad")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body("this is not json")
        .create();

    let agent = http_agent();
    let mut resp = agent
        .get(&format!("{}/api/bad", server.url()))
        .call()
        .unwrap();

    #[derive(serde::Deserialize)]
    #[allow(dead_code)]
    struct Expected {
        name: String,
    }

    let result: Result<Expected, _> = resp.body_mut().read_json();
    assert!(result.is_err());
    mock.assert();
}

#[test]
fn test_http_empty_json_body_returns_parse_error() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/api/empty")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body("")
        .create();

    let agent = http_agent();
    let mut resp = agent
        .get(&format!("{}/api/empty", server.url()))
        .call()
        .unwrap();

    #[derive(serde::Deserialize)]
    #[allow(dead_code)]
    struct Expected {
        name: String,
    }

    let result: Result<Expected, _> = resp.body_mut().read_json();
    assert!(result.is_err());
    mock.assert();
}

#[test]
fn test_http_multiple_headers() {
    // Simulates AWS pattern: multiple headers on same request
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/api/aws")
        .match_header("Authorization", "AWS4-HMAC-SHA256 cred=test")
        .match_header("x-amz-date", "20260324T120000Z")
        .with_status(200)
        .with_header("content-type", "text/xml")
        .with_body("<result/>")
        .create();

    let agent = http_agent();
    let mut resp = agent
        .get(&format!("{}/api/aws", server.url()))
        .header("Authorization", "AWS4-HMAC-SHA256 cred=test")
        .header("x-amz-date", "20260324T120000Z")
        .call()
        .unwrap();

    let body = resp.body_mut().read_to_string().unwrap();
    assert_eq!(body, "<result/>");
    mock.assert();
}

#[test]
fn test_http_connection_refused_maps_to_http_error() {
    // Connect to a port that's not listening
    let agent = http_agent();
    let err = agent.get("http://127.0.0.1:1").call().unwrap_err();

    let provider_err = map_ureq_error(err);
    match provider_err {
        ProviderError::Http(msg) => assert!(!msg.is_empty()),
        other => panic!("expected Http, got {:?}", other),
    }
}

#[test]
fn test_http_nested_json_deserialization() {
    // Simulates the real provider response pattern with nested structures
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/api/droplets")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{
            "data": [
                {"id": "1", "name": "web-01", "ip": "1.2.3.4"},
                {"id": "2", "name": "web-02", "ip": "5.6.7.8"}
            ],
            "meta": {"total": 2}
        }"#,
        )
        .create();

    #[derive(serde::Deserialize)]
    #[allow(dead_code)]
    struct Host {
        id: String,
        name: String,
        ip: String,
    }
    #[derive(serde::Deserialize)]
    struct Meta {
        total: u32,
    }
    #[derive(serde::Deserialize)]
    struct Resp {
        data: Vec<Host>,
        meta: Meta,
    }

    let agent = http_agent();
    let mut resp = agent
        .get(&format!("{}/api/droplets", server.url()))
        .call()
        .unwrap();

    let body: Resp = resp.body_mut().read_json().unwrap();
    assert_eq!(body.data.len(), 2);
    assert_eq!(body.data[0].name, "web-01");
    assert_eq!(body.data[1].ip, "5.6.7.8");
    assert_eq!(body.meta.total, 2);
    mock.assert();
}

#[test]
fn test_http_xml_deserialization_with_quick_xml() {
    // Simulates the AWS EC2 pattern: XML response parsed with quick-xml
    let mut server = mockito::Server::new();
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <DescribeInstancesResponse>
            <reservationSet>
                <item>
                    <instancesSet>
                        <item>
                            <instanceId>i-abc123</instanceId>
                            <instanceState><name>running</name></instanceState>
                        </item>
                    </instancesSet>
                </item>
            </reservationSet>
        </DescribeInstancesResponse>"#;

    let mock = server
        .mock("GET", "/ec2")
        .with_status(200)
        .with_header("content-type", "text/xml")
        .with_body(xml)
        .create();

    let agent = http_agent();
    let mut resp = agent.get(&format!("{}/ec2", server.url())).call().unwrap();

    let body = resp.body_mut().read_to_string().unwrap();
    // Verify we can parse the XML with quick-xml after reading via ureq v3
    #[derive(serde::Deserialize)]
    struct InstanceState {
        name: String,
    }
    #[derive(serde::Deserialize)]
    struct Instance {
        #[serde(rename = "instanceId")]
        instance_id: String,
        #[serde(rename = "instanceState")]
        instance_state: InstanceState,
    }
    #[derive(serde::Deserialize)]
    struct InstanceSet {
        item: Vec<Instance>,
    }
    #[derive(serde::Deserialize)]
    struct Reservation {
        #[serde(rename = "instancesSet")]
        instances_set: InstanceSet,
    }
    #[derive(serde::Deserialize)]
    struct ReservationSet {
        item: Vec<Reservation>,
    }
    #[derive(serde::Deserialize)]
    struct DescribeResp {
        #[serde(rename = "reservationSet")]
        reservation_set: ReservationSet,
    }

    let parsed: DescribeResp = quick_xml::de::from_str(&body).unwrap();
    assert_eq!(
        parsed.reservation_set.item[0].instances_set.item[0].instance_id,
        "i-abc123"
    );
    assert_eq!(
        parsed.reservation_set.item[0].instances_set.item[0]
            .instance_state
            .name,
        "running"
    );
    mock.assert();
}

// =========================================================================
// paginate: shared pagination skeleton + uniform partial-failure contract
// =========================================================================

fn ph(id: &str) -> ProviderHost {
    ProviderHost::new(
        id.to_string(),
        id.to_string(),
        "1.2.3.4".to_string(),
        vec![],
    )
}

#[test]
fn test_paginate_single_page_returns_hosts() {
    let cancel = AtomicBool::new(false);
    let out = paginate(&cancel, |_idx| {
        Ok(PageResult {
            hosts: vec![ph("a"), ph("b")],
            more: false,
        })
    })
    .unwrap();
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].server_id, "a");
    assert_eq!(out[1].server_id, "b");
}

#[test]
fn test_paginate_accumulates_pages_in_order() {
    let cancel = AtomicBool::new(false);
    let out = paginate(&cancel, |idx| {
        Ok(PageResult {
            hosts: vec![ph(&format!("p{idx}"))],
            more: idx < 2,
        })
    })
    .unwrap();
    assert_eq!(
        out.iter().map(|h| h.server_id.as_str()).collect::<Vec<_>>(),
        vec!["p0", "p1", "p2"]
    );
}

#[test]
fn test_paginate_empty_page_stops() {
    let cancel = AtomicBool::new(false);
    let out = paginate(&cancel, |_idx| {
        Ok(PageResult {
            hosts: vec![],
            more: false,
        })
    })
    .unwrap();
    assert!(out.is_empty());
}

#[test]
fn test_paginate_first_page_error_propagates_not_partial() {
    let cancel = AtomicBool::new(false);
    let err = paginate(&cancel, |_idx| {
        Err::<PageResult, _>(ProviderError::Http("boom".to_string()))
    })
    .unwrap_err();
    // First page failed with nothing collected: hard error, provider skipped.
    match err {
        ProviderError::Http(m) => assert_eq!(m, "boom"),
        other => panic!("expected Http error, got {other:?}"),
    }
}

#[test]
fn test_paginate_later_page_error_returns_partial() {
    let cancel = AtomicBool::new(false);
    let err = paginate(&cancel, |idx| {
        if idx == 0 {
            Ok(PageResult {
                hosts: vec![ph("a"), ph("b")],
                more: true,
            })
        } else {
            Err(ProviderError::Http("page 2 down".to_string()))
        }
    })
    .unwrap_err();
    // Later page failed after collecting hosts: keep them as partial so add/
    // update still runs but remove and stale marking are suppressed upstream.
    match err {
        ProviderError::PartialResult {
            hosts,
            failures,
            total,
        } => {
            assert_eq!(hosts.len(), 2);
            assert_eq!(failures, 1);
            assert_eq!(total, 2);
        }
        other => panic!("expected PartialResult, got {other:?}"),
    }
}

#[test]
fn test_paginate_auth_failure_propagates_even_after_hosts() {
    let cancel = AtomicBool::new(false);
    let err = paginate(&cancel, |idx| {
        if idx == 0 {
            Ok(PageResult {
                hosts: vec![ph("a")],
                more: true,
            })
        } else {
            Err(ProviderError::AuthFailed)
        }
    })
    .unwrap_err();
    // Auth failure invalidates the whole sync; never downgrade to partial.
    assert!(matches!(err, ProviderError::AuthFailed));
}

#[test]
fn test_paginate_rate_limit_propagates_even_after_hosts() {
    let cancel = AtomicBool::new(false);
    let err = paginate(&cancel, |idx| {
        if idx == 0 {
            Ok(PageResult {
                hosts: vec![ph("a")],
                more: true,
            })
        } else {
            Err(ProviderError::RateLimited)
        }
    })
    .unwrap_err();
    assert!(matches!(err, ProviderError::RateLimited));
}

#[test]
fn test_paginate_cancelled_before_first_page() {
    let cancel = AtomicBool::new(true);
    let calls = std::cell::Cell::new(0u64);
    let err = paginate(&cancel, |_idx| {
        calls.set(calls.get() + 1);
        Ok(PageResult {
            hosts: vec![ph("a")],
            more: false,
        })
    })
    .unwrap_err();
    assert!(matches!(err, ProviderError::Cancelled));
    assert_eq!(
        calls.get(),
        0,
        "closure must not run when cancelled upfront"
    );
}

#[test]
fn test_paginate_cancelled_between_pages() {
    let cancel = AtomicBool::new(false);
    let err = paginate(&cancel, |idx| {
        // First page succeeds and asks for more, then cancellation is
        // requested before the next iteration's top-of-loop check.
        if idx == 0 {
            cancel.store(true, Ordering::Relaxed);
            Ok(PageResult {
                hosts: vec![ph("a")],
                more: true,
            })
        } else {
            panic!("must not fetch another page after cancellation");
        }
    })
    .unwrap_err();
    assert!(matches!(err, ProviderError::Cancelled));
}

#[test]
fn test_paginate_runaway_guard_caps_pages() {
    let cancel = AtomicBool::new(false);
    let calls = std::cell::Cell::new(0u64);
    // A provider that never signals the last page must not loop forever.
    let out = paginate(&cancel, |_idx| {
        calls.set(calls.get() + 1);
        Ok(PageResult {
            hosts: vec![ph("x")],
            more: true,
        })
    })
    .unwrap();
    assert_eq!(out.len() as u64, MAX_PAGES);
    assert_eq!(calls.get(), MAX_PAGES);
}

#[test]
fn bearer_auth_prefixes_with_bearer_space() {
    assert_eq!(bearer_auth("tk-abc"), "Bearer tk-abc");
}

#[test]
fn bearer_auth_with_empty_token_still_emits_prefix() {
    // The caller is responsible for empty-token checks. The helper itself
    // must remain trivial so every provider produces the same shape.
    assert_eq!(bearer_auth(""), "Bearer ");
}

#[test]
fn bearer_auth_preserves_token_verbatim() {
    // JWTs and some provider tokens contain dots and dashes. The helper
    // must not re-encode them.
    let jwt = "eyJ.payload-thing.sig_ABC";
    assert_eq!(bearer_auth(jwt), format!("Bearer {jwt}"));
}

#[test]
fn metadata_builder_preserves_insertion_order() {
    // Insertion order matters for downstream column rendering, so the
    // builder must be a Vec, not a HashMap.
    let mut m = ProviderMetadata::new();
    m.push("region", "ams3")
        .push("status", "active")
        .push("plan", "s-1vcpu-1gb");
    let pairs = m.finish();
    assert_eq!(
        pairs,
        vec![
            ("region".to_string(), "ams3".to_string()),
            ("status".to_string(), "active".to_string()),
            ("plan".to_string(), "s-1vcpu-1gb".to_string()),
        ]
    );
}

#[test]
fn metadata_builder_push_opt_skips_none() {
    let mut m = ProviderMetadata::new();
    m.push("region", "ams3")
        .push_opt::<&str>("image", None)
        .push("status", "active");
    let pairs = m.finish();
    assert_eq!(pairs.len(), 2);
    assert_eq!(pairs[0].0, "region");
    assert_eq!(pairs[1].0, "status");
}

#[test]
fn metadata_builder_push_opt_includes_some() {
    let mut m = ProviderMetadata::new();
    m.push_opt("image", Some("ubuntu-22-04-x64"))
        .push_opt::<String>("project", None);
    let pairs = m.finish();
    assert_eq!(
        pairs,
        vec![("image".to_string(), "ubuntu-22-04-x64".to_string())]
    );
}

#[test]
fn metadata_builder_accepts_both_str_and_string() {
    // Callers should be able to pass either &str or String without
    // adding .to_string() everywhere.
    let owned = String::from("active");
    let mut m = ProviderMetadata::new();
    m.push("status", &owned).push("region", owned.clone());
    let pairs = m.finish();
    assert_eq!(pairs.len(), 2);
}
