use super::*;

// -----------------------------------------------------------------------
// Config parsing and compartment validation
// -----------------------------------------------------------------------

/// Credentials of the `[DEFAULT]` profile.
fn parse_oci_config(content: &str, key_content: &str) -> Result<OciCredentials, ProviderError> {
    profile_credentials(&OciProfiles::parse(content), DEFAULT_PROFILE, key_content)
}

/// The `key_file` of the `[DEFAULT]` profile.
fn extract_key_file(content: &str) -> Result<String, ProviderError> {
    profile_key_file(&OciProfiles::parse(content), DEFAULT_PROFILE)
}

fn minimal_config() -> &'static str {
    "[DEFAULT]\ntenancy=ocid1.tenancy.oc1..aaa\nuser=ocid1.user.oc1..bbb\nfingerprint=aa:bb:cc\nregion=us-ashburn-1\nkey_file=~/.oci/key.pem\n"
}

#[test]
fn test_parse_oci_config_valid() {
    let creds = parse_oci_config(minimal_config(), "PEM_CONTENT").unwrap();
    assert_eq!(creds.tenancy, "ocid1.tenancy.oc1..aaa");
    assert_eq!(creds.user, "ocid1.user.oc1..bbb");
    assert_eq!(creds.fingerprint, "aa:bb:cc");
    assert_eq!(creds.region, "us-ashburn-1");
    assert_eq!(creds.key_pem, "PEM_CONTENT");
}

#[test]
fn test_parse_oci_config_missing_tenancy() {
    let cfg = "[DEFAULT]\nuser=ocid1.user.oc1..bbb\nfingerprint=aa:bb:cc\n";
    let err = parse_oci_config(cfg, "").unwrap_err();
    assert!(err.to_string().contains("tenancy"));
}

#[test]
fn test_parse_oci_config_missing_user() {
    let cfg = "[DEFAULT]\ntenancy=ocid1.tenancy.oc1..aaa\nfingerprint=aa:bb:cc\n";
    let err = parse_oci_config(cfg, "").unwrap_err();
    assert!(err.to_string().contains("user"));
}

#[test]
fn test_parse_oci_config_missing_fingerprint() {
    let cfg = "[DEFAULT]\ntenancy=ocid1.tenancy.oc1..aaa\nuser=ocid1.user.oc1..bbb\n";
    let err = parse_oci_config(cfg, "").unwrap_err();
    assert!(err.to_string().contains("fingerprint"));
}

#[test]
fn test_parse_oci_config_no_default_profile() {
    let cfg = "[OTHER]\ntenancy=ocid1.tenancy.oc1..aaa\nuser=u\nfingerprint=f\n";
    let err = parse_oci_config(cfg, "").unwrap_err();
    assert!(err.to_string().contains("tenancy"));
}

#[test]
fn test_parse_oci_config_multiple_profiles_reads_default() {
    let cfg = "[OTHER]\ntenancy=wrong\n[DEFAULT]\ntenancy=right\nuser=u\nfingerprint=f\n";
    let creds = parse_oci_config(cfg, "").unwrap();
    assert_eq!(creds.tenancy, "right");
}

#[test]
fn test_parse_oci_config_whitespace_trimmed() {
    let cfg = "[DEFAULT]\n tenancy = ocid1.tenancy.oc1..aaa \n user = u \n fingerprint = f \n";
    let creds = parse_oci_config(cfg, "").unwrap();
    assert_eq!(creds.tenancy, "ocid1.tenancy.oc1..aaa");
    assert_eq!(creds.user, "u");
    assert_eq!(creds.fingerprint, "f");
}

#[test]
fn test_parse_oci_config_crlf() {
    let cfg = "[DEFAULT]\r\ntenancy=ocid1.tenancy.oc1..aaa\r\nuser=u\r\nfingerprint=f\r\n";
    let creds = parse_oci_config(cfg, "").unwrap();
    assert_eq!(creds.tenancy, "ocid1.tenancy.oc1..aaa");
}

#[test]
fn test_parse_oci_config_empty_file() {
    let err = parse_oci_config("", "").unwrap_err();
    assert!(err.to_string().contains("tenancy"));
}

#[test]
fn test_validate_compartment_valid() {
    assert!(validate_compartment("ocid1.compartment.oc1..aaaaaaaa1234").is_ok());
}

#[test]
fn test_validate_compartment_tenancy_accepted() {
    assert!(validate_compartment("ocid1.tenancy.oc1..aaaaaaaa1234").is_ok());
}

#[test]
fn test_validate_compartment_invalid() {
    assert!(validate_compartment("ocid1.instance.oc1..xxx").is_err());
    assert!(validate_compartment("not-an-ocid").is_err());
    assert!(validate_compartment("").is_err());
}

// -----------------------------------------------------------------------
// RFC 7231 date formatting
// -----------------------------------------------------------------------

#[test]
fn test_format_rfc7231_known_vector() {
    // 1774526400 = Thu, 26 Mar 2026 12:00:00 GMT
    assert_eq!(
        format_rfc7231(1_774_526_400),
        "Thu, 26 Mar 2026 12:00:00 GMT"
    );
}

#[test]
fn test_format_rfc7231_epoch_zero() {
    assert_eq!(format_rfc7231(0), "Thu, 01 Jan 1970 00:00:00 GMT");
}

#[test]
fn test_format_rfc7231_leap_year() {
    // 1582934400 = Sat, 29 Feb 2020 00:00:00 GMT
    assert_eq!(
        format_rfc7231(1_582_934_400),
        "Sat, 29 Feb 2020 00:00:00 GMT"
    );
}

// -----------------------------------------------------------------------
// RSA signing
// -----------------------------------------------------------------------

fn load_test_key() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/test_oci_key.pem"
    ))
    .expect("test key fixture missing")
}

fn load_test_key_pkcs1() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/test_oci_key_pkcs1.pem"
    ))
    .expect("test pkcs1 key fixture missing")
}

fn make_creds(key_pem: String) -> OciCredentials {
    OciCredentials {
        tenancy: "ocid1.tenancy.oc1..aaa".into(),
        user: "ocid1.user.oc1..bbb".into(),
        fingerprint: "aa:bb:cc:dd".into(),
        key_pem,
        region: "us-ashburn-1".into(),
    }
}

#[test]
fn test_sign_request_authorization_header_format() {
    let creds = make_creds(load_test_key());
    let rsa_key = parse_private_key(&creds.key_pem).unwrap();
    let date = "Thu, 26 Mar 2026 12:00:00 GMT";
    let result = sign_request(
        &creds,
        &rsa_key,
        date,
        "iaas.us-ashburn-1.oraclecloud.com",
        "/20160918/instances",
    )
    .unwrap();
    assert!(result.starts_with("Signature version=\"1\",keyId="));
    assert!(result.contains("algorithm=\"rsa-sha256\""));
    // Exact match on the headers field
    assert!(result.contains("headers=\"date (request-target) host\""));
    assert!(result.contains("signature=\""));
    // Verify keyId format is exactly tenancy/user/fingerprint
    let expected_key_id = format!(
        "keyId=\"{}/{}/{}\"",
        creds.tenancy, creds.user, creds.fingerprint
    );
    assert!(
        result.contains(&expected_key_id),
        "keyId mismatch: expected {} in {}",
        expected_key_id,
        result
    );
}

#[test]
fn test_sign_request_deterministic() {
    let key = load_test_key();
    let creds1 = make_creds(key.clone());
    let creds2 = make_creds(key);
    let rsa_key = parse_private_key(&creds1.key_pem).unwrap();
    let date = "Thu, 26 Mar 2026 12:00:00 GMT";
    let host = "iaas.us-ashburn-1.oraclecloud.com";
    let path = "/20160918/instances";
    let r1 = sign_request(&creds1, &rsa_key, date, host, path).unwrap();
    let r2 = sign_request(&creds2, &rsa_key, date, host, path).unwrap();
    assert_eq!(r1, r2);
}

#[test]
fn test_sign_request_different_hosts_differ() {
    let key = load_test_key();
    let creds1 = make_creds(key.clone());
    let creds2 = make_creds(key);
    let rsa_key = parse_private_key(&creds1.key_pem).unwrap();
    let date = "Thu, 26 Mar 2026 12:00:00 GMT";
    let path = "/20160918/instances";
    let r1 = sign_request(
        &creds1,
        &rsa_key,
        date,
        "iaas.us-ashburn-1.oraclecloud.com",
        path,
    )
    .unwrap();
    let r2 = sign_request(
        &creds2,
        &rsa_key,
        date,
        "iaas.us-phoenix-1.oraclecloud.com",
        path,
    )
    .unwrap();
    assert_ne!(r1, r2);
}

#[test]
fn test_parse_private_key_pkcs1() {
    let pem = load_test_key_pkcs1();
    assert!(parse_private_key(&pem).is_ok());
}

#[test]
fn test_parse_private_key_pkcs8() {
    let pem = load_test_key();
    assert!(parse_private_key(&pem).is_ok());
}

#[test]
fn test_parse_private_key_encrypted_detected() {
    let fake_encrypted = "-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\nDEK-Info: ...\ndata\n-----END RSA PRIVATE KEY-----";
    let err = parse_private_key(fake_encrypted).unwrap_err();
    assert!(err.to_string().to_lowercase().contains("encrypt"));
}

#[test]
fn test_parse_private_key_proc_type_encrypted() {
    // Different wording but also contains ENCRYPTED
    let pem = "-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\nABC\n-----END RSA PRIVATE KEY-----";
    let err = parse_private_key(pem).unwrap_err();
    assert!(err.to_string().to_lowercase().contains("encrypt"));
}

#[test]
fn test_parse_private_key_malformed() {
    let err = parse_private_key("not a pem key at all").unwrap_err();
    assert!(err.to_string().contains("Failed to parse OCI private key"));
}

// -----------------------------------------------------------------------
// extract_key_file
// -----------------------------------------------------------------------

#[test]
fn test_extract_key_file_present() {
    let cfg = "[DEFAULT]\ntenancy=t\nkey_file=~/.oci/key.pem\n";
    assert_eq!(extract_key_file(cfg).unwrap(), "~/.oci/key.pem");
}

#[test]
fn test_extract_key_file_missing() {
    let cfg = "[DEFAULT]\ntenancy=t\n";
    assert!(extract_key_file(cfg).is_err());
}

// -----------------------------------------------------------------------
// JSON deserialization
// -----------------------------------------------------------------------

#[test]
fn test_deserialize_list_instances() {
    let json = r#"[
        {
            "id": "ocid1.instance.oc1..aaa",
            "displayName": "my-server",
            "lifecycleState": "RUNNING",
            "shape": "VM.Standard2.1",
            "imageId": "ocid1.image.oc1..img",
            "freeformTags": {"env": "prod", "team": "ops"}
        }
    ]"#;
    let items: Vec<OciInstance> = serde_json::from_str(json).unwrap();
    assert_eq!(items.len(), 1);
    let inst = &items[0];
    assert_eq!(inst.id, "ocid1.instance.oc1..aaa");
    assert_eq!(inst.display_name, "my-server");
    assert_eq!(inst.shape, "VM.Standard2.1");
    let tags = inst.freeform_tags.as_ref().unwrap();
    assert_eq!(tags.get("env").map(String::as_str), Some("prod"));
    assert_eq!(tags.get("team").map(String::as_str), Some("ops"));
}

#[test]
fn test_deserialize_list_instances_empty() {
    let json = r#"[]"#;
    let items: Vec<OciInstance> = serde_json::from_str(json).unwrap();
    assert_eq!(items.len(), 0);
}

#[test]
fn test_deserialize_list_instances_null_image_id() {
    let json = r#"[
        {
            "id": "ocid1.instance.oc1..bbb",
            "displayName": "no-image",
            "lifecycleState": "STOPPED",
            "shape": "VM.Standard2.1"
        }
    ]"#;
    let items: Vec<OciInstance> = serde_json::from_str(json).unwrap();
    assert_eq!(items.len(), 1);
    assert!(items[0].image_id.is_none());
    assert!(items[0].freeform_tags.is_none());
}

#[test]
fn test_deserialize_vnic_attachment_is_primary() {
    let json = r#"[
        {
            "instanceId": "ocid1.instance.oc1..aaa",
            "vnicId": "ocid1.vnic.oc1..vvv",
            "lifecycleState": "ATTACHED",
            "isPrimary": true
        }
    ]"#;
    let items: Vec<OciVnicAttachment> = serde_json::from_str(json).unwrap();
    assert_eq!(items.len(), 1);
    let att = &items[0];
    assert_eq!(att.instance_id, "ocid1.instance.oc1..aaa");
    assert_eq!(att.vnic_id.as_deref(), Some("ocid1.vnic.oc1..vvv"));
    assert_eq!(att.lifecycle_state, "ATTACHED");
    assert_eq!(att.is_primary, Some(true));
}

#[test]
fn test_deserialize_vnic_public_and_private() {
    let json = r#"{"publicIp": "1.2.3.4", "privateIp": "10.0.0.5"}"#;
    let vnic: OciVnic = serde_json::from_str(json).unwrap();
    assert_eq!(vnic.public_ip.as_deref(), Some("1.2.3.4"));
    assert_eq!(vnic.private_ip.as_deref(), Some("10.0.0.5"));
}

#[test]
fn test_deserialize_vnic_private_only() {
    let json = r#"{"privateIp": "10.0.0.5"}"#;
    let vnic: OciVnic = serde_json::from_str(json).unwrap();
    assert!(vnic.public_ip.is_none());
    assert_eq!(vnic.private_ip.as_deref(), Some("10.0.0.5"));
}

#[test]
fn test_deserialize_image() {
    let json = r#"{"displayName": "Oracle-Linux-8.9"}"#;
    let img: OciImage = serde_json::from_str(json).unwrap();
    assert_eq!(img.display_name.as_deref(), Some("Oracle-Linux-8.9"));
}

#[test]
fn test_deserialize_error_body() {
    let json = r#"{"code": "NotAuthenticated", "message": "Missing or invalid credentials."}"#;
    let err: OciErrorBody = serde_json::from_str(json).unwrap();
    assert_eq!(err.code.as_deref(), Some("NotAuthenticated"));
    assert_eq!(
        err.message.as_deref(),
        Some("Missing or invalid credentials.")
    );
}

#[test]
fn test_deserialize_error_body_missing_fields() {
    let json = r#"{}"#;
    let err: OciErrorBody = serde_json::from_str(json).unwrap();
    assert!(err.code.is_none());
    assert!(err.message.is_none());
}

// -----------------------------------------------------------------------
// IP selection, VNIC mapping, tag extraction
// -----------------------------------------------------------------------

#[test]
fn test_select_ip_public_preferred() {
    let vnic = OciVnic {
        public_ip: Some("1.2.3.4".to_string()),
        private_ip: Some("10.0.0.1".to_string()),
    };
    assert_eq!(select_ip(&vnic), "1.2.3.4");
}

#[test]
fn test_select_ip_private_fallback() {
    let vnic = OciVnic {
        public_ip: None,
        private_ip: Some("10.0.0.1".to_string()),
    };
    assert_eq!(select_ip(&vnic), "10.0.0.1");
}

#[test]
fn test_select_ip_empty() {
    let vnic = OciVnic {
        public_ip: None,
        private_ip: None,
    };
    assert_eq!(select_ip(&vnic), "");
}

#[test]
fn test_select_primary_vnic() {
    let attachments = vec![
        OciVnicAttachment {
            instance_id: "inst-1".to_string(),
            vnic_id: Some("vnic-secondary".to_string()),
            lifecycle_state: "ATTACHED".to_string(),
            is_primary: Some(false),
        },
        OciVnicAttachment {
            instance_id: "inst-1".to_string(),
            vnic_id: Some("vnic-primary".to_string()),
            lifecycle_state: "ATTACHED".to_string(),
            is_primary: Some(true),
        },
    ];
    assert_eq!(
        select_vnic_for_instance(&attachments, "inst-1"),
        Some("vnic-primary".to_string())
    );
}

#[test]
fn test_select_vnic_no_primary_uses_first() {
    let attachments = vec![
        OciVnicAttachment {
            instance_id: "inst-1".to_string(),
            vnic_id: Some("vnic-first".to_string()),
            lifecycle_state: "ATTACHED".to_string(),
            is_primary: None,
        },
        OciVnicAttachment {
            instance_id: "inst-1".to_string(),
            vnic_id: Some("vnic-second".to_string()),
            lifecycle_state: "ATTACHED".to_string(),
            is_primary: None,
        },
    ];
    assert_eq!(
        select_vnic_for_instance(&attachments, "inst-1"),
        Some("vnic-first".to_string())
    );
}

#[test]
fn test_select_vnic_no_attachment() {
    let attachments: Vec<OciVnicAttachment> = vec![];
    assert_eq!(select_vnic_for_instance(&attachments, "inst-1"), None);
}

#[test]
fn test_select_vnic_filters_by_instance_id() {
    let attachments = vec![OciVnicAttachment {
        instance_id: "inst-other".to_string(),
        vnic_id: Some("vnic-other".to_string()),
        lifecycle_state: "ATTACHED".to_string(),
        is_primary: Some(true),
    }];
    assert_eq!(select_vnic_for_instance(&attachments, "inst-1"), None);
}

#[test]
fn test_extract_freeform_tags() {
    let mut map = std::collections::HashMap::new();
    map.insert("env".to_string(), "prod".to_string());
    map.insert("role".to_string(), "".to_string());
    map.insert("team".to_string(), "ops".to_string());
    let tags = extract_tags(&Some(map));
    // sorted
    assert_eq!(tags, vec!["env:prod", "role", "team:ops"]);
}

#[test]
fn test_extract_freeform_tags_empty() {
    let tags = extract_tags(&None);
    assert!(tags.is_empty());
}

// -----------------------------------------------------------------------
// Region constants and Provider trait
// -----------------------------------------------------------------------

#[test]
fn test_oci_regions_count() {
    assert_eq!(OCI_REGIONS.len(), 38);
}

#[test]
fn test_oci_regions_no_duplicates() {
    let mut ids: Vec<&str> = OCI_REGIONS.iter().map(|(id, _)| *id).collect();
    ids.sort_unstable();
    let before = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), before, "duplicate region IDs found");
}

#[test]
fn test_oci_region_groups_cover_all() {
    use std::collections::HashSet;
    let group_indices: HashSet<usize> = OCI_REGION_GROUPS
        .iter()
        .flat_map(|(_, s, e)| *s..*e)
        .collect();
    let all_indices: HashSet<usize> = (0..OCI_REGIONS.len()).collect();
    assert_eq!(
        group_indices, all_indices,
        "region groups must cover all region indices exactly"
    );
    for (_, start, end) in OCI_REGION_GROUPS {
        assert!(*end <= OCI_REGIONS.len());
        assert!(start < end);
    }
}

#[test]
fn test_oracle_provider_name() {
    let oracle = Oracle {
        regions: Vec::new(),
        compartment: String::new(),
        profile: String::new(),
    };
    assert_eq!(oracle.name(), "oracle");
    assert_eq!(oracle.short_label(), "oci");
}

#[test]
fn test_oracle_empty_compartment_error() {
    let oracle = Oracle {
        regions: Vec::new(),
        compartment: String::new(),
        profile: String::new(),
    };
    let cancel = AtomicBool::new(false);
    let err = oracle
        .fetch_hosts_with_progress(
            "some_token",
            &cancel,
            &crate::runtime::env::Env::empty(),
            &|_| {},
        )
        .unwrap_err();
    assert!(err.to_string().contains("compartment"));
}

// -----------------------------------------------------------------------
// Additional coverage
// -----------------------------------------------------------------------

#[test]
fn test_malformed_json_instance_list() {
    let result = serde_json::from_str::<Vec<OciInstance>>("not json");
    assert!(result.is_err());
}

#[test]
fn test_parse_private_key_empty_string() {
    let err = parse_private_key("").unwrap_err();
    assert!(
        err.to_string().contains("Failed to parse OCI private key"),
        "got: {}",
        err
    );
}

#[test]
fn test_parse_oci_config_missing_region_defaults_empty() {
    let cfg = "[DEFAULT]\ntenancy=ocid1.tenancy.oc1..aaa\nuser=u\nfingerprint=f\n";
    let creds = parse_oci_config(cfg, "").unwrap();
    assert_eq!(creds.region, "");
}

#[test]
fn test_sign_request_headers_exact() {
    let creds = make_creds(load_test_key());
    let rsa_key = parse_private_key(&creds.key_pem).unwrap();
    let date = "Thu, 26 Mar 2026 12:00:00 GMT";
    let result = sign_request(
        &creds,
        &rsa_key,
        date,
        "iaas.us-ashburn-1.oraclecloud.com",
        "/20160918/instances",
    )
    .unwrap();
    // Exact match on the headers= field value
    assert!(
        result.contains("headers=\"date (request-target) host\""),
        "headers field mismatch in: {}",
        result
    );
}

#[test]
fn test_sign_request_key_id_format() {
    let creds = make_creds(load_test_key());
    let rsa_key = parse_private_key(&creds.key_pem).unwrap();
    let date = "Thu, 26 Mar 2026 12:00:00 GMT";
    let result = sign_request(
        &creds,
        &rsa_key,
        date,
        "iaas.us-ashburn-1.oraclecloud.com",
        "/20160918/instances",
    )
    .unwrap();
    let expected = format!(
        "keyId=\"{}/{}/{}\"",
        creds.tenancy, creds.user, creds.fingerprint
    );
    assert!(
        result.contains(&expected),
        "expected keyId {} in: {}",
        expected,
        result
    );
}

#[test]
fn test_deserialize_multiple_instances() {
    let json = r#"[
        {
            "id": "ocid1.instance.oc1..aaa",
            "displayName": "server-1",
            "lifecycleState": "RUNNING",
            "shape": "VM.Standard2.1"
        },
        {
            "id": "ocid1.instance.oc1..bbb",
            "displayName": "server-2",
            "lifecycleState": "STOPPED",
            "shape": "VM.Standard.E4.Flex",
            "imageId": "ocid1.image.oc1..img2"
        }
    ]"#;
    let items: Vec<OciInstance> = serde_json::from_str(json).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].id, "ocid1.instance.oc1..aaa");
    assert_eq!(items[0].display_name, "server-1");
    assert_eq!(items[1].id, "ocid1.instance.oc1..bbb");
    assert_eq!(items[1].display_name, "server-2");
    assert_eq!(items[1].image_id.as_deref(), Some("ocid1.image.oc1..img2"));
}

#[test]
fn test_extract_freeform_tags_special_chars() {
    let mut map = std::collections::HashMap::new();
    map.insert("path".to_string(), "/usr/local/bin".to_string());
    map.insert("env:tier".to_string(), "prod/us-east".to_string());
    let tags = extract_tags(&Some(map));
    assert!(tags.contains(&"env:tier:prod/us-east".to_string()));
    assert!(tags.contains(&"path:/usr/local/bin".to_string()));
}

// -----------------------------------------------------------------------
// HTTP roundtrip tests (mockito)
// -----------------------------------------------------------------------

#[test]
fn test_http_list_instances_roundtrip() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/20160918/instances")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded(
                "compartmentId".into(),
                "ocid1.compartment.oc1..aaa".into(),
            ),
            mockito::Matcher::UrlEncoded("limit".into(), "100".into()),
        ]))
        .match_header("Authorization", mockito::Matcher::Any)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"[
                {
                    "id": "ocid1.instance.oc1..inst1",
                    "displayName": "web-prod-1",
                    "lifecycleState": "RUNNING",
                    "shape": "VM.Standard2.1",
                    "imageId": "ocid1.image.oc1..img1",
                    "freeformTags": {"env": "prod", "team": "web"}
                }
            ]"#,
        )
        .create();

    let agent = super::super::http_agent();
    let url = format!(
        "{}/20160918/instances?compartmentId=ocid1.compartment.oc1..aaa&limit=100",
        server.url()
    );
    let items: Vec<OciInstance> = agent
        .get(&url)
        .header("Authorization", "Signature version=\"1\",keyId=\"fake\"")
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();

    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "ocid1.instance.oc1..inst1");
    assert_eq!(items[0].display_name, "web-prod-1");
    assert_eq!(items[0].lifecycle_state, "RUNNING");
    assert_eq!(items[0].shape, "VM.Standard2.1");
    assert_eq!(items[0].image_id.as_deref(), Some("ocid1.image.oc1..img1"));
    let tags = items[0].freeform_tags.as_ref().unwrap();
    assert_eq!(tags.get("env").unwrap(), "prod");
    assert_eq!(tags.get("team").unwrap(), "web");
    mock.assert();
}

#[test]
fn test_http_list_instances_pagination() {
    let mut server = mockito::Server::new();
    let page1 = server
        .mock("GET", "/20160918/instances")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded("compartmentId".into(), "ocid1.compartment.oc1..aaa".into()),
            mockito::Matcher::UrlEncoded("limit".into(), "100".into()),
        ]))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_header("opc-next-page", "page2-token")
        .with_body(
            r#"[{"id": "ocid1.instance.oc1..a", "displayName": "srv-1", "lifecycleState": "RUNNING", "shape": "VM.Standard2.1"}]"#,
        )
        .create();
    let page2 = server
        .mock("GET", "/20160918/instances")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded("compartmentId".into(), "ocid1.compartment.oc1..aaa".into()),
            mockito::Matcher::UrlEncoded("limit".into(), "100".into()),
            mockito::Matcher::UrlEncoded("page".into(), "page2-token".into()),
        ]))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"[{"id": "ocid1.instance.oc1..b", "displayName": "srv-2", "lifecycleState": "STOPPED", "shape": "VM.Standard.E4.Flex"}]"#,
        )
        .create();

    let agent = super::super::http_agent();
    // Page 1
    let resp1 = agent
        .get(&format!(
            "{}/20160918/instances?compartmentId=ocid1.compartment.oc1..aaa&limit=100",
            server.url()
        ))
        .header("Authorization", "Signature version=\"1\",keyId=\"fake\"")
        .call()
        .unwrap();
    let next_page = resp1
        .headers()
        .get("opc-next-page")
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let items1: Vec<OciInstance> =
        serde_json::from_str(&resp1.into_body().read_to_string().unwrap()).unwrap();
    assert_eq!(items1.len(), 1);
    assert_eq!(items1[0].id, "ocid1.instance.oc1..a");
    assert_eq!(next_page.as_deref(), Some("page2-token"));

    // Page 2
    let items2: Vec<OciInstance> = agent
        .get(&format!(
            "{}/20160918/instances?compartmentId=ocid1.compartment.oc1..aaa&limit=100&page=page2-token",
            server.url()
        ))
        .header("Authorization", "Signature version=\"1\",keyId=\"fake\"")
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();
    assert_eq!(items2.len(), 1);
    assert_eq!(items2[0].id, "ocid1.instance.oc1..b");

    page1.assert();
    page2.assert();
}

#[test]
fn test_http_list_instances_auth_failure() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/20160918/instances")
        .match_query(mockito::Matcher::Any)
        .with_status(401)
        .with_body(r#"{"code": "NotAuthenticated", "message": "The required information to complete authentication was not provided."}"#)
        .create();

    let agent = super::super::http_agent();
    let result = agent
        .get(&format!(
            "{}/20160918/instances?compartmentId=ocid1.compartment.oc1..aaa&limit=100",
            server.url()
        ))
        .header("Authorization", "Signature version=\"1\",keyId=\"bad\"")
        .call();

    match result {
        Err(ureq::Error::StatusCode(401)) => {} // expected
        other => panic!("expected 401 error, got {:?}", other),
    }
    mock.assert();
}

#[test]
fn test_http_vnic_attachments_roundtrip() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/20160918/vnicAttachments")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded(
                "compartmentId".into(),
                "ocid1.compartment.oc1..aaa".into(),
            ),
            mockito::Matcher::UrlEncoded("limit".into(), "100".into()),
        ]))
        .match_header("Authorization", mockito::Matcher::Any)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"[
                {
                    "instanceId": "ocid1.instance.oc1..inst1",
                    "vnicId": "ocid1.vnic.oc1..vnic1",
                    "lifecycleState": "ATTACHED",
                    "isPrimary": true
                },
                {
                    "instanceId": "ocid1.instance.oc1..inst1",
                    "vnicId": "ocid1.vnic.oc1..vnic2",
                    "lifecycleState": "ATTACHED",
                    "isPrimary": false
                }
            ]"#,
        )
        .create();

    let agent = super::super::http_agent();
    let url = format!(
        "{}/20160918/vnicAttachments?compartmentId=ocid1.compartment.oc1..aaa&limit=100",
        server.url()
    );
    let items: Vec<OciVnicAttachment> = agent
        .get(&url)
        .header("Authorization", "Signature version=\"1\",keyId=\"fake\"")
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();

    assert_eq!(items.len(), 2);
    assert_eq!(items[0].instance_id, "ocid1.instance.oc1..inst1");
    assert_eq!(items[0].vnic_id.as_deref(), Some("ocid1.vnic.oc1..vnic1"));
    assert_eq!(items[0].lifecycle_state, "ATTACHED");
    assert_eq!(items[0].is_primary, Some(true));
    assert_eq!(items[1].is_primary, Some(false));
    mock.assert();
}

#[test]
fn test_http_vnic_attachments_auth_failure() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/20160918/vnicAttachments")
        .match_query(mockito::Matcher::Any)
        .with_status(401)
        .with_body(r#"{"code": "NotAuthenticated", "message": "Invalid credentials"}"#)
        .create();

    let agent = super::super::http_agent();
    let result = agent
        .get(&format!(
            "{}/20160918/vnicAttachments?compartmentId=ocid1.compartment.oc1..aaa&limit=100",
            server.url()
        ))
        .header("Authorization", "Signature version=\"1\",keyId=\"bad\"")
        .call();

    match result {
        Err(ureq::Error::StatusCode(401)) => {} // expected
        other => panic!("expected 401 error, got {:?}", other),
    }
    mock.assert();
}

#[test]
fn test_http_get_vnic_roundtrip() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/20160918/vnics/ocid1.vnic.oc1..vnic1")
        .match_header("Authorization", mockito::Matcher::Any)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"publicIp": "129.146.10.1", "privateIp": "10.0.0.5"}"#)
        .create();

    let agent = super::super::http_agent();
    let url = format!("{}/20160918/vnics/ocid1.vnic.oc1..vnic1", server.url());
    let vnic: OciVnic = agent
        .get(&url)
        .header("Authorization", "Signature version=\"1\",keyId=\"fake\"")
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();

    assert_eq!(vnic.public_ip.as_deref(), Some("129.146.10.1"));
    assert_eq!(vnic.private_ip.as_deref(), Some("10.0.0.5"));
    mock.assert();
}

#[test]
fn test_http_get_vnic_auth_failure() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/20160918/vnics/ocid1.vnic.oc1..vnic1")
        .match_query(mockito::Matcher::Any)
        .with_status(401)
        .with_body(r#"{"code": "NotAuthenticated", "message": "Invalid credentials"}"#)
        .create();

    let agent = super::super::http_agent();
    let result = agent
        .get(&format!(
            "{}/20160918/vnics/ocid1.vnic.oc1..vnic1",
            server.url()
        ))
        .header("Authorization", "Signature version=\"1\",keyId=\"bad\"")
        .call();

    match result {
        Err(ureq::Error::StatusCode(401)) => {} // expected
        other => panic!("expected 401 error, got {:?}", other),
    }
    mock.assert();
}

#[test]
fn test_http_get_image_roundtrip() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/20160918/images/ocid1.image.oc1..img1")
        .match_header("Authorization", mockito::Matcher::Any)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"displayName": "Oracle-Linux-8.8-2024.01.26-0"}"#)
        .create();

    let agent = super::super::http_agent();
    let url = format!("{}/20160918/images/ocid1.image.oc1..img1", server.url());
    let image: OciImage = agent
        .get(&url)
        .header("Authorization", "Signature version=\"1\",keyId=\"fake\"")
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();

    assert_eq!(
        image.display_name.as_deref(),
        Some("Oracle-Linux-8.8-2024.01.26-0")
    );
    mock.assert();
}

#[test]
fn test_http_get_image_auth_failure() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/20160918/images/ocid1.image.oc1..img1")
        .match_query(mockito::Matcher::Any)
        .with_status(401)
        .with_body(r#"{"code": "NotAuthenticated", "message": "Invalid credentials"}"#)
        .create();

    let agent = super::super::http_agent();
    let result = agent
        .get(&format!(
            "{}/20160918/images/ocid1.image.oc1..img1",
            server.url()
        ))
        .header("Authorization", "Signature version=\"1\",keyId=\"bad\"")
        .call();

    match result {
        Err(ureq::Error::StatusCode(401)) => {} // expected
        other => panic!("expected 401 error, got {:?}", other),
    }
    mock.assert();
}

// ── ListCompartments HTTP tests ─────────────────────────────────

#[test]
fn test_deserialize_compartment() {
    let json = r#"[
        {"id": "ocid1.compartment.oc1..child1", "lifecycleState": "ACTIVE"},
        {"id": "ocid1.compartment.oc1..child2", "lifecycleState": "DELETED"}
    ]"#;
    let items: Vec<OciCompartment> = serde_json::from_str(json).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].id, "ocid1.compartment.oc1..child1");
    assert_eq!(items[0].lifecycle_state, "ACTIVE");
    assert_eq!(items[1].lifecycle_state, "DELETED");
}

#[test]
fn test_deserialize_compartment_empty() {
    let json = r#"[]"#;
    let items: Vec<OciCompartment> = serde_json::from_str(json).unwrap();
    assert_eq!(items.len(), 0);
}

#[test]
fn test_http_list_compartments_roundtrip() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/20160918/compartments")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded("compartmentId".into(), "ocid1.tenancy.oc1..root".into()),
            mockito::Matcher::UrlEncoded("compartmentIdInSubtree".into(), "true".into()),
            mockito::Matcher::UrlEncoded("lifecycleState".into(), "ACTIVE".into()),
            mockito::Matcher::UrlEncoded("limit".into(), "100".into()),
        ]))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"[
                {"id": "ocid1.compartment.oc1..prod", "lifecycleState": "ACTIVE"},
                {"id": "ocid1.compartment.oc1..staging", "lifecycleState": "ACTIVE"},
                {"id": "ocid1.compartment.oc1..old", "lifecycleState": "DELETED"}
            ]"#,
        )
        .create();

    let agent = super::super::http_agent();
    let url = format!(
        "{}/20160918/compartments?compartmentId={}&compartmentIdInSubtree=true&lifecycleState=ACTIVE&limit=100",
        server.url(),
        "ocid1.tenancy.oc1..root"
    );
    let items: Vec<OciCompartment> = agent
        .get(&url)
        .header("date", "Thu, 27 Mar 2026 12:00:00 GMT")
        .header("Authorization", "Signature version=\"1\",keyId=\"test\"")
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();

    // Only ACTIVE compartments should be kept by caller
    let active: Vec<_> = items
        .iter()
        .filter(|c| c.lifecycle_state == "ACTIVE")
        .collect();
    assert_eq!(active.len(), 2);
    assert_eq!(active[0].id, "ocid1.compartment.oc1..prod");
    assert_eq!(active[1].id, "ocid1.compartment.oc1..staging");
    mock.assert();
}

#[test]
fn test_http_list_compartments_auth_failure() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", "/20160918/compartments")
        .match_query(mockito::Matcher::Any)
        .with_status(401)
        .with_body(r#"{"code": "NotAuthenticated", "message": "Not authenticated"}"#)
        .create();

    let agent = super::super::http_agent();
    let result = agent
        .get(&format!(
            "{}/20160918/compartments?compartmentId=x&compartmentIdInSubtree=true&lifecycleState=ACTIVE&limit=100",
            server.url()
        ))
        .header("date", "Thu, 27 Mar 2026 12:00:00 GMT")
        .header("Authorization", "Signature version=\"1\",keyId=\"bad\"")
        .call();

    match result {
        Err(ureq::Error::StatusCode(401)) => {} // expected
        other => panic!("expected 401 error, got {:?}", other),
    }
    mock.assert();
}

#[test]
fn fetch_region_drives_full_pipeline_against_mock() {
    // Drives the production per-region pipeline end to end through the
    // endpoint seam: OCI request signing, the compartment/instance/VNIC/image
    // multi-step join, deserialize and ProviderHost mapping. Both the Identity
    // and Compute bases point at one mock server.
    let mut server = mockito::Server::new();
    let compartments = server
        .mock("GET", "/20160918/compartments")
        .match_query(mockito::Matcher::Any)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body("[]")
        .create();
    let instances = server
        .mock("GET", "/20160918/instances")
        .match_query(mockito::Matcher::Any)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"[{
                "id": "ocid1.instance.oc1..inst1",
                "displayName": "web-prod-1",
                "lifecycleState": "RUNNING",
                "shape": "VM.Standard2.1",
                "imageId": "ocid1.image.oc1..img1"
            }]"#,
        )
        .create();
    let attachments = server
        .mock("GET", "/20160918/vnicAttachments")
        .match_query(mockito::Matcher::Any)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"[{
                "instanceId": "ocid1.instance.oc1..inst1",
                "vnicId": "ocid1.vnic.oc1..vnic1",
                "lifecycleState": "ATTACHED",
                "isPrimary": true
            }]"#,
        )
        .create();
    let image = server
        .mock(
            "GET",
            mockito::Matcher::Regex(r"/20160918/images/.*".into()),
        )
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"displayName": "Oracle-Linux-8.9"}"#)
        .create();
    let vnic = server
        .mock("GET", mockito::Matcher::Regex(r"/20160918/vnics/.*".into()))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"publicIp": "129.146.10.1", "privateIp": "10.0.0.5"}"#)
        .create();

    let oracle = Oracle {
        regions: vec!["us-ashburn-1".to_string()],
        compartment: "ocid1.compartment.oc1..aaa".to_string(),
        profile: String::new(),
    };
    let creds = make_creds(load_test_key());
    let rsa_key = parse_private_key(&creds.key_pem).unwrap();
    let base = server.url();
    let hosts = oracle
        .fetch_region(
            &creds,
            &rsa_key,
            &OciRegionCtx {
                region: "us-ashburn-1",
                iaas_base: &base,
                identity_base: &base,
            },
            &AtomicBool::new(false),
            &|_| {},
        )
        .expect("fetch_region must succeed against the mock");
    compartments.assert();
    instances.assert();
    attachments.assert();
    image.assert();
    vnic.assert();

    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0].server_id, "ocid1.instance.oc1..inst1");
    assert_eq!(hosts[0].name, "web-prod-1");
    assert_eq!(hosts[0].ip, "129.146.10.1");
}

#[test]
fn fetch_region_maps_auth_failure_to_provider_error() {
    let mut server = mockito::Server::new();
    let mock = server
        .mock("GET", mockito::Matcher::Any)
        .with_status(401)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code": "NotAuthenticated"}"#)
        .create();

    let oracle = Oracle {
        regions: vec!["us-ashburn-1".to_string()],
        compartment: "ocid1.compartment.oc1..aaa".to_string(),
        profile: String::new(),
    };
    let creds = make_creds(load_test_key());
    let rsa_key = parse_private_key(&creds.key_pem).unwrap();
    let base = server.url();
    let result = oracle.fetch_region(
        &creds,
        &rsa_key,
        &OciRegionCtx {
            region: "us-ashburn-1",
            iaas_base: &base,
            identity_base: &base,
        },
        &AtomicBool::new(false),
        &|_| {},
    );
    mock.assert();
    assert!(
        matches!(result, Err(ProviderError::AuthFailed)),
        "401 must map to AuthFailed, got {result:?}"
    );
}

// -----------------------------------------------------------------------
// Profiles
// -----------------------------------------------------------------------

fn two_profile_config() -> &'static str {
    "[DEFAULT]\n\
     tenancy=ocid1.tenancy.oc1..default\n\
     user=ocid1.user.oc1..default\n\
     fingerprint=aa:aa:aa\n\
     region=us-ashburn-1\n\
     key_file=~/.oci/default.pem\n\
     \n\
     [ADMIN_USER]\n\
     user=ocid1.user.oc1..admin\n\
     fingerprint=bb:bb:bb\n\
     key_file=~/.oci/admin.pem\n"
}

#[test]
fn profile_names_keep_file_order() {
    let profiles = OciProfiles::parse("[ZETA]\na=1\n[DEFAULT]\na=2\n[ALPHA]\na=3\n");
    assert_eq!(profiles.names(), vec!["ZETA", "DEFAULT", "ALPHA"]);
}

#[test]
fn named_profile_uses_its_own_values() {
    let profiles = OciProfiles::parse(two_profile_config());
    let creds = profile_credentials(&profiles, "ADMIN_USER", "PEM").unwrap();
    assert_eq!(creds.user, "ocid1.user.oc1..admin");
    assert_eq!(creds.fingerprint, "bb:bb:bb");
    assert_eq!(
        profile_key_file(&profiles, "ADMIN_USER").unwrap(),
        "~/.oci/admin.pem"
    );
}

#[test]
fn named_profile_inherits_missing_keys_from_default() {
    let profiles = OciProfiles::parse(two_profile_config());
    let creds = profile_credentials(&profiles, "ADMIN_USER", "PEM").unwrap();
    assert_eq!(creds.tenancy, "ocid1.tenancy.oc1..default");
    assert_eq!(creds.region, "us-ashburn-1");
}

#[test]
fn named_profile_inherits_key_file_from_default() {
    let cfg = "[DEFAULT]\ntenancy=t\nuser=u\nfingerprint=f\nkey_file=/keys/shared.pem\n[OTHER]\nuser=u2\n";
    let profiles = OciProfiles::parse(cfg);
    assert_eq!(
        profile_key_file(&profiles, "OTHER").unwrap(),
        "/keys/shared.pem"
    );
    assert!(check_profile(&profiles, "OTHER", "cfg").is_ok());
}

#[test]
fn default_profile_does_not_read_other_profiles() {
    let profiles = OciProfiles::parse(two_profile_config());
    let creds = profile_credentials(&profiles, DEFAULT_PROFILE, "PEM").unwrap();
    assert_eq!(creds.user, "ocid1.user.oc1..default");
    assert_eq!(creds.fingerprint, "aa:aa:aa");
}

#[test]
fn profile_names_are_case_sensitive() {
    let profiles = OciProfiles::parse(two_profile_config());
    assert!(profiles.contains("ADMIN_USER"));
    assert!(!profiles.contains("admin_user"));
}

#[test]
fn profile_written_twice_reads_as_one_and_last_value_wins() {
    let profiles = OciProfiles::parse("[A]\nuser=first\n[B]\nuser=b\n[A]\nuser=second\nregion=r\n");
    assert_eq!(profiles.names(), vec!["A", "B"]);
    assert_eq!(profiles.get("A", "user"), Some("second"));
    assert_eq!(profiles.get("A", "region"), Some("r"));
}

#[test]
fn profile_parse_handles_crlf_comments_and_spaces() {
    let profiles = OciProfiles::parse(
        "# top\r\n[P]\r\n# note\r\n  user = u1  \r\n\r\nregion=eu-frankfurt-1\r\n",
    );
    assert_eq!(profiles.get("P", "user"), Some("u1"));
    assert_eq!(profiles.get("P", "region"), Some("eu-frankfurt-1"));
}

#[test]
fn effective_profile_defaults_when_empty() {
    assert_eq!(effective_profile(""), "DEFAULT");
    assert_eq!(effective_profile("   "), "DEFAULT");
    assert_eq!(effective_profile(" ADMIN_USER "), "ADMIN_USER");
}

#[test]
fn check_profile_names_the_known_profiles_when_missing() {
    let profiles = OciProfiles::parse(two_profile_config());
    let err = check_profile(&profiles, "NOPE", "/home/u/.oci/config").unwrap_err();
    let text = err.to_string();
    assert!(text.contains("'NOPE'"), "{text}");
    assert!(text.contains("/home/u/.oci/config"), "{text}");
    assert!(text.contains("DEFAULT, ADMIN_USER"), "{text}");
}

#[test]
fn check_profile_on_a_file_without_profiles() {
    let profiles = OciProfiles::parse("user=u\n");
    let err = check_profile(&profiles, "DEFAULT", "cfg").unwrap_err();
    assert!(err.to_string().contains("no profiles"), "{err}");
}

#[test]
fn check_profile_refuses_a_session_token_profile() {
    let cfg = "[DEFAULT]\ntenancy=t\nuser=u\nfingerprint=f\nkey_file=k\n[SESSION]\nfingerprint=f2\nkey_file=k2\nsecurity_token_file=/tmp/token\n";
    let profiles = OciProfiles::parse(cfg);
    assert_eq!(
        profiles.problem("SESSION"),
        Some(OciProfileProblem::SessionToken)
    );
    let err = check_profile(&profiles, "SESSION", "cfg").unwrap_err();
    assert!(err.to_string().contains("security_token_file"), "{err}");
    // The other profiles are not affected.
    assert_eq!(profiles.problem("DEFAULT"), None);
}

#[test]
fn check_profile_names_the_missing_key_and_the_profile() {
    let profiles = OciProfiles::parse("[DEFAULT]\ntenancy=t\n[PART]\nuser=u\nkey_file=k\n");
    assert_eq!(
        profiles.problem("PART"),
        Some(OciProfileProblem::MissingKey("fingerprint"))
    );
    let err = check_profile(&profiles, "PART", "cfg").unwrap_err();
    assert_eq!(
        err.to_string(),
        ProviderError::Http("OCI config missing 'fingerprint' in [PART]".into()).to_string()
    );
}

#[test]
fn expand_home_resolves_a_leading_tilde() {
    let env = crate::runtime::env::Env::for_test("/home/tester");
    assert_eq!(
        expand_home("~/.oci/config", &env),
        "/home/tester/.oci/config"
    );
    assert_eq!(expand_home("/abs/config", &env), "/abs/config");
    assert_eq!(expand_home("rel/config", &env), "rel/config");
    let no_home = crate::runtime::env::Env::empty();
    assert_eq!(expand_home("~/.oci/config", &no_home), "~/.oci/config");
}

fn oracle_with_profile(profile: &str) -> Oracle {
    Oracle {
        regions: vec!["us-ashburn-1".to_string()],
        compartment: "ocid1.compartment.oc1..aaa".to_string(),
        profile: profile.to_string(),
    }
}

#[test]
fn fetch_reports_a_profile_the_config_file_lacks() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join(".oci")).unwrap();
    std::fs::write(home.path().join(".oci/config"), two_profile_config()).unwrap();
    let env = crate::runtime::env::Env::for_test(home.path());
    // The token carries a tilde, so this also proves the path is expanded.
    let err = oracle_with_profile("NOPE")
        .fetch_hosts_with_progress("~/.oci/config", &AtomicBool::new(false), &env, &|_| {})
        .unwrap_err();
    let text = err.to_string();
    assert!(text.contains("Profile 'NOPE' is not in"), "{text}");
    assert!(text.contains("Found: DEFAULT, ADMIN_USER"), "{text}");
}

#[test]
fn fetch_reads_the_key_file_of_the_named_profile() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join(".oci")).unwrap();
    std::fs::write(home.path().join(".oci/config"), two_profile_config()).unwrap();
    let env = crate::runtime::env::Env::for_test(home.path());
    // Neither key file exists, so the error names the one that was opened.
    let named = oracle_with_profile("ADMIN_USER")
        .fetch_hosts_with_progress("~/.oci/config", &AtomicBool::new(false), &env, &|_| {})
        .unwrap_err()
        .to_string();
    // The whole path, so the `~/` of key_file is known to be expanded.
    let admin_key = home.path().join(".oci/admin.pem");
    assert!(named.contains(admin_key.to_str().unwrap()), "{named}");
    let default = oracle_with_profile("")
        .fetch_hosts_with_progress("~/.oci/config", &AtomicBool::new(false), &env, &|_| {})
        .unwrap_err()
        .to_string();
    let default_key = home.path().join(".oci/default.pem");
    assert!(default.contains(default_key.to_str().unwrap()), "{default}");
}

#[test]
fn fetch_does_not_read_the_oci_cli_profile_variable() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join(".oci")).unwrap();
    std::fs::write(home.path().join(".oci/config"), two_profile_config()).unwrap();
    let env =
        crate::runtime::env::Env::for_test(home.path()).with_var("OCI_CLI_PROFILE", "ADMIN_USER");
    let err = oracle_with_profile("")
        .fetch_hosts_with_progress("~/.oci/config", &AtomicBool::new(false), &env, &|_| {})
        .unwrap_err()
        .to_string();
    assert!(err.contains("default.pem"), "{err}");
}

#[test]
fn fetch_reports_an_empty_key_file_as_missing() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("config");
    std::fs::write(
        &path,
        "[DEFAULT]\ntenancy=t\nuser=u\nfingerprint=f\nkey_file=/k.pem\n[P]\nkey_file=\n",
    )
    .unwrap();
    let err = oracle_with_profile("P")
        .fetch_hosts_with_progress(
            path.to_str().unwrap(),
            &AtomicBool::new(false),
            &crate::runtime::env::Env::for_test(home.path()),
            &|_| {},
        )
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        ProviderError::Http("OCI config missing 'key_file' in [P]".into()).to_string()
    );
}

#[test]
fn header_with_trailing_text_still_starts_a_profile() {
    let cfg =
        "[DEFAULT]\nuser=d\nkey_file=~/d.pem\n[PROD] # production\nuser=p\nkey_file=~/p.pem\n";
    let profiles = OciProfiles::parse(cfg);
    assert_eq!(profiles.names(), vec!["DEFAULT", "PROD"]);
    // The keys under the header stay out of [DEFAULT].
    assert_eq!(profiles.get("DEFAULT", "user"), Some("d"));
    assert_eq!(profiles.get("DEFAULT", "key_file"), Some("~/d.pem"));
    assert_eq!(profiles.get("PROD", "user"), Some("p"));
}

#[test]
fn header_name_is_kept_as_written() {
    // `[ A ]` and `[A]` are two profiles, so neither reads the other's keys.
    let profiles = OciProfiles::parse("[A]\nuser=exact\n[ A ]\nuser=spaced\n[B]x]\nuser=b\n");
    assert_eq!(profiles.names(), vec!["A", " A ", "B]x"]);
    assert_eq!(profiles.get("A", "user"), Some("exact"));
}

#[test]
fn padded_default_header_is_not_the_default_profile() {
    let cfg = "[ DEFAULT ]\ntenancy=t\nfingerprint=f\nkey_file=k\n[PROD]\nuser=p\n";
    let profiles = OciProfiles::parse(cfg);
    assert_eq!(profiles.get("PROD", "tenancy"), None);
    assert_eq!(
        profiles.problem("PROD"),
        Some(OciProfileProblem::MissingKey("tenancy"))
    );
}

#[test]
fn empty_brackets_are_not_a_header() {
    // `[]=x` is a key, so the lines after it stay in the profile above.
    let profiles = OciProfiles::parse("[DEFAULT]\nuser=d\n[PROD]\ntenancy=tp\n[]=x\nuser=after\n");
    assert_eq!(profiles.names(), vec!["DEFAULT", "PROD"]);
    assert_eq!(profiles.get("PROD", "user"), Some("after"));
    assert_eq!(profiles.get("PROD", "[]"), Some("x"));
}

#[test]
fn deeper_indented_line_continues_the_value_above() {
    let cfg = "[DEFAULT]\ntenancy=td\nuser=ud\nfingerprint=fd\nkey_file=kd\n\
               [PROD]\ntenancy=tp\n    user=up\n    key_file=kp\n";
    let profiles = OciProfiles::parse(cfg);
    // The indented lines are part of tenancy, so user is still inherited.
    assert_eq!(profiles.get("PROD", "user"), Some("ud"));
    assert_eq!(
        profiles.get("PROD", "tenancy"),
        Some("tp\nuser=up\nkey_file=kp")
    );
    assert_eq!(
        profiles.problem("PROD"),
        Some(OciProfileProblem::MultilineValue("tenancy"))
    );
    let err = check_profile(&profiles, "PROD", "cfg").unwrap_err();
    assert!(err.to_string().contains("same indentation"), "{err}");
    assert_eq!(profiles.problem("DEFAULT"), None);
}

#[test]
fn indented_header_below_a_key_is_not_a_profile() {
    let cfg = "[DEFAULT]\ntenancy=td\nuser=ud\nfingerprint=fd\nkey_file=kd\n\
               [PROD]\ntenancy=tp\n  [OTHER]\nuser=uo\n";
    let profiles = OciProfiles::parse(cfg);
    assert_eq!(profiles.names(), vec!["DEFAULT", "PROD"]);
    assert_eq!(profiles.get("PROD", "user"), Some("uo"));
    assert!(check_profile(&profiles, "OTHER", "cfg").is_err());
    assert_eq!(
        profiles.problem("PROD"),
        Some(OciProfileProblem::MultilineValue("tenancy"))
    );
}

#[test]
fn continuation_survives_blank_and_comment_lines_and_tabs() {
    let cfg = "[P]\ntenancy=t\n\n  # note\n\tuser=u\n";
    let profiles = OciProfiles::parse(cfg);
    assert_eq!(profiles.get("P", "user"), None);
    assert_eq!(profiles.get("P", "tenancy"), Some("t\nuser=u"));
}

#[test]
fn evenly_indented_profile_reads_as_plain_keys() {
    let cfg = "[P]\n  tenancy=t\n  user=u\n  fingerprint=f\n  key_file=k\n  region=r\n";
    let profiles = OciProfiles::parse(cfg);
    assert_eq!(profiles.get("P", "user"), Some("u"));
    assert_eq!(profiles.problem("P"), None);
}

#[test]
fn multiline_region_is_refused() {
    let cfg = "[P]\ntenancy=t\nuser=u\nfingerprint=f\nkey_file=k\nregion=r\n  extra\n";
    assert_eq!(
        OciProfiles::parse(cfg).problem("P"),
        Some(OciProfileProblem::MultilineValue("region"))
    );
}

#[test]
fn separator_control_characters_are_stripped_from_values() {
    let profiles = OciProfiles::parse("[P]\nuser=u\u{1f}\n");
    assert_eq!(profiles.get("P", "user"), Some("u"));
}

#[test]
fn keys_are_case_insensitive_and_take_either_delimiter() {
    let cfg = "[DEFAULT]\nuser=d\nkey_file=~/d.pem\n[P]\nUser=p\nKEY_FILE: ~/p.pem\nfingerprint=aa:bb\nregion = a = b\n";
    let profiles = OciProfiles::parse(cfg);
    assert_eq!(profiles.get("P", "user"), Some("p"));
    assert_eq!(profiles.get("P", "key_file"), Some("~/p.pem"));
    // The first delimiter ends the key, so a later one stays in the value.
    assert_eq!(profiles.get("P", "fingerprint"), Some("aa:bb"));
    assert_eq!(profiles.get("P", "region"), Some("a = b"));
}

#[test]
fn semicolon_lines_are_comments() {
    let profiles = OciProfiles::parse("[P]\n; user=hidden\n# user=hidden\nuser=shown\n");
    assert_eq!(profiles.get("P", "user"), Some("shown"));
    let only_comments = OciProfiles::parse("[P]\n; user=hidden\n");
    assert_eq!(only_comments.get("P", "user"), None);
}

#[test]
fn fetch_refuses_a_session_token_profile() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("config");
    std::fs::write(
        &path,
        "[DEFAULT]\ntenancy=t\nuser=u\nfingerprint=f\nkey_file=k\n[S]\nsecurity_token_file=/tmp/t\n",
    )
    .unwrap();
    let env = crate::runtime::env::Env::for_test(home.path());
    let err = oracle_with_profile("S")
        .fetch_hosts_with_progress(
            path.to_str().unwrap(),
            &AtomicBool::new(false),
            &env,
            &|_| {},
        )
        .unwrap_err();
    assert!(err.to_string().contains("security_token_file"), "{err}");
}

#[test]
fn factory_passes_the_stored_profile_to_the_provider() {
    let section = crate::providers::config::ProviderSection {
        id: crate::providers::config::ProviderConfigId::bare("oracle"),
        profile: "ADMIN_USER".to_string(),
        compartment: "ocid1.compartment.oc1..aaa".to_string(),
        ..Default::default()
    };
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("config");
    std::fs::write(&path, "[DEFAULT]\ntenancy=t\n").unwrap();
    let provider =
        crate::providers::get_provider_with_config(&section).expect("oracle is a known provider");
    let err = provider
        .fetch_hosts_cancellable(
            path.to_str().unwrap(),
            &AtomicBool::new(false),
            &crate::runtime::env::Env::for_test(home.path()),
        )
        .unwrap_err();
    assert!(err.to_string().contains("'ADMIN_USER'"), "{err}");
}

#[test]
fn named_profile_works_in_a_file_without_default() {
    let cfg = "[ONLY]\ntenancy=t\nuser=u\nfingerprint=f\nkey_file=/k.pem\nregion=uk-london-1\n";
    let profiles = OciProfiles::parse(cfg);
    assert!(check_profile(&profiles, "ONLY", "cfg").is_ok());
    let creds = profile_credentials(&profiles, "ONLY", "PEM").unwrap();
    assert_eq!(creds.tenancy, "t");
    assert_eq!(creds.region, "uk-london-1");
    // An empty profile setting still means [DEFAULT], which this file lacks.
    let err = check_profile(&profiles, effective_profile(""), "cfg").unwrap_err();
    assert!(err.to_string().contains("Found: ONLY"), "{err}");
}

#[test]
fn naming_default_reads_the_same_as_leaving_it_empty() {
    let profiles = OciProfiles::parse(two_profile_config());
    let typed = profile_credentials(&profiles, effective_profile("DEFAULT"), "PEM").unwrap();
    let empty = profile_credentials(&profiles, effective_profile(""), "PEM").unwrap();
    assert_eq!(typed.user, empty.user);
    assert_eq!(typed.fingerprint, empty.fingerprint);
}

#[test]
fn an_empty_required_value_counts_as_missing() {
    let cfg = "[DEFAULT]\ntenancy=t\nuser=u\nfingerprint=f\nkey_file=/k.pem\n[P]\nkey_file=\n";
    let profiles = OciProfiles::parse(cfg);
    assert_eq!(
        profiles.problem("P"),
        Some(OciProfileProblem::MissingKey("key_file"))
    );
}

#[test]
fn an_empty_security_token_file_is_not_a_session_profile() {
    let cfg =
        "[DEFAULT]\ntenancy=t\nuser=u\nfingerprint=f\nkey_file=/k.pem\n[P]\nsecurity_token_file=\n";
    assert_eq!(OciProfiles::parse(cfg).problem("P"), None);
}

#[test]
fn fetch_names_the_profile_when_no_region_is_known() {
    let home = tempfile::tempdir().unwrap();
    let key = home.path().join("key.pem");
    std::fs::write(&key, load_test_key()).unwrap();
    let path = home.path().join("config");
    std::fs::write(
        &path,
        format!(
            "[DEFAULT]\ntenancy=t\n[NOREGION]\nuser=u\nfingerprint=f\nkey_file={}\n",
            key.display()
        ),
    )
    .unwrap();
    let oracle = Oracle {
        regions: Vec::new(),
        compartment: "ocid1.compartment.oc1..aaa".to_string(),
        profile: "NOREGION".to_string(),
    };
    let err = oracle
        .fetch_hosts_with_progress(
            path.to_str().unwrap(),
            &AtomicBool::new(false),
            &crate::runtime::env::Env::for_test(home.path()),
            &|_| {},
        )
        .unwrap_err();
    assert!(
        err.to_string().contains("[NOREGION] has no region"),
        "{err}"
    );
}

#[test]
fn a_lone_carriage_return_ends_a_line() {
    let cfg =
        "[DEFAULT]\rtenancy=t\ruser=d\rfingerprint=f\rkey_file=k\r[PROD]\ruser=p\rfingerprint=cc\r";
    let profiles = OciProfiles::parse(cfg);
    assert_eq!(profiles.names(), vec!["DEFAULT", "PROD"]);
    assert_eq!(profiles.get("PROD", "user"), Some("p"));
    assert_eq!(profiles.get("PROD", "fingerprint"), Some("cc"));
    assert_eq!(profiles.problem("PROD"), None);
}

#[test]
fn a_carriage_return_inside_a_line_does_not_hide_the_next_key() {
    let cfg = "[DEFAULT]\nuser=d\n[PROD]\nnote=a\r[OTHER]\nuser=o\n";
    let profiles = OciProfiles::parse(cfg);
    assert_eq!(profiles.names(), vec!["DEFAULT", "PROD", "OTHER"]);
    assert_eq!(profiles.get("PROD", "user"), Some("d"));
    assert_eq!(profiles.get("OTHER", "user"), Some("o"));
}

#[test]
fn a_carriage_return_at_line_start_is_not_indentation() {
    let profiles = OciProfiles::parse("[P]\n  note=a\n \r  region=eu-x\n");
    assert_eq!(profiles.get("P", "region"), Some("eu-x"));
}

#[test]
fn indentation_counts_characters_not_bytes() {
    // Two no-break spaces are shallower than three spaces.
    let deeper = OciProfiles::parse("[P]\n\u{a0}\u{a0}note=a\n   user=hidden\n");
    assert_eq!(deeper.get("P", "user"), None);
    // One ideographic space is shallower than two spaces.
    let shallower = OciProfiles::parse("[P]\n  note=a\n\u{3000}region=eu-x\n");
    assert_eq!(shallower.get("P", "region"), Some("eu-x"));
}
