//! Oracle Cloud: lists compute instances with a profile from `~/.oci/config`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::signature::{SignatureEncoding, Signer};
use serde::Deserialize;

use super::{Provider, ProviderError, ProviderHost};

/// Oracle Cloud Infrastructure provider configuration.
pub struct Oracle {
    pub regions: Vec<String>,
    pub compartment: String,
    /// Profile to read from the OCI config file. Empty means `[DEFAULT]`.
    pub profile: String,
}

/// The profile OCI tooling reads when none is named.
pub const DEFAULT_PROFILE: &str = "DEFAULT";

/// The profile a stored setting names: `[DEFAULT]` when it is empty.
pub fn effective_profile(profile: &str) -> &str {
    let trimmed = profile.trim();
    if trimmed.is_empty() {
        DEFAULT_PROFILE
    } else {
        trimmed
    }
}

/// Expand a leading `~/` against the home directory purple runs with.
pub fn expand_home(path: &str, env: &crate::runtime::env::Env) -> String {
    match (path.strip_prefix("~/"), env.paths()) {
        (Some(rest), Some(paths)) => paths.home().join(rest).to_string_lossy().into_owned(),
        _ => path.to_string(),
    }
}

/// Characters that start a comment line in an OCI config file.
const COMMENT_PREFIXES: [char; 2] = ['#', ';'];

/// Characters that end a line.
const LINE_BREAKS: [char; 2] = ['\n', '\r'];

/// Characters that separate a key from its value.
const KEY_DELIMITERS: [char; 2] = ['=', ':'];

/// Whitespace as the OCI SDKs strip it, which includes the four ASCII
/// separator controls.
fn is_ini_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// The profile name of a `[NAME]` header line, kept as written. Text after
/// the last `]` is ignored, the way the OCI SDKs read it.
fn section_name(line: &str) -> Option<&str> {
    let rest = line.strip_prefix('[')?;
    let end = rest.rfind(']')?;
    let name = &rest[..end];
    (!name.is_empty()).then_some(name)
}

/// The profiles of an OCI config file, in file order.
///
/// Profile names are case-sensitive. A key a profile does not set is read
/// from `[DEFAULT]`, which is how the OCI SDKs resolve it.
#[derive(Debug, Default)]
pub struct OciProfiles {
    sections: Vec<(String, Vec<(String, String)>)>,
}

impl OciProfiles {
    pub fn parse(content: &str) -> Self {
        let mut sections: Vec<(String, Vec<(String, String)>)> = Vec::new();
        let mut current: Option<usize> = None;
        // Indent of the last key line in the current profile.
        let mut key_indent: Option<usize> = None;

        // `\n`, `\r` and `\r\n` each end a line. The empty piece inside a
        // `\r\n` reads as a blank line.
        for line in content.split(LINE_BREAKS) {
            let trimmed = line.trim_matches(is_ini_space);
            if trimmed.is_empty() || trimmed.starts_with(COMMENT_PREFIXES) {
                continue;
            }

            // A line indented deeper than the key above it continues that
            // key's value, whatever it looks like. Indent counts characters.
            let indent = line.chars().take_while(|c| is_ini_space(*c)).count();
            if let (Some(index), Some(above)) = (current, key_indent)
                && indent > above
                && let Some((_, value)) = sections[index].1.last_mut()
            {
                value.push('\n');
                value.push_str(trimmed);
                continue;
            }

            if let Some(name) = section_name(trimmed) {
                key_indent = None;
                // A profile written twice reads as one.
                let index = sections
                    .iter()
                    .position(|(n, _)| n == name)
                    .unwrap_or_else(|| {
                        sections.push((name.to_string(), Vec::new()));
                        sections.len() - 1
                    });
                current = Some(index);
                continue;
            }

            let Some(index) = current else {
                continue;
            };
            // Keys are case-insensitive and end at the first delimiter.
            if let Some((key, value)) = trimmed.split_once(KEY_DELIMITERS) {
                sections[index].1.push((
                    key.trim_matches(is_ini_space).to_lowercase(),
                    value.trim_matches(is_ini_space).to_string(),
                ));
                key_indent = Some(indent);
            }
        }

        Self { sections }
    }

    /// Profile names in file order.
    pub fn names(&self) -> Vec<&str> {
        self.sections.iter().map(|(n, _)| n.as_str()).collect()
    }

    pub fn contains(&self, profile: &str) -> bool {
        self.sections.iter().any(|(n, _)| n == profile)
    }

    /// The value a profile sets itself. The last assignment wins.
    fn own(&self, profile: &str, key: &str) -> Option<&str> {
        self.sections
            .iter()
            .find(|(n, _)| n == profile)
            .and_then(|(_, pairs)| pairs.iter().rev().find(|(k, _)| k == key))
            .map(|(_, v)| v.as_str())
    }

    /// The value a profile resolves to: its own, else the one in `[DEFAULT]`.
    pub fn get(&self, profile: &str, key: &str) -> Option<&str> {
        self.own(profile, key)
            .or_else(|| self.own(DEFAULT_PROFILE, key))
    }

    /// Why purple cannot sign requests with this profile, if it cannot.
    pub fn problem(&self, profile: &str) -> Option<OciProfileProblem> {
        // A session token profile carries no `user`, so inheriting one from
        // `[DEFAULT]` would sign as the wrong principal.
        if profile != DEFAULT_PROFILE
            && self
                .own(profile, "security_token_file")
                .is_some_and(|path| !path.is_empty())
        {
            return Some(OciProfileProblem::SessionToken);
        }
        // An empty value signs nothing, so it counts as missing.
        if let Some(key) = REQUIRED_KEYS
            .into_iter()
            .find(|key| self.get(profile, key).is_none_or(str::is_empty))
        {
            return Some(OciProfileProblem::MissingKey(key));
        }
        // A value that swallowed the lines below it is not what was meant.
        SIGNING_KEYS
            .into_iter()
            .find(|key| self.get(profile, key).is_some_and(|v| v.contains('\n')))
            .map(OciProfileProblem::MultilineValue)
    }
}

/// Keys every profile needs, after inheritance, to sign a request.
const REQUIRED_KEYS: [&str; 4] = ["tenancy", "user", "fingerprint", "key_file"];

/// Every key purple reads to build and address a signed request.
const SIGNING_KEYS: [&str; 5] = ["tenancy", "user", "fingerprint", "key_file", "region"];

/// What stops a profile from being used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OciProfileProblem {
    /// Signs with a session token, which purple does not read.
    SessionToken,
    MissingKey(&'static str),
    /// The value runs over several lines because of indentation.
    MultilineValue(&'static str),
}

/// Parsed OCI API credentials.
#[derive(Debug)]
struct OciCredentials {
    tenancy: String,
    user: String,
    fingerprint: String,
    key_pem: String,
    region: String,
}

/// Check that `profile` exists in the file at `path` and can sign requests.
fn check_profile(profiles: &OciProfiles, profile: &str, path: &str) -> Result<(), ProviderError> {
    if !profiles.contains(profile) {
        return Err(ProviderError::Http(crate::messages::oci_profile_not_found(
            profile,
            path,
            &profiles.names().join(", "),
        )));
    }
    match profiles.problem(profile) {
        Some(OciProfileProblem::SessionToken) => Err(ProviderError::Http(
            crate::messages::oci_profile_session_token(profile),
        )),
        Some(OciProfileProblem::MissingKey(key)) => Err(ProviderError::Http(
            crate::messages::oci_config_missing_key(key, profile),
        )),
        Some(OciProfileProblem::MultilineValue(key)) => Err(ProviderError::Http(
            crate::messages::oci_config_multiline_value(key, profile),
        )),
        None => Ok(()),
    }
}

/// Build the credentials of one profile. `key_content` is the content of the
/// profile's key file, already read.
fn profile_credentials(
    profiles: &OciProfiles,
    profile: &str,
    key_content: &str,
) -> Result<OciCredentials, ProviderError> {
    let required = |key: &'static str| {
        profiles
            .get(profile, key)
            .map(str::to_string)
            .ok_or_else(|| {
                ProviderError::Http(crate::messages::oci_config_missing_key(key, profile))
            })
    };
    Ok(OciCredentials {
        tenancy: required("tenancy")?,
        user: required("user")?,
        fingerprint: required("fingerprint")?,
        key_pem: key_content.to_string(),
        region: profiles
            .get(profile, "region")
            .unwrap_or_default()
            .to_string(),
    })
}

/// The `key_file` path of one profile.
fn profile_key_file(profiles: &OciProfiles, profile: &str) -> Result<String, ProviderError> {
    profiles
        .get(profile, "key_file")
        .map(str::to_string)
        .ok_or_else(|| {
            ProviderError::Http(crate::messages::oci_config_missing_key("key_file", profile))
        })
}

/// Validate that an OCID string has a compartment or tenancy prefix.
fn validate_compartment(ocid: &str) -> Result<(), ProviderError> {
    if ocid.starts_with("ocid1.compartment.oc1..") || ocid.starts_with("ocid1.tenancy.oc1..") {
        Ok(())
    } else {
        Err(ProviderError::Http(format!(
            "Invalid compartment OCID: '{}'. Must start with 'ocid1.compartment.oc1..' or 'ocid1.tenancy.oc1..'",
            ocid
        )))
    }
}

// ---------------------------------------------------------------------------
// RFC 7231 date formatting
// ---------------------------------------------------------------------------

const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Format a Unix timestamp as an RFC 7231 date string.
///
/// Example: `Thu, 26 Mar 2026 12:00:00 GMT`
fn format_rfc7231(epoch_secs: u64) -> String {
    let d = super::epoch_to_date(epoch_secs);
    // Day of week: Jan 1 1970 was a Thursday (index 0 in WEEKDAYS)
    let weekday = WEEKDAYS[(d.epoch_days % 7) as usize];
    format!(
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        weekday,
        d.day,
        MONTHS[(d.month - 1) as usize],
        d.year,
        d.hours,
        d.minutes,
        d.seconds,
    )
}

// ---------------------------------------------------------------------------
// RSA private key parsing
// ---------------------------------------------------------------------------

/// Parse a PEM-encoded RSA private key (PKCS#1 or PKCS#8).
fn parse_private_key(pem: &str) -> Result<rsa::RsaPrivateKey, ProviderError> {
    if pem.contains("ENCRYPTED") {
        return Err(ProviderError::Http(
            "OCI private key is encrypted. Please provide an unencrypted key.".into(),
        ));
    }

    // Try PKCS#1 first, then PKCS#8
    if let Ok(key) = rsa::RsaPrivateKey::from_pkcs1_pem(pem) {
        return Ok(key);
    }

    rsa::RsaPrivateKey::from_pkcs8_pem(pem)
        .map_err(|e| ProviderError::Http(format!("Failed to parse OCI private key: {}", e)))
}

// ---------------------------------------------------------------------------
// HTTP request signing
// ---------------------------------------------------------------------------

/// Build the OCI `Authorization` header value for a GET request.
///
/// Signs `date`, `(request-target)` and `host` headers using RSA-SHA256.
/// The caller must parse the RSA private key once and pass it in to avoid
/// re-parsing on every request.
fn sign_request(
    creds: &OciCredentials,
    rsa_key: &rsa::RsaPrivateKey,
    date: &str,
    host: &str,
    path_and_query: &str,
) -> Result<String, ProviderError> {
    let signing_string = format!(
        "date: {}\n(request-target): get {}\nhost: {}",
        date, path_and_query, host
    );

    let signing_key = rsa::pkcs1v15::SigningKey::<sha2::Sha256>::new(rsa_key.clone());
    let signature = signing_key.sign(signing_string.as_bytes());
    let sig_b64 = STANDARD.encode(signature.to_bytes());

    let key_id = format!("{}/{}/{}", creds.tenancy, creds.user, creds.fingerprint);
    Ok(format!(
        "Signature version=\"1\",keyId=\"{}\",algorithm=\"rsa-sha256\",headers=\"date (request-target) host\",signature=\"{}\"",
        key_id, sig_b64
    ))
}

// ---------------------------------------------------------------------------
// JSON response models
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct OciCompartment {
    id: String,
    #[serde(rename = "lifecycleState")]
    lifecycle_state: String,
}

#[derive(Deserialize)]
struct OciInstance {
    id: String,
    #[serde(rename = "displayName")]
    display_name: String,
    #[serde(rename = "lifecycleState")]
    lifecycle_state: String,
    shape: String,
    #[serde(rename = "imageId")]
    image_id: Option<String>,
    #[serde(rename = "freeformTags")]
    freeform_tags: Option<std::collections::HashMap<String, String>>,
}

#[derive(Deserialize)]
struct OciVnicAttachment {
    #[serde(rename = "instanceId")]
    instance_id: String,
    #[serde(rename = "vnicId")]
    vnic_id: Option<String>,
    #[serde(rename = "lifecycleState")]
    lifecycle_state: String,
    #[serde(rename = "isPrimary")]
    is_primary: Option<bool>,
}

#[derive(Deserialize)]
struct OciVnic {
    #[serde(rename = "publicIp")]
    public_ip: Option<String>,
    #[serde(rename = "privateIp")]
    private_ip: Option<String>,
}

#[derive(Deserialize)]
struct OciImage {
    #[serde(rename = "displayName")]
    display_name: Option<String>,
}

// ureq 3.x does not expose the response body on StatusCode errors, so we
// cannot parse OCI error JSON from failed responses. Other providers in this
// codebase handle errors the same way (status code only). Kept for future use
// if ureq adds body-on-error support.
#[derive(Deserialize)]
#[allow(dead_code)]
struct OciErrorBody {
    code: Option<String>,
    message: Option<String>,
}

// ---------------------------------------------------------------------------
// IP selection, VNIC mapping and helpers
// ---------------------------------------------------------------------------

fn select_ip(vnic: &OciVnic) -> String {
    if let Some(ip) = &vnic.public_ip
        && !ip.is_empty()
    {
        return ip.clone();
    }
    if let Some(ip) = &vnic.private_ip
        && !ip.is_empty()
    {
        return ip.clone();
    }
    String::new()
}

fn select_vnic_for_instance(
    attachments: &[OciVnicAttachment],
    instance_id: &str,
) -> Option<String> {
    let matching: Vec<_> = attachments
        .iter()
        .filter(|a| a.instance_id == instance_id && a.lifecycle_state == "ATTACHED")
        .collect();
    if let Some(primary) = matching.iter().find(|a| a.is_primary == Some(true)) {
        return primary.vnic_id.clone();
    }
    matching.first().and_then(|a| a.vnic_id.clone())
}

fn extract_tags(freeform_tags: &Option<std::collections::HashMap<String, String>>) -> Vec<String> {
    match freeform_tags {
        Some(tags) => {
            let mut result: Vec<String> = tags
                .iter()
                .map(|(k, v)| {
                    if v.is_empty() {
                        k.clone()
                    } else {
                        format!("{}:{}", k, v)
                    }
                })
                .collect();
            result.sort();
            result
        }
        None => Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Region constants
// ---------------------------------------------------------------------------

pub const OCI_REGIONS: &[(&str, &str)] = &[
    // Americas (0..12)
    ("us-ashburn-1", "Ashburn"),
    ("us-phoenix-1", "Phoenix"),
    ("us-sanjose-1", "San Jose"),
    ("us-chicago-1", "Chicago"),
    ("ca-toronto-1", "Toronto"),
    ("ca-montreal-1", "Montreal"),
    ("br-saopaulo-1", "Sao Paulo"),
    ("br-vinhedo-1", "Vinhedo"),
    ("mx-queretaro-1", "Queretaro"),
    ("mx-monterrey-1", "Monterrey"),
    ("cl-santiago-1", "Santiago"),
    ("co-bogota-1", "Bogota"),
    // EMEA (12..29)
    ("eu-amsterdam-1", "Amsterdam"),
    ("eu-frankfurt-1", "Frankfurt"),
    ("eu-zurich-1", "Zurich"),
    ("eu-stockholm-1", "Stockholm"),
    ("eu-marseille-1", "Marseille"),
    ("eu-milan-1", "Milan"),
    ("eu-paris-1", "Paris"),
    ("eu-madrid-1", "Madrid"),
    ("eu-jovanovac-1", "Jovanovac"),
    ("uk-london-1", "London"),
    ("uk-cardiff-1", "Cardiff"),
    ("me-jeddah-1", "Jeddah"),
    ("me-abudhabi-1", "Abu Dhabi"),
    ("me-dubai-1", "Dubai"),
    ("me-riyadh-1", "Riyadh"),
    ("af-johannesburg-1", "Johannesburg"),
    ("il-jerusalem-1", "Jerusalem"),
    // Asia Pacific (29..38)
    ("ap-tokyo-1", "Tokyo"),
    ("ap-osaka-1", "Osaka"),
    ("ap-seoul-1", "Seoul"),
    ("ap-chuncheon-1", "Chuncheon"),
    ("ap-singapore-1", "Singapore"),
    ("ap-sydney-1", "Sydney"),
    ("ap-melbourne-1", "Melbourne"),
    ("ap-mumbai-1", "Mumbai"),
    ("ap-hyderabad-1", "Hyderabad"),
];

pub const OCI_REGION_GROUPS: &[(&str, usize, usize)] = &[
    ("Americas", 0, 12),
    ("EMEA", 12, 29),
    ("Asia Pacific", 29, 38),
];

// ---------------------------------------------------------------------------
// Provider trait implementation
// ---------------------------------------------------------------------------

impl Provider for Oracle {
    fn name(&self) -> &str {
        "oracle"
    }

    fn short_label(&self) -> &str {
        "oci"
    }

    fn fetch_hosts_cancellable(
        &self,
        token: &str,
        cancel: &AtomicBool,
        env: &crate::runtime::env::Env,
    ) -> Result<Vec<ProviderHost>, ProviderError> {
        self.fetch_hosts_with_progress(token, cancel, env, &|_| {})
    }

    fn fetch_hosts_with_progress(
        &self,
        token: &str,
        cancel: &AtomicBool,
        env: &crate::runtime::env::Env,
        progress: &dyn Fn(&str),
    ) -> Result<Vec<ProviderHost>, ProviderError> {
        if self.compartment.is_empty() {
            return Err(ProviderError::Http(
                "No compartment configured. Run: purple provider add oracle --token ~/.oci/config --compartment <OCID>".to_string(),
            ));
        }
        validate_compartment(&self.compartment)?;

        let config_path = expand_home(token, env);
        let config_content = std::fs::read_to_string(&config_path).map_err(|e| {
            ProviderError::Http(format!(
                "Cannot read OCI config file '{}': {}",
                config_path, e
            ))
        })?;
        let profiles = OciProfiles::parse(&config_content);
        let profile = effective_profile(&self.profile);
        check_profile(&profiles, profile, &config_path)?;
        log::debug!(
            "[purple] oracle: signing with profile [{}] from {}",
            profile,
            config_path
        );
        let key_file = profile_key_file(&profiles, profile)?;
        let expanded = expand_home(&key_file, env);
        let key_content = std::fs::read_to_string(&expanded).map_err(|e| {
            ProviderError::Http(format!("Cannot read OCI private key '{}': {}", expanded, e))
        })?;
        let creds = profile_credentials(&profiles, profile, &key_content)?;
        let rsa_key = parse_private_key(&creds.key_pem)?;

        let regions: Vec<String> = if self.regions.is_empty() {
            if creds.region.is_empty() {
                return Err(ProviderError::Http(crate::messages::oci_no_region(profile)));
            }
            vec![creds.region.clone()]
        } else {
            self.regions.clone()
        };

        let mut all_hosts = Vec::new();
        let mut region_failures = 0usize;
        let total_regions = regions.len();
        for region in &regions {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(ProviderError::Cancelled);
            }
            progress(&format!("Syncing {} ...", region));
            let iaas_base = format!("https://iaas.{}.oraclecloud.com", region);
            let identity_base = format!("https://identity.{}.oraclecloud.com", region);
            let ctx = OciRegionCtx {
                region,
                iaas_base: &iaas_base,
                identity_base: &identity_base,
            };
            match self.fetch_region(&creds, &rsa_key, &ctx, cancel, progress) {
                Ok(mut hosts) => all_hosts.append(&mut hosts),
                Err(ProviderError::AuthFailed) => return Err(ProviderError::AuthFailed),
                Err(ProviderError::RateLimited) => return Err(ProviderError::RateLimited),
                Err(ProviderError::Cancelled) => return Err(ProviderError::Cancelled),
                Err(ProviderError::PartialResult {
                    hosts: mut partial, ..
                }) => {
                    all_hosts.append(&mut partial);
                    region_failures += 1;
                }
                Err(_) => {
                    region_failures += 1;
                }
            }
        }
        if region_failures > 0 {
            if all_hosts.is_empty() {
                return Err(ProviderError::Http(format!(
                    "Failed to sync all {} region(s)",
                    total_regions
                )));
            }
            return Err(ProviderError::PartialResult {
                hosts: all_hosts,
                failures: region_failures,
                total: total_regions,
            });
        }
        Ok(all_hosts)
    }
}

/// Authority (host[:port]) portion of a scheme-qualified base URL, used as
/// the signing host. `https://iaas.eu.oraclecloud.com` -> `iaas.eu.oraclecloud.com`;
/// a mock `http://127.0.0.1:1234` -> `127.0.0.1:1234`.
fn authority_of(base: &str) -> &str {
    base.split_once("://").map(|(_, a)| a).unwrap_or(base)
}

/// Per-region endpoint context for one OCI fetch: the region label plus the
/// full scheme+host of the Compute and Identity endpoints. Real OCI hosts in
/// production, a mock URL in tests.
#[derive(Clone, Copy)]
struct OciRegionCtx<'a> {
    region: &'a str,
    iaas_base: &'a str,
    identity_base: &'a str,
}

impl Oracle {
    /// Perform a signed GET request against the OCI API.
    fn signed_get(
        &self,
        creds: &OciCredentials,
        rsa_key: &rsa::RsaPrivateKey,
        agent: &ureq::Agent,
        host: &str,
        url: &str,
    ) -> Result<ureq::http::Response<ureq::Body>, ProviderError> {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let date = format_rfc7231(now);

        // Extract path+query from URL (everything after the host part)
        let path_and_query = if let Some(pos) = url.find(host) {
            &url[pos + host.len()..]
        } else {
            // Fallback: strip scheme + host
            url.splitn(4, '/').nth(3).map_or("/", |p| {
                // We need the leading slash
                &url[url.len() - p.len() - 1..]
            })
        };

        let auth = sign_request(creds, rsa_key, &date, host, path_and_query)?;

        agent
            .get(url)
            .header("date", &date)
            .header("Authorization", &auth)
            .call()
            .map_err(|e| match e {
                ureq::Error::StatusCode(401 | 403) => ProviderError::AuthFailed,
                ureq::Error::StatusCode(429) => ProviderError::RateLimited,
                ureq::Error::StatusCode(code) => ProviderError::Http(format!("HTTP {}", code)),
                other => super::map_ureq_error(other),
            })
    }

    /// List active sub-compartments (Identity API supports compartmentIdInSubtree).
    /// `identity_base` is the full scheme+host of the Identity endpoint
    /// (`https://identity.{region}.oraclecloud.com` in production, a mock URL
    /// in tests). The signing host is derived from it so signed_get's path
    /// extraction stays consistent.
    fn list_compartments(
        &self,
        creds: &OciCredentials,
        rsa_key: &rsa::RsaPrivateKey,
        agent: &ureq::Agent,
        identity_base: &str,
        cancel: &AtomicBool,
    ) -> Result<Vec<String>, ProviderError> {
        let host = authority_of(identity_base);
        let compartment_encoded = urlencoding_encode(&self.compartment);

        let mut compartment_ids = vec![self.compartment.clone()];
        let mut next_page: Option<String> = None;
        for _ in 0..500 {
            if cancel.load(Ordering::Relaxed) {
                return Err(ProviderError::Cancelled);
            }

            let url = match &next_page {
                Some(page) => format!(
                    "{}/20160918/compartments?compartmentId={}&compartmentIdInSubtree=true&lifecycleState=ACTIVE&limit=100&page={}",
                    identity_base,
                    compartment_encoded,
                    urlencoding_encode(page)
                ),
                None => format!(
                    "{}/20160918/compartments?compartmentId={}&compartmentIdInSubtree=true&lifecycleState=ACTIVE&limit=100",
                    identity_base, compartment_encoded
                ),
            };

            let mut resp = self.signed_get(creds, rsa_key, agent, host, &url)?;

            let opc_next = resp
                .headers()
                .get("opc-next-page")
                .and_then(|v| v.to_str().ok())
                .filter(|s| !s.is_empty())
                .map(String::from);

            let items: Vec<OciCompartment> = resp
                .body_mut()
                .read_json()
                .map_err(|e| ProviderError::Parse(e.to_string()))?;

            compartment_ids.extend(
                items
                    .into_iter()
                    .filter(|c| c.lifecycle_state == "ACTIVE")
                    .map(|c| c.id),
            );

            match opc_next {
                Some(p) => next_page = Some(p),
                None => break,
            }
        }
        Ok(compartment_ids)
    }

    /// Fetch one region against explicit endpoint bases. `iaas_base` and
    /// `identity_base` are the full scheme+host of the Compute and Identity
    /// endpoints (real OCI hosts in production, a mock URL in tests). The
    /// signing host is derived from `iaas_base`.
    fn fetch_region(
        &self,
        creds: &OciCredentials,
        rsa_key: &rsa::RsaPrivateKey,
        ctx: &OciRegionCtx,
        cancel: &AtomicBool,
        progress: &dyn Fn(&str),
    ) -> Result<Vec<ProviderHost>, ProviderError> {
        let OciRegionCtx {
            region,
            iaas_base,
            identity_base,
        } = *ctx;
        let agent = super::http_agent();
        let host = authority_of(iaas_base);

        // Step 0: Discover all compartments (root + sub-compartments)
        progress("Listing compartments...");
        let compartment_ids =
            self.list_compartments(creds, rsa_key, &agent, identity_base, cancel)?;
        let total_compartments = compartment_ids.len();

        // Step 1: List instances across all compartments (paginated per compartment)
        let mut instances: Vec<OciInstance> = Vec::new();
        for (ci, comp_id) in compartment_ids.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(ProviderError::Cancelled);
            }
            if total_compartments > 1 {
                progress(&format!(
                    "Listing instances ({}/{} compartments)...",
                    ci + 1,
                    total_compartments
                ));
            } else {
                progress("Listing instances...");
            }
            let compartment_encoded = urlencoding_encode(comp_id);
            let mut next_page: Option<String> = None;
            for _ in 0..500 {
                if cancel.load(Ordering::Relaxed) {
                    return Err(ProviderError::Cancelled);
                }

                let url = match &next_page {
                    Some(page) => format!(
                        "{}/20160918/instances?compartmentId={}&limit=100&page={}",
                        iaas_base,
                        compartment_encoded,
                        urlencoding_encode(page)
                    ),
                    None => format!(
                        "{}/20160918/instances?compartmentId={}&limit=100",
                        iaas_base, compartment_encoded
                    ),
                };

                let mut resp = self.signed_get(creds, rsa_key, &agent, host, &url)?;

                let opc_next = resp
                    .headers()
                    .get("opc-next-page")
                    .and_then(|v| v.to_str().ok())
                    .filter(|s| !s.is_empty())
                    .map(String::from);

                let page_items: Vec<OciInstance> = resp
                    .body_mut()
                    .read_json()
                    .map_err(|e| ProviderError::Parse(e.to_string()))?;

                instances.extend(
                    page_items
                        .into_iter()
                        .filter(|i| i.lifecycle_state != "TERMINATED"),
                );

                match opc_next {
                    Some(p) => next_page = Some(p),
                    None => break,
                }
            }
        }

        // Step 2: List VNIC attachments across all compartments (paginated per compartment)
        progress("Listing VNIC attachments...");
        let mut attachments: Vec<OciVnicAttachment> = Vec::new();
        for comp_id in &compartment_ids {
            if cancel.load(Ordering::Relaxed) {
                return Err(ProviderError::Cancelled);
            }
            let compartment_encoded = urlencoding_encode(comp_id);
            let mut next_page: Option<String> = None;
            for _ in 0..500 {
                if cancel.load(Ordering::Relaxed) {
                    return Err(ProviderError::Cancelled);
                }

                let url = match &next_page {
                    Some(page) => format!(
                        "{}/20160918/vnicAttachments?compartmentId={}&limit=100&page={}",
                        iaas_base,
                        compartment_encoded,
                        urlencoding_encode(page)
                    ),
                    None => format!(
                        "{}/20160918/vnicAttachments?compartmentId={}&limit=100",
                        iaas_base, compartment_encoded
                    ),
                };

                let mut resp = self.signed_get(creds, rsa_key, &agent, host, &url)?;

                let opc_next = resp
                    .headers()
                    .get("opc-next-page")
                    .and_then(|v| v.to_str().ok())
                    .filter(|s| !s.is_empty())
                    .map(String::from);

                let page_items: Vec<OciVnicAttachment> = resp
                    .body_mut()
                    .read_json()
                    .map_err(|e| ProviderError::Parse(e.to_string()))?;

                attachments.extend(page_items);

                match opc_next {
                    Some(p) => next_page = Some(p),
                    None => break,
                }
            }
        }

        // Step 3: Resolve images (N+1 per unique imageId)
        let unique_image_ids: Vec<String> = {
            let mut ids: Vec<String> = instances
                .iter()
                .filter_map(|i| i.image_id.clone())
                .collect();
            ids.sort_unstable();
            ids.dedup();
            ids
        };
        let total_images = unique_image_ids.len();
        let mut image_names: HashMap<String, String> = HashMap::new();
        for (n, image_id) in unique_image_ids.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(ProviderError::Cancelled);
            }
            progress(&format!("Resolving images ({}/{})...", n + 1, total_images));

            let url = format!("{}/20160918/images/{}", iaas_base, image_id);
            match self.signed_get(creds, rsa_key, &agent, host, &url) {
                Ok(mut resp) => {
                    if let Ok(img) = resp.body_mut().read_json::<OciImage>()
                        && let Some(name) = img.display_name
                    {
                        image_names.insert(image_id.clone(), name);
                    }
                }
                Err(ProviderError::AuthFailed) => return Err(ProviderError::AuthFailed),
                Err(ProviderError::RateLimited) => return Err(ProviderError::RateLimited),
                Err(_) => {} // Non-fatal: skip silently
            }
        }

        // Step 4: Get VNIC + build hosts (N+1 per VNIC for RUNNING instances)
        let total_instances = instances.len();
        let mut hosts: Vec<ProviderHost> = Vec::new();
        let mut fetch_failures = 0usize;
        for (n, instance) in instances.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(ProviderError::Cancelled);
            }
            progress(&format!("Fetching IPs ({}/{})...", n + 1, total_instances));

            let ip = if instance.lifecycle_state == "RUNNING" {
                match select_vnic_for_instance(&attachments, &instance.id) {
                    Some(vnic_id) => {
                        let url = format!("{}/20160918/vnics/{}", iaas_base, vnic_id);
                        match self.signed_get(creds, rsa_key, &agent, host, &url) {
                            Ok(mut resp) => match resp.body_mut().read_json::<OciVnic>() {
                                Ok(vnic) => {
                                    let raw = select_ip(&vnic);
                                    super::strip_cidr(&raw).to_string()
                                }
                                Err(_) => {
                                    fetch_failures += 1;
                                    String::new()
                                }
                            },
                            Err(ProviderError::AuthFailed) => {
                                return Err(ProviderError::AuthFailed);
                            }
                            Err(ProviderError::RateLimited) => {
                                return Err(ProviderError::RateLimited);
                            }
                            Err(ProviderError::Http(ref msg)) if msg == "HTTP 404" => {
                                // 404: race condition, silent skip
                                String::new()
                            }
                            Err(_) => {
                                fetch_failures += 1;
                                String::new()
                            }
                        }
                    }
                    None => String::new(),
                }
            } else {
                String::new()
            };

            let os_name = instance
                .image_id
                .as_ref()
                .and_then(|id| image_names.get(id))
                .cloned()
                .unwrap_or_default();

            let mut metadata = super::ProviderMetadata::new();
            metadata.push("region", region.to_string());
            metadata.push("shape", instance.shape.clone());
            if !os_name.is_empty() {
                metadata.push("os", os_name);
            }
            metadata.push("status", instance.lifecycle_state.clone());

            hosts.push(ProviderHost {
                server_id: instance.id.clone(),
                name: instance.display_name.clone(),
                ip,
                tags: extract_tags(&instance.freeform_tags),
                metadata: metadata.finish(),
                ..Default::default()
            });
        }

        if fetch_failures > 0 {
            if hosts.is_empty() {
                return Err(ProviderError::Http(format!(
                    "Failed to fetch details for all {} instances",
                    total_instances
                )));
            }
            return Err(ProviderError::PartialResult {
                hosts,
                failures: fetch_failures,
                total: total_instances,
            });
        }

        Ok(hosts)
    }
}

/// Minimal percent-encoding for query parameter values (delegates to shared implementation).
fn urlencoding_encode(input: &str) -> String {
    super::percent_encode(input)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "oracle_tests.rs"]
mod tests;
