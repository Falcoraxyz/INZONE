//! Checking for and installing a newer INZONE.
//!
//! A release is described by a small JSON manifest:
//!
//! ```json
//! { "version": "0.2.0", "url": "https://host/INZONE-Setup-0.2.0.exe",
//!   "sha256": "…", "notes": "what changed" }
//! ```
//!
//! Where the manifest lives is up to whoever ships the build: INZONE reads
//! `INZONE_UPDATE_URL` from the environment and checks nothing when it is
//! unset (there is no update service of ours to phone home to).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Where this build checks for a newer one when nothing else is set:
/// the manifest published with the project's GitHub Pages.
pub const DEFAULT_UPDATE_URL: &str = "https://falcoraxyz.github.io/INZONE/update.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ReleaseInfo {
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub notes: String,
}

/// Parse a release manifest; a version and a url are the minimum.
pub fn parse_manifest(json: &str) -> Option<ReleaseInfo> {
    let info: ReleaseInfo = serde_json::from_str(json).ok()?;
    if info.version.trim().is_empty() || info.url.trim().is_empty() {
        return None;
    }
    Some(info)
}

/// The manifest to read: the environment wins when set, else the pref.
pub fn manifest_url(from_env: Option<&str>, from_prefs: &str) -> String {
    match from_env.map(str::trim).filter(|u| !u.is_empty()) {
        Some(url) => url.to_string(),
        None => from_prefs.trim().to_string(),
    }
}

fn core_parts(v: &str) -> Vec<u64> {
    let base = v.trim().trim_start_matches('v');
    let base = base.split(['-', '+']).next().unwrap_or(base);
    base.split('.')
        .map(|p| p.trim().parse::<u64>().unwrap_or(0))
        .collect()
}

fn suffix(v: &str) -> Option<&str> {
    let v = v.trim().trim_start_matches('v');
    v.split_once('-').map(|(_, s)| s.split('+').next().unwrap_or(s))
}

/// Compare dotted versions: "0.10" is above "0.9", "1.0" equals "1.0.0", and
/// a pre-release ("0.2.0-beta") sorts below its release ("0.2.0").
pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut x, mut y) = (core_parts(a), core_parts(b));
    let n = x.len().max(y.len());
    x.resize(n, 0);
    y.resize(n, 0);
    match x.cmp(&y) {
        std::cmp::Ordering::Equal => match (suffix(a), suffix(b)) {
            (None, None) => std::cmp::Ordering::Equal,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            (Some(sa), Some(sb)) => sa.cmp(sb),
        },
        other => other,
    }
}

pub fn is_newer(current: &str, candidate: &str) -> bool {
    compare_versions(current, candidate) == std::cmp::Ordering::Less
}

fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 0xf) as usize] as char);
    }
    out
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    to_hex(&h.finalize())
}

/// Whether downloaded bytes are the release we asked for. An empty expected
/// hash can't be checked and is refused rather than trusted.
pub fn hash_matches(bytes: &[u8], expected: &str) -> bool {
    let expected = expected.trim().to_ascii_lowercase();
    !expected.is_empty() && sha256_bytes(bytes) == expected
}

fn agent() -> ureq::Agent {
    crate::net::agent(Duration::from_secs(8))
}

/// Fetch and parse the manifest. Any failure is "no update": a browser must
/// never be noisy because a server is down.
pub fn check(url: &str) -> Option<ReleaseInfo> {
    let mut response = agent().get(url).call().ok()?;
    let body = response.body_mut().read_to_string().ok()?;
    parse_manifest(&body)
}

/// Download a release to `dest`, accepting it only when its SHA-256 matches.
pub fn download_verified(
    url: &str,
    dest: &std::path::Path,
    expected_sha256: &str,
) -> Result<(), String> {
    // A 20 MB installer can take longer than a quick check on a slow line.
    let mut response = crate::net::download_agent(Duration::from_secs(900))
        .get(url)
        .call()
        .map_err(|e| format!("download failed: {e}"))?;
    let bytes = response
        .body_mut()
        .with_config()
        // An installer is tens of megabytes; ureq's default cap is 10 MB.
        .limit(256 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("download failed: {e}"))?;
    if !hash_matches(&bytes, expected_sha256) {
        return Err("the download didn't match its checksum".into());
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("couldn't save: {e}"))?;
    }
    std::fs::write(dest, bytes).map_err(|e| format!("couldn't save: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_address_prefers_the_environment_then_the_pref() {
        assert_eq!(
            manifest_url(Some("https://a.test/u.json"), "https://b.test/u.json"),
            "https://a.test/u.json"
        );
        assert_eq!(
            manifest_url(Some("  "), "https://b.test/u.json"),
            "https://b.test/u.json",
            "an empty environment value falls back to the pref"
        );
        assert_eq!(manifest_url(None, " https://b.test/u.json "), "https://b.test/u.json");
        assert_eq!(manifest_url(None, "  "), "", "empty turns checks off");
    }

    #[test]
    fn versions_compare_the_way_people_expect() {
        assert!(is_newer("0.1.0", "0.2.0"));
        assert!(is_newer("0.9.9", "0.10.0"), "numbers, not text");
        assert!(is_newer("1.0", "1.0.1"));
        assert!(!is_newer("1.0.0", "1.0"), "1.0 equals 1.0.0");
        assert!(!is_newer("2.0.0", "1.9.9"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(is_newer("0.2.0-beta", "0.2.0"), "a pre-release is below its release");
        assert!(is_newer("0.2.0", "0.2.1-beta"));
        // From a beta, the plain release is an update, not the other way round.
        assert!(is_newer("0.2.1-beta", "0.2.1"));
        assert!(!is_newer("0.2.1", "0.2.1-beta"));
        assert!(is_newer("v1.2.3", "1.2.4"), "a leading v is ignored");
    }

    #[test]
    fn manifests_need_a_version_and_a_url() {
        let ok = parse_manifest(
            r#"{"version":"0.2.0","url":"https://x.test/INZONE-Setup-0.2.0.exe","sha256":"ab","notes":"nicer"}"#,
        )
        .unwrap();
        assert_eq!(ok.version, "0.2.0");
        assert_eq!(ok.notes, "nicer");
        let minimal = parse_manifest(r#"{"version":"0.2.0","url":"https://x.test/a.exe"}"#).unwrap();
        assert_eq!(minimal.sha256, "", "fields can be left out");
        assert!(parse_manifest(r#"{"version":"","url":"https://x.test/a.exe"}"#).is_none());
        assert!(parse_manifest(r#"{"version":"1.0"}"#).is_none());
        assert!(parse_manifest("not json").is_none());
    }

    #[test]
    #[ignore = "needs the network"]
    fn a_release_downloads_and_verifies() {
        let info = check(DEFAULT_UPDATE_URL).expect("the manifest answers");
        let dir = std::env::temp_dir().join("inzone-update-test");
        let dest = dir.join("setup.exe");
        let started = std::time::Instant::now();
        let result = download_verified(&info.url, &dest, &info.sha256);
        eprintln!(
            "download of {} took {:.1}s: {result:?}",
            info.version,
            started.elapsed().as_secs_f32()
        );
        assert!(result.is_ok());
        let _ = std::fs::remove_file(&dest);
    }

    #[test]
    fn checksums_are_checked_not_trusted() {
        // Known SHA-256 values.
        assert_eq!(
            sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(hash_matches(b"abc", "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"));
        assert!(!hash_matches(b"abc", ""));
        assert!(!hash_matches(b"abd", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
        assert!(!hash_matches(b"abc", "not-a-hash"));
    }
}
