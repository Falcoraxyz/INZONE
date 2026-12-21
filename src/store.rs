//! Everything Search remembers, kept as small JSON files in the user's data
//! folder, just like the Mac app's Application Support directory.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::i18n::Lang;
use crate::logic::SearchEngine;

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePref {
    pub const ALL: [ThemePref; 3] = [ThemePref::System, ThemePref::Light, ThemePref::Dark];

    pub fn label(self) -> &'static str {
        match self {
            ThemePref::System => "System",
            ThemePref::Light => "Light",
            ThemePref::Dark => "Dark",
        }
    }
}

/// How wide reading mode lays the article out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReaderWidth {
    Narrow,
    #[default]
    Normal,
    Wide,
}

impl ReaderWidth {
    pub const ALL: [ReaderWidth; 3] = [ReaderWidth::Narrow, ReaderWidth::Normal, ReaderWidth::Wide];

    pub fn label(self) -> &'static str {
        match self {
            ReaderWidth::Narrow => "Narrow",
            ReaderWidth::Normal => "Normal",
            ReaderWidth::Wide => "Wide",
        }
    }

    pub fn px(self) -> u32 {
        match self {
            ReaderWidth::Narrow => 620,
            ReaderWidth::Normal => 740,
            ReaderWidth::Wide => 900,
        }
    }
}

/// The size of reading mode's article text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReaderSize {
    Small,
    #[default]
    Normal,
    Large,
}

impl ReaderSize {
    pub const ALL: [ReaderSize; 3] = [ReaderSize::Small, ReaderSize::Normal, ReaderSize::Large];

    pub fn label(self) -> &'static str {
        match self {
            ReaderSize::Small => "Small",
            ReaderSize::Normal => "Normal",
            ReaderSize::Large => "Large",
        }
    }

    pub fn px(self) -> u32 {
        match self {
            ReaderSize::Small => 18,
            ReaderSize::Normal => 20,
            ReaderSize::Large => 23,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WindowPrefs {    pub x: Option<f32>,
    pub y: Option<f32>,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl Default for WindowPrefs {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: 1280.0,
            height: 820.0,
            maximized: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: ThemePref,
    /// The language of the interface; English when a file has none.
    pub language: Lang,
    /// Reading mode's column width and text size.
    pub reader_width: ReaderWidth,
    pub reader_size: ReaderSize,
    pub engine: SearchEngine,
    /// Suggestions from history and bookmarks in the field.
    pub suggestions: bool,
    /// Suggestions from the search engine's own service. Off by default:
    /// it means partial queries leave the PC.
    pub engine_suggestions: bool,
    /// Let WebView2 save and fill passwords and remember form fields. The
    /// data stays in the local, encrypted WebView2 profile.
    pub passwords: bool,
    /// Let a coding agent drive the browser (each action still asks).
    pub agent_control: bool,
    /// Extensions (by folder) that are installed but switched off.
    pub extensions_disabled: Vec<String>,
    /// Proxy for every page (empty = a direct connection), like
    /// `http://127.0.0.1:8080` or `socks5://host:1080`.
    pub proxy: String,
    /// A user agent to pretend to be; empty keeps WebView2's own.
    pub user_agent: String,
    /// Keyboard changes by action id (see keys.rs): the combination chosen.
    pub shortcuts: std::collections::BTreeMap<String, String>,
    /// The manifest address the updater reads. Empty turns checks off.
    pub update_url: String,
    pub adblock: bool,
    pub restore_session: bool,
    pub sidebar_visible: bool,
    pub shield_paused: Vec<String>,
    pub window: WindowPrefs,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemePref::System,
            language: Lang::English,
            reader_width: ReaderWidth::Normal,
            reader_size: ReaderSize::Normal,
            engine: SearchEngine::Google,
            suggestions: true,
            engine_suggestions: false,
            passwords: true,
            agent_control: true,
            extensions_disabled: Vec::new(),
            proxy: String::new(),
            user_agent: String::new(),
            shortcuts: std::collections::BTreeMap::new(),
            update_url: crate::update::DEFAULT_UPDATE_URL.to_string(),
            adblock: true,
            restore_session: true,
            sidebar_visible: true,
            shield_paused: Vec::new(),
            window: WindowPrefs::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bookmark {
    pub id: u64,
    pub url: String,
    pub title: String,
    pub added_at: i64,
    /// The folder it sits in; none is the top level. Older files have no
    /// folder and load straight into the top level.
    #[serde(default)]
    pub folder_id: Option<u64>,
    /// Free labels, lower-case, for searching (`#rust`). Older files have none.
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Folder {
    pub id: u64,
    pub name: String,
    /// None is a folder at the top level.
    #[serde(default)]
    pub parent_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub visited_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DownloadRecord {
    pub id: u64,
    pub url: String,
    pub filename: String,
    pub path: String,
    pub started_at: i64,
    pub finished: bool,
    pub success: bool,
    /// Bytes arrived and expected (0 when the size is unknown), and whether
    /// the user paused it. Older files have none of these.
    #[serde(default)]
    pub received: i64,
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub paused: bool,
    /// The live WebView2 operation, while it runs. Never written to disk.
    #[serde(skip)]
    pub op: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HiddenRule {
    pub host: String,
    pub selector: String,
    pub created_at: i64,
}

/// What INZONE remembers about one installed extension so it can be updated.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct ExtensionRecord {
    /// The Chrome Web Store id it came from (32 letters a-p), empty for a
    /// folder added by hand.
    pub store_id: String,
    /// The manifest version it was installed at.
    pub version: String,
}

/// Extension records by folder name.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct ExtensionMeta {
    pub by_folder: std::collections::BTreeMap<String, ExtensionRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct SessionPane {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionSplitDir {
    Row,
    Column,
}

/// A tab's pane layout on disk: leaves point into its `panes` list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionPaneNode {
    Leaf { index: usize },
    Split {
        dir: SessionSplitDir,
        ratio: f32,
        first: Box<SessionPaneNode>,
        second: Box<SessionPaneNode>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct SessionSpace {
    pub id: u64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct SessionTab {
    /// The focused pane, kept at the top level so older session files still
    /// restore as a single pane.
    pub url: String,
    pub title: String,
    pub pinned: bool,
    /// Every pane in the tab, in order; the focused one is `focused`.
    pub panes: Vec<SessionPane>,
    pub focused: usize,
    /// How the panes are arranged; a tab saved without one lays its panes out
    /// side by side.
    pub layout: Option<SessionPaneNode>,
    /// The workspace this tab belongs to.
    pub space: u64,
    /// The tab group it is in, if any: `0` is none, so older files restore
    /// ungrouped.
    pub group: u64,
    /// The window it was shown in: `0` is the main one, so older files
    /// restore everything there.
    pub window: u64,
}

/// A window beside the main one, as it was: where it sat and what it showed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct SessionWindow {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    /// The tab in front, by id, and the workspace it was on.
    pub active: u64,
    pub active_space: u64,
}

/// A named, coloured group of tabs inside one workspace.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct SessionGroup {
    pub id: u64,
    pub space: u64,
    pub name: String,
    /// Index into the palette's group colours.
    pub color: usize,
    pub collapsed: bool,
    /// The group it sits inside: `0` is the top level.
    pub parent: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct SessionData {
    pub tabs: Vec<SessionTab>,
    pub active: usize,
    pub closed: Vec<SessionTab>,
    /// The workspaces, in sidebar order, and the one in front.
    pub spaces: Vec<SessionSpace>,
    pub active_space: u64,
    /// Tab groups, in creation order.
    pub groups: Vec<SessionGroup>,
    /// Windows beside the main one.
    pub windows: Vec<SessionWindow>,
}

/// Addresses that can take part in a session. Private tabs are never written,
/// and neither are blank ones: a session with only a blank tab reopens as one.
pub fn is_restorable_address(url: &str) -> bool {
    !url.is_empty() && url != "about:blank" && !url.starts_with("javascript:")
}

#[derive(Debug, Clone)]
pub struct Store {
    pub dir: PathBuf,
    pub webview_dir: PathBuf,
    pub downloads_dir: PathBuf,
    /// Unpacked browser extensions, one folder each.
    pub extensions_dir: PathBuf,
    /// Adblock-style filter lists (`*.txt`), read at launch and on reload.
    pub filters_dir: PathBuf,
}

impl Store {
    pub fn discover() -> Self {
        let data_root = std::env::var_os("INZONE_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("INZONE"))
            })
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .map(|p| PathBuf::from(p).join("AppData").join("Roaming").join("INZONE"))
            })
            .unwrap_or_else(|| std::env::temp_dir().join("INZONE"));

        let local_root = std::env::var_os("INZONE_WEBVIEW_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("INZONE"))
            })
            .unwrap_or_else(|| data_root.join("WebView2"));
        let webview_dir = if local_root.ends_with("WebView2") {
            local_root
        } else {
            local_root.join("WebView2")
        };

        let downloads_dir = std::env::var_os("INZONE_DOWNLOADS_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Downloads"))
            })
            .unwrap_or_else(|| data_root.join("Downloads"));

        let extensions_dir = data_root.join("Extensions");
        let filters_dir = data_root.join("Filters");
        Self {
            dir: data_root,
            webview_dir,
            downloads_dir,
            extensions_dir,
            filters_dir,
        }
    }

    pub fn ensure_dirs(&self) {
        let _ = fs::create_dir_all(&self.dir);
        let _ = fs::create_dir_all(&self.webview_dir);
        let _ = fs::create_dir_all(&self.downloads_dir);
        let _ = fs::create_dir_all(&self.extensions_dir);
        let _ = fs::create_dir_all(&self.filters_dir);
    }

    fn read_json<T: for<'de> Deserialize<'de>>(&self, name: &str) -> Option<T> {
        let path = self.dir.join(name);
        let text = fs::read_to_string(&path).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn read_json_or_default<T: for<'de> Deserialize<'de> + Default>(&self, name: &str) -> T {
        self.read_json(name).unwrap_or_default()
    }

    pub fn write_json<T: Serialize>(&self, name: &str, value: &T) -> std::io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let final_path = self.dir.join(name);
        let tmp_path = self.dir.join(format!("{name}.tmp"));
        let text = serde_json::to_string_pretty(value)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(&tmp_path, text)?;
        // MoveFileEx with replace-existing under the hood on Windows.
        fs::rename(&tmp_path, &final_path)?;
        Ok(())
    }

    pub fn load_prefs(&self) -> Prefs {
        self.read_json_or_default("prefs.json")
    }

    pub fn save_prefs(&self, prefs: &Prefs) {
        let _ = self.write_json("prefs.json", prefs);
    }

    pub fn load_bookmarks(&self) -> Vec<Bookmark> {
        self.read_json_or_default("bookmarks.json")
    }

    pub fn save_bookmarks(&self, bookmarks: &[Bookmark]) {
        let _ = self.write_json("bookmarks.json", &bookmarks);
    }

    pub fn load_extension_meta(&self) -> ExtensionMeta {
        self.read_json_or_default("extension-meta.json")
    }

    pub fn save_extension_meta(&self, meta: &ExtensionMeta) {
        let _ = self.write_json("extension-meta.json", meta);
    }

    pub fn load_folders(&self) -> Vec<Folder> {
        self.read_json_or_default("folders.json")
    }

    pub fn save_folders(&self, folders: &[Folder]) {
        let _ = self.write_json("folders.json", &folders);
    }

    pub fn load_history(&self) -> Vec<HistoryEntry> {
        self.read_json_or_default("history.json")
    }

    pub fn save_history(&self, history: &[HistoryEntry]) {
        let _ = self.write_json("history.json", &history);
    }

    pub fn load_downloads(&self) -> Vec<DownloadRecord> {
        self.read_json_or_default("downloads.json")
    }

    pub fn save_downloads(&self, downloads: &[DownloadRecord]) {
        let _ = self.write_json("downloads.json", &downloads);
    }

    pub fn load_hidden(&self) -> Vec<HiddenRule> {
        self.read_json_or_default("hidden.json")
    }

    pub fn save_hidden(&self, rules: &[HiddenRule]) {
        let _ = self.write_json("hidden.json", &rules);
    }

    pub fn load_session(&self) -> SessionData {
        self.read_json_or_default("session.json")
    }

    pub fn save_session(&self, session: &SessionData) {
        let _ = self.write_json("session.json", session);
    }

    pub fn clear_history(&self) {
        self.save_history(&[]);
    }
}

/// Pick a file name in `dir` that doesn't overwrite something already there.
pub fn unique_download_path(dir: &Path, filename: &str) -> PathBuf {
    let clean = sanitize_filename(filename);
    let candidate = dir.join(&clean);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(&clean);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("download");
    let ext = path.extension().and_then(|s| s.to_str());
    for n in 1..10_000 {
        let name = match ext {
            Some(ext) => format!("{stem} ({n}).{ext}"),
            None => format!("{stem} ({n})"),
        };
        let candidate = dir.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}-{}.download", now_unix()))
}

pub fn sanitize_filename(name: &str) -> String {
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim()
        .trim_matches('.');
    let mut out: String = base
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    if out.is_empty() {
        out = "download".into();
    }
    // Keep names comfortably under the Windows path limit.
    if out.len() > 160 {
        out.truncate(160);
    }
    out
}

/// File name suggested by a download URL when the browser hasn't supplied one.
pub fn filename_from_url(address: &str) -> String {
    if let Ok(url) = url::Url::parse(address) {
        if let Some(seg) = url.path_segments().and_then(|mut s| s.next_back()) {
            if !seg.is_empty() {
                return sanitize_filename(&percent_decode_light(seg));
            }
        }
    }
    "download".into()
}

fn percent_decode_light(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("search-store-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn prefs_round_trip_and_defaults_for_missing_fields() {
        let dir = temp_dir("prefs");
        let store = Store {
            dir: dir.clone(),
            webview_dir: dir.join("wv"),
            downloads_dir: dir.join("dl"),

            extensions_dir: dir.join("ext"),

            filters_dir: dir.join("filters"),
        };
        let mut prefs = store.load_prefs();
        assert!(prefs.adblock);
        assert_eq!(prefs.theme, ThemePref::System);
        prefs.theme = ThemePref::Dark;
        prefs.engine = SearchEngine::Brave;
        prefs.shield_paused.push("example.com".into());
        store.save_prefs(&prefs);
        let again = store.load_prefs();
        assert_eq!(again.theme, ThemePref::Dark);
        assert_eq!(again.engine, SearchEngine::Brave);
        assert_eq!(again.shield_paused, vec!["example.com"]);

        // A file from an older version with only one field still loads with defaults.
        fs::write(dir.join("prefs.json"), r#"{"theme":"light"}"#).unwrap();
        let old = store.load_prefs();
        assert_eq!(old.theme, ThemePref::Light);
        assert!(old.restore_session);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_files_fall_back_to_empty_values() {
        let dir = temp_dir("corrupt");
        fs::write(dir.join("bookmarks.json"), "{ not json").unwrap();
        fs::write(dir.join("history.json"), "[]").unwrap();
        let store = Store {
            dir: dir.clone(),
            webview_dir: dir.join("wv"),
            downloads_dir: dir.join("dl"),

            extensions_dir: dir.join("ext"),

            filters_dir: dir.join("filters"),
        };
        assert!(store.load_bookmarks().is_empty());
        assert!(store.load_history().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bookmarks_and_session_survive_a_save() {
        let dir = temp_dir("lists");
        let store = Store {
            dir: dir.clone(),
            webview_dir: dir.join("wv"),
            downloads_dir: dir.join("dl"),

            extensions_dir: dir.join("ext"),

            filters_dir: dir.join("filters"),
        };
        let books = vec![Bookmark {
            id: 1,
            url: "https://example.com/".into(),
            title: "Example".into(),
            added_at: 42,
            folder_id: Some(7),
            tags: vec!["docs".into(), "rust".into()],
        }];
        store.save_bookmarks(&books);
        assert_eq!(store.load_bookmarks(), books);
        // A bookmark saved before folders existed loads at the top level.
        fs::write(
            dir.join("bookmarks.json"),
            r#"[{"id":3,"url":"https://old.test/","title":"Old","added_at":1}]"#,
        )
        .unwrap();
        let old = store.load_bookmarks();
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].folder_id, None);
        store.save_bookmarks(&books);
        let folders = vec![
            Folder { id: 7, name: "Dev".into(), parent_id: None },
            Folder { id: 8, name: "Rust".into(), parent_id: Some(7) },
        ];
        store.save_folders(&folders);
        assert_eq!(store.load_folders(), folders);
        let mut meta = ExtensionMeta::default();
        meta.by_folder.insert(
            "Dev tools".into(),
            ExtensionRecord { store_id: "abcdefghijklmnopabcdefghijklmnop".into(), version: "1.2".into() },
        );
        store.save_extension_meta(&meta);
        assert_eq!(store.load_extension_meta(), meta);
        let session = SessionData {
            tabs: vec![SessionTab {
                url: "https://example.com/".into(),
                title: "Example".into(),
                pinned: true,
                panes: vec![
                    SessionPane { url: "https://example.com/".into(), title: "Example".into() },
                    SessionPane { url: "https://docs.rs/".into(), title: "docs.rs".into() },
                ],
                focused: 1,
                layout: Some(SessionPaneNode::Split {
                    dir: SessionSplitDir::Row,
                    ratio: 0.3,
                    first: Box::new(SessionPaneNode::Leaf { index: 0 }),
                    second: Box::new(SessionPaneNode::Leaf { index: 1 }),
                }),
                space: 1,
                group: 4,
                window: 2,
            }],
            active: 0,
            closed: vec![],
            spaces: vec![SessionSpace { id: 1, name: "main".into() }],
            active_space: 1,
            groups: vec![SessionGroup {
                id: 4,
                space: 1,
                name: "docs".into(),
                color: 2,
                collapsed: true,
                parent: 0,
            }],
            windows: vec![SessionWindow {
                id: 2,
                x: 120.0,
                y: 80.0,
                active: 9,
                active_space: 1,
            }],
        };
        store.save_session(&session);
        assert_eq!(store.load_session(), session);

        // A session written by an older build has no pane list at all.
        fs::write(
            dir.join("session.json"),
            r#"{"tabs":[{"url":"https://old.test/","title":"Old","pinned":false}],"active":0,"closed":[]}"#,
        )
        .unwrap();
        let old = store.load_session();
        assert_eq!(old.tabs.len(), 1);
        assert_eq!(old.tabs[0].url, "https://old.test/");
        assert!(old.tabs[0].panes.is_empty());
        assert_eq!(old.tabs[0].focused, 0);
        assert_eq!(old.tabs[0].group, 0, "an old tab is in no group");
        assert_eq!(old.tabs[0].window, 0, "an old tab is in the main window");
        assert!(old.spaces.is_empty());
        assert_eq!(old.active_space, 0);
        assert!(old.groups.is_empty());
        assert!(old.windows.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unique_download_names_do_not_clobber() {
        let dir = temp_dir("downloads");
        assert_eq!(unique_download_path(&dir, "file.zip"), dir.join("file.zip"));
        fs::write(dir.join("file.zip"), "x").unwrap();
        assert_eq!(unique_download_path(&dir, "file.zip"), dir.join("file (1).zip"));
        fs::write(dir.join("file (1).zip"), "x").unwrap();
        assert_eq!(unique_download_path(&dir, "file.zip"), dir.join("file (2).zip"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn filenames_are_sanitized() {
        assert_eq!(sanitize_filename("../../evil.txt"), "evil.txt");
        assert_eq!(sanitize_filename("a:b?.txt"), "a_b_.txt");
        assert_eq!(sanitize_filename(""), "download");
        assert_eq!(sanitize_filename("report%20final.pdf"), "report%20final.pdf");
        assert_eq!(sanitize_filename("invoice.pdf"), "invoice.pdf");
        assert_eq!(filename_from_url("https://example.com/a/My%20File.pdf?x=1"), "My File.pdf");
        assert_eq!(filename_from_url("https://example.com/"), "download");
    }

    #[test]
    fn restorable_addresses_exclude_private_blank_and_scripts() {
        assert!(is_restorable_address("https://example.com/"));
        assert!(!is_restorable_address(""));
        assert!(!is_restorable_address("about:blank"));
        assert!(!is_restorable_address("javascript:alert(1)"));
    }
}
