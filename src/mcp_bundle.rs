//! The bundle purple offers to the desktop app: a manifest plus an icon that
//! start the installed purple binary. Also reads back what the app installed.

use std::path::{Path, PathBuf};

use log::{debug, warn};
use serde_json::{Value, json};

use crate::fs_util;

/// The manifest the release bundles are built from too.
const MANIFEST_TEMPLATE: &str = include_str!("../mcpb/manifest.template.json");
const ICON: &[u8] = include_bytes!("../mcpb/icon.png");
const VERSION_PLACEHOLDER: &str = "__VERSION__";
/// Only true for a bundle that carries its own binary.
const OWN_BINARY_SENTENCE: &str =
    " That needs purple installed next to this bundle (Homebrew, cargo or getpurple.sh).";

const MANIFEST_NAME: &str = "manifest.json";
const ICON_NAME: &str = "icon.png";
/// Where the app unpacks each bundle, one directory per id.
const EXTENSIONS_DIR: &str = concat!("Cl", "aude Extensions");
/// Where the app keeps `<id>.json` with the on or off state.
const SETTINGS_DIR: &str = concat!("Cl", "aude Extensions Settings");

/// The manifest of a bundle that starts `server` with `args`.
fn manifest(server: &str, args: &[&str]) -> Value {
    let text = MANIFEST_TEMPLATE.replace(VERSION_PLACEHOLDER, env!("CARGO_PKG_VERSION"));
    let mut manifest: Value = serde_json::from_str(&text).unwrap_or_default();
    if let Some(long) = manifest["long_description"].as_str() {
        manifest["long_description"] = json!(long.replace(OWN_BINARY_SENTENCE, ""));
    }
    manifest["server"] = json!({
        "type": "binary",
        "entry_point": server,
        "mcp_config": { "command": server, "args": args }
    });
    if let Some(fields) = manifest.as_object_mut() {
        // The installed purple has its own settings for these.
        fields.shift_remove("user_config");
    }
    manifest
}

/// Writes the bundle to `file`.
pub(crate) fn write(file: &Path, server: &str, args: &[&str]) -> std::io::Result<()> {
    let body = serde_json::to_vec_pretty(&manifest(server, args))?;
    let bytes = zip(&[(MANIFEST_NAME, body.as_slice()), (ICON_NAME, ICON)]);
    match fs_util::atomic_write(file, &bytes) {
        Ok(()) => {
            debug!(
                "[purple] MCP bundle written: {} path={server}",
                file.display()
            );
            Ok(())
        }
        Err(e) => {
            warn!("[config] MCP bundle not written: {}: {e}", file.display());
            Err(e)
        }
    }
}

/// A purple bundle the app has installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Installed {
    pub(crate) command: String,
    pub(crate) args: Vec<String>,
    pub(crate) version: String,
    pub(crate) enabled: bool,
}

impl Installed {
    /// Whether the bundle starts `server` with `args`.
    pub(crate) fn starts(&self, server: &str, args: &[&str]) -> bool {
        self.command == server && self.args == args
    }

    /// Whether the bundle starts a purple installed on this machine with
    /// `args`. A release bundle starts the binary it carries.
    pub(crate) fn starts_installed(&self, args: &[&str]) -> bool {
        Path::new(&self.command).is_absolute() && self.args == args
    }

    /// Whether the bundle is on and matches what purple would offer now.
    pub(crate) fn is_current(&self, server: &str, args: &[&str]) -> bool {
        self.enabled && self.version == env!("CARGO_PKG_VERSION") && self.starts(server, args)
    }
}

fn read_json(file: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// The purple bundles under the app's directory.
pub(crate) fn installed(app_dir: &Path) -> Vec<Installed> {
    let own: Value = serde_json::from_str(MANIFEST_TEMPLATE).unwrap_or_default();
    let Ok(entries) = std::fs::read_dir(app_dir.join(EXTENSIONS_DIR)) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .collect();
    dirs.sort();
    let read = |dir: &PathBuf| {
        let manifest = read_json(&dir.join(MANIFEST_NAME))?;
        // The app picks the id, so the manifest itself is compared.
        if manifest["name"] != own["name"] || manifest["homepage"] != own["homepage"] {
            return None;
        }
        let mut settings = dir.file_name()?.to_os_string();
        settings.push(".json");
        let enabled = read_json(&app_dir.join(SETTINGS_DIR).join(settings))
            .and_then(|settings| settings["isEnabled"].as_bool())
            .unwrap_or(false);
        let start = &manifest["server"]["mcp_config"];
        Some(Installed {
            command: start["command"].as_str().unwrap_or_default().to_string(),
            args: start["args"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|arg| Some(arg.as_str()?.to_string()))
                .collect(),
            version: manifest["version"].as_str().unwrap_or_default().to_string(),
            enabled,
        })
    };
    dirs.iter().filter_map(read).collect()
}

// ── The archive ─────────────────────────────────────────────────

const LOCAL_HEADER: u32 = 0x0403_4b50;
const CENTRAL_HEADER: u32 = 0x0201_4b50;
const END_RECORD: u32 = 0x0605_4b50;
/// Version 2.0 of the format, the lowest one readers expect.
const ZIP_VERSION: u16 = 20;
/// 1 January 1980, the first date the format knows.
const ZIP_DATE: u16 = 0x0021;
/// The reversed CRC-32 polynomial.
const CRC_POLYNOMIAL: u32 = 0xedb8_8320;

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, byte| {
        (0..u8::BITS).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ (CRC_POLYNOMIAL & (crc & 1).wrapping_neg())
        })
    })
}

/// The fields a local and a central header share, from the version on.
fn entry_fields(name: &str, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    // Version, no flags, stored without compression, midnight, date.
    for field in [ZIP_VERSION, 0, 0, 0, ZIP_DATE] {
        out.extend(field.to_le_bytes());
    }
    let size = body.len() as u32;
    for field in [crc32(body), size, size] {
        out.extend(field.to_le_bytes());
    }
    // Name length, no extra field.
    for field in [name.len() as u16, 0] {
        out.extend(field.to_le_bytes());
    }
    out
}

/// A zip archive of small files, stored without compression.
fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, body) in files {
        let offset = out.len() as u32;
        let fields = entry_fields(name, body);
        out.extend(LOCAL_HEADER.to_le_bytes());
        out.extend(&fields);
        out.extend(name.as_bytes());
        out.extend(*body);

        central.extend(CENTRAL_HEADER.to_le_bytes());
        central.extend(ZIP_VERSION.to_le_bytes());
        central.extend(&fields);
        // No comment, first disk, no attributes.
        central.extend([0u8; 10]);
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    let count = files.len() as u16;
    out.extend(&central);
    out.extend(END_RECORD.to_le_bytes());
    for field in [0, 0, count, count] {
        out.extend(field.to_le_bytes());
    }
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    // No comment.
    out.extend(0u16.to_le_bytes());
    out
}

/// Puts a bundle in place the way the app does. For tests.
#[cfg(test)]
pub(crate) fn place(app_dir: &Path, id: &str, manifest: &Value, enabled: bool) {
    let file = app_dir.join(EXTENSIONS_DIR).join(id).join(MANIFEST_NAME);
    fs_util::atomic_write(&file, manifest.to_string().as_bytes()).unwrap();
    let state = json!({ "isEnabled": enabled }).to_string();
    let settings = app_dir.join(SETTINGS_DIR).join(format!("{id}.json"));
    fs_util::atomic_write(&settings, state.as_bytes()).unwrap();
}

/// The manifest purple offers. For tests.
#[cfg(test)]
pub(crate) fn offered_manifest(server: &str) -> Value {
    manifest(server, &["mcp"])
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVER: &str = "/opt/my bin/purple";

    #[test]
    fn the_manifest_starts_the_installed_binary() {
        let made = manifest(SERVER, &["mcp"]);
        assert_eq!(made["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(made["server"]["entry_point"], SERVER);
        assert_eq!(
            made["server"]["mcp_config"],
            json!({"command": SERVER, "args": ["mcp"]})
        );
        assert!(made.get("user_config").is_none());
        for field in ["author", "description", "icon", "homepage", "license"] {
            assert!(!made[field].is_null(), "{field}");
        }
        assert!(MANIFEST_TEMPLATE.contains(OWN_BINARY_SENTENCE));
        let text = made.to_string();
        assert!(!text.contains("next to this bundle"));
        assert!(!text.contains(VERSION_PLACEHOLDER));
        assert!(!text.contains("${"), "no variable is left: {text}");
    }

    #[test]
    fn crc32_of_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[cfg(unix)]
    #[test]
    fn the_archive_unpacks_with_another_reader() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("purple.mcpb");
        write(&file, SERVER, &["mcp"]).unwrap();
        let out = dir.path().join("out");
        let script = "import sys,zipfile\n\
            z=zipfile.ZipFile(sys.argv[1])\n\
            assert z.testzip() is None\n\
            z.extractall(sys.argv[2])\n";
        let Ok(ran) = std::process::Command::new("python3")
            .args(["-I", "-c", script])
            .args([&file, &out])
            .output()
        else {
            eprintln!("python3 is not here, archive not read back");
            return;
        };
        assert!(ran.status.success(), "{ran:?}");
        assert_eq!(std::fs::read(out.join(ICON_NAME)).unwrap(), ICON);
        assert_eq!(
            read_json(&out.join(MANIFEST_NAME)).unwrap(),
            manifest(SERVER, &["mcp"])
        );
    }

    #[test]
    fn an_installed_bundle_is_read_back() {
        let dir = tempfile::tempdir().unwrap();
        assert!(installed(dir.path()).is_empty());
        place(dir.path(), "a.other", &json!({"name": "purple"}), true);
        assert!(installed(dir.path()).is_empty(), "a namesake is not purple");

        let ours = offered_manifest(SERVER);
        place(dir.path(), "b.purple", &ours, true);
        let found = installed(dir.path()).remove(0);
        assert!(found.is_current(SERVER, &["mcp"]));
        assert!(!found.is_current("/other/purple", &["mcp"]));
        assert!(!found.is_current(SERVER, &["mcp", "--read-only"]));

        place(dir.path(), "b.purple", &ours, false);
        let off = installed(dir.path()).remove(0);
        assert!(off.starts(SERVER, &["mcp"]));
        assert!(!off.is_current(SERVER, &["mcp"]));

        let mut old = ours.clone();
        old["version"] = json!("0.0.1");
        place(dir.path(), "b.purple", &old, true);
        assert!(!installed(dir.path())[0].is_current(SERVER, &["mcp"]));
    }
}
