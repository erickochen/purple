//! purple does TLS with rustls only. A crate that links OpenSSL ties the
//! binary to the OpenSSL version of the machine that built it.

use std::path::Path;

/// Crates that link OpenSSL or pull it in.
const OPENSSL_CRATES: [&str; 4] = ["native-tls", "openssl", "openssl-sys", "openssl-src"];

fn locked_packages(lockfile: &str) -> Vec<&str> {
    lockfile
        .lines()
        .filter_map(|line| line.strip_prefix("name = \""))
        .filter_map(|rest| rest.strip_suffix('"'))
        .collect()
}

/// Lockfiles that pin what a purple build links, relative to the crate root.
const LOCKFILES: [&str; 2] = ["Cargo.lock", "fuzz/Cargo.lock"];
/// The fuzz crate is in the repository and not in the published package.
const FUZZ_DIR: &str = "fuzz";

#[test]
fn lockfiles_hold_no_openssl_crate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for lockfile in LOCKFILES {
        if lockfile.starts_with(FUZZ_DIR) && !root.join(FUZZ_DIR).is_dir() {
            continue;
        }
        let path = root.join(lockfile);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let packages = locked_packages(&text);
        assert!(
            packages.contains(&"rustls"),
            "expected rustls in {}",
            path.display()
        );
        for name in OPENSSL_CRATES {
            assert!(
                !packages.contains(&name),
                "{name} is in {}. Use rustls for TLS.",
                path.display()
            );
        }
    }
}

#[test]
fn locked_packages_reads_package_names() {
    let lockfile = "[[package]]\nname = \"openssl-sys\"\nversion = \"0.9.0\"\n";
    assert_eq!(locked_packages(lockfile), vec!["openssl-sys"]);
}
