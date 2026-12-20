//! Ad and tracker filtering, on Brave's `adblock` engine: the same Adblock /
//! EasyList syntax, network matching and cosmetic rules that Brave uses,
//! fed from the lists in the Filters folder.
//!
//! The engine is the whole filter set: `blocks` answers a request and
//! `cosmetic_for` gives the selectors to hide on a page.

use std::path::Path;

use adblock::engine::Engine;
use adblock::lists::{FilterSet as ListSet, ParseOptions};
use adblock::request::Request;

pub struct FilterSet {
    engine: Engine,
    rule_count: usize,
}

impl FilterSet {
    /// Build one engine from list texts and the scriptlets it may call.
    fn with_resources(
        lists: impl IntoIterator<Item = String>,
        resources: Vec<adblock::resources::Resource>,
    ) -> Self {
        let mut set = ListSet::new(false);
        let mut rule_count = 0;
        for text in lists {
            rule_count += text
                .lines()
                .filter(|line| {
                    let line = line.trim();
                    !line.is_empty() && !line.starts_with('!') && !line.starts_with('[')
                })
                .count();
            set.add_filter_list(text, ParseOptions::default());
        }
        let mut engine = Engine::new_with_filter_set(set);
        // Scriptlets the lists call (`+js(...)`) are provided by the browser.
        engine.use_resources(resources);
        Self { engine, rule_count }
    }

    pub fn rule_count(&self) -> usize {
        self.rule_count
    }

    /// Whether any list was loaded at all.
    pub fn is_empty(&self) -> bool {
        self.rule_count == 0
    }

    /// Whether a request from `source_url` should be blocked. `request_type`
    /// is the Adblock name for what is being fetched ("script", "image",
    /// "xhr", "media", ...).
    pub fn blocks(&self, url: &str, source_url: &str, request_type: &str) -> bool {
        let Ok(request) = Request::new(url, source_url, request_type, "GET") else {
            return false;
        };
        self.engine.check_network_request(&request).should_block()
    }

    /// The CSS selectors the lists hide on this page.
    pub fn cosmetic_for(&self, url: &str) -> Vec<String> {
        self.engine
            .url_cosmetic_resources(url)
            .hide_selectors
            .into_iter()
            .collect()
    }

    /// The scriptlets the lists want on this page, as JS.
    pub fn scriptlets_for(&self, url: &str) -> String {
        self.engine.url_cosmetic_resources(url).injected_script
    }
}

/// Where Brave's validated lists are mirrored, and the index that maps a
/// list's original address to the file it is stored as.
const MIRROR_META: &str =
    "https://raw.githubusercontent.com/brave/adblock-lists-mirror/lists/lists/metadata.json";
const MIRROR_BASE: &str =
    "https://raw.githubusercontent.com/brave/adblock-lists-mirror/lists/lists/";

/// Brave's compiled scriptlet bundle (MPL-2.0), fetched rather than copied
/// into this MIT tree.
const BRAVE_RESOURCES_URL: &str =
    "https://raw.githubusercontent.com/brave/adblock-resources/master/dist/resources.json";

/// The lists worth carrying: Brave's own rules (unbreak included) and
/// uBlock Origin's main list, where the YouTube fixes live. Matched by URL.
const WANTED: &[(&str, &str)] = &[
    ("brave-specific", "brave-lists/brave-specific.txt"),
    ("brave-unbreak", "brave-lists/brave-unbreak.txt"),
    ("brave-firstparty", "brave-lists/brave-firstparty.txt"),
    ("brave-social", "brave-lists/brave-social.txt"),
    ("ubo-quick-fixes", "filters/quick-fixes.txt"),
    ("ubo-filters", "filters/filters.txt"),
];

/// Fetch Brave's lists into `dir`, one file each, and return how many were
/// saved. The mirror is the one Brave validates its shipped lists against.
/// Network and disk errors come back as a sentence for the toast.
pub fn download_brave_lists(dir: &Path) -> Result<usize, String> {
    let agent = crate::net::agent(std::time::Duration::from_secs(30));
    let mut meta_resp = agent
        .get(MIRROR_META)
        .call()
        .map_err(|e| format!("metadata: {e}"))?;
    let meta_text = meta_resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("metadata: {e}"))?;
    let meta: std::collections::HashMap<String, String> =
        serde_json::from_str(&meta_text).map_err(|e| format!("metadata: {e}"))?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut saved = 0;
    for (name, needle) in WANTED {
        let Some(hash) = meta
            .iter()
            .find(|(_, url)| url.contains(needle))
            .map(|(hash, _)| hash)
        else {
            continue;
        };
        let url = format!("{MIRROR_BASE}{hash}.txt");
        let mut resp = agent
            .get(&url)
            .call()
            .map_err(|e| format!("{name}: {e}"))?;
        let text = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| format!("{name}: {e}"))?;
        std::fs::write(dir.join(format!("{name}.txt")), text)
            .map_err(|e| format!("{name}: {e}"))?;
        saved += 1;
    }
    // Brave's scriptlets too, so `+js(...)` rules behave as they do in Brave.
    let mut resp = agent
        .get(BRAVE_RESOURCES_URL)
        .call()
        .map_err(|e| format!("scriptlets: {e}"))?;
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("scriptlets: {e}"))?;
    std::fs::write(dir.join(crate::scriptlets::BRAVE_RESOURCES_FILE), text)
        .map_err(|e| format!("scriptlets: {e}"))?;
    saved += 1;
    Ok(saved)
}

/// Load every `.txt` file in a folder as one filter set, with the scriptlets
/// available there (Brave's bundle included when it was downloaded).
pub fn load_folder(dir: &Path) -> FilterSet {
    let mut lists = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("txt") {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    lists.push(text);
                }
            }
        }
    }
    let mut resources = crate::scriptlets::resources();
    resources.extend(crate::scriptlets::brave_resources(dir));
    FilterSet::with_resources(lists, resources)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(rules: &str) -> FilterSet {
        FilterSet::with_resources([rules.to_string()], crate::scriptlets::resources())
    }

    #[test]
    fn a_list_blocks_and_its_exception_unblocks() {
        let f = set("||ads.test^\n@@||ads.test/ok.js\n");
        assert!(f.blocks("https://ads.test/banner.js", "https://page.test/", "script"));
        assert!(!f.blocks("https://ads.test/ok.js", "https://page.test/", "script"));
        assert!(!f.blocks("https://page.test/app.js", "https://page.test/", "script"));
        assert_eq!(f.rule_count(), 2);
    }

    #[test]
    fn type_and_domain_options_are_honoured() {
        let f = set("||img.test^$image\n||only.test^$domain=shop.test\n");
        assert!(f.blocks("https://img.test/a.png", "https://page.test/", "image"));
        assert!(!f.blocks("https://img.test/a.js", "https://page.test/", "script"));
        assert!(f.blocks("https://only.test/x", "https://shop.test/", "script"));
        assert!(!f.blocks("https://only.test/x", "https://other.test/", "script"));
    }

    #[test]
    fn cosmetic_rules_come_out_for_their_host() {
        let f = set("example.com##.ad-banner\n##.everywhere\n");
        let here = f.cosmetic_for("https://example.com/page");
        assert!(here.contains(&".ad-banner".to_string()));
        let elsewhere = f.cosmetic_for("https://other.test/");
        assert!(!elsewhere.contains(&".ad-banner".to_string()));
    }

    #[test]
    fn scriptlets_from_the_lists_are_written_out() {
        let f = set("example.com##+js(json-prune, ads.playerAds)\n");
        let js = f.scriptlets_for("https://example.com/");
        assert!(js.contains("jsonPrune("), "the list's scriptlet is invoked: {js}");
        assert!(js.contains("function jsonPrune"), "its definition comes with it");
        // Another site does not get it.
        assert!(!f.scriptlets_for("https://other.test/").contains("jsonPrune("));

        let f = set(
            "example.com##+js(json-prune-fetch-response, adPlacements, , , propsToMatch, /\\/player/)\n",
        );
        let js = f.scriptlets_for("https://example.com/");
        assert!(
            js.contains("jsonPruneFetchResponse("),
            "fetch responses are pruned too: {js}"
        );
    }

    #[test]
    fn a_folder_of_txt_files_is_read() {
        let dir = std::env::temp_dir().join(format!("inzone-filters-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("one.txt"), "||ads.test^\n").unwrap();
        std::fs::write(dir.join("notes.md"), "||ignored.test^\n").unwrap();
        let f = load_folder(&dir);
        assert!(f.blocks("https://ads.test/x", "https://page.test/", "image"));
        assert!(!f.blocks("https://ignored.test/x", "https://page.test/", "image"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
