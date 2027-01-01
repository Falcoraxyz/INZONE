//! Unpacked browser extensions: what a folder has to look like before INZONE
//! hands it to WebView2, and the small filesystem jobs around keeping them.
//!
//! Extensions are ordinary folders under the data folder's `Extensions`
//! directory; WebView2 loads every one of them when a webview is made.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::Deserialize;
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2Profile7, ICoreWebView2_13};
use webview2_com::ProfileAddBrowserExtensionCompletedHandler;
use windows_core::{HSTRING, Interface, PWSTR};
use wry::WebViewExtWindows;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionInfo {
    /// The folder name, which is how one is removed.
    pub id: String,
    pub name: String,
    pub version: String,
    pub manifest_version: u32,
    pub description: String,
    /// The page the toolbar button opens, relative to the extension folder.
    pub popup: Option<String>,
    /// The options page, when the extension has one.
    pub options: Option<String>,
}

#[derive(Deserialize)]
struct Manifest {
    name: Option<String>,
    version: Option<String>,
    manifest_version: Option<u32>,
    description: Option<String>,
    action: Option<ActionManifest>,
    browser_action: Option<ActionManifest>,
    page_action: Option<ActionManifest>,
    options_page: Option<String>,
    options_ui: Option<OptionsUi>,
}

#[derive(Deserialize)]
struct ActionManifest {
    default_popup: Option<String>,
}

#[derive(Deserialize)]
struct OptionsUi {
    page: Option<String>,
}

/// A manifest page path, if it is a real relative path (not a localized
/// placeholder or empty).
fn page_path(raw: Option<&str>) -> Option<String> {
    let t = raw?.trim();
    if t.is_empty() || t.starts_with("__MSG_") {
        return None;
    }
    Some(t.trim_start_matches('/').to_string())
}

/// Chrome manifests may point at localized strings (`__MSG_name__`). The
/// browser here doesn't resolve those, so the folder name stands in.
fn clean_name(raw: &str, fallback: &str) -> String {
    let t = raw.trim();
    if t.is_empty() || t.starts_with("__MSG_") {
        fallback.to_string()
    } else {
        t.to_string()
    }
}

/// Read one extension folder. A folder without a usable manifest.json is not
/// an extension and is skipped.
pub fn read_extension(dir: &std::path::Path) -> Option<ExtensionInfo> {
    let text = std::fs::read_to_string(dir.join("manifest.json")).ok()?;
    let manifest: Manifest = serde_json::from_str(&text).ok()?;
    let id = dir.file_name()?.to_string_lossy().to_string();
    let manifest_version = manifest.manifest_version.unwrap_or(0);
    if manifest_version != 2 && manifest_version != 3 {
        return None;
    }
    let popup = page_path(
        manifest
            .action
            .as_ref()
            .and_then(|a| a.default_popup.as_deref())
            .or_else(|| manifest.browser_action.as_ref().and_then(|a| a.default_popup.as_deref()))
            .or_else(|| manifest.page_action.as_ref().and_then(|a| a.default_popup.as_deref())),
    );
    let options = page_path(
        manifest
            .options_ui
            .as_ref()
            .and_then(|o| o.page.as_deref())
            .or(manifest.options_page.as_deref()),
    );
    Some(ExtensionInfo {
        name: clean_name(manifest.name.as_deref().unwrap_or(""), &id),
        version: manifest.version.unwrap_or_default(),
        manifest_version,
        description: manifest.description.unwrap_or_default(),
        id,
        popup,
        options,
    })
}

/// Every extension in the folder, by name.
pub fn list_extensions(root: &std::path::Path) -> Vec<ExtensionInfo> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<ExtensionInfo> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| read_extension(&e.path()))
        .collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// A unique folder name under `root` for a new extension, based on `base`.
pub fn extension_folder_name(root: &std::path::Path, base: &str) -> String {
    let clean: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let clean = clean.trim().trim_matches(['.', '-']).to_string();
    let clean = if clean.is_empty() {
        "extension".to_string()
    } else {
        clean
    };
    let mut candidate = clean.clone();
    let mut n = 2;
    while root.join(&candidate).exists() {
        candidate = format!("{clean} {n}");
        n += 1;
    }
    candidate
}

/// The extensions that are switched on, given the ones switched off (by
/// folder id).
#[allow(dead_code)] // part of the extension API, read by tests
pub fn enabled<'a>(
    list: &'a [ExtensionInfo],
    disabled: &[String],
) -> Vec<&'a ExtensionInfo> {
    list.iter()
        .filter(|e| !disabled.iter().any(|d| d == &e.id))
        .collect()
}

/// Load every enabled extension folder into one webview's profile. WebView2
/// loads them asynchronously; a failure (a bad manifest, a policy that
/// forbids extensions) lands in `errors` so the window can say what happened
/// instead of failing quietly. Returns how many were handed over.
pub fn load_into(
    wv: &wry::WebView,
    root: &std::path::Path,
    disabled: &[String],
    errors: Arc<Mutex<Vec<String>>>,
    ids: Arc<Mutex<HashMap<String, String>>>,
) -> windows_core::Result<usize> {
    let core = wv.webview();
    let profile = unsafe {
        core.cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile7>()?
    };
    let Ok(entries) = std::fs::read_dir(root) else {
        return Ok(0);
    };
    let mut count = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if disabled.iter().any(|d| d == &name) {
            continue;
        }
        let errors = errors.clone();
        let ids = ids.clone();
        let folder = name.clone();
        let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |result, ext| {
            match result {
                Ok(()) => {
                    if let Some(ext) = ext {
                        // WebView2 names it once loaded; that id is what a
                        // chrome-extension:// address (the popup, options) needs.
                        let mut raw = PWSTR::null();
                        if unsafe { ext.Id(&mut raw) }.is_ok() && !raw.is_null() {
                            if let Ok(id) = unsafe { raw.to_string() } {
                                if let Ok(mut map) = ids.lock() {
                                    map.insert(folder.clone(), id);
                                }
                            }
                        }
                    }
                }
                Err(err) => {
                    if let Ok(mut list) = errors.lock() {
                        list.push(format!("{folder}: {err}"));
                    }
                }
            }
            Ok(())
        }));
        unsafe {
            profile.AddBrowserExtension(&HSTRING::from(path.as_path()), &handler)?;
        }
        count += 1;
    }
    Ok(count)
}

/// Copy a folder tree, for bringing an unpacked extension in.
pub fn copy_tree(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "inzone-ext-test-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_extension(root: &std::path::Path, folder: &str, manifest: &str) -> std::path::PathBuf {
        let dir = root.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("manifest.json"), manifest).unwrap();
        dir
    }

    #[test]
    fn a_manifest_names_an_extension() {
        let root = temp_dir("read");
        make_extension(
            &root,
            "dark-reader",
            r#"{"manifest_version":3,"name":"Dark Reader","version":"4.9.1","description":"Dark mode everywhere"}"#,
        );
        let info = read_extension(&root.join("dark-reader")).unwrap();
        assert_eq!(info.name, "Dark Reader");
        assert_eq!(info.version, "4.9.1");
        assert_eq!(info.manifest_version, 3);
        assert_eq!(info.id, "dark-reader");
        assert_eq!(info.description, "Dark mode everywhere");
        // A localized name falls back to the folder.
        make_extension(&root, "localized", r#"{"manifest_version":2,"name":"__MSG_appName__"}"#);
        assert_eq!(read_extension(&root.join("localized")).unwrap().name, "localized");
        // Not extensions: no manifest, broken JSON, an impossible version.
        std::fs::create_dir_all(root.join("empty")).unwrap();
        assert!(read_extension(&root.join("empty")).is_none());
        make_extension(&root, "broken", "{ not json");
        assert!(read_extension(&root.join("broken")).is_none());
        make_extension(&root, "old", r#"{"manifest_version":1,"name":"Old"}"#);
        assert!(read_extension(&root.join("old")).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_manifest_names_its_popup_and_options_page() {
        let root = temp_dir("pages");
        make_extension(
            &root,
            "vpn",
            r#"{"manifest_version":3,"name":"VPN","version":"1","action":{"default_popup":"popup/index.html"}}"#,
        );
        let info = read_extension(&root.join("vpn")).unwrap();
        assert_eq!(info.popup.as_deref(), Some("popup/index.html"));
        assert_eq!(info.options, None);
        // Older manifests say browser_action, or point options at a page.
        make_extension(
            &root,
            "old",
            r#"{"manifest_version":2,"name":"Old","browser_action":{"default_popup":"/pop.html"},"options_page":"settings.html"}"#,
        );
        let info = read_extension(&root.join("old")).unwrap();
        assert_eq!(info.popup.as_deref(), Some("pop.html"));
        assert_eq!(info.options.as_deref(), Some("settings.html"));
        make_extension(
            &root,
            "opts",
            r#"{"manifest_version":3,"name":"Opts","options_ui":{"page":"options.html"}}"#,
        );
        let info = read_extension(&root.join("opts")).unwrap();
        assert_eq!(info.popup, None);
        assert_eq!(info.options.as_deref(), Some("options.html"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_list_is_sorted_and_skips_junk() {
        let root = temp_dir("list");
        make_extension(&root, "b-ext", r#"{"manifest_version":3,"name":"Bravo"}"#);
        make_extension(&root, "a-ext", r#"{"manifest_version":3,"name":"alpha"}"#);
        std::fs::create_dir_all(root.join("not-an-extension")).unwrap();
        std::fs::write(root.join("a-file.txt"), "x").unwrap();
        let names: Vec<String> = list_extensions(&root).into_iter().map(|e| e.name).collect();
        assert_eq!(names, vec!["alpha", "Bravo"]);
        assert!(list_extensions(&root.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_folders_get_unique_clean_names() {
        let root = temp_dir("names");
        assert_eq!(extension_folder_name(&root, "My Extension"), "My Extension");
        std::fs::create_dir_all(root.join("My Extension")).unwrap();
        assert_eq!(extension_folder_name(&root, "My Extension"), "My Extension 2");
        assert_eq!(extension_folder_name(&root, "a/b:c"), "a-b-c");
        assert_eq!(extension_folder_name(&root, "   "), "extension");
        assert_eq!(extension_folder_name(&root, "..."), "extension");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn disabled_extensions_are_left_out() {
        let list = vec![
            ExtensionInfo { id: "a".into(), name: "A".into(), version: "1".into(), manifest_version: 3, description: String::new(), popup: None, options: None },
            ExtensionInfo { id: "b".into(), name: "B".into(), version: "1".into(), manifest_version: 3, description: String::new(), popup: None, options: None },
        ];
        assert_eq!(enabled(&list, &[]).len(), 2);
        let on = enabled(&list, &["a".to_string()]);
        assert_eq!(on.len(), 1);
        assert_eq!(on[0].id, "b");
        assert!(enabled(&list, &["a".to_string(), "b".to_string()]).is_empty());
        // Unknown ids in the list don't hide anything.
        assert_eq!(enabled(&list, &["zzz".to_string()]).len(), 2);
    }

    #[test]
    fn a_folder_tree_copies_whole() {
        let root = temp_dir("copy");
        let from = root.join("from");
        std::fs::create_dir_all(from.join("icons")).unwrap();
        std::fs::write(from.join("manifest.json"), "{}").unwrap();
        std::fs::write(from.join("icons").join("a.png"), [1u8, 2, 3]).unwrap();
        let to = root.join("to");
        copy_tree(&from, &to).unwrap();
        assert_eq!(std::fs::read_to_string(to.join("manifest.json")).unwrap(), "{}");
        assert_eq!(std::fs::read(to.join("icons").join("a.png")).unwrap(), vec![1, 2, 3]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
