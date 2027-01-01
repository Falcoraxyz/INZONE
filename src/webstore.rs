//! Installing extensions from the Chrome Web Store: read the link, download
//! the CRX, check its signature, unpack it.
//!
//! A CRX3 file is `Cr24`, a version (3), a header length, a protobuf header
//! (RSA proofs plus signed data) and a zip archive. The signature covers
//! `"CRX3 SignedData\0"`, the signed data's length (little-endian), the signed
//! data and the zip. Nothing is unpacked unless that checks out against a key
//! whose id matches the signed id.

use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

static STAGING_NEXT: AtomicU64 = AtomicU64::new(1);

/// A staging folder of its own per unpack, so two installs can run at once.
fn staging_dir(prefix: &str) -> std::path::PathBuf {
    let n = STAGING_NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("{prefix}-{}-{n}", std::process::id()))
}

pub const SIGNATURE_CONTEXT: &[u8] = b"CRX3 SignedData\x00";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrxProof {
    pub public_key: Vec<u8>,
    pub signature: Vec<u8>,
}

/// A Chrome extension id: 32 letters from a to p.
pub fn is_extension_id(id: &str) -> bool {
    id.len() == 32 && id.chars().all(|c| ('a'..='p').contains(&c))
}

fn nibble(n: u8) -> char {
    (b'a' + n) as char
}

fn id_from_digest(digest: &[u8]) -> String {
    let mut out = String::with_capacity(32);
    for b in digest.iter().take(16) {
        out.push(nibble(b >> 4));
        out.push(nibble(b & 0xf));
    }
    out
}

/// The id a public key gives an extension: the first 16 bytes of its SHA-256,
/// each nibble written as a letter a-p.
pub fn extension_id_from_public_key(public_key: &[u8]) -> String {
    id_from_digest(&Sha256::digest(public_key))
}

/// The id from a Chrome Web Store address
/// (`https://chromewebstore.google.com/detail/<name>/<id>` or `?id=<id>`).
pub fn extension_id_from_url(text: &str) -> Option<String> {
    let url = url::Url::parse(text.trim()).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    if !(host.ends_with("chromewebstore.google.com") || host.ends_with("chrome.google.com")) {
        return None;
    }
    if let Some((_, value)) = url.query_pairs().find(|(k, _)| k == "id") {
        if is_extension_id(&value) {
            return Some(value.to_string());
        }
    }
    let last = url
        .path_segments()?
        .filter(|s| !s.is_empty())
        .next_back()?
        .to_string();
    if is_extension_id(&last) { Some(last) } else { None }
}

/// The extension id inside a Web Store CRX download address. Clicking "Add to
/// Chrome" in the store starts one of these in the page; the app takes it over
/// and installs the extension itself.
pub fn extension_id_from_download_url(text: &str) -> Option<String> {
    let url = url::Url::parse(text.trim()).ok()?;
    // clients2.google.com/service/update2/crx?...&x=id%3D<id>%26uc
    // Google answers browsers it doesn't know (and old versions) through
    // permanently-removed.invalid, with the same query.
    if let Some((_, x)) = url.query_pairs().find(|(k, _)| k == "x") {
        if let Some(rest) = x.strip_prefix("id=") {
            let id = rest.split('&').next().unwrap_or("");
            if is_extension_id(id) {
                return Some(id.to_string());
            }
        }
    }
    // The direct blob address .../<ID>_<version>.crx, in upper case.
    let host = url.host_str()?.to_ascii_lowercase();
    if host.ends_with(".googleusercontent.com") {
        let name = url.path_segments()?.next_back()?.to_ascii_lowercase();
        if let Some((candidate, _)) = name.split_once('_') {
            if is_extension_id(candidate) {
                return Some(candidate.to_string());
            }
        }
    }
    None
}

/// Where the Web Store serves an extension's CRX to a browser like this one.
/// The version is the browser it claims to be: the service answers 204 to
/// versions it thinks are too old for some extensions.
pub fn download_url(id: &str) -> String {
    format!(
        "https://clients2.google.com/service/update2/crx?response=redirect\
         &prodversion=131.0.6778.86&acceptformat=crx2,crx3&x=id%3D{id}%26uc"
    )
}

/// The CRX header and the zip archive inside it.
pub fn split_crx3(bytes: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    if bytes.len() < 12 || &bytes[0..4] != b"Cr24" {
        return Err("not a CRX file".into());
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    if version != 3 {
        return Err(format!("CRX version {version} isn't supported (only 3)"));
    }
    let header_len = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let header_end = 12usize
        .checked_add(header_len)
        .ok_or("the CRX header length is nonsense")?;
    if header_end > bytes.len() {
        return Err("the CRX file is truncated".into());
    }
    Ok((bytes[12..header_end].to_vec(), bytes[header_end..].to_vec()))
}

fn read_varint(data: &[u8], at: &mut usize) -> Option<u64> {
    let mut result = 0u64;
    let mut shift = 0;
    loop {
        let b = *data.get(*at)?;
        *at += 1;
        result |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            return Some(result);
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

/// Walk the protobuf fields of a message, handing over each length-delimited
/// payload. Anything that isn't well-formed ends the walk with None.
fn for_each_field(data: &[u8], mut f: impl FnMut(u64, &[u8])) -> Option<()> {
    let mut at = 0;
    while at < data.len() {
        let key = read_varint(data, &mut at)?;
        let field = key >> 3;
        let wire = key & 7;
        match wire {
            0 => {
                read_varint(data, &mut at)?;
            }
            1 => at = at.checked_add(8)?,
            5 => at = at.checked_add(4)?,
            2 => {
                let len = read_varint(data, &mut at)? as usize;
                let end = at.checked_add(len)?;
                let payload = data.get(at..end)?;
                at = end;
                f(field, payload);
            }
            _ => return None,
        }
        if at > data.len() {
            return None;
        }
    }
    Some(())
}

/// The RSA proofs and the signed header data of a CRX header.
pub fn parse_crx_header(header: &[u8]) -> Result<(Vec<CrxProof>, Vec<u8>), String> {
    let mut proofs: Vec<CrxProof> = Vec::new();
    let mut signed: Vec<u8> = Vec::new();
    let parsed = for_each_field(header, |field, payload| match field {
        // AsymmetricKeyProof sha256_with_rsa = 2
        2 => {
            let mut public_key = Vec::new();
            let mut signature = Vec::new();
            let _ = for_each_field(payload, |f, b| match f {
                1 => public_key = b.to_vec(),
                2 => signature = b.to_vec(),
                _ => {}
            });
            proofs.push(CrxProof { public_key, signature });
        }
        // bytes signed_header_data = 10000
        10000 => signed = payload.to_vec(),
        _ => {}
    });
    if parsed.is_none() {
        return Err("the CRX header is malformed".into());
    }
    if proofs.is_empty() {
        return Err("the CRX file carries no RSA proof".into());
    }
    if signed.is_empty() {
        return Err("the CRX header has no signed data".into());
    }
    Ok((proofs, signed))
}

/// What the signature covers: the context, the signed data's length, the
/// signed data, then the archive.
pub fn signed_payload(signed_header: &[u8], zip: &[u8]) -> Vec<u8> {
    let mut payload =
        Vec::with_capacity(SIGNATURE_CONTEXT.len() + 4 + signed_header.len() + zip.len());
    payload.extend_from_slice(SIGNATURE_CONTEXT);
    payload.extend_from_slice(&(signed_header.len() as u32).to_le_bytes());
    payload.extend_from_slice(signed_header);
    payload.extend_from_slice(zip);
    payload
}

/// Check a CRX's signature against the key its id names, and return the zip
/// together with the public key the Store id comes from.
pub fn verify_crx_with_key(bytes: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let (header, zip) = split_crx3(bytes)?;
    let (proofs, signed) = parse_crx_header(&header)?;
    let mut signed_id: Vec<u8> = Vec::new();
    let _ = for_each_field(&signed, |field, payload| {
        // SignedData { bytes crx_id = 1; }
        if field == 1 {
            signed_id = payload.to_vec();
        }
    });
    if signed_id.len() != 16 {
        return Err("the CRX signed data names no extension".into());
    }
    use rsa::pkcs8::DecodePublicKey;
    use rsa::signature::Verifier;

    let payload = signed_payload(&signed, &zip);
    for proof in &proofs {
        // The key must be the one the signed id names.
        if extension_id_from_public_key(&proof.public_key) != id_from_digest(&signed_id) {
            continue;
        }
        let Ok(key) = rsa::RsaPublicKey::from_public_key_der(&proof.public_key) else {
            continue;
        };
        // rsa carries its own sha2 (a different major version than ours), so
        // the verifying key hashes the payload itself.
        let verifying = rsa::pkcs1v15::VerifyingKey::<rsa::sha2::Sha256>::new(key);
        let Ok(signature) = rsa::pkcs1v15::Signature::try_from(proof.signature.as_slice())
        else {
            continue;
        };
        if verifying.verify(&payload, &signature).is_ok() {
            return Ok((zip, proof.public_key.clone()));
        }
    }
    Err("the extension's signature didn't check out".into())
}

/// Check a CRX's signature against the key its id names, and return the zip.
#[cfg(test)]
pub fn verify_crx(bytes: &[u8]) -> Result<Vec<u8>, String> {
    verify_crx_with_key(bytes).map(|(zip, _)| zip)
}

/// Write the CRX's public key into an unpacked manifest as `"key"`, so the
/// browser gives the extension its real Chrome Web Store id instead of one
/// derived from the folder it happens to live in. Some extensions send that
/// id to their servers (and check the Origin they receive), so it matters.
pub fn set_manifest_key(dir: &std::path::Path, key: &[u8]) -> Result<(), String> {
    use base64::Engine as _;
    let path = dir.join("manifest.json");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("the extension has no readable manifest: {e}"))?;
    let mut value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("the extension manifest is malformed: {e}"))?;
    let object = value
        .as_object_mut()
        .ok_or("the extension manifest isn't an object")?;
    object.insert(
        "key".into(),
        serde_json::Value::String(base64::engine::general_purpose::STANDARD.encode(key)),
    );
    let pretty = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
    std::fs::write(&path, pretty).map_err(|e| e.to_string())
}

/// Unpack an extension archive into `dest`, never writing outside it.
pub fn unpack_zip(zip: &[u8], dest: &std::path::Path) -> Result<(), String> {
    let reader = std::io::Cursor::new(zip);
    let mut archive = zip::ZipArchive::new(reader)
        .map_err(|e| format!("the extension archive is unreadable: {e}"))?;
    std::fs::create_dir_all(dest).map_err(|e| format!("couldn't make {}: {e}", dest.display()))?;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("the extension archive is unreadable: {e}"))?;
        // `enclosed_name` is the guard against "../" entries.
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut file = std::fs::File::create(&out).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut file).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Unpack a verified archive into the Extensions folder under a unique name.
#[cfg(test)]
pub fn install_zip(zip: &[u8], root: &std::path::Path) -> Result<crate::extensions::ExtensionInfo, String> {
    install_zip_with_key(zip, root, None)
}

/// Unpack a verified archive into the Extensions folder under a unique name,
/// stamping the Store public key into its manifest when one was verified.
pub fn install_zip_with_key(
    zip: &[u8],
    root: &std::path::Path,
    key: Option<&[u8]>,
) -> Result<crate::extensions::ExtensionInfo, String> {
    let staging = staging_dir("inzone-ext");
    let _ = std::fs::remove_dir_all(&staging);
    unpack_zip(zip, &staging)?;
    if let Some(key) = key {
        set_manifest_key(&staging, key)?;
        let _ = std::fs::write(staging.join(".inzone-store-key-v2"), b"1");
    }
    let info = crate::extensions::read_extension(&staging)
        .ok_or("the archive isn't an extension (no usable manifest.json)")?;
    let name = crate::extensions::extension_folder_name(root, &info.name);
    let dest = root.join(&name);
    let _ = std::fs::remove_dir_all(&dest);
    if std::fs::rename(&staging, &dest).is_err() {
        crate::extensions::copy_tree(&staging, &dest).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_dir_all(&staging);
    }
    crate::extensions::read_extension(&dest)
        .ok_or_else(|| "the extension didn't unpack".to_string())
}

/// Replace an extension's folder with the contents of a verified archive.
/// The folder is only touched once the archive is unpacked and readable.
#[cfg(test)]
pub fn install_zip_into(
    zip: &[u8],
    dest: &std::path::Path,
) -> Result<crate::extensions::ExtensionInfo, String> {
    install_zip_into_with_key(zip, dest, None)
}

/// Replace an extension's folder with a verified archive, stamping the Store
/// public key into its manifest when one was verified.
pub fn install_zip_into_with_key(
    zip: &[u8],
    dest: &std::path::Path,
    key: Option<&[u8]>,
) -> Result<crate::extensions::ExtensionInfo, String> {
    let staging = staging_dir("inzone-ext-up");
    let _ = std::fs::remove_dir_all(&staging);
    unpack_zip(zip, &staging)?;
    if let Some(key) = key {
        set_manifest_key(&staging, key)?;
        let _ = std::fs::write(staging.join(".inzone-store-key-v2"), b"1");
    }
    crate::extensions::read_extension(&staging)
        .ok_or("the archive isn't an extension (no usable manifest.json)")?;
    if dest.exists() {
        std::fs::remove_dir_all(dest)
            .map_err(|e| format!("couldn't replace {}: {e}", dest.display()))?;
    }
    if std::fs::rename(&staging, dest).is_err() {
        crate::extensions::copy_tree(&staging, dest).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_dir_all(&staging);
    }
    crate::extensions::read_extension(dest)
        .ok_or_else(|| "the extension didn't unpack".to_string())
}

/// Fetch an extension's CRX from the Web Store.
pub fn fetch_crx(id: &str) -> Result<Vec<u8>, String> {
    let agent = crate::net::agent(Duration::from_secs(30));
    let mut response = agent
        .get(download_url(id))
        .call()
        .map_err(|e| format!("couldn't download the extension: {e}"))?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| format!("couldn't download the extension: {e}"))?;
    if bytes.is_empty() {
        return Err("the Web Store sent nothing for that extension".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn varint(mut value: u64, out: &mut Vec<u8>) {
        loop {
            let mut byte = (value & 0x7f) as u8;
            value >>= 7;
            if value != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if value == 0 {
                break;
            }
        }
    }

    fn field_len(number: u64, payload: &[u8], out: &mut Vec<u8>) {
        varint(number << 3 | 2, out);
        varint(payload.len() as u64, out);
        out.extend_from_slice(payload);
    }

    fn fake_crx(header: &[u8], zip: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"Cr24");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&(header.len() as u32).to_le_bytes());
        out.extend_from_slice(header);
        out.extend_from_slice(zip);
        out
    }

    #[test]
    fn store_links_give_extension_ids() {
        let id = "cjpalhdlnbpafiamejdnhcphjbkeiagm"; // a well-known shape
        assert!(is_extension_id(id));
        assert!(!is_extension_id("CJPALHDLNBPBPAFIAMEJDNHDCPHJBKEIAGM"), "ids are lower case");
        assert!(!is_extension_id("zzzz"), "too short");
        assert!(!is_extension_id("z0000000000000000000000000000000"), "letters stop at p");
        assert_eq!(
            extension_id_from_url(&format!("https://chromewebstore.google.com/detail/dark-reader/{id}")),
            Some(id.to_string())
        );
        assert_eq!(
            extension_id_from_url(&format!("https://chrome.google.com/webstore/detail/x/{id}?hl=en")),
            Some(id.to_string())
        );
        assert_eq!(
            extension_id_from_url(&format!("https://chromewebstore.google.com/search?q=a&id={id}")),
            Some(id.to_string())
        );
        assert_eq!(extension_id_from_url("https://example.com/"), None);
        assert_eq!(extension_id_from_url("https://chromewebstore.google.com/detail/x/short"), None);
        assert_eq!(extension_id_from_url("not a url"), None);
        let dl = download_url(id);
        assert!(dl.starts_with("https://clients2.google.com/service/update2/crx?"));
        assert!(dl.contains(&format!("id%3D{id}")));
    }

    #[test]
    fn crx_download_addresses_name_the_extension() {
        let id = "pphgdbgldlmicfdkhondlafkiomnelnk";
        // What clicking "Add to Chrome" starts in WebView2.
        assert_eq!(
            extension_id_from_download_url(&format!(
                "https://permanently-removed.invalid/?response=redirect&os=win&arch=x64&prod=chromiumcrx&prodchannel=&prodversion=159.0.4402.78&lang=en-US&acceptformat=crx3,puff&x=id%3D{id}%26installsource%3Dondemand%26uc"
            )),
            Some(id.to_string())
        );
        assert_eq!(
            extension_id_from_download_url(&format!(
                "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=131.0.6778.86&acceptformat=crx2,crx3&x=id%3D{id}%26uc"
            )),
            Some(id.to_string())
        );
        assert_eq!(
            extension_id_from_download_url(&format!(
                "https://clients2.googleusercontent.com/crx/blobs/abc/{}_1_19_0_0.crx",
                id.to_ascii_uppercase()
            )),
            Some(id.to_string())
        );
        // Ordinary downloads are not extensions.
        assert_eq!(extension_id_from_download_url("https://example.com/a.crx"), None);
        assert_eq!(extension_id_from_download_url("https://example.com/?x=id%3Dshort%26uc"), None);
        assert_eq!(extension_id_from_download_url("not a url"), None);
    }

    #[test]
    fn the_id_comes_from_the_key() {
        let key = b"some public key bytes";
        let id = extension_id_from_public_key(key);
        assert_eq!(id.len(), 32);
        assert!(id.chars().all(|c| ('a'..='p').contains(&c)));
        // Same key, same id; a different key, a different id.
        assert_eq!(id, extension_id_from_public_key(key));
        assert_ne!(id, extension_id_from_public_key(b"another key"));
        // The first nibble is the first nibble of the digest.
        let digest = Sha256::digest(key);
        assert_eq!(id.chars().next().unwrap(), nibble(digest[0] >> 4));
    }

    #[test]
    fn a_crx_is_split_into_header_and_archive() {
        let crx = fake_crx(b"header-bytes", b"PK\x03\x04zip");
        let (header, zip) = split_crx3(&crx).unwrap();
        assert_eq!(header, b"header-bytes");
        assert_eq!(zip, b"PK\x03\x04zip");
        assert!(split_crx3(b"not a crx at all").is_err());
        assert!(split_crx3(&[]).is_err());
        // A version we can't read.
        let mut v2 = crx.clone();
        v2[4..8].copy_from_slice(&2u32.to_le_bytes());
        assert!(split_crx3(&v2).is_err());
        // A header longer than the file.
        let mut truncated = crx.clone();
        truncated[8..12].copy_from_slice(&999u32.to_le_bytes());
        assert!(split_crx3(&truncated).is_err());
    }

    #[test]
    fn the_header_yields_its_proofs_and_signed_data() {
        let mut proof = Vec::new();
        field_len(1, b"public-key", &mut proof);
        field_len(2, b"signature", &mut proof);
        let mut header = Vec::new();
        field_len(2, &proof, &mut header);
        field_len(10000, b"signed-header", &mut header);
        let (proofs, signed) = parse_crx_header(&header).unwrap();
        assert_eq!(proofs.len(), 1);
        assert_eq!(proofs[0].public_key, b"public-key");
        assert_eq!(proofs[0].signature, b"signature");
        assert_eq!(signed, b"signed-header");
        // Missing pieces are refused.
        assert!(parse_crx_header(&[]).is_err());
        let mut no_signed = Vec::new();
        field_len(2, &proof, &mut no_signed);
        assert!(parse_crx_header(&no_signed).is_err());
    }

    #[test]
    fn the_signed_payload_has_the_documented_shape() {
        let payload = signed_payload(b"hdr", b"zip");
        let mut expected = Vec::new();
        expected.extend_from_slice(b"CRX3 SignedData\x00");
        expected.extend_from_slice(&3u32.to_le_bytes());
        expected.extend_from_slice(b"hdr");
        expected.extend_from_slice(b"zip");
        assert_eq!(payload, expected);
    }

    #[test]
    fn unsigned_or_mismatched_crxs_are_refused() {
        // A proof whose key doesn't match the signed id.
        let mut proof = Vec::new();
        field_len(1, b"public-key", &mut proof);
        field_len(2, b"signature", &mut proof);
        let mut header = Vec::new();
        field_len(2, &proof, &mut header);
        let mut signed = Vec::new();
        field_len(1, &[7u8; 16], &mut signed);
        field_len(10000, &signed, &mut header);
        let crx = fake_crx(&header, b"PK\x03\x04");
        let err = verify_crx(&crx).unwrap_err();
        assert!(err.contains("signature"), "{err}");
        // Garbage after a valid magic is refused, not a panic.
        assert!(verify_crx(&fake_crx(b"", b"")).is_err());
        assert!(verify_crx(b"Cr24\x03\x00\x00\x00\x00\x00\x00\x00").is_err());
    }

    /// Touches the network, so it only runs on request:
    /// `cargo test a_real_store_extension_verifies -- --ignored`.
    #[test]
    #[ignore]
    fn a_real_store_extension_verifies() {
        // uBlock Origin Lite, a well-known extension.
        let id = "ddkjiahejlhfcafbddmgiahcphecmpfh";
        let crx = fetch_crx(id).expect("download");
        let zip = verify_crx(&crx).expect("verify");
        assert!(zip.starts_with(b"PK"));
        let dir = std::env::temp_dir().join(format!("inzone-crx-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        unpack_zip(&zip, &dir).expect("unpack");
        let manifest = std::fs::read_to_string(dir.join("manifest.json")).expect("manifest");
        assert!(manifest.contains("manifest_version"));
        // An update replaces an older copy in place.
        let existing = dir.join("already-there");
        std::fs::create_dir_all(&existing).unwrap();
        std::fs::write(existing.join("manifest.json"), r#"{"manifest_version":3,"name":"Old","version":"0.0.1"}"#).unwrap();
        let updated = install_zip_into(&zip, &existing).expect("update");
        assert_eq!(updated.id, "already-there");
        assert_ne!(updated.version, "0.0.1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_store_key_is_stamped_into_the_manifest() {
        use base64::Engine as _;
        let dir = std::env::temp_dir().join(format!("inzone-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("Extensions");
        std::fs::create_dir_all(&root).unwrap();
        let mut zip_bytes = Vec::new();
        {
            use std::io::Write;
            let mut writer = zip::ZipWriter::new(std::io::Cursor::new(&mut zip_bytes));
            let options: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default();
            writer.start_file("manifest.json", options).unwrap();
            writer
                .write_all(br#"{"manifest_version":3,"name":"Key test","version":"1.0"}"#)
                .unwrap();
            writer.finish().unwrap();
        }
        let key = b"a store public key";
        let info = install_zip_with_key(&zip_bytes, &root, Some(key)).unwrap();
        let manifest = std::fs::read_to_string(root.join(&info.id).join("manifest.json")).unwrap();
        let value: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(
            value.get("key").and_then(|v| v.as_str()),
            Some(base64::engine::general_purpose::STANDARD.encode(key).as_str())
        );
        assert_eq!(value.get("name").and_then(|v| v.as_str()), Some("Key test"));
        // Without a key, the manifest is left as the archive wrote it.
        let plain = install_zip_with_key(&zip_bytes, &root, None).unwrap();
        let manifest = std::fs::read_to_string(root.join(&plain.id).join("manifest.json")).unwrap();
        let value: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert!(value.get("key").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_zip_with_a_manifest_installs_as_an_extension() {
        let dir = std::env::temp_dir().join(format!("inzone-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("Extensions");
        std::fs::create_dir_all(&root).unwrap();
        let mut zip_bytes = Vec::new();
        {
            use std::io::Write;
            let mut writer = zip::ZipWriter::new(std::io::Cursor::new(&mut zip_bytes));
            let options: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default();
            writer.start_file("manifest.json", options).unwrap();
            writer
                .write_all(br#"{"manifest_version":3,"name":"Store test","version":"1.2"}"#)
                .unwrap();
            writer.start_file("content.js", options).unwrap();
            writer.write_all(b"// hi").unwrap();
            writer.finish().unwrap();
        }
        let info = install_zip(&zip_bytes, &root).unwrap();
        assert_eq!(info.name, "Store test");
        assert_eq!(info.version, "1.2");
        assert!(root.join("Store test").join("content.js").exists());
        // Installing the same extension again makes a second folder, not a mess.
        let again = install_zip(&zip_bytes, &root).unwrap();
        assert_eq!(again.name, "Store test");
        assert_eq!(crate::extensions::list_extensions(&root).len(), 2);
        // An archive without a manifest is refused.
        let mut junk = Vec::new();
        {
            use std::io::Write;
            let mut writer = zip::ZipWriter::new(std::io::Cursor::new(&mut junk));
            writer.start_file("readme.txt", zip::write::SimpleFileOptions::default()).unwrap();
            writer.write_all(b"nothing").unwrap();
            writer.finish().unwrap();
        }
        assert!(install_zip(&junk, &root).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unpacking_never_writes_outside_the_folder() {
        let dir = std::env::temp_dir().join(format!("inzone-unzip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Build a zip in memory with a normal file, a nested one and a "../" one.
        let mut zip_bytes = Vec::new();
        {
            let mut writer = zip::ZipWriter::new(std::io::Cursor::new(&mut zip_bytes));
            let options: zip::write::SimpleFileOptions =
                zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            use std::io::Write;
            writer.start_file("manifest.json", options).unwrap();
            writer.write_all(br#"{"manifest_version":3,"name":"T"}"#).unwrap();
            writer.start_file("icons/a.txt", options).unwrap();
            writer.write_all(b"nested").unwrap();
            writer.start_file("../evil.txt", options).unwrap();
            writer.write_all(b"bad").unwrap();
            writer.finish().unwrap();
        }
        let dest = dir.join("out");
        unpack_zip(&zip_bytes, &dest).unwrap();
        assert!(dest.join("manifest.json").exists());
        assert_eq!(std::fs::read_to_string(dest.join("icons/a.txt")).unwrap(), "nested");
        assert!(!dir.join("evil.txt").exists(), "a ../ entry is skipped");
        assert!(!dest.join("../evil.txt").exists());
        assert!(unpack_zip(b"not a zip", &dir.join("x")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
