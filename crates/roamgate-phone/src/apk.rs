//! An APK as the home stores it: its sha256 and size, and what its
//! manifest says (package, versionCode, versionName, the launcher
//! activity).

use std::io::{Cursor, Read};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::axml::{self, Node, Value};

/// The largest APK the home takes.
pub const MAX_APK_BYTES: u64 = 512 * 1024 * 1024;
/// The largest manifest read out of one.
const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;

const ATTR_NAME: u32 = 0x0101_0003;
const ATTR_VERSION_CODE: u32 = 0x0101_021b;
const ATTR_VERSION_NAME: u32 = 0x0101_021c;
const ATTR_MIN_SDK: u32 = 0x0101_020c;

/// An APK's identity and manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Apk {
    pub sha256: String,
    pub size: u64,
    pub package: String,
    pub version_code: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_sdk: Option<i64>,
    /// The activity the launcher starts, fully named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launcher: Option<String>,
    /// The file's name where the agent had it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
}

/// The manifest's fields.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Manifest {
    pub package: String,
    pub version_code: i64,
    pub version_name: Option<String>,
    pub min_sdk: Option<i64>,
    pub launcher: Option<String>,
}

fn attribute<'a>(attributes: &'a [axml::Attribute], id: u32, name: &str) -> Option<&'a Value> {
    attributes
        .iter()
        .find(|a| (id != 0 && a.id == id) || (a.id == 0 && a.name == name))
        .map(|a| &a.value)
}

fn text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Text(text) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

fn int(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Int(number) => Some(*number),
        Value::Text(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// `.Main` and `Main` of `net.x` are `net.x.Main`.
fn full_class(package: &str, name: &str) -> String {
    if let Some(rest) = name.strip_prefix('.') {
        format!("{package}.{rest}")
    } else if !name.contains('.') {
        format!("{package}.{name}")
    } else {
        name.to_owned()
    }
}

/// A valid Java package name: dot-separated identifiers, two at least.
pub fn valid_package(package: &str) -> bool {
    let parts: Vec<&str> = package.split('.').collect();
    package.len() <= 255
        && parts.len() >= 2
        && parts.iter().all(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

/// What a compiled manifest says.
pub fn read_manifest(bytes: &[u8]) -> Result<Manifest, String> {
    let nodes = axml::parse(bytes)?;
    let mut manifest = Manifest::default();
    // The activity being read, and whether its current filter is MAIN /
    // LAUNCHER.
    let mut activity: Option<String> = None;
    let (mut main, mut launcher) = (false, false);
    for node in &nodes {
        match node {
            Node::Start { name, attributes } => match name.as_str() {
                "manifest" => {
                    manifest.package =
                        text(attribute(attributes, 0, "package")).unwrap_or_default();
                    manifest.version_code =
                        int(attribute(attributes, ATTR_VERSION_CODE, "versionCode")).unwrap_or(0);
                    manifest.version_name =
                        text(attribute(attributes, ATTR_VERSION_NAME, "versionName"));
                }
                "uses-sdk" => {
                    manifest.min_sdk = int(attribute(attributes, ATTR_MIN_SDK, "minSdkVersion"));
                }
                "activity" | "activity-alias" => {
                    activity = text(attribute(attributes, ATTR_NAME, "name"));
                }
                "intent-filter" => (main, launcher) = (false, false),
                "action" => {
                    main |= text(attribute(attributes, ATTR_NAME, "name")).as_deref()
                        == Some("android.intent.action.MAIN");
                }
                "category" => {
                    launcher |= text(attribute(attributes, ATTR_NAME, "name")).as_deref()
                        == Some("android.intent.category.LAUNCHER");
                }
                _ => {}
            },
            Node::End { name } => match name.as_str() {
                "intent-filter" if main && launcher && manifest.launcher.is_none() => {
                    if let Some(activity) = &activity {
                        manifest.launcher = Some(activity.clone());
                    }
                }
                "activity" | "activity-alias" => activity = None,
                _ => {}
            },
        }
    }
    if !valid_package(&manifest.package) {
        return Err("the APK's manifest names no valid package".into());
    }
    if manifest.version_code <= 0 {
        return Err("the APK's manifest has no versionCode".into());
    }
    if let Some(launcher) = &manifest.launcher {
        manifest.launcher = Some(full_class(&manifest.package, launcher));
    }
    Ok(manifest)
}

/// The sha256 of `bytes`, in lower-case hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Reads an APK: a zip with a compiled `AndroidManifest.xml`.
pub fn read_apk(bytes: &[u8], file_name: Option<&str>) -> Result<Apk, String> {
    if bytes.len() as u64 > MAX_APK_BYTES {
        return Err(format!(
            "the APK is larger than {} MiB",
            MAX_APK_BYTES / 1024 / 1024
        ));
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| "this is not an APK (not a zip archive)".to_owned())?;
    let mut entry = archive
        .by_name("AndroidManifest.xml")
        .map_err(|_| "this is not an APK (no AndroidManifest.xml)".to_owned())?;
    if entry.size() > MAX_MANIFEST_BYTES {
        return Err("the APK's manifest is too large".into());
    }
    let mut manifest = Vec::new();
    entry
        .by_ref()
        .take(MAX_MANIFEST_BYTES)
        .read_to_end(&mut manifest)
        .map_err(|error| format!("the APK's manifest cannot be read: {error}"))?;
    let manifest = read_manifest(&manifest)?;
    Ok(Apk {
        sha256: sha256_hex(bytes),
        size: bytes.len() as u64,
        package: manifest.package,
        version_code: manifest.version_code,
        version_name: manifest.version_name,
        min_sdk: manifest.min_sdk,
        launcher: manifest.launcher,
        file_name: file_name
            .map(|name| name.rsplit(['/', '\\']).next().unwrap_or(name).to_owned())
            .filter(|name| !name.is_empty()),
    })
}

/// An APK of `package` at `version_code` with a launcher activity
/// `.MainActivity`: the tests' and the parity fixtures'.
pub fn fixture_apk(package: &str, version_code: i64, version_name: &str) -> Vec<u8> {
    use crate::axml::encode::{Attr, Item, document};
    use std::io::Write;
    let manifest = document(&[
        Item::Start(
            "manifest",
            vec![
                Attr::Int("versionCode", ATTR_VERSION_CODE, version_code),
                Attr::Text("versionName", ATTR_VERSION_NAME, version_name),
                Attr::Text("package", 0, package),
            ],
        ),
        Item::Start(
            "uses-sdk",
            vec![Attr::Int("minSdkVersion", ATTR_MIN_SDK, 26)],
        ),
        Item::End("uses-sdk"),
        Item::Start("application", vec![]),
        Item::Start("activity", vec![Attr::Text("name", ATTR_NAME, ".Settings")]),
        Item::End("activity"),
        Item::Start(
            "activity",
            vec![Attr::Text("name", ATTR_NAME, ".MainActivity")],
        ),
        Item::Start("intent-filter", vec![]),
        Item::Start(
            "action",
            vec![Attr::Text("name", ATTR_NAME, "android.intent.action.MAIN")],
        ),
        Item::End("action"),
        Item::Start(
            "category",
            vec![Attr::Text(
                "name",
                ATTR_NAME,
                "android.intent.category.LAUNCHER",
            )],
        ),
        Item::End("category"),
        Item::End("intent-filter"),
        Item::End("activity"),
        Item::End("application"),
        Item::End("manifest"),
    ]);
    let mut out = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut out);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .last_modified_time(zip::DateTime::default());
        writer
            .start_file("AndroidManifest.xml", options)
            .expect("a zip entry");
        writer.write_all(&manifest).expect("written");
        writer.finish().expect("a zip");
    }
    out.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_manifest_of_an_apk() {
        let bytes = fixture_apk("net.example.app", 12, "1.2");
        let apk = read_apk(&bytes, Some("/tmp/out/app-debug.apk")).unwrap();
        assert_eq!(apk.package, "net.example.app");
        assert_eq!(apk.version_code, 12);
        assert_eq!(apk.version_name.as_deref(), Some("1.2"));
        assert_eq!(apk.min_sdk, Some(26));
        assert_eq!(
            apk.launcher.as_deref(),
            Some("net.example.app.MainActivity")
        );
        assert_eq!(apk.file_name.as_deref(), Some("app-debug.apk"));
        assert_eq!(apk.size, bytes.len() as u64);
        assert_eq!(apk.sha256, sha256_hex(&bytes));
        assert_eq!(apk.sha256.len(), 64);
    }

    #[test]
    fn refuses_what_is_not_an_apk() {
        assert_eq!(
            read_apk(b"hello", None).unwrap_err(),
            "this is not an APK (not a zip archive)"
        );
        let mut zip = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut zip);
            writer
                .start_file("x.txt", zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.finish().unwrap();
        }
        assert_eq!(
            read_apk(&zip.into_inner(), None).unwrap_err(),
            "this is not an APK (no AndroidManifest.xml)"
        );
        assert!(read_apk(&fixture_apk("app", 1, "1"), None).is_err());
        assert!(read_apk(&fixture_apk("net.x.y", 0, "1"), None).is_err());
    }

    #[test]
    fn names_classes_in_full() {
        assert_eq!(full_class("net.x", ".Main"), "net.x.Main");
        assert_eq!(full_class("net.x", "Main"), "net.x.Main");
        assert_eq!(full_class("net.x", "org.y.Main"), "org.y.Main");
        assert!(valid_package("net.ts.roamgate"));
        assert!(!valid_package("net..x"));
        assert!(!valid_package("1net.x"));
        assert!(!valid_package("net.x; rm"));
    }

    /// Prints the parity fixture's base64 (run with --ignored --nocapture).
    #[test]
    #[ignore]
    fn print_fixture() {
        use base64::Engine;
        println!(
            "net.example.app 12: {}",
            base64::engine::general_purpose::STANDARD.encode(fixture_apk(
                "net.example.app",
                12,
                "1.2"
            ))
        );
    }
}
