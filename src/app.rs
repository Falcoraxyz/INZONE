//! The browser's state and the things it does: tabs, webviews, shortcuts,
//! persistence. Drawing lives in the sibling `ui` modules.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Key, Modifiers, Pos2, Rect, ViewportCommand, pos2};
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle};
use serde_json::Value;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{
    NewWindowResponse, PageLoadEvent, Rect as WvRect, Theme as WvTheme, WebContext, WebView,
    WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
};

use crate::control;
use crate::extensions::{self, ExtensionInfo};
use crate::keys;
use crate::logic::{self, Resolved, SearchEngine, is_loadable};
use crate::netblock::Blocker;
use crate::scripts;
use crate::update;
use crate::store::{
    self, now_unix, unique_download_path, Bookmark, DownloadRecord, Folder, HiddenRule,
    HistoryEntry, Prefs, SessionData, SessionTab, Store, ThemePref,
};
use crate::theme::{self, Palette};
use crate::widgets::Icon;

pub const APP_NAME: &str = "INZONE";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MAX_SUGGESTIONS: usize = 8;
pub const HISTORY_LIMIT: usize = 5000;
/// Below this width the window is laid out like a phone: the column folds
/// to its rail and, when opened, takes the whole screen instead of a slice.
pub const COMPACT_W: f32 = 640.0;
/// Windows beside the main one, at most.
pub const MAX_EXTRA_WINDOWS: usize = 4;

/// A bare native window handle, which wry accepts as a webview's parent. It
/// lets a page live in any window of this process, not just the main one.
#[derive(Clone, Copy)]
pub struct RawHwnd(pub isize);

impl HasWindowHandle for RawHwnd {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, HandleError> {
        let hwnd = std::num::NonZeroIsize::new(self.0).ok_or(HandleError::NotSupported)?;
        let raw = RawWindowHandle::Win32(Win32WindowHandle::new(hwnd));
        // Safety: the handle belongs to a live window of this process, and is
        // only used for the length of the borrow.
        unsafe { Ok(raw_window_handle::WindowHandle::borrow_raw(raw)) }
    }
}

/// The native window carrying this title, if Windows has made it yet. Extra
/// windows are given a title of their own so they can be found again.
fn find_window(title: &str) -> Option<isize> {
    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    // Safety: a NUL-terminated wide string, read only.
    let hwnd = unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) };
    (hwnd != 0).then_some(hwnd)
}

#[link(name = "user32")]
unsafe extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> isize;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    None,
    Menu,
    Bookmarks,
    History,
    Downloads,
    Settings,
    HiddenHere,
    Extensions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FieldMode {
    #[default]
    NewTab,
    OverPage,
    TabSwitch,
}

#[derive(Debug, Clone)]
pub enum SuggestionAction {
    Navigate(String),
    SwitchTab(u64),
    /// A palette command, by the id `logic::COMMANDS` gives it.
    Command(&'static str),
}

/// What a palette command does. Kept apart from the menu's own actions so the
/// palette can be tested without a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteAct {
    NewTab,
    NewPrivate,
    CloseTab,
    ReopenTab,
    DuplicateTab,
    PinTab,
    Reload,
    Back,
    Forward,
    Find,
    Reading,
    FloatVideo,
    Hide,
    Hidden,
    Bookmark,
    Bookmarks,
    History,
    Downloads,
    Settings,
    ThemeLight,
    ThemeDark,
    ThemeSystem,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleSidebar,
    DownloadsFolder,
    CopyAddress,
    InstallUpdate,
    NewSpace,
    NextSpace,
    CloseSpace,
    ImportBookmarks,
    ExportBookmarks,
    ReloadFilters,
    UpdateFilterLists,
    MusicView,
    MusicCard,
    InstallExtension,
    UpdateExtensions,
    Extensions,
    PrintPage,
    ToggleFullscreen,
}

pub fn palette_action(id: &str) -> Option<PaletteAct> {
    Some(match id {
        "new-tab" => PaletteAct::NewTab,
        "new-private" => PaletteAct::NewPrivate,
        "close-tab" => PaletteAct::CloseTab,
        "reopen-tab" => PaletteAct::ReopenTab,
        "duplicate-tab" => PaletteAct::DuplicateTab,
        "pin-tab" => PaletteAct::PinTab,
        "reload" => PaletteAct::Reload,
        "back" => PaletteAct::Back,
        "forward" => PaletteAct::Forward,
        "find" => PaletteAct::Find,
        "reading" => PaletteAct::Reading,
        "float-video" => PaletteAct::FloatVideo,
        "hide" => PaletteAct::Hide,
        "hidden" => PaletteAct::Hidden,
        "bookmark" => PaletteAct::Bookmark,
        "bookmarks" => PaletteAct::Bookmarks,
        "history" => PaletteAct::History,
        "downloads" => PaletteAct::Downloads,
        "settings" => PaletteAct::Settings,
        "theme-light" => PaletteAct::ThemeLight,
        "theme-dark" => PaletteAct::ThemeDark,
        "theme-system" => PaletteAct::ThemeSystem,
        "zoom-in" => PaletteAct::ZoomIn,
        "zoom-out" => PaletteAct::ZoomOut,
        "zoom-reset" => PaletteAct::ZoomReset,
        "toggle-sidebar" => PaletteAct::ToggleSidebar,
        "downloads-folder" => PaletteAct::DownloadsFolder,
        "copy-address" => PaletteAct::CopyAddress,
        "install-update" => PaletteAct::InstallUpdate,
        "new-workspace" => PaletteAct::NewSpace,
        "next-workspace" => PaletteAct::NextSpace,
        "close-workspace" => PaletteAct::CloseSpace,
        "import-bookmarks" => PaletteAct::ImportBookmarks,
        "export-bookmarks" => PaletteAct::ExportBookmarks,
        "reload-filters" => PaletteAct::ReloadFilters,
        "update-filter-lists" => PaletteAct::UpdateFilterLists,
        "music-view" => PaletteAct::MusicView,
        "music-card" => PaletteAct::MusicCard,
        "install-extension" => PaletteAct::InstallExtension,
        "update-extensions" => PaletteAct::UpdateExtensions,
        "extensions" => PaletteAct::Extensions,
        "print-page" => PaletteAct::PrintPage,
        "toggle-fullscreen" => PaletteAct::ToggleFullscreen,
        _ => return None,
    })
}

#[derive(Debug, Clone)]
pub struct Suggestion {
    pub title: String,
    pub detail: String,
    pub icon: Icon,
    pub action: SuggestionAction,
}

/// A tool a page registered through WebMCP (`navigator.modelContext`).
#[derive(Debug, Clone, serde::Deserialize)]
pub struct PageTool {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, rename = "inputSchema")]
    pub schema: Value,
}

/// One page in a tab. A tab with several panes shows several pages at once,
/// side by side, each with its own WebView2.
pub struct Pane {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub loading: bool,
    pub reading: bool,
    pub zoom: f64,
    pub webview: Option<WebView>,
    /// Rules added while this is a private tab, kept only in this pane.
    pub local_hidden: Vec<String>,
    /// Network-level ad and tracker blocking for this pane, and its count.
    pub blocker: Blocker,
    /// The site this pane shows, kept where the request handler can read it.
    pub page_host: Arc<std::sync::Mutex<String>>,
    /// Whether it is making sound, and whether it is muted (WebView2's state).
    pub playing_audio: bool,
    pub muted: bool,
}

impl Pane {
    fn new(id: u64) -> Self {
        Self {
            id,
            title: "New Tab".into(),
            url: String::new(),
            loading: false,
            reading: false,
            zoom: 1.0,
            webview: None,
            local_hidden: Vec::new(),
            blocker: Blocker::new(true),
            page_host: Arc::new(std::sync::Mutex::new(String::new())),

            playing_audio: false,

            muted: false,
        }
    }

    fn restored(id: u64, url: &str, title: &str) -> Self {
        Self {
            id,
            title: if title.trim().is_empty() {
                logic::title_from_url(url)
            } else {
                title.to_string()
            },
            url: url.to_string(),
            loading: true,
            reading: false,
            zoom: 1.0,
            webview: None,
            local_hidden: Vec::new(),
            blocker: Blocker::new(true),
            page_host: Arc::new(std::sync::Mutex::new(String::new())),

            playing_audio: false,

            muted: false,
        }
    }

    pub fn is_blank(&self) -> bool {
        self.url.is_empty() && self.webview.is_none()
    }

    pub fn host(&self) -> Option<String> {
        logic::host_of(&self.url)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDir {
    /// Side by side.
    Row,
    /// Stacked.
    Column,
}

/// How a tab's panes share its area: a binary tree whose leaves hold pane
/// ids, so splits can nest in any direction.
#[derive(Debug, Clone)]
pub enum PaneNode {
    Leaf(u64),
    Split {
        dir: SplitDir,
        ratio: f32,
        first: Box<PaneNode>,
        second: Box<PaneNode>,
    },
}

pub const MAX_PANES: usize = 4;

/// A divider share saved by an older build (or a corrupt file) falls back to
/// half.
pub fn sanitize_ratio(r: f32) -> f32 {
    if r.is_finite() && r > 0.01 && r < 0.99 {
        r.clamp(0.15, 0.85)
    } else {
        0.5
    }
}

impl PaneNode {
    fn collect_leaves(&self, out: &mut Vec<u64>) {
        match self {
            PaneNode::Leaf(id) => out.push(*id),
            PaneNode::Split { first, second, .. } => {
                first.collect_leaves(out);
                second.collect_leaves(out);
            }
        }
    }

    /// The pane ids under this node, in visual order (left/top first).
    pub fn leaves(&self) -> Vec<u64> {
        let mut out = Vec::new();
        self.collect_leaves(&mut out);
        out
    }

}

pub struct Tab {
    pub id: u64,
    pub pinned: bool,
    pub private: bool,
    /// At least one, at most `MAX_PANES`.
    pub panes: Vec<Pane>,
    /// The pane with the keyboard.
    pub focused: u64,
    /// How the panes share the area.
    pub layout: PaneNode,
    /// The workspace this tab belongs to.
    pub space: u64,
    /// The tab group it is in, if any.
    pub group: Option<u64>,
    /// The window whose native surface shows its pages (0 is the main one).
    pub window: u64,
}

impl Tab {
    pub fn focused(&self) -> &Pane {
        self.panes
            .iter()
            .find(|p| p.id == self.focused)
            .unwrap_or(&self.panes[0])
    }

    pub fn focused_mut(&mut self) -> &mut Pane {
        let idx = self.focus_index();
        &mut self.panes[idx]
    }

    /// Where the focused pane sits in `panes`.
    pub fn focus_index(&self) -> usize {
        self.panes
            .iter()
            .position(|p| p.id == self.focused)
            .unwrap_or(0)
    }

    /// Whether the pane at this index has the keyboard.
    pub fn is_focused_at(&self, index: usize) -> bool {
        self.focus_index() == index
    }

    /// Add a pane beside the focused one; it takes the keyboard. False at
    /// the cap.
    pub fn split(&mut self, dir: SplitDir, new_pane: Pane) -> bool {
        if self.panes.len() >= MAX_PANES {
            return false;
        }
        let target = self.focused;
        let at = self.focus_index() + 1;
        let new_id = new_pane.id;
        self.panes.insert(at, new_pane);
        if !split_leaf(&mut self.layout, target, new_id, dir) {
            // The layout and the list disagree: start a simple one over.
            let ids: Vec<u64> = self.panes.iter().map(|p| p.id).collect();
            self.layout = default_layout(&ids);
        }
        self.focused = new_id;
        true
    }

    /// Close the focused pane; the one that takes its place gets the
    /// keyboard. Returns the removed pane, or None when it was the last one
    /// (the whole tab goes instead).
    pub fn close_focused(&mut self) -> Option<Pane> {
        if self.panes.len() <= 1 {
            return None;
        }
        let idx = self.focus_index();
        let id = self.panes[idx].id;
        let removed = self.panes.remove(idx);
        remove_leaf(&mut self.layout, id);
        let leaves = self.layout.leaves();
        self.focused = leaves
            .get(idx.min(leaves.len().saturating_sub(1)))
            .copied()
            .unwrap_or(self.panes[0].id);
        Some(removed)
    }

    /// Move the keyboard to the pane in a direction, by where they are.
    pub fn focus_dir(&mut self, dir: FocusDir, area: Rect) -> bool {
        let rects = layout_rects(&self.layout, area, PANE_GAP);
        match neighbor(&rects, self.focused, dir) {
            Some(next) => {
                self.focused = next;
                true
            }
            None => false,
        }
    }

    pub fn title(&self) -> &str {
        &self.focused().title
    }

    pub fn url(&self) -> &str {
        &self.focused().url
    }

    pub fn is_blank(&self) -> bool {
        self.focused().is_blank()
    }

    pub fn host(&self) -> Option<String> {
        self.focused().host()
    }

    pub fn webview(&self) -> Option<&WebView> {
        self.focused().webview.as_ref()
    }

}

#[derive(Debug, Clone)]
pub struct ClosedTab {
    pub url: String,
    pub title: String,
    pub pinned: bool,
}

/// What a tab row shows about sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioMark {
    None,
    Playing,
    Muted,
}

pub fn audio_mark(playing: bool, muted: bool) -> AudioMark {
    if muted {
        AudioMark::Muted
    } else if playing {
        AudioMark::Playing
    } else {
        AudioMark::None
    }
}

/// A workspace: a named group of tabs, herdr's top level.
#[derive(Debug, Clone)]
pub struct Space {
    pub id: u64,
    pub name: String,
}

/// A named, coloured group of tabs inside one workspace. Collapsed groups
/// keep their tabs out of the column.
#[derive(Debug, Clone)]
pub struct Group {
    pub id: u64,
    pub space: u64,
    pub name: String,
    /// Index into the palette's group colours.
    pub color: usize,
    pub collapsed: bool,
    /// The group it sits inside, if any.
    pub parent: Option<u64>,
}

/// A bookmark being edited in the panel: what it is now, and the tags as
/// typed (comma separated).
#[derive(Debug, Clone)]
pub struct BookmarkEdit {
    pub id: u64,
    pub title: String,
    pub folder: Option<u64>,
    pub tags: String,
}

/// What a context menu was opened on, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuTarget {
    Tab(u64),
    Space(u64),
    Group(u64),
}

#[derive(Debug, Clone, Copy)]
pub struct ContextMenu {
    pub target: MenuTarget,
    pub pos: Pos2,
}

/// The actions a context menu can offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CtxAct {
    NewTab,
    DuplicateTab,
    TogglePin,
    MoveSpace,
    CloseTab,
    NewSpace,
    RenameSpace,
    CloseSpace,
    NewGroup,
    RemoveGroup,
    ToggleGroup,
    RenameGroup,
    GroupColor,
    Ungroup,
    MoveOutGroup,
    NewWindow,
}

/// The rows of the menu for a target, as (action, label, key hint). Pure, so
/// what is offered where is tested without a window.
pub fn context_rows(
    target: MenuTarget,
    pinned: bool,
    space_count: usize,
    grouped: bool,
    nested: bool,
) -> Vec<(CtxAct, &'static str, &'static str)> {
    match target {
        MenuTarget::Tab(_) => {
            let mut rows = vec![
                (CtxAct::NewTab, crate::i18n::tr("New tab"), "ctrl+t"),
                (CtxAct::DuplicateTab, crate::i18n::tr("Duplicate tab"), "ctrl+d"),
                (
                    CtxAct::TogglePin,
                    if pinned {
                        crate::i18n::tr("Unpin tab")
                    } else {
                        crate::i18n::tr("Pin tab")
                    },
                    "",
                ),
            ];
            if grouped {
                rows.push((CtxAct::RemoveGroup, crate::i18n::tr("Remove from group"), ""));
            } else {
                rows.push((CtxAct::NewGroup, crate::i18n::tr("New tab group"), ""));
            }
            if space_count > 1 {
                rows.push((CtxAct::MoveSpace, crate::i18n::tr("Move to next workspace"), ""));
            }
            rows.push((CtxAct::NewWindow, crate::i18n::tr("Open in new window"), ""));
            rows.push((CtxAct::CloseTab, crate::i18n::tr("Close tab"), "ctrl+w"));
            rows
        }
        MenuTarget::Space(_) => {
            let mut rows = vec![
                (CtxAct::NewSpace, crate::i18n::tr("New workspace"), ""),
                (CtxAct::RenameSpace, crate::i18n::tr("Rename workspace"), ""),
            ];
            if space_count > 1 {
                rows.push((CtxAct::CloseSpace, crate::i18n::tr("Close workspace"), ""));
            }
            rows
        }
        MenuTarget::Group(_) => {
            let mut rows = vec![
                (CtxAct::ToggleGroup, crate::i18n::tr("Collapse or expand"), ""),
                (CtxAct::RenameGroup, crate::i18n::tr("Rename group"), ""),
                (CtxAct::GroupColor, crate::i18n::tr("Change colour"), ""),
                (CtxAct::Ungroup, crate::i18n::tr("Ungroup tabs"), ""),
            ];
            if nested {
                rows.push((CtxAct::MoveOutGroup, crate::i18n::tr("Move out of group"), ""));
            }
            rows
        }
    }
}

/// The colour of a tab group, by index, from the palette's accents.
pub fn group_color(pal: &Palette, index: usize) -> egui::Color32 {
    match index % 6 {
        0 => pal.accent,
        1 => pal.mauve,
        2 => pal.warning,
        3 => pal.safe,
        4 => pal.danger,
        _ => pal.ink,
    }
}

/// Apply a typed name to a group; a blank field keeps the old name. True
/// when the group was found and renamed.
pub fn apply_group_name(groups: &mut [Group], id: u64, text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    match groups.iter_mut().find(|g| g.id == id) {
        Some(g) => {
            g.name = trimmed.to_string();
            true
        }
        None => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiEvent {
    Shortcut(String),
    Title(u64, String),
    LoadStarted(u64, String),
    LoadFinished(u64, String),
    NewWindow(String),
    /// A pointer press or focus inside the page, from this pane.
    PagePointer(u64),
    PageFocus(u64),
    HidePicked(String),
    HideCancel,
    FindResult { pane: u64, current: i64, total: i64 },
    ReaderResult { pane: u64, ok: bool, error: String },
    /// Picture-in-picture was asked for: did it work, and was it to close it.
    Pip { ok: bool, off: bool },
    /// The store page started a CRX download: install that extension instead.
    StoreExtension { id: String },
    DownloadStarted { url: String, filename: String, path: String, private: bool },
    DownloadCompleted { url: String, path: Option<String>, success: bool, private: bool },
    /// A live download operation was created, by its id.
    DownloadOperation { url: String, op: u64 },
    DownloadProgress { op: u64, received: i64, total: i64 },
    DownloadState { op: u64, done: bool },
    /// The sound of a page, for the music view: its spectrum bands (0..255).
    Music { pane: u64, bars: Vec<u8> },
    /// What the player says it is doing, in percent where it has a scale.
    MusicState { paused: bool, rate_pct: u32, volume_pct: u32, muted: bool },
    MusicError(String),
    /// The in-page player card was shown or hidden.
    MusicCard(bool),
    /// A page's WebMCP tool list changed, as JSON.
    PageTools { pane: u64, tools: String },
    /// A page's WebMCP tool answered.
    WebMcpResult { id: u64, ok: bool, result: String, error: String },
}

#[derive(Default)]
pub struct Bus {
    pub events: VecDeque<UiEvent>,
}

/// What a round of extension updates did.
pub struct ExtensionUpdate {
    pub checked: usize,
    pub updated: usize,
    pub errors: usize,
    /// (folder, new version) for each extension that was replaced.
    pub versions: Vec<(String, String)>,
}

/// Which installed extensions came from the Store and can be checked, as
/// (folder, Store id, installed version). Folders that are gone, and ones
/// added by hand, are left out.
fn update_plan(
    meta: &store::ExtensionMeta,
    installed: &[ExtensionInfo],
) -> Vec<(String, String, String)> {
    meta.by_folder
        .iter()
        .filter(|(folder, rec)| {
            !rec.store_id.is_empty() && installed.iter().any(|e| &e.id == *folder)
        })
        .map(|(folder, rec)| (folder.clone(), rec.store_id.clone(), rec.version.clone()))
        .collect()
}

/// A request from an agent, with the channel its answer goes back on.
pub struct ControlCall {
    pub request: control::Request,
    pub reply: std::sync::mpsc::Sender<control::Response>,
}

/// A per-run secret for the control socket. The real gate is the prompt; this
/// keeps other machines and accidental connections out.
fn control_token() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let mut h: u64 = nanos ^ (pid << 32) ^ 0x9e37_79b9_7f4a_7c15;
    let mut out = String::new();
    for _ in 0..4 {
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        out.push_str(&format!("{h:016x}"));
    }
    out
}

/// One agent connection: check the token, then answer requests one by one,
/// handing each to the window and waiting for its reply.
fn serve_control(
    stream: std::net::TcpStream,
    token: String,
    tx: std::sync::mpsc::Sender<ControlCall>,
    ctx: egui::Context,
) {
    use std::io::{BufRead, BufReader, Write};
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_half);
    let mut writer = stream;
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    if !control::token_ok(line.trim(), &token) {
        let _ = writeln!(
            writer,
            "{}",
            control::encode_line(&control::Response::err("bad token")).trim_end()
        );
        return;
    }
    loop {
        line.clear();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let response = match control::decode_request(&line) {
            Ok(request) => {
                let (reply, answer) = std::sync::mpsc::channel();
                if tx.send(ControlCall { request, reply }).is_err() {
                    return;
                }
                ctx.request_repaint();
                answer
                    .recv_timeout(Duration::from_secs(120))
                    .unwrap_or_else(|_| control::Response::err("the browser didn't answer"))
            }
            Err(err) => control::Response::err(err),
        };
        if writeln!(writer, "{}", control::encode_line(&response).trim_end()).is_err() {
            break;
        }
    }
}

pub fn push_event(bus: &Rc<RefCell<Bus>>, ctx: &egui::Context, event: UiEvent) {
    if let Ok(mut bus) = bus.try_borrow_mut() {
        bus.events.push_back(event);
    }
    ctx.request_repaint();
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub text: String,
    pub icon: Icon,
    pub born: Instant,
    pub until: Instant,
}

#[derive(Default)]
pub struct FieldState {
    pub open: bool,
    pub tab_switch: bool,
    pub text: String,
    pub picked: usize,
    pub select_all: bool,
    pub focus_pending: bool,
    pub last_text: String,
    pub last_mode: Option<FieldMode>,
    pub suggestions: Vec<Suggestion>,
}

#[derive(Default)]
pub struct FindState {
    pub open: bool,
    pub query: String,
    pub current: i64,
    pub total: i64,
    pub focus_pending: bool,
    pub select_all: bool,
    pub last_sent: String,
}

#[derive(Default)]
pub struct HideState {
    pub active: bool,
}

/// What one window is showing and how. These are the App fields that differ
/// between windows; they are swapped in while a window draws and out after.
pub struct WindowState {
    /// The tab in front, by id (indices move as tabs are added and closed).
    pub active_id: u64,
    pub active_space: u64,
    pub renaming_space: Option<(u64, String)>,
    pub renaming_group: Option<(u64, String)>,
    pub group_rename_focus: bool,
    pub space_row_rects: Vec<(u64, Rect)>,
    pub group_row_rects: Vec<(u64, Rect)>,
    pub tab_row_centers: Vec<(u64, f32)>,
    pub context_menu: Option<ContextMenu>,
    pub drag_space: Option<u64>,
    pub drag_tab: Option<u64>,
    pub drag_group: Option<u64>,
    pub bookmark_folder: Option<u64>,
    pub editing_bookmark: Option<BookmarkEdit>,
    pub renaming_folder: Option<(u64, String)>,
    pub rename_focus: bool,
    pub panel: Panel,
    pub panel_query: String,
    pub panel_query_focus_pending: bool,
    pub confirm_clear_history: bool,
    pub confirm_clear_data: bool,
    pub field: FieldState,
    pub find: FindState,
    pub hide: HideState,
    pub toast: Option<Toast>,
    pub last_web_area: Option<Rect>,
    pub web_shown: Vec<(u64, Rect)>,
    pub pending_focus_webview: bool,
    pub scroll_active_into_view: bool,
    pub engine_query: String,
    pub engine_suggestions: Vec<String>,
    pub suggest_requested: Option<String>,
    pub suggest_rx: Option<std::sync::mpsc::Receiver<(String, Vec<String>)>>,
    pub suggest_changed_at: Instant,
    pub suggest_cache: logic::SuggestCache,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            active_id: 0,
            active_space: 0,
            renaming_space: None,
            renaming_group: None,
            group_rename_focus: false,
            space_row_rects: Vec::new(),
            group_row_rects: Vec::new(),
            tab_row_centers: Vec::new(),
            context_menu: None,
            drag_space: None,
            drag_tab: None,
            drag_group: None,
            bookmark_folder: None,
            editing_bookmark: None,
            renaming_folder: None,
            rename_focus: false,
            panel: Panel::None,
            panel_query: String::new(),
            panel_query_focus_pending: false,
            confirm_clear_history: false,
            confirm_clear_data: false,
            field: FieldState::default(),
            find: FindState::default(),
            hide: HideState::default(),
            toast: None,
            last_web_area: None,
            web_shown: Vec::new(),
            pending_focus_webview: false,
            scroll_active_into_view: false,
            engine_query: String::new(),
            engine_suggestions: Vec::new(),
            suggest_requested: None,
            suggest_rx: None,
            suggest_changed_at: Instant::now(),
            suggest_cache: logic::SuggestCache::default(),
        }
    }
}

impl WindowState {
    /// Move the live per-window fields into a state (the live fields are left
    /// at their defaults; `put_into` always follows).
    fn take_from(app: &mut App) -> Self {
        Self {
            active_id: app.tabs.get(app.active).map(|t| t.id).unwrap_or(0),
            active_space: app.active_space,
            renaming_space: app.renaming_space.take(),
            renaming_group: app.renaming_group.take(),
            group_rename_focus: app.group_rename_focus,
            space_row_rects: std::mem::take(&mut app.space_row_rects),
            group_row_rects: std::mem::take(&mut app.group_row_rects),
            tab_row_centers: std::mem::take(&mut app.tab_row_centers),
            context_menu: app.context_menu.take(),
            drag_space: app.drag_space.take(),
            drag_tab: app.drag_tab.take(),
            drag_group: app.drag_group.take(),
            bookmark_folder: app.bookmark_folder.take(),
            editing_bookmark: app.editing_bookmark.take(),
            renaming_folder: app.renaming_folder.take(),
            rename_focus: app.rename_focus,
            panel: app.panel,
            panel_query: std::mem::take(&mut app.panel_query),
            panel_query_focus_pending: app.panel_query_focus_pending,
            confirm_clear_history: app.confirm_clear_history,
            confirm_clear_data: app.confirm_clear_data,
            field: std::mem::take(&mut app.field),
            find: std::mem::take(&mut app.find),
            hide: std::mem::take(&mut app.hide),
            toast: app.toast.take(),
            last_web_area: app.last_web_area.take(),
            web_shown: std::mem::take(&mut app.web_shown),
            pending_focus_webview: app.pending_focus_webview,
            scroll_active_into_view: app.scroll_active_into_view,
            engine_query: std::mem::take(&mut app.engine_query),
            engine_suggestions: std::mem::take(&mut app.engine_suggestions),
            suggest_requested: app.suggest_requested.take(),
            suggest_rx: app.suggest_rx.take(),
            suggest_changed_at: app.suggest_changed_at,
            suggest_cache: std::mem::take(&mut app.suggest_cache),
        }
    }

    /// Put a state back into the live fields.
    fn put_into(self, app: &mut App) {
        app.active = app.tab_index_by_id(self.active_id).unwrap_or(0);
        app.active_space = self.active_space;
        app.renaming_space = self.renaming_space;
        app.renaming_group = self.renaming_group;
        app.group_rename_focus = self.group_rename_focus;
        app.space_row_rects = self.space_row_rects;
        app.group_row_rects = self.group_row_rects;
        app.tab_row_centers = self.tab_row_centers;
        app.context_menu = self.context_menu;
        app.drag_space = self.drag_space;
        app.drag_tab = self.drag_tab;
        app.drag_group = self.drag_group;
        app.bookmark_folder = self.bookmark_folder;
        app.editing_bookmark = self.editing_bookmark;
        app.renaming_folder = self.renaming_folder;
        app.rename_focus = self.rename_focus;
        app.panel = self.panel;
        app.panel_query = self.panel_query;
        app.panel_query_focus_pending = self.panel_query_focus_pending;
        app.confirm_clear_history = self.confirm_clear_history;
        app.confirm_clear_data = self.confirm_clear_data;
        app.field = self.field;
        app.find = self.find;
        app.hide = self.hide;
        app.toast = self.toast;
        app.last_web_area = self.last_web_area;
        app.web_shown = self.web_shown;
        app.pending_focus_webview = self.pending_focus_webview;
        app.scroll_active_into_view = self.scroll_active_into_view;
        app.engine_query = self.engine_query;
        app.engine_suggestions = self.engine_suggestions;
        app.suggest_requested = self.suggest_requested;
        app.suggest_rx = self.suggest_rx;
        app.suggest_changed_at = self.suggest_changed_at;
        app.suggest_cache = self.suggest_cache;
    }
}

/// A native window beside the main one.
pub struct ExtraWindow {
    pub id: u64,
    /// Where the window is on screen, in points, fixed at creation.
    pub position: [f32; 2],
    /// The native handle, once Windows has made the window.
    pub hwnd: Option<isize>,
}

/// Chrome's extension popup bounds: big enough for a panel, small enough to
/// sit beside the page it belongs to.
pub const POPUP_MIN_W: f32 = 120.0;
pub const POPUP_MIN_H: f32 = 80.0;
pub const POPUP_MAX_W: f32 = 800.0;
pub const POPUP_MAX_H: f32 = 600.0;
pub const POPUP_INITIAL_W: f32 = 360.0;
pub const POPUP_INITIAL_H: f32 = 480.0;

/// A small top-level window showing one extension's popup page. It is not a
/// tab: it has no sidebar or toolbars, moves like any other window, and fits
/// itself to the page the extension draws.
pub struct ExtensionPopup {
    pub id: u64,
    pub folder: String,
    pub name: String,
    pub page: String,
    pub url: String,
    /// Where the window opens on screen, in points.
    pub position: [f32; 2],
    pub hwnd: Option<isize>,
    pub webview: Option<WebView>,
    /// The page reports its content size here from the injected script.
    pub measured: Arc<std::sync::Mutex<Option<(f32, f32)>>>,
    /// The size last asked of the viewport, so each change is sent once.
    pub applied_size: (f32, f32),
    /// The last webview bounds, so native resizing follows the window.
    pub last_bounds: Option<Rect>,
    /// Replaces the placeholder page once the extension has a runtime id.
    pub loading_page: bool,
    /// Set once the window has been placed; after that the user can move it.
    pub placed: bool,
}

/// Where an extension page should open once WebView2 names the extension.
#[derive(Clone)]
pub struct PendingExtensionOpen {
    pub folder: String,
    pub page: String,
    pub name: String,
    /// Some(id) for an extension popup window, None for a tab (options).
    pub popup_id: Option<u64>,
}

pub fn extension_popup_viewport_id(id: u64) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("inzone-extension-popup", id))
}

/// Fit a measured page size into the popup bounds Chrome uses.
pub fn clamp_popup_size(width: f32, height: f32) -> (f32, f32) {
    let w = if width.is_finite() && width > 0.0 { width } else { POPUP_INITIAL_W };
    let h = if height.is_finite() && height > 0.0 { height } else { POPUP_INITIAL_H };
    (
        w.ceil().clamp(POPUP_MIN_W, POPUP_MAX_W),
        h.ceil().clamp(POPUP_MIN_H, POPUP_MAX_H),
    )
}

/// Place a popup beside the sidebar, near the bottom-left where the extensions
/// button lives, keeping the whole window on the main window's screen.
pub fn popup_anchor(
    main_x: f32,
    main_y: f32,
    main_w: f32,
    main_h: f32,
    sidebar: f32,
    popup_w: f32,
    popup_h: f32,
) -> [f32; 2] {
    let x = (main_x + sidebar + 16.0)
        .min(main_x + main_w - popup_w - 8.0)
        .max(main_x + 8.0);
    let y = (main_y + main_h - popup_h - 56.0).max(main_y + 8.0);
    [x, y]
}

/// Store extensions whose manifest has no `"key"` yet get a folder-derived
/// id in WebView2, which some extensions reject. These are worth fetching
/// again once so their real Store id is stamped in. A missing repair marker
/// also forces a one-time reinstall so WebView2 re-registers with the real id.
fn extension_key_repairs(
    meta: &store::ExtensionMeta,
    root: &std::path::Path,
) -> Vec<(String, String)> {
    meta.by_folder
        .iter()
        .filter_map(|(folder, rec)| {
            if rec.store_id.is_empty() {
                return None;
            }
            let dir = root.join(folder);
            let text = std::fs::read_to_string(dir.join("manifest.json")).ok()?;
            let manifest: Value = serde_json::from_str(&text).ok()?;
            let has_key = manifest
                .get("key")
                .and_then(|v| v.as_str())
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            let marker = dir.join(".inzone-store-key-v2");
            let needs = !has_key || !marker.exists();
            needs.then(|| (folder.clone(), rec.store_id.clone()))
        })
        .collect()
}

/// The script a popup page gets before its own code: it measures the drawn
/// content (ignoring fixed overlays and the viewport itself) and tells the
/// browser whenever that changes, so the window can shrink or grow to fit.
pub const POPUP_MEASURE_SCRIPT: &str = r#"
(function () {
  function measure() {
    try {
      var body = document.body;
      if (!body) return;
      var de = document.documentElement;
      var num = function (v) { var n = parseFloat(v); return isFinite(n) ? n : 0; };
      var visible = function (el) {
        if (!el || el === body || el === de) return false;
        var tag = el.tagName;
        if (tag === 'SCRIPT' || tag === 'STYLE' || tag === 'LINK' || tag === 'META' || tag === 'TEMPLATE' || tag === 'HEAD') return false;
        var r = el.getBoundingClientRect();
        if (r.width <= 0 || r.height <= 0) return false;
        for (var p = el; p && p !== body; p = p.parentElement) {
          var cs = getComputedStyle(p);
          if (cs.display === 'none' || cs.visibility === 'hidden') return false;
          if (cs.position === 'fixed' || cs.position === 'sticky') return false;
        }
        return true;
      };
      var maxR = 0, maxB = 0;
      var use = function (el) {
        if (!visible(el)) return;
        var r = el.getBoundingClientRect();
        // Ignore viewport-filling wrappers; we want the content's own size.
        if (r.width >= window.innerWidth - 2 && r.height >= window.innerHeight - 2) return;
        var right = Math.max(r.right, el.scrollWidth, el.offsetWidth);
        var bottom = Math.max(r.bottom, el.scrollHeight, el.offsetHeight);
        if (right > maxR) maxR = right;
        if (bottom > maxB) maxB = bottom;
      };
      // Prefer the app root (common for extension popups), then body children.
      var app = body.querySelector('#app') || body.querySelector('[role="main"]') || body.firstElementChild;
      if (app) {
        use(app);
        var kids = app.querySelectorAll('*');
        for (var i = 0; i < kids.length && i < 400; i++) use(kids[i]);
      }
      if (maxR <= 0 || maxB <= 0) {
        var nodes = body.querySelectorAll('*');
        for (var i = 0; i < nodes.length && i < 600; i++) use(nodes[i]);
      }
      if (maxR <= 0 || maxB <= 0) {
        var r = body.getBoundingClientRect();
        maxR = r.width; maxB = r.height;
      }
      var bs = getComputedStyle(body);
      var w = Math.ceil(maxR + num(bs.marginRight));
      var h = Math.ceil(maxB + num(bs.marginBottom));
      if (w > 0 && h > 0 && window.ipc && window.ipc.postMessage) {
        window.ipc.postMessage(JSON.stringify({ type: 'inzone-popup-size', w: w, h: h }));
      }
    } catch (e) {}
  }
  function start() {
    measure();
    try {
      var ro = new ResizeObserver(function () { measure(); });
      if (document.documentElement) ro.observe(document.documentElement);
      if (document.body) ro.observe(document.body);
      var app = document.getElementById('app');
      if (app) ro.observe(app);
      if (document.body) {
        var mo = new MutationObserver(function () { measure(); });
        mo.observe(document.body, { childList: true, subtree: true, attributes: true, characterData: true });
      }
    } catch (e) {}
    setTimeout(measure, 150);
    setTimeout(measure, 600);
    setTimeout(measure, 1500);
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start);
  else start();
})();
"#;

pub struct App {
    pub window: Arc<winit::window::Window>,
    pub repaint: egui::Context,
    pub web_context: WebContext,
    pub bus: Rc<RefCell<Bus>>,

    pub store: Store,
    pub prefs: Prefs,
    pub pal: Palette,
    /// The ZONE mark, when the embedded artwork decoded.
    pub logo: Option<egui::TextureHandle>,
    pub last_theme_key: (ThemePref, bool),

    pub spaces: Vec<Space>,
    pub active_space: u64,
    pub next_space_id: u64,
    /// In a narrow window the column opens as a full screen of its own; this
    /// is that state, kept apart from the desktop preference.
    pub compact_open: bool,
    /// Windows beside the main one, and their UI state by id while not drawn.
    pub extra_windows: Vec<ExtraWindow>,
    /// Extension popup windows, sized to their content and not parts of tabs.
    pub extension_popups: Vec<ExtensionPopup>,
    pub next_popup_id: u64,
    pub window_states: HashMap<u64, WindowState>,
    /// The window being drawn; 0 is the main one.
    pub drawing_window: u64,
    /// Native handle of each window, by id.
    pub window_hwnds: HashMap<u64, isize>,
    pub next_window_id: u64,
    /// The workspace being renamed in the column, with the text so far.
    pub renaming_space: Option<(u64, String)>,
    /// Where each workspace row was drawn, for dropping a dragged tab on one.
    pub space_row_rects: Vec<(u64, Rect)>,
    pub groups: Vec<Group>,
    pub next_group_id: u64,
    /// The tab group being renamed in the column, with the text so far.
    pub renaming_group: Option<(u64, String)>,
    /// The group rename field was just made: take the keyboard once it has
    /// drawn.
    pub group_rename_focus: bool,
    /// Where each group header was drawn, for dropping a dragged tab on one.
    pub group_row_rects: Vec<(u64, Rect)>,
    /// The right-click menu, if one is open.
    pub context_menu: Option<ContextMenu>,
    /// A bookmark being dragged to another folder.
    pub dragging_bookmark: Option<u64>,
    /// The workspace being dragged to a new place in the list.
    pub drag_space: Option<u64>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub next_id: u64,
    pub next_pane_id: u64,
    /// The herdr-style prefix key (Ctrl+B) is armed until this moment.
    pub prefix: Option<Instant>,
    /// Settings is waiting for a key press to bind to this action.
    pub capturing_shortcut: Option<keys::Action>,
    pub closed: Vec<ClosedTab>,
    pub scroll_active_into_view: bool,
    pub drag_tab: Option<u64>,
    pub drag_group: Option<u64>,
    pub tab_row_centers: Vec<(u64, f32)>,

    /// Adblock-style rules from the Filters folder (see filters.rs).
    pub filters: Arc<crate::filters::FilterSet>,
    pub bookmarks: Vec<Bookmark>,
    pub folders: Vec<Folder>,
    /// Unpacked extensions in the data folder, as last read from disk.
    pub extensions: Vec<ExtensionInfo>,
    /// What WebView2 said when an extension wouldn't load.
    pub extension_errors: Arc<std::sync::Mutex<Vec<String>>>,
    /// The runtime id WebView2 gave each loaded extension folder, so its
    /// pages (popup, options) can be opened at chrome-extension://<id>/...
    pub extension_runtime_ids: Arc<std::sync::Mutex<HashMap<String, String>>>,
    /// An extension page waiting for WebView2 to finish loading it. Opened as
    /// soon as its runtime id is known.
    pub pending_extension_open: Option<PendingExtensionOpen>,
    /// A Web Store install running on a worker thread, and the Store id it
    /// is for (taken when it finishes).
    pub extension_install_rx:
        Option<std::sync::mpsc::Receiver<Result<ExtensionInfo, String>>>,
    pub extension_install_store: Option<String>,
    /// Where each installed extension came from, so it can be updated.
    pub extension_meta: store::ExtensionMeta,
    /// A round of extension updates running on a worker thread.
    pub extension_update_rx: Option<std::sync::mpsc::Receiver<ExtensionUpdate>>,
    /// A one-time repair of older Store installs that lack their manifest key.
    pub extension_repair_rx: Option<std::sync::mpsc::Receiver<Vec<(String, String)>>>,
    /// A round of filter-list downloads running on a worker thread.
    pub filter_update_rx: Option<std::sync::mpsc::Receiver<Result<usize, String>>>,
    /// A connection check running on a worker thread: the exit address.
    pub proxy_check_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// The folder the bookmarks panel is showing; new bookmarks land in it.
    pub bookmark_folder: Option<u64>,
    /// A bookmark being edited in the panel.
    pub editing_bookmark: Option<BookmarkEdit>,
    /// A folder's name being edited, same shape.
    pub renaming_folder: Option<(u64, String)>,
    /// The rename field was just made: take the keyboard once it has drawn.
    pub rename_focus: bool,
    pub history: Vec<HistoryEntry>,
    pub downloads: Vec<DownloadRecord>,
    pub hidden_rules: Vec<HiddenRule>,
    pub next_bookmark_id: u64,
    pub next_folder_id: u64,
    pub next_download_id: u64,

    /// The proxy and user-agent lines as they are being typed in Settings;
    /// Apply writes them to the prefs.
    pub proxy_text: String,
    pub ua_text: String,

    pub panel: Panel,
    pub panel_query: String,
    pub panel_query_focus_pending: bool,
    pub confirm_clear_history: bool,
    pub confirm_clear_data: bool,

    pub field: FieldState,
    pub find: FindState,
    pub hide: HideState,
    pub toast: Option<Toast>,

    /// The pane shown as a music screen, and what its sound is doing.
    pub music_view: Option<u64>,
    pub music_bars: Vec<u8>,
    pub music_history: VecDeque<f32>,
    pub music_error: Option<String>,
    pub music_paused: bool,
    pub music_rate: f32,
    pub music_volume: f32,
    /// Whether the INZONE player card is shown inside the page.
    pub music_card_on: bool,

    /// Calls from an agent, answered on a frame, and one waiting for a nod.
    pub control_rx: Option<std::sync::mpsc::Receiver<ControlCall>>,
    pub pending_consent: Option<ControlCall>,
    /// The WebMCP tools of the page in front, and the pane they came from.
    pub page_tools: Vec<PageTool>,
    pub page_tools_pane: u64,
    /// WebMCP calls waiting for their page's answer, by id.
    pub webmcp_pending: HashMap<u64, std::sync::mpsc::Sender<control::Response>>,
    pub webmcp_next: u64,

    /// A newer release, when one was found, and the checks in flight.
    pub update: Option<update::ReleaseInfo>,
    pub update_rx: Option<std::sync::mpsc::Receiver<Option<update::ReleaseInfo>>>,
    pub update_download_rx:
        Option<std::sync::mpsc::Receiver<Result<std::path::PathBuf, String>>>,
    pub update_checked_at: Option<Instant>,
    /// A check asked for by hand, which answers even when nothing is newer.
    pub manual_update_check: bool,

    /// The text the engine suggestions belong to, and the suggestions.
    pub engine_query: String,
    pub engine_suggestions: Vec<String>,
    /// The request in flight, if any: the query it was for, and its channel.
    pub suggest_requested: Option<String>,
    pub suggest_rx: Option<std::sync::mpsc::Receiver<(String, Vec<String>)>>,
    /// When the field's text last changed, for the debounce.
    pub suggest_changed_at: Instant,
    /// Answers already fetched, so a retyped query costs nothing.
    pub suggest_cache: logic::SuggestCache,

    pub last_web_area: Option<Rect>,
    /// Every webview currently shown, with where it was placed. Pane ids are
    /// never reused, so an entry is only dropped when that view is hidden.
    pub web_shown: Vec<(u64, Rect)>,
    pub pending_focus_webview: bool,
    pub last_url_poll: Instant,
    pub session_dirty: bool,
    pub last_session_save: Instant,
    pub last_window_save: Instant,
    pub saved_on_close: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let store = Store::discover();
        store.ensure_dirs();
        let prefs = store.load_prefs();
        let bookmarks = store.load_bookmarks();
        let folders = store.load_folders();
        let extensions = extensions::list_extensions(&store.extensions_dir);
        let extension_meta = store.load_extension_meta();
        // Older Store installs were unpacked before the CRX key was kept.
        // Fetch them once more so WebView2 gives them their real Store id.
        let repair_plan = extension_key_repairs(&extension_meta, &store.extensions_dir);
        let extension_repair_rx = if repair_plan.is_empty() {
            None
        } else {
            let root = store.extensions_dir.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut renamed: Vec<(String, String)> = Vec::new();
                for (folder, store_id) in repair_plan {
                    let result = crate::webstore::fetch_crx(&store_id)
                        .and_then(|crx| crate::webstore::verify_crx_with_key(&crx))
                        .and_then(|(zip, key)| {
                            // Install into a fresh folder so WebView2 re-registers
                            // the extension with the real Store key/id.
                            let new_folder = format!("{folder} (store)");
                            let new_folder = if new_folder == folder || root.join(&new_folder).exists() {
                                format!("{folder} (store {})", &store_id[..8.min(store_id.len())])
                            } else {
                                new_folder
                            };
                            let dest = root.join(&new_folder);
                            crate::webstore::install_zip_into_with_key(&zip, &dest, Some(&key))?;
                            let _ = std::fs::write(dest.join(".inzone-store-key-v2"), b"1");
                            let _ = std::fs::remove_dir_all(root.join(&folder));
                            Ok::<String, String>(new_folder)
                        });
                    if let Ok(new_folder) = result {
                        if new_folder != folder {
                            renamed.push((folder, new_folder));
                        }
                    }
                }
                let _ = tx.send(renamed);
            });
            Some(rx)
        };
        let filters = Arc::new(crate::filters::load_folder(&store.filters_dir));
        let mut history = store.load_history();
        history.sort_by_key(|h| h.visited_at);
        // A download cannot survive a restart: whatever was still running is
        // over, and saying so is better than a row that never finishes.
        let mut downloads = store.load_downloads();
        for d in &mut downloads {
            if !d.finished {
                d.finished = true;
                d.success = false;
                d.paused = false;
            }
        }
        let hidden_rules = store.load_hidden();
        let session = if prefs.restore_session {
            store.load_session()
        } else {
            SessionData::default()
        };

        let window = cc
            .winit_window()
            .expect("eframe runs with a winit window")
            .clone();
        // Ask winit directly as well as through the viewport builder: Windows
        // must have no caption for Search's title row to sit inside the column.
        window.set_decorations(false);
        window.set_title(APP_NAME);

        let repaint = cc.egui_ctx.clone();
        let dark = theme::resolve_dark(prefs.theme, &repaint);
        theme::install_fonts(&repaint);
        let pal = theme::palette(dark);
        theme::apply_style(&repaint, &pal);
        let last_theme_key = (prefs.theme, dark);

        // The real ZONE mark, embedded: the vector icon only approximates it.
        let logo = image::load_from_memory(include_bytes!(
            "../Icon/ZONE-icon-pack/00-master/zone-symbol-transparent-1024.png"
        ))
        .ok()
        .map(|img| {
            let img = img.to_rgba8();
            let (w, h) = img.dimensions();
            let color = egui::ColorImage::from_rgba_unmultiplied(
                [w as usize, h as usize],
                img.as_raw(),
            );
            repaint.load_texture("inzone-logo", color, egui::TextureOptions::LINEAR)
        });

        let web_context = WebContext::new(Some(store.webview_dir.clone()));
        let bus = Rc::new(RefCell::new(Bus::default()));

        // Workspaces come back with their tabs; an older session has none and
        // gets a single "main".
        let mut spaces: Vec<Space> = session
            .spaces
            .iter()
            .map(|s| Space {
                id: s.id,
                name: if s.name.trim().is_empty() { "main".into() } else { s.name.clone() },
            })
            .collect();
        if spaces.is_empty() {
            spaces.push(Space { id: 1, name: "main".into() });
        }
        let next_space_id = spaces.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        let mut window_hwnds: HashMap<u64, isize> = HashMap::new();
        if let Ok(handle) = window.window_handle() {
            if let RawWindowHandle::Win32(w) = handle.as_raw() {
                window_hwnds.insert(0, w.hwnd.get());
            }
        }
        let active_space = if spaces.iter().any(|s| s.id == session.active_space) {
            session.active_space
        } else {
            spaces[0].id
        };

        // Tab groups come back with their workspace; one whose workspace is
        // gone, or that has no name, is repaired rather than dropped.
        let mut groups: Vec<Group> = session
            .groups
            .iter()
            .filter(|g| spaces.iter().any(|s| s.id == g.space))
            .map(|g| Group {
                id: g.id,
                space: g.space,
                name: if g.name.trim().is_empty() {
                    format!("group {}", g.id)
                } else {
                    g.name.clone()
                },
                color: g.color,
                collapsed: g.collapsed,
                parent: if g.parent != 0
                    && session
                        .groups
                        .iter()
                        .any(|x| x.id == g.parent && x.space == g.space)
                {
                    Some(g.parent)
                } else {
                    None
                },
            })
            .collect();
        groups.sort_by_key(|g| g.id);
        let next_group_id = groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;

        // Extra windows come back where they were, with the tab they showed.
        let mut extra_windows: Vec<ExtraWindow> = Vec::new();
        let mut window_states: HashMap<u64, WindowState> = HashMap::new();
        if prefs.restore_session {
            for w in &session.windows {
                if w.id == 0 || extra_windows.iter().any(|e| e.id == w.id) {
                    continue;
                }
                extra_windows.push(ExtraWindow {
                    id: w.id,
                    position: [w.x, w.y],
                    hwnd: None,
                });
                window_states.insert(
                    w.id,
                    WindowState {
                        active_id: w.active,
                        active_space: w.active_space,
                        ..WindowState::default()
                    },
                );
            }
        }
        let next_window_id = extra_windows.iter().map(|w| w.id).max().unwrap_or(0) + 1;

        let mut tabs: Vec<Tab> = Vec::new();
        let mut next_id = 1u64;
        let mut next_pane_id = 1u64;
        if prefs.restore_session {
            for st in &session.tabs {
                // Newer files carry every pane; older ones only the page in
                // front, which restores as a single pane.
                let mut specs: Vec<(String, String)> = st
                    .panes
                    .iter()
                    .map(|p| (p.url.clone(), p.title.clone()))
                    .collect();
                if specs.is_empty() && !st.url.is_empty() {
                    specs.push((st.url.clone(), st.title.clone()));
                }
                specs.retain(|(u, _)| store::is_restorable_address(u));
                if specs.is_empty() {
                    continue;
                }
                let mut panes = Vec::new();
                for (url, title) in specs {
                    panes.push(Pane::restored(next_pane_id, &url, &title));
                    next_pane_id += 1;
                }
                let focused = panes[st.focused.min(panes.len() - 1)].id;
                let layout = restored_layout(&st.layout, &panes);
                let space = if spaces.iter().any(|s| s.id == st.space) {
                    st.space
                } else {
                    spaces[0].id
                };
                tabs.push(Tab {
                    id: next_id,
                    pinned: st.pinned,
                    private: false,
                    panes,
                    focused,
                    layout,
                    space,
                    group: if groups.iter().any(|g| g.id == st.group && g.space == space) {
                        Some(st.group)
                    } else {
                        None
                    },
                    window: if extra_windows.iter().any(|w| w.id == st.window) {
                        st.window
                    } else {
                        0
                    },
                });
                next_id += 1;
            }
        }
        let mut closed: Vec<ClosedTab> = Vec::new();
        if prefs.restore_session {
            for c in &session.closed {
                if store::is_restorable_address(&c.url) {
                    closed.push(ClosedTab {
                        url: c.url.clone(),
                        title: c.title.clone(),
                        pinned: c.pinned,
                    });
                }
            }
            if closed.len() > 20 {
                let drop = closed.len() - 20;
                closed.drain(0..drop);
            }
        }

        let active = if tabs.is_empty() {
            let pane = Pane::new(next_pane_id);
            next_pane_id += 1;
            let focused = pane.id;
            tabs.push(Tab {
                id: next_id,
                pinned: false,
                private: false,
                panes: vec![pane],
                focused,
                layout: PaneNode::Leaf(focused),
                space: active_space,
                group: None,
                window: 0,
            });
            next_id += 1;
            0
        } else {
            session.active.min(tabs.len() - 1)
        };

        let next_bookmark_id = bookmarks.iter().map(|b| b.id).max().unwrap_or(0) + 1;
        let next_folder_id = folders.iter().map(|f| f.id).max().unwrap_or(0) + 1;
        let next_download_id = downloads.iter().map(|d| d.id).max().unwrap_or(0) + 1;
        let proxy_text = prefs.proxy.clone();
        let ua_text = prefs.user_agent.clone();

        let mut app = Self {
            window,
            repaint,
            web_context,
            bus,
            store,
            prefs,
            pal,
            logo,
            last_theme_key,
            spaces,
            active_space,
            next_space_id,
            compact_open: false,
            extra_windows,
            extension_popups: Vec::new(),
            next_popup_id: 1,
            window_states,
            drawing_window: 0,
            window_hwnds,
            next_window_id,
            renaming_space: None,
            space_row_rects: Vec::new(),
            groups,
            next_group_id,
            renaming_group: None,
            group_rename_focus: false,
            group_row_rects: Vec::new(),
            context_menu: None,
            dragging_bookmark: None,
            drag_space: None,
            tabs,
            active,
            next_id,
            next_pane_id,
            prefix: None,
            capturing_shortcut: None,
            closed,
            scroll_active_into_view: false,
            drag_tab: None,
            drag_group: None,
            tab_row_centers: Vec::new(),
            filters,
            bookmarks,
            folders,
            extensions,
            extension_errors: Arc::new(std::sync::Mutex::new(Vec::new())),
            extension_runtime_ids: Arc::new(std::sync::Mutex::new(HashMap::new())),
            pending_extension_open: None,
            extension_install_rx: None,
            extension_install_store: None,
            extension_meta,
            extension_update_rx: None,
            extension_repair_rx,
            filter_update_rx: None,
            proxy_check_rx: None,
            bookmark_folder: None,
            editing_bookmark: None,
            renaming_folder: None,
            rename_focus: false,
            history,
            downloads,
            hidden_rules,
            next_bookmark_id,
            next_folder_id,
            next_download_id,
            proxy_text,
            ua_text,
            panel: Panel::None,
            panel_query: String::new(),
            panel_query_focus_pending: false,
            confirm_clear_history: false,
            confirm_clear_data: false,
            field: FieldState {
                focus_pending: true,
                ..Default::default()
            },
            find: FindState::default(),
            hide: HideState::default(),
            toast: None,
            music_view: None,
            music_bars: Vec::new(),
            music_history: VecDeque::new(),
            music_error: None,
            music_paused: false,
            music_rate: 1.0,
            music_volume: 1.0,
            music_card_on: false,
            control_rx: None,
            pending_consent: None,
            page_tools: Vec::new(),
            page_tools_pane: 0,
            webmcp_pending: HashMap::new(),
            webmcp_next: 1,
            update: None,
            update_rx: None,
            update_download_rx: None,
            update_checked_at: None,
            manual_update_check: false,
            engine_query: String::new(),
            engine_suggestions: Vec::new(),
            suggest_requested: None,
            suggest_rx: None,
            suggest_changed_at: Instant::now(),
            suggest_cache: logic::SuggestCache::new(64),
            last_web_area: None,
            web_shown: Vec::new(),
            pending_focus_webview: false,
            last_url_poll: Instant::now(),
            session_dirty: false,
            last_session_save: Instant::now(),
            last_window_save: Instant::now(),
            saved_on_close: false,
        };

        // The control socket is how an agent asks for things.
        app.start_control_server();

        // The tab in front can start loading straight away; others wait until
        // they are clicked, which is how a restored session costs nothing.
        if !app.tabs[app.active].is_blank() {
            app.ensure_tab_panes(app.active);
            app.pending_focus_webview = true;
        } else {
            app.field.focus_pending = true;
        }
        app.settle_windows();
        app.update_window_title();
        app
    }

    pub fn is_private_active(&self) -> bool {
        self.tabs.get(self.active).map(|t| t.private).unwrap_or(false)
    }

    pub fn is_blank_active(&self) -> bool {
        self.tabs.get(self.active).map(|t| t.is_blank()).unwrap_or(true)
    }

    pub fn field_mode(&self) -> FieldMode {
        if self.field.tab_switch {
            FieldMode::TabSwitch
        } else if self.is_blank_active() {
            FieldMode::NewTab
        } else {
            FieldMode::OverPage
        }
    }

    pub fn tab_index_by_id(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    pub fn current_url(&self) -> String {
        let pane = self.tabs[self.active].focused();
        if let Some(wv) = &pane.webview {
            if let Ok(url) = wv.url() {
                if !url.is_empty() && url != "about:blank" {
                    return url;
                }
            }
        }
        pane.url.clone()
    }

    /// Where a pane lives: (tab index, pane index).
    pub fn pane_position(&self, pane_id: u64) -> Option<(usize, usize)> {
        for (ti, tab) in self.tabs.iter().enumerate() {
            if let Some(pi) = tab.panes.iter().position(|p| p.id == pane_id) {
                return Some((ti, pi));
            }
        }
        None
    }

    pub fn toast(&mut self, text: impl Into<String>, icon: Icon) {
        let now = Instant::now();
        self.toast = Some(Toast {
            text: text.into(),
            icon,
            born: now,
            until: now + Duration::from_secs(4),
        });
    }

    pub fn update_window_title(&self) {
        // Extra windows carry a fixed title of their own.
        if self.drawing_window != 0 {
            return;
        }
        let title = match self.tabs.get(self.active) {
            Some(t) if t.is_blank() => crate::i18n::tr("New Tab"),
            Some(t) if !t.title().trim().is_empty() => t.title().trim(),
            _ => "New Tab",
        };
        self.window.set_title(&format!("{title} — {APP_NAME}"));
    }

    // ------------------------------------------------------------------
    // Lifecycle: theme, events, shortcuts, UI, webview placement
    // ------------------------------------------------------------------

    pub fn on_new_frame(&mut self, ctx: &egui::Context) {
        crate::i18n::set_language(self.prefs.language);
        self.maybe_apply_theme(ctx);
        if let Some(t) = &self.toast {
            if Instant::now() >= t.until {
                self.toast = None;
            }
        }
        self.handle_close_requested(ctx);
        self.drain_events(ctx);
        self.handle_egui_keys(ctx);
        self.poll_active_url();
        self.poll_engine_suggestions();
        self.poll_update(ctx);
        self.poll_pending_extension_open(ctx);
        self.poll_control(ctx);
        // What WebView2 said about extensions that wouldn't load.
        let errors: Vec<String> = self
            .extension_errors
            .lock()
            .map(|mut list| list.drain(..).collect())
            .unwrap_or_default();
        for err in errors {
            eprintln!("[extensions] {err}");
            self.toast(format!("{} · {err}", crate::i18n::tr("Extension wouldn't load")), Icon::Warning);
        }
        // A Web Store install that finished on its worker thread.
        if let Some(rx) = &self.extension_install_rx {
            if let Ok(result) = rx.try_recv() {
                self.extension_install_rx = None;
                match result {
                    Ok(info) => {
                        // Remember where it came from, and its version, so a
                        // later update knows what to compare.
                        if let Some(store_id) = self.extension_install_store.take() {
                            self.extension_meta.by_folder.insert(
                                info.id.clone(),
                                store::ExtensionRecord {
                                    store_id,
                                    version: info.version.clone(),
                                },
                            );
                            self.store.save_extension_meta(&self.extension_meta);
                        }
                        self.refresh_extensions();
                        self.rebuild_webviews();
                        self.toast(
                            format!("{} {} · {}", crate::i18n::tr("Added"), info.name, crate::i18n::tr("pages reload with it")),
                            Icon::Check,
                        );
                    }
                    Err(err) => self.toast(err, Icon::Warning),
                }
            }
        }
        // A round of extension updates that finished.
        if let Some(rx) = &self.extension_update_rx {
            if let Ok(outcome) = rx.try_recv() {
                self.extension_update_rx = None;
                for (folder, version) in &outcome.versions {
                    if let Some(rec) = self.extension_meta.by_folder.get_mut(folder) {
                        rec.version = version.clone();
                    }
                }
                if !outcome.versions.is_empty() {
                    self.store.save_extension_meta(&self.extension_meta);
                    self.refresh_extensions();
                    self.rebuild_webviews();
                }
                let message = if outcome.updated > 0 {
                    let failures = if outcome.errors > 0 {
                        format!(" · {} failed", outcome.errors)
                    } else {
                        String::new()
                    };
                    format!(
                        "Updated {} extension(s){failures} · pages reloaded",
                        outcome.updated
                    )
                } else if outcome.errors > 0 {
                    format!("No updates · {} check(s) failed", outcome.errors)
                } else {
                    format!("All {} extension(s) are up to date", outcome.checked)
                };
                self.toast(
                    message,
                    if outcome.errors > 0 {
                        Icon::Warning
                    } else {
                        Icon::Check
                    },
                );
            }
        }
        // The one-time repair of older Store installs missing their key.
        if let Some(rx) = &self.extension_repair_rx {
            if let Ok(renamed) = rx.try_recv() {
                self.extension_repair_rx = None;
                if !renamed.is_empty() {
                    let mut meta = self.store.load_extension_meta();
                    for (old, new) in &renamed {
                        if let Some(rec) = meta.by_folder.remove(old) {
                            meta.by_folder.insert(new.clone(), rec);
                        }
                    }
                    let _ = self.store.save_extension_meta(&meta);
                    if let Ok(mut ids) = self.extension_runtime_ids.lock() {
                        ids.clear();
                    }
                    self.refresh_extensions();
                    self.rebuild_webviews();
                    ctx.request_repaint();
                }
            }
        }
        // A round of filter-list downloads that finished.
        if let Some(rx) = &self.filter_update_rx {
            if let Ok(result) = rx.try_recv() {
                self.filter_update_rx = None;
                match result {
                    Ok(n) => {
                        self.filters = Arc::new(crate::filters::load_folder(&self.store.filters_dir));
                        self.rebuild_webviews();
                        self.toast(
                            format!(
                                "{} · {n} {}",
                                crate::i18n::tr("Filter lists updated"),
                                crate::i18n::tr("lists")
                            ),
                            Icon::Shield,
                        );
                    }
                    Err(err) => self.toast(err, Icon::Warning),
                }
            }
        }
        // A connection check that finished.
        if let Some(rx) = &self.proxy_check_rx {
            if let Ok(result) = rx.try_recv() {
                self.proxy_check_rx = None;
                match result {
                    Ok(address) => self.toast(
                        format!("{} {address}", crate::i18n::tr("Connected as")),
                        Icon::Globe,
                    ),
                    Err(err) => self.toast(
                        format!("{}: {err}", crate::i18n::tr("Connection check failed")),
                        Icon::Warning,
                    ),
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Agent control: the local socket (see control.rs)
    // ------------------------------------------------------------------

    fn start_control_server(&mut self) {
        let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:0") else {
            return;
        };
        let Ok(addr) = listener.local_addr() else {
            return;
        };
        let token = control_token();
        let info = control::ControlInfo {
            port: addr.port(),
            token: token.clone(),
        };
        if info.save(&self.store.dir).is_err() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.control_rx = Some(rx);
        let ctx = self.repaint.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let tx = tx.clone();
                let token = token.clone();
                let ctx = ctx.clone();
                std::thread::spawn(move || serve_control(stream, token, tx, ctx));
            }
        });
    }

    fn poll_control(&mut self, ctx: &egui::Context) {
        let mut calls = Vec::new();
        if let Some(rx) = &self.control_rx {
            while let Ok(call) = rx.try_recv() {
                calls.push(call);
            }
        }
        for call in calls {
            if self.pending_consent.is_some() {
                let _ = call.reply.send(control::Response::err("another request is waiting"));
                continue;
            }
            match control::gate(self.prefs.agent_control, &call.request) {
                control::Gate::Run => self.execute_control(call, ctx),
                control::Gate::Ask => {
                    self.pending_consent = Some(call);
                    ctx.request_repaint();
                }
                control::Gate::Deny => {
                    let _ = call.reply.send(control::Response::err(
                        "agent control is off in INZONE's Settings",
                    ));
                }
            }
        }
    }

    /// Answer the waiting request: run it, or say no.
    pub fn allow_pending_consent(&mut self, allow: bool, ctx: &egui::Context) {
        let Some(call) = self.pending_consent.take() else {
            return;
        };
        if allow {
            self.execute_control(call, ctx);
        } else {
            let _ = call
                .reply
                .send(control::Response::err("denied by the person using the browser"));
        }
        ctx.request_repaint();
    }

    /// Run a request and answer it - now, or later when the page replies.
    fn execute_control(&mut self, call: ControlCall, ctx: &egui::Context) {
        if let Some(response) = self.run_control(&call.request, &call.reply, ctx) {
            let _ = call.reply.send(response);
        }
    }

    /// The immediate answer, or None when the reply will come from the page.
    fn run_control(
        &mut self,
        request: &control::Request,
        reply: &std::sync::mpsc::Sender<control::Response>,
        ctx: &egui::Context,
    ) -> Option<control::Response> {
        use crate::control::{PageRead, Request, Response};
        Some(match request.clone() {
            Request::ListTabs => {
                let active_id = self.tabs[self.active].id;
                let tabs: Vec<serde_json::Value> = self
                    .tabs
                    .iter()
                    .map(|t| {
                        serde_json::json!({
                            "id": t.id,
                            "title": t.title(),
                            "url": t.url(),
                            "workspace": self.space_name(t.space),
                            "panes": t.panes.len(),
                            "active": t.id == active_id,
                        })
                    })
                    .collect();
                Response::ok(serde_json::json!(tabs))
            }
            Request::CurrentUrl => Response::ok(serde_json::json!({
                "url": self.current_url(),
                "title": self.tabs[self.active].title(),
            })),
            Request::OpenUrl { url } => {
                self.navigate_new_tab(url, false, ctx);
                Response::ok(serde_json::json!("opened"))
            }
            Request::SwitchTab { id } => match self.tab_index_by_id(id) {
                Some(idx) => {
                    self.activate_tab(idx, ctx);
                    Response::ok(serde_json::json!("switched"))
                }
                None => Response::err("no such tab"),
            },
            Request::CloseTab { id } => match self.tab_index_by_id(id) {
                Some(idx) => {
                    self.close_tab(idx, ctx);
                    Response::ok(serde_json::json!("closed"))
                }
                None => Response::err("no such tab"),
            },
            Request::PageText => return self.read_page(PageRead::Text, reply.clone()),
            Request::PageTitle => return self.read_page(PageRead::Title, reply.clone()),
            Request::ListLinks => return self.read_page(PageRead::Links, reply.clone()),
            Request::ClickElement { selector } => {
                return self.interact_page(
                    crate::control::Interact::Click,
                    &selector,
                    "",
                    reply.clone(),
                );
            }
            Request::TypeText { selector, text } => {
                return self.interact_page(
                    crate::control::Interact::Type,
                    &selector,
                    &text,
                    reply.clone(),
                );
            }
            Request::ScrollPage { down } => {
                return self.interact_page(
                    if down {
                        crate::control::Interact::ScrollDown
                    } else {
                        crate::control::Interact::ScrollUp
                    },
                    "",
                    "",
                    reply.clone(),
                );
            }
            Request::PageTools => {
                let front = self.tabs[self.active].focused().id;
                let tools: Vec<serde_json::Value> = if self.page_tools_pane == front {
                    self.page_tools
                        .iter()
                        .map(|t| {
                            serde_json::json!({
                                "name": t.name,
                                "description": t.description,
                                "inputSchema": t.schema,
                            })
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                Response::ok(serde_json::json!(tools))
            }
            Request::PageToolCall { name, arguments } => {
                return self.webmcp_call(&name, &arguments, reply.clone());
            }
        })
    }

    /// Run a script in the focused page. The answer arrives later, through
    /// the callback, so the reply is sent from there - None says so.
    fn page_script<M>(
        &mut self,
        script: String,
        reply: std::sync::mpsc::Sender<control::Response>,
        map: M,
    ) -> Option<control::Response>
    where
        M: Fn(String) -> control::Response + Send + 'static,
    {
        let Some(wv) = self.tabs[self.active].webview() else {
            return Some(control::Response::err("no page is open"));
        };
        let sent = wv
            .evaluate_script_with_callback(&script, move |result: String| {
                let _ = reply.send(map(result));
            })
            .is_ok();
        if sent {
            None
        } else {
            Some(control::Response::err("the page couldn't be asked"))
        }
    }

    /// Run one of the page's WebMCP tools. The page answers as a promise, so
    /// the reply comes from the callback.
    fn webmcp_call(
        &mut self,
        name: &str,
        arguments: &serde_json::Value,
        reply: std::sync::mpsc::Sender<control::Response>,
    ) -> Option<control::Response> {
        let Some(wv) = self.tabs[self.active].webview() else {
            return Some(control::Response::err("no page is open"));
        };
        let id = self.webmcp_next;
        self.webmcp_next += 1;
        let name = serde_json::to_string(name).unwrap_or_else(|_| "\"\"".into());
        let args = serde_json::to_string(&arguments.to_string()).unwrap_or_else(|_| "\"{}\"".into());
        let script = format!("window.__webmcp && window.__webmcp.run({id}, {name}, {args})");
        if wv.evaluate_script(&script).is_err() {
            return Some(control::Response::err("the page couldn't be asked"));
        }
        // The page answers by message, so the reply goes from there.
        self.webmcp_pending.insert(id, reply);
        None
    }

    fn read_page(
        &mut self,
        kind: control::PageRead,
        reply: std::sync::mpsc::Sender<control::Response>,
    ) -> Option<control::Response> {
        if self.tabs[self.active].webview().is_none() {
            // A blank tab reads as nothing rather than an error.
            return Some(match kind {
                control::PageRead::Links => control::Response::ok(serde_json::json!([])),
                _ => control::Response::ok(serde_json::json!("")),
            });
        }
        let script = control::page_script(kind).to_string();
        self.page_script(script, reply, move |raw| control::page_response(kind, &raw))
    }

    fn interact_page(
        &mut self,
        kind: crate::control::Interact,
        selector: &str,
        text: &str,
        reply: std::sync::mpsc::Sender<control::Response>,
    ) -> Option<control::Response> {
        if self.tabs[self.active].webview().is_none() {
            return Some(control::Response::err("no page is open"));
        }
        let script = control::interact_script(kind, selector, text);
        self.page_script(script, reply, |raw| control::interact_response(&raw))
    }

    /// Check for a newer release at launch and once an hour after (only when
    /// an update URL is configured), then offer to install what was found.
    fn poll_update(&mut self, _ctx: &egui::Context) {
        if let Some(rx) = &self.update_rx {
            if let Ok(found) = rx.try_recv() {
                self.update_rx = None;
                match found {
                    Some(info) if update::is_newer(VERSION, &info.version) => {
                        if self.update.as_ref().map(|u| u.version.clone())
                            != Some(info.version.clone())
                            || self.manual_update_check
                        {
                            self.toast(
                                format!("INZONE {} {} · >install update", info.version, crate::i18n::tr("is available")),
                                Icon::Download,
                            );
                        }
                        self.update = Some(info);
                    }
                    Some(_) => {
                        if self.manual_update_check {
                            self.toast(crate::i18n::tr("INZONE is up to date"), Icon::Check);
                        }
                    }
                    None => {
                        if self.manual_update_check {
                            self.toast(crate::i18n::tr("Couldn't check for updates"), Icon::Warning);
                        }
                    }
                }
                self.manual_update_check = false;
            }
        }
        if let Some(rx) = &self.update_download_rx {
            if let Ok(result) = rx.try_recv() {
                self.update_download_rx = None;
                match result {
                    Ok(path) => match std::process::Command::new(&path).spawn() {
                        Ok(_) => self.toast(
                            crate::i18n::tr("Update ready, opening the installer…"),
                            Icon::Check,
                        ),
                        Err(err) => self.toast(
                            format!(
                                "{}: {err} · {}",
                                crate::i18n::tr("Couldn't open the installer"),
                                path.display()
                            ),
                            Icon::Warning,
                        ),
                    },
                    Err(err) => self.toast(
                        format!("{}: {err}", crate::i18n::tr("Update download failed")),
                        Icon::Warning,
                    ),
                }
                self.repaint.request_repaint();
            }
        }
        let due = self
            .update_checked_at
            .map(|at| at.elapsed() >= Duration::from_secs(3600))
            .unwrap_or(true);
        if !due || self.update_rx.is_some() {
            return;
        }
        self.update_checked_at = Some(Instant::now());
        let url = self.update_url();
        if url.is_empty() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let info = update::check(&url);
            let _ = tx.send(info);
        });
        self.update_rx = Some(rx);
    }

    /// The manifest address to ask: the environment wins, then Settings.
    pub fn update_url(&self) -> String {
        let env = std::env::var("INZONE_UPDATE_URL").ok();
        update::manifest_url(env.as_deref(), &self.prefs.update_url)
    }

    /// Check for a release now, whatever the hour is, and answer even when
    /// there is nothing newer.
    pub fn check_updates_now(&mut self, ctx: &egui::Context) {
        if self.update_rx.is_some() {
            self.toast(crate::i18n::tr("Already checking for updates"), Icon::Download);
            return;
        }
        let url = self.update_url();
        if url.is_empty() {
            self.toast(
                crate::i18n::tr("No update address is set (INZONE_UPDATE_URL)"),
                Icon::Warning,
            );
            return;
        }
        self.update_checked_at = Some(Instant::now());
        self.manual_update_check = true;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let info = update::check(&url);
            let _ = tx.send(info);
        });
        self.update_rx = Some(rx);
        self.toast(crate::i18n::tr("Checking for updates…"), Icon::Download);
        ctx.request_repaint();
    }

    /// Download the found release in the background, check its hash, and hand
    /// it to the installer (which closes this copy itself).
    pub fn install_update(&mut self, ctx: &egui::Context) {
        let Some(info) = self.update.clone() else {
            self.toast(crate::i18n::tr("No update to install"), Icon::Check);
            return;
        };
        if self.update_download_rx.is_some() {
            self.toast(crate::i18n::tr("The update is already downloading"), Icon::Download);
            return;
        }
        let dest = self
            .store
            .dir
            .join("updates")
            .join(format!("inzone-setup-{}.exe", info.version));
        if dest.is_file() {
            // A previous try may have finished after an error elsewhere.
            match std::process::Command::new(&dest).spawn() {
                Ok(_) => {
                    self.toast(
                        crate::i18n::tr("Update ready, opening the installer…"),
                        Icon::Check,
                    );
                    ctx.request_repaint();
                    return;
                }
                Err(_) => {
                    let _ = std::fs::remove_file(&dest);
                }
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = update::download_verified(&info.url, &dest, &info.sha256)
                .map(|()| dest);
            let _ = tx.send(result);
        });
        self.update_download_rx = Some(rx);
        self.toast(crate::i18n::tr("Downloading the update…"), Icon::Download);
        ctx.request_repaint();
    }

    /// Ask the search engine for suggestions once the text has settled, and
    /// fold the answer into the list when it is still about what is typed.
    fn poll_engine_suggestions(&mut self) {
        if let Some(rx) = &self.suggest_rx {
            match rx.try_recv() {
                Ok((query, list)) => {
                    self.suggest_rx = None;
                    self.suggest_requested = None;
                    let current = self.field.text.trim().to_string();
                    self.engine_query = query.clone();
                    self.engine_suggestions = if query == current {
                        list.clone()
                    } else {
                        Vec::new()
                    };
                    self.suggest_cache.insert(query.clone(), list);
                    if query == current {
                        self.refresh_suggestions();
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.suggest_rx = None;
                    self.suggest_requested = None;
                }
            }
        }
        let text = self.field.text.trim().to_string();
        let eligible = self.prefs.suggestions
            && self.prefs.engine_suggestions
            && !self.field.tab_switch
            && logic::palette_query(&self.field.text).is_none()
            && !self.is_private_active()
            && logic::suggest_query_allowed(&text)
            && self.suggest_rx.is_none()
            && self.suggest_requested.as_deref() != Some(text.as_str())
            && self.suggest_changed_at.elapsed() >= Duration::from_millis(300);
        if !eligible {
            return;
        }
        // Answered before: instant, and no request.
        if let Some(list) = self.suggest_cache.get(&text) {
            self.engine_query = text.clone();
            self.engine_suggestions = list;
            self.suggest_requested = Some(text);
            self.refresh_suggestions();
            return;
        }
        let Some(url) = logic::engine_suggest_url(self.prefs.engine, &text) else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let query = text.clone();
        let engine = self.prefs.engine;
        std::thread::spawn(move || {
            let list = fetch_engine_suggestions(&url, engine);
            let _ = tx.send((query, list));
        });
        self.suggest_rx = Some(rx);
        self.suggest_requested = Some(text);
    }

    fn maybe_apply_theme(&mut self, ctx: &egui::Context) {
        let dark = theme::resolve_dark(self.prefs.theme, ctx);
        let key = (self.prefs.theme, dark);
        if key != self.last_theme_key {
            self.pal = theme::palette(dark);
            theme::apply_style(ctx, &self.pal);
            self.last_theme_key = key;
            // WebView2 picks its colour scheme when it is made, so every
            // view is remade.
            self.rebuild_webviews();
            ctx.request_repaint();
        }
    }

    fn handle_close_requested(&mut self, ctx: &egui::Context) {
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing && !self.saved_on_close {
            self.save_everything_now(ctx);
            self.saved_on_close = true;
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        let events: Vec<UiEvent> = {
            let mut bus = match self.bus.try_borrow_mut() {
                Ok(b) => b,
                Err(_) => return,
            };
            bus.events.drain(..).collect()
        };
        for ev in events {
            self.handle_event(ev, ctx);
        }
    }

    fn handle_event(&mut self, ev: UiEvent, ctx: &egui::Context) {
        match ev {
            UiEvent::Shortcut(combo) => self.run_combo(&combo, ctx),
            UiEvent::Title(id, title) => self.on_title(id, title),
            UiEvent::LoadStarted(id, url) => self.on_load_started(id, &url),
            UiEvent::LoadFinished(id, url) => self.on_load_finished(id, &url),
            UiEvent::NewWindow(url) => {
                if is_loadable(&url) {
                    self.open_url_in_new_tab(url, false);
                }
            }
            UiEvent::PagePointer(pane_id) => {
                // Clicking a page gives that pane the keyboard.
                if let Some((tab_idx, pane_idx)) = self.pane_position(pane_id) {
                    if tab_idx == self.active && !self.tabs[tab_idx].is_focused_at(pane_idx) {
                        self.tabs[tab_idx].focused = self.tabs[tab_idx].panes[pane_idx].id;
                        self.update_window_title();
                        self.session_dirty = true;
                    }
                }
                if self.field.open || self.field.tab_switch {
                    self.dismiss_field(ctx);
                }
            }
            UiEvent::PageFocus(_) => {
                if self.field.open || self.field.tab_switch {
                    self.dismiss_field(ctx);
                }
            }
            UiEvent::HidePicked(selector) => self.hide_picked(&selector, ctx),
            UiEvent::HideCancel => self.cancel_hide(false, ctx),
            UiEvent::FindResult { pane, current, total } => {
                if self.tabs[self.active].focused().id == pane {
                    self.find.current = current;
                    self.find.total = total;
                }
            }
            UiEvent::ReaderResult { pane, ok, error } => {
                let Some((tab_idx, pane_idx)) = self.pane_position(pane) else {
                    return;
                };
                if ok {
                    self.tabs[tab_idx].panes[pane_idx].reading = true;
                    self.tabs[tab_idx].panes[pane_idx].loading = false;
                } else {
                    self.tabs[tab_idx].panes[pane_idx].reading = false;
                }
                let is_focused = tab_idx == self.active && self.tabs[tab_idx].is_focused_at(pane_idx);
                if !is_focused {
                    return;
                }
                if ok {
                    self.find.current = 0;
                    self.find.total = 0;
                    self.toast(
                        crate::i18n::tr("Reading mode · Ctrl+Shift+R returns to the page"),
                        Icon::Reader,
                    );
                } else {
                    let why = if error == "no article" || error == "too short" {
                        "Couldn't find an article on this page."
                    } else if error == "already" {
                        "Already in reading mode."
                    } else {
                        "Reading mode isn't available on this page."
                    };
                    self.toast(why, Icon::Reader);
                }
            }
            UiEvent::Pip { ok, off } => {
                if !ok {
                    self.toast(crate::i18n::tr("No video to float here"), Icon::Warning);
                } else if off {
                    self.toast(crate::i18n::tr("Video back in the page"), Icon::Check);
                } else {
                    self.toast(crate::i18n::tr("Video floated · Ctrl+Shift+P again to put it back"), Icon::Check);
                }
            }
            UiEvent::StoreExtension { id } => self.start_extension_install(id, ctx),
            UiEvent::DownloadStarted {
                url,
                filename,
                path,
                private,
            } => {
                // A private tab's download is not written anywhere: not in
                // the downloads list, not on disk as a record.
                if !private {
                    let rec = DownloadRecord {
                        id: self.next_download_id,
                        url,
                        filename: filename.clone(),
                        path,
                        started_at: now_unix(),
                        finished: false,
                        success: false,
                        received: 0,
                        total: 0,
                        paused: false,
                        op: None,
                    };
                    self.next_download_id += 1;
                    self.downloads.push(rec);
                    self.store.save_downloads(&self.downloads);
                }
                let mark = if private {
                    format!(" · {}", crate::i18n::tr("private"))
                } else {
                    String::new()
                };
                self.toast(
                    format!("{} {filename}{mark}", crate::i18n::tr("Downloading")),
                    Icon::Download,
                );
            }
            UiEvent::DownloadCompleted {
                url,
                path,
                success,
                private,
            } => {
                // Nothing was recorded for a private download, and it must
                // not mark an ordinary one finished.
                if private {
                    crate::downloads::forget_url(&url);
                    return;
                }
                // Pausing interrupts the download too: wry reports that as a
                // failed completion. It is only paused, and it can resume.
                if let Some(rec) = self.downloads.iter().rev().find(|d| !d.finished && d.url == url) {
                    if let Some(op) = rec.op {
                        if crate::downloads::is_paused(op) {
                            if let Some(rec) =
                                self.downloads.iter_mut().find(|d| d.op == Some(op))
                            {
                                rec.paused = true;
                            }
                            return;
                        }
                    }
                }
                crate::downloads::forget_url(&url);
                let matching = self
                    .downloads
                    .iter()
                    .rposition(|d| !d.finished && d.url == url)
                    .or_else(|| self.downloads.iter().rposition(|d| !d.finished));
                let record = matching.and_then(|i| self.downloads.get_mut(i));
                if let Some(rec) = record {
                    rec.finished = true;
                    rec.success = success;
                    rec.op = None;
                    rec.paused = false;
                    if let Some(p) = path {
                        rec.path = p;
                    }
                    let name = rec.filename.clone();
                    self.store.save_downloads(&self.downloads);
                    if success {
                        self.toast(format!("{} {name}", crate::i18n::tr("Downloaded")), Icon::Check);
                    } else {
                        self.toast(format!("{} · {name}", crate::i18n::tr("Download failed")), Icon::Warning);
                    }
                }
            }
            UiEvent::DownloadOperation { url, op } => {
                if let Some(rec) = self
                    .downloads
                    .iter_mut()
                    .rev()
                    .find(|d| d.url == url && !d.finished)
                {
                    rec.op = Some(op);
                } else {
                    // Nothing will show it (a private download): let it go.
                    crate::downloads::forget(op);
                }
            }
            UiEvent::DownloadProgress {
                op,
                received,
                total,
            } => {
                if let Some(rec) = self.downloads.iter_mut().find(|d| d.op == Some(op)) {
                    rec.received = received;
                    rec.total = total;
                }
            }
            UiEvent::DownloadState { op, done } => {
                if let Some(rec) = self.downloads.iter_mut().find(|d| d.op == Some(op)) {
                    if done {
                        rec.op = None;
                    }
                }
            }
            UiEvent::Music { pane, bars } => {
                if self.music_view == Some(pane) {
                    let level = bars.iter().map(|b| *b as f32).sum::<f32>()
                        / (bars.len().max(1) as f32)
                        / 255.0;
                    self.music_bars = bars;
                    self.music_history.push_back(level);
                    while self.music_history.len() > 160 {
                        self.music_history.pop_front();
                    }
                }
            }
            UiEvent::MusicState {
                paused,
                rate_pct,
                volume_pct,
                muted,
            } => {
                self.music_paused = paused;
                self.music_rate = rate_pct as f32 / 100.0;
                self.music_volume = if muted { 0.0 } else { volume_pct as f32 / 100.0 };
            }
            UiEvent::MusicError(err) => {
                self.toast(format!("{}: {err}", crate::i18n::tr("Music")), Icon::Warning);
                self.music_error = Some(err);
            }
            UiEvent::MusicCard(on) => self.toast(
                if on {
                    crate::i18n::tr("Music card shown")
                } else {
                    crate::i18n::tr("Music card hidden")
                },
                Icon::Check,
            ),
            UiEvent::PageTools { pane, tools } => {
                // Only the page in front matters to an agent.
                if self.tabs[self.active].focused().id == pane {
                    self.page_tools = serde_json::from_str::<Vec<PageTool>>(&tools).unwrap_or_default();
                    self.page_tools_pane = pane;
                }
            }
            UiEvent::WebMcpResult {
                id,
                ok,
                result,
                error,
            } => {
                if let Some(reply) = self.webmcp_pending.remove(&id) {
                    let _ = reply.send(if ok {
                        control::Response::ok(
                            serde_json::from_str(&result).unwrap_or(serde_json::Value::Null),
                        )
                    } else {
                        control::Response::err(error)
                    });
                }
            }
        }
    }

    fn on_title(&mut self, pane_id: u64, title: String) {
        let Some((tab_idx, pane_idx)) = self.pane_position(pane_id) else {
            return;
        };
        let clean = title.trim().to_string();
        let url = self.tabs[tab_idx].panes[pane_idx].url.clone();
        let new_title = if clean.is_empty() {
            logic::title_from_url(&url)
        } else {
            clean
        };
        if self.tabs[tab_idx].panes[pane_idx].title == new_title {
            return;
        }
        self.tabs[tab_idx].panes[pane_idx].title = new_title.clone();
        self.session_dirty = true;
        // Keep the newest history entry for this address in step with the
        // page's own title as it settles.
        if !self.tabs[tab_idx].private && !url.is_empty() {
            if let Some(h) = self.history.iter_mut().rev().find(|h| h.url == url) {
                if h.visited_at + 30 >= now_unix() && h.title != new_title {
                    h.title = new_title;
                    self.store.save_history(&self.history);
                }
            }
        }
        if tab_idx == self.active && self.tabs[tab_idx].is_focused_at(pane_idx) {
            self.update_window_title();
        }
    }

    fn on_load_started(&mut self, pane_id: u64, url: &str) {
        let Some((tab_idx, pane_idx)) = self.pane_position(pane_id) else {
            return;
        };
        let pane = &mut self.tabs[tab_idx].panes[pane_idx];
        pane.loading = true;
        pane.reading = false;
        if is_loadable(url) || url == "about:blank" {
            pane.url = url.to_string();
        }
        if pane.title == "New Tab" {
            pane.title = logic::title_from_url(&pane.url);
        }
        self.session_dirty = true;
        if tab_idx == self.active && self.tabs[tab_idx].is_focused_at(pane_idx) {
            self.update_window_title();
        }
    }

    fn on_load_finished(&mut self, pane_id: u64, url: &str) {
        let Some((tab_idx, pane_idx)) = self.pane_position(pane_id) else {
            return;
        };
        {
            let pane = &mut self.tabs[tab_idx].panes[pane_idx];
            pane.loading = false;
            if is_loadable(url) || url == "about:blank" {
                pane.url = url.to_string();
            }
            if pane.title.trim().is_empty() || pane.title == "New Tab" {
                pane.title = logic::title_from_url(&pane.url);
            }
        }
        let (pane_url, pane_title, private) = {
            let pane = &self.tabs[tab_idx].panes[pane_idx];
            (pane.url.clone(), pane.title.clone(), self.tabs[tab_idx].private)
        };
        if !private && store::is_restorable_address(&pane_url) && pane_url != "about:blank" {
            self.record_visit(&pane_url, &pane_title);
        }
        self.apply_page_scripts(tab_idx);
        // A new site may be one the person excused (or not).
        self.refresh_blocking();
        if tab_idx == self.active && self.tabs[tab_idx].is_focused_at(pane_idx) {
            if self.find.open && !self.find.query.is_empty() {
                if let Some(wv) = &self.tabs[tab_idx].panes[pane_idx].webview {
                    let _ = wv.evaluate_script(&scripts::find_run_script(&self.find.query));
                }
            }
            self.update_window_title();
        }
        self.session_dirty = true;
    }

    fn record_visit(&mut self, url: &str, title: &str) {
        push_visit(&mut self.history, url, title, now_unix(), HISTORY_LIMIT);
        self.store.save_history(&self.history);
    }

    fn poll_active_url(&mut self) {
        if self.last_url_poll.elapsed() < Duration::from_millis(700) {
            return;
        }
        self.last_url_poll = Instant::now();
        // Redirects and client-side navigation change the URL without a load
        // event we can rely on; ask the webviews what they are showing.
        let mut updates: Vec<(usize, String)> = Vec::new();
        if let Some(tab) = self.tabs.get(self.active) {
            for (i, pane) in tab.panes.iter().enumerate() {
                let Some(wv) = &pane.webview else {
                    continue;
                };
                let Ok(url) = wv.url() else {
                    continue;
                };
                if url.is_empty() || url == "about:blank" || url == pane.url || !is_loadable(&url) {
                    continue;
                }
                updates.push((i, url));
            }
        }
        let private = self.tabs[self.active].private;
        for (i, url) in updates {
            let reading = self.tabs[self.active].panes[i].reading;
            self.tabs[self.active].panes[i].url = url.clone();
            self.session_dirty = true;
            if !reading && !private {
                let title = self.tabs[self.active].panes[i].title.clone();
                self.record_visit(&url, &title);
            }
        }
        // Sound marks for the tab rows, from WebView2's own state.
        let mut audio: Vec<(usize, usize, bool, bool)> = Vec::new();
        for (ti, tab) in self.tabs.iter().enumerate() {
            for (pi, pane) in tab.panes.iter().enumerate() {
                if let Some(wv) = &pane.webview {
                    let (playing, muted) = crate::audio::state(wv);
                    audio.push((ti, pi, playing, muted));
                }
            }
        }
        for (ti, pi, playing, muted) in audio {
            self.tabs[ti].panes[pi].playing_audio = playing;
            self.tabs[ti].panes[pi].muted = muted;
        }
    }

    /// Mute or unmute every pane of a tab.
    pub fn set_tab_muted(&mut self, idx: usize, muted: bool, ctx: &egui::Context) {
        if idx >= self.tabs.len() {
            return;
        }
        for pane in &mut self.tabs[idx].panes {
            if let Some(wv) = &pane.webview {
                crate::audio::set_muted(wv, muted);
            }
            pane.muted = muted;
        }
        ctx.request_repaint();
    }

    // ------------------------------------------------------------------
    // Webviews
    // ------------------------------------------------------------------

    fn initial_web_area(&self) -> Rect {
        let inner = self.window.inner_size();
        let scale = self.window.scale_factor() as f32;
        let w = inner.width as f32 / scale;
        let h = inner.height as f32 / scale;
        let side = if self.prefs.sidebar_visible { 236.0 } else { 0.0 };
        let top = if self.prefs.sidebar_visible { 0.0 } else { 40.0 };
        Rect::from_min_max(
            pos2(side, top),
            pos2(w.max(side + 64.0), h.max(top + 64.0)),
        )
    }

    fn wv_theme(&self) -> WvTheme {
        match self.prefs.theme {
            ThemePref::Light => WvTheme::Light,
            ThemePref::Dark => WvTheme::Dark,
            ThemePref::System => WvTheme::Auto,
        }
    }

    /// Every pane of a tab that is on screen gets its webview.
    pub fn ensure_tab_panes(&mut self, tab_idx: usize) {
        if tab_idx >= self.tabs.len() {
            return;
        }
        for pane_idx in 0..self.tabs[tab_idx].panes.len() {
            self.ensure_pane_webview(tab_idx, pane_idx);
        }
    }

    pub fn ensure_focused_webview(&mut self) {
        let tab = self.active;
        let pane = self.tabs.get(tab).map(|t| t.focus_index()).unwrap_or(0);
        self.ensure_pane_webview(tab, pane);
    }

    pub fn ensure_pane_webview(&mut self, tab_idx: usize, pane_idx: usize) {
        if tab_idx >= self.tabs.len()
            || pane_idx >= self.tabs[tab_idx].panes.len()
            || self.tabs[tab_idx].panes[pane_idx].webview.is_some()
        {
            return;
        }
        // A blank pane is drawn by the interface (the home field, or a quiet
        // tile), not by an empty page engine: about:blank is just black.
        if self.tabs[tab_idx].panes[pane_idx].url.is_empty() {
            return;
        }
        let id = self.tabs[tab_idx].panes[pane_idx].id;
        let private = self.tabs[tab_idx].private;
        let combos = keys::all_combos(&self.prefs.shortcuts);
        let pip = keys::combo_for(keys::Action::FloatVideo, &self.prefs.shortcuts);
        let mut initial = scripts::init_script(
            self.prefs.adblock,
            &self.prefs.shield_paused,
            &combos,
            &pip,
        );
        // YouTube ad data must be pruned before the page's own code runs.
        initial.push('\n');
        initial.push_str(&scripts::youtube_bootstrap_script());
        // WebMCP has to exist before the page asks for it.
        initial.push('\n');
        initial.push_str(&scripts::webmcp_shim_script());
        let wv_theme = self.wv_theme();
        let area = self.last_web_area.unwrap_or_else(|| self.initial_web_area());
        let bounds = wv_rect(area);

        let bus = self.bus.clone();
        let ctx = self.repaint.clone();
        let Some(parent) = self.current_hwnd().map(RawHwnd) else {
            return;
        };
        let downloads_dir = self.store.downloads_dir.clone();

        // Handlers only ever enqueue what happened; the app applies it on the
        // main thread at the top of the next frame.
        let ipc = {
            let bus = bus.clone();
            let ctx = ctx.clone();
            move |req: wry::http::Request<String>| {
                handle_ipc(id, req.body(), &bus, &ctx);
            }
        };
        let title_handler = {
            let bus = bus.clone();
            let ctx = ctx.clone();
            move |title: String| push_event(&bus, &ctx, UiEvent::Title(id, title))
        };
        let load_handler = {
            let bus = bus.clone();
            let ctx = ctx.clone();
            move |event: PageLoadEvent, url: String| match event {
                PageLoadEvent::Started => push_event(&bus, &ctx, UiEvent::LoadStarted(id, url)),
                PageLoadEvent::Finished => push_event(&bus, &ctx, UiEvent::LoadFinished(id, url)),
                #[allow(unreachable_patterns)]
                _ => {}
            }
        };
        let new_window = {
            let bus = bus.clone();
            let ctx = ctx.clone();
            move |url: String, _features: wry::NewWindowFeatures| {
                push_event(&bus, &ctx, UiEvent::NewWindow(url));
                NewWindowResponse::Deny
            }
        };
        let download_started = {
            let bus = bus.clone();
            let ctx = ctx.clone();
            let dir = downloads_dir.clone();
            move |url: String, path: &mut PathBuf| -> bool {
                // "Add to Chrome" on the store starts a CRX download that
                // WebView2 cannot finish. Stop it and install it ourselves.
                if let Some(id) = crate::webstore::extension_id_from_download_url(&url) {
                    push_event(&bus, &ctx, UiEvent::StoreExtension { id });
                    return false;
                }
                let suggested = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| store::filename_from_url(&url));
                let _ = std::fs::create_dir_all(&dir);
                let target = unique_download_path(&dir, &suggested);
                let filename = target
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("download")
                    .to_string();
                let path_string = target.to_string_lossy().to_string();
                *path = target;
                push_event(
                    &bus,
                    &ctx,
                    UiEvent::DownloadStarted {
                        url,
                        filename,
                        path: path_string,
                        private,
                    },
                );
                true
            }
        };
        let download_completed = {
            let bus = bus.clone();
            let ctx = ctx.clone();
            move |url: String, path: Option<PathBuf>, success: bool| {
                push_event(
                    &bus,
                    &ctx,
                    UiEvent::DownloadCompleted {
                        url,
                        path: path.map(|p| p.to_string_lossy().to_string()),
                        success,
                        private,
                    },
                );
            }
        };

        let mut builder = WebViewBuilder::new_with_web_context(&mut self.web_context)
            .with_bounds(bounds)
            .with_visible(false)
            .with_incognito(private)
            // The extension switch is WebView2's; the folders themselves are
            // loaded below, where a failure can be reported.
            .with_browser_extensions_enabled(true)
            .with_theme(wv_theme)
            .with_browser_accelerator_keys(false)
            .with_autoplay(true)
            .with_devtools(true)
            .with_initialization_script(initial)
            .with_ipc_handler(ipc)
            .with_document_title_changed_handler(title_handler)
            .with_on_page_load_handler(load_handler)
            .with_new_window_req_handler(new_window)
            .with_download_started_handler(download_started)
            .with_download_completed_handler(download_completed)
            .with_navigation_handler(|_url| true);
        // Network settings are read when a view is made; applying them
        // remakes the views (see `apply_network`).
        if let Ok(Some(proxy)) = logic::parse_proxy(&self.prefs.proxy) {
            let endpoint = wry::ProxyEndpoint {
                host: proxy.host,
                port: proxy.port,
            };
            builder = builder.with_proxy_config(if proxy.socks {
                wry::ProxyConfig::Socks5(endpoint)
            } else {
                wry::ProxyConfig::Http(endpoint)
            });
        }
        if !self.prefs.user_agent.trim().is_empty() {
            builder = builder.with_user_agent(self.prefs.user_agent.trim().to_string());
        }

        match builder.build_as_child(&parent) {
            Ok(wv) => {
                let pane = &self.tabs[tab_idx].panes[pane_idx];
                if !pane.url.is_empty() {
                    let _ = wv.load_url(&pane.url);
                }
                if (pane.zoom - 1.0).abs() > 0.001 {
                    let _ = wv.zoom(pane.zoom);
                }
                self.tabs[tab_idx].panes[pane_idx].webview = Some(wv);
                // A fresh view is not the one on screen, even in the same place.
                self.web_shown.retain(|(shown_id, _)| *shown_id != id);
                // Network-level ad blocking rides on the raw WebView2 that
                // wry hands out.
                let blocker = self.tabs[tab_idx].panes[pane_idx].blocker.clone();
                let host = self.tabs[tab_idx].panes[pane_idx].host();
                blocker.set_on(blocking_on(
                    self.prefs.adblock,
                    &self.prefs.shield_paused,
                    host.as_deref(),
                ));
                let page_host = self.tabs[tab_idx].panes[pane_idx].page_host.clone();
                let filters = self.filters.clone();
                if let Some(wv) = &self.tabs[tab_idx].panes[pane_idx].webview {
                    let _ = crate::netblock::attach(wv, &blocker, filters, page_host);
                    let _ = crate::downloads::attach(wv, self.bus.clone(), self.repaint.clone());
                    let _ = crate::wvsettings::apply(wv, self.prefs.passwords, self.prefs.passwords);
                    let _ = extensions::load_into(
                        wv,
                        &self.store.extensions_dir,
                        &self.prefs.extensions_disabled,
                        self.extension_errors.clone(),
                        self.extension_runtime_ids.clone(),
                    );
                }
            }
            Err(err) => {
                self.tabs[tab_idx].panes[pane_idx].loading = false;
                self.toast(
                    format!("{}: {err}", crate::i18n::tr("Couldn't start the page engine")),
                    Icon::Warning,
                );
            }
        }
    }

    /// Push the current site's hidden selectors and ad-blocking decision into
    /// every live page of a tab.
    pub fn apply_page_scripts(&self, tab_idx: usize) {
        let Some(tab) = self.tabs.get(tab_idx) else {
            return;
        };
        for pane in &tab.panes {
            let Some(wv) = &pane.webview else {
                continue;
            };
            let Some(host) = pane.host() else {
                continue;
            };
            let site = logic::site_key(&host);
            let mut selectors = hidden_for_site(&self.hidden_rules, &pane.local_hidden, &host);
            // Filter lists hide their own clutter too (## selectors).
            for selector in self.filters.cosmetic_for(&pane.url) {
                if !selectors.contains(&selector) {
                    selectors.push(selector);
                }
            }
            let _ = wv.evaluate_script(&scripts::hidden_sync_script(&selectors));
            // The scriptlets the lists call, once per address (a new page
            // starts a fresh window, and the guard is per document).
            let scriptlets = self.filters.scriptlets_for(&pane.url);
            if !scriptlets.is_empty() {
                let url = serde_json::to_string(&pane.url).unwrap_or_else(|_| "\"\"".into());
                let guarded = format!(
                    "if (window.__searchScriptletUrl !== {url}) {{ window.__searchScriptletUrl = {url}; {scriptlets} }}"
                );
                let _ = wv.evaluate_script(&guarded);
            }
            let ads_on = self.prefs.adblock && !self.is_shield_paused(&site);
            let _ = wv.evaluate_script(&scripts::ads_script(ads_on));
            // The player's own ads need more than a request refused.
            if ads_on && (host == "youtube.com" || host.ends_with(".youtube.com")) {
                let _ = wv.evaluate_script(&scripts::youtube_script());
            }
            // The music screen's bridge (it only listens when asked).
            if host == "youtube.com" || host.ends_with(".youtube.com") {
                let _ = wv.evaluate_script(&scripts::music_bridge_script());
                if self.music_view == Some(pane.id) {
                    let _ = wv.evaluate_script(&scripts::music_on_script(true));
                }
            }
        }
    }

    pub fn is_shield_paused(&self, site: &str) -> bool {
        self.prefs
            .shield_paused
            .iter()
            .any(|s| logic::site_matches(s, site))
    }

    /// Bring every pane's network blocking in line with the settings and the
    /// site it is showing: the per-site pause covers both the hiding and the
    /// blocking.
    pub fn refresh_blocking(&mut self) {
        let adblock = self.prefs.adblock;
        let paused = self.prefs.shield_paused.clone();
        for tab in &mut self.tabs {
            for pane in &mut tab.panes {
                let host = pane.host();
                pane.blocker
                    .set_on(blocking_on(adblock, &paused, host.as_deref()));
            }
        }
    }

    pub fn clear_find_highlights(&self) {
        for tab in &self.tabs {
            for pane in &tab.panes {
                if let Some(wv) = &pane.webview {
                    let _ = wv.evaluate_script(&scripts::find_clear_script());
                }
            }
        }
    }

    /// Place, show or hide the native webviews for the panes of the tab in
    /// front. Native views always float above egui's surface, so a panel or
    /// the field drawer over the page means every webview is hidden for that
    /// frame.
    pub fn sync_webview(&mut self, web_area: Option<Rect>, ctx: &egui::Context) {
        self.last_web_area = web_area;
        // A tab being shown in another window moves its pages there first.
        if self.tabs.get(self.active).map(|t| t.window) != Some(self.drawing_window) {
            if let Some(hwnd) = self.window_hwnds.get(&self.drawing_window).copied() {
                let active = self.active;
                let ids: Vec<u64> = self.tabs[active].panes.iter().map(|p| p.id).collect();
                eprintln!(
                    "[multi] moving tab {} (window {:?}) to window {} hwnd {hwnd}",
                    self.tabs[active].id, self.tabs[active].window, self.drawing_window
                );
                for pane in &self.tabs[active].panes {
                    if let Some(wv) = &pane.webview {
                        let _ = wv.reparent(hwnd);
                    }
                }
                self.tabs[active].window = self.drawing_window;
                // They were placed in the old window: every window forgets
                // them, so the old one will not hide what this one shows.
                self.forget_shown(&ids);
            }
        }
        // The request handler reads each pane's site from here for $domain
        // rules; keep it current in one place.
        for tab in &self.tabs {
            for pane in &tab.panes {
                if let Ok(mut host) = pane.page_host.lock() {
                    let now = pane.host().unwrap_or_default();
                    if *host != now {
                        *host = now;
                    }
                }
            }
        }
        let desired: Vec<(u64, Rect)> = match web_area {
            Some(area) if self.panel == Panel::None => {
                let tab = &self.tabs[self.active];
                let music = self.music_view;
                layout_rects(&tab.layout, area, PANE_GAP)
                    .into_iter()
                    .filter(|(id, _)| music != Some(*id))
                    .map(|(id, cell)| (id, webview_rect(cell, tab.panes.len())))
                    .collect()
            }
            _ => Vec::new(),
        };

        // Hide what is no longer wanted.
        let shown = std::mem::take(&mut self.web_shown);
        let mut keep: Vec<(u64, Rect)> = Vec::new();
        for (pane_id, rect) in shown {
            if desired.iter().any(|(id, _)| *id == pane_id) {
                keep.push((pane_id, rect));
            } else if let Some((tab_idx, pane_idx)) = self.pane_position(pane_id) {
                if let Some(wv) = &self.tabs[tab_idx].panes[pane_idx].webview {
                    let _ = wv.set_visible(false);
                    // Hand the keyboard back to egui: a hidden WebView2 keeps
                    // the focus otherwise, and shortcuts typed over a panel
                    // would go nowhere.
                    let _ = wv.focus_parent();
                }
            }
        }
        self.web_shown = keep;

        // Pages glide to their new cells when a split opens or closes; while a
        // divider is being dragged they follow the pointer exactly.
        let dragging = ctx.input(|i| i.pointer.primary_down());
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
        for (pane_id, rect) in desired {
            let Some((tab_idx, pane_idx)) = self.pane_position(pane_id) else {
                continue;
            };
            let Some(wv) = &self.tabs[tab_idx].panes[pane_idx].webview else {
                continue;
            };
            let previous = self
                .web_shown
                .iter()
                .find(|(id, _)| *id == pane_id)
                .map(|(_, r)| *r);
            let place = match previous {
                Some(prev) if prev != rect && !dragging => {
                    let (next, moving) = crate::motion::approach(prev, rect, dt);
                    if moving {
                        ctx.request_repaint();
                    }
                    next
                }
                _ => rect,
            };
            let already = self
                .web_shown
                .iter()
                .any(|(id, r)| *id == pane_id && *r == rect);
            if already {
                continue;
            }
            let _ = wv.set_bounds(wv_rect(place));
            let _ = wv.set_visible(true);
            self.web_shown.retain(|(id, _)| *id != pane_id);
            self.web_shown.push((pane_id, place));
        }

        if self.pending_focus_webview {
            self.pending_focus_webview = false;
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            // When egui has something to type into (the field, a strip, a
            // panel), the keyboard belongs to it, not to the page.
            let egui_wants_keys = self.field.open
                || self.field.tab_switch
                || self.panel != Panel::None
                || self.find.open
                || self.hide.active;
            if egui_wants_keys {
                for pane in &self.tabs[self.active].panes {
                    if let Some(wv) = &pane.webview {
                        let _ = wv.focus_parent();
                    }
                }
                return;
            }
            // The page in front gets the keyboard; when the pane is blank it
            // is egui's, so every page must let go of it first (a WebView2
            // keeps the focus otherwise, and typing lands in the old pane).
            let focused = self.tabs[self.active].focused;
            let mut page = false;
            for pane in &self.tabs[self.active].panes {
                if let Some(wv) = &pane.webview {
                    if pane.id == focused {
                        page = true;
                    } else {
                        let _ = wv.focus_parent();
                    }
                }
            }
            if page {
                if let Some(wv) = self.tabs[self.active].webview() {
                    let _ = wv.focus();
                }
            } else if self.panel == Panel::None {
                self.field.focus_pending = true;
            }
        }
    }
}

impl App {
    // ------------------------------------------------------------------
    // Keyboard
    // ------------------------------------------------------------------

    fn handle_egui_keys(&mut self, ctx: &egui::Context) {
        // Capturing a new key for Settings takes the next key press, before
        // anything else can act on it.
        if let Some(action) = self.capturing_shortcut {
            let pressed = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
            });
            if let Some((key, modifiers)) = pressed {
                ctx.input_mut(|i| {
                    i.events.retain(|e| {
                        !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_))
                    });
                });
                if key == Key::Escape {
                    self.capturing_shortcut = None;
                } else if let Some(combo) = keys::format_combo(modifiers, key) {
                    if let Some(taken) = keys::conflict(&combo, action, &self.prefs.shortcuts) {
                        // Keep waiting: another key can be tried at once.
                        self.toast(
                            format!("{combo} {} {}", crate::i18n::tr("is already"), crate::i18n::tr_any(taken.label())),
                            Icon::Warning,
                        );
                    } else {
                        self.prefs
                            .shortcuts
                            .insert(action.id().to_string(), combo.clone());
                        self.store.save_prefs(&self.prefs);
                        self.capturing_shortcut = None;
                        self.push_combos_to_pages();
                        self.toast(format!("{} {} {combo}", crate::i18n::tr_any(action.label()), crate::i18n::tr("is now")), Icon::Check);
                    }
                }
            }
            return;
        }

        // The prefix key waits for its next key, tmux-style: everything typed
        // meanwhile belongs to the prefix, not to the page or the field.
        if let Some(armed) = self.prefix {
            if armed.elapsed() > Duration::from_millis(1600) {
                self.prefix = None;
            } else {
                let key = ctx.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        egui::Event::Key { key, pressed: true, .. } => Some(*key),
                        _ => None,
                    })
                });
                if let Some(key) = key {
                    ctx.input_mut(|i| {
                        i.events.retain(|e| {
                            !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_))
                        });
                    });
                    self.run_prefix_key(key, ctx);
                }
                return;
            }
        }

        // Escape closes whatever layer is open, innermost first.
        let escape = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if escape {
            if self.pending_consent.is_some() {
                self.allow_pending_consent(false, ctx);
                return;
            }
            if self.context_menu.is_some() {
                self.context_menu = None;
                return;
            }
            if self.renaming_space.is_some() {
                self.renaming_space = None;
                return;
            }
            if self.editing_bookmark.is_some() {
                self.editing_bookmark = None;
                return;
            }
            if self.renaming_folder.is_some() {
                self.renaming_folder = None;
                return;
            }
            if self.hide.active {
                self.cancel_hide(true, ctx);
                return;
            }
            if self.panel != Panel::None {
                self.close_panel(ctx);
                return;
            }
            if self.find.open {
                self.close_find(ctx);
                return;
            }
            if self.field.tab_switch {
                self.field.tab_switch = false;
                self.field.open = false;
                self.field.text.clear();
                self.field.picked = 0;
                self.field.focus_pending = self.is_blank_active();
                if !self.is_blank_active() {
                    self.pending_focus_webview = true;
                }
                return;
            }
            if self.field.open {
                self.dismiss_field(ctx);
                return;
            }
            if self.toast.is_some() {
                self.toast = None;
                return;
            }
        }

        // Tab folds the column, except where it is needed for moving between
        // fields: an open address drawer, a panel, an inline rename.
        let tab_free = !self.field.open
            && !self.field.tab_switch
            && self.panel == Panel::None
            && self.renaming_space.is_none()
            && self.renaming_group.is_none()
            && self.editing_bookmark.is_none()
            && self.renaming_folder.is_none()
            && !self.find.open
            && !self.hide.active;
        if tab_free && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
            self.toggle_column(ctx);
            return;
        }

        // Whatever the keymap says, richest combinations first so a shifted
        // key never falls through to its unshifted neighbour.
        let mut bindings: Vec<(String, Modifiers, Key)> = keys::all_combos(&self.prefs.shortcuts)
            .into_iter()
            .filter_map(|combo| {
                let (mods, key) = keys::parse_combo(&combo)?;
                Some((combo, mods, key))
            })
            .collect();
        bindings.sort_by_key(|(_, m, _)| {
            -((m.ctrl as i32) + (m.shift as i32) + (m.alt as i32))
        });
        let mut fired: Vec<String> = Vec::new();
        for (combo, mods, key) in bindings {
            if ctx.input_mut(|i| i.consume_key(mods, key)) {
                fired.push(combo);
            }
        }
        for n in 1..=9 {
            if let Some(key) = keys::key_from_name(&n.to_string()) {
                if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, key)) {
                    fired.push(format!("ctrl+{n}"));
                }
            }
        }
        for combo in fired {
            self.run_combo(&combo, ctx);
        }
    }

    /// Run whatever a combination means: a keymap action, or Ctrl+1..9.
    pub fn run_combo(&mut self, combo: &str, ctx: &egui::Context) {
        if let Some(action) = keys::action_for(combo, &self.prefs.shortcuts) {
            self.run_action(action, ctx);
            return;
        }
        if let Some(rest) = combo.strip_prefix("ctrl+") {
            if let Ok(n) = rest.parse::<usize>() {
                if (1..=9).contains(&n) {
                    self.jump_to_tab_number(n, ctx);
                }
            }
        }
    }

    pub fn run_action(&mut self, action: keys::Action, ctx: &egui::Context) {
        use keys::Action;
        match action {
            Action::AddressField => self.open_field(false, ctx),
            Action::SwitchTabField => self.open_field(true, ctx),
            Action::NewTab => self.new_blank_tab(false, ctx),
            Action::NewPrivateTab => self.new_blank_tab(true, ctx),
            Action::CloseTab => self.close_tab(self.active, ctx),
            Action::ReopenTab => self.reopen_closed_tab(ctx),
            Action::Reload => self.reload_active(false, ctx),
            Action::ReloadHard => self.reload_active(true, ctx),
            Action::ReadingMode => {
                if self.find.open {
                    self.find.open = false;
                }
                self.toggle_reader(ctx)
            }
            Action::FloatVideo => self.float_video(ctx),
            Action::DuplicateTab => self.duplicate_tab(self.active, ctx),
            Action::Prefix => self.arm_prefix(ctx),
            Action::Bookmark => self.toggle_bookmark_current(ctx),
            Action::BookmarksPanel => self.toggle_panel(Panel::Bookmarks, ctx),
            Action::Find => self.open_find(ctx),
            Action::HistoryPanel => self.toggle_panel(Panel::History, ctx),
            Action::DownloadsPanel => self.toggle_panel(Panel::Downloads, ctx),
            Action::SettingsPanel => self.toggle_panel(Panel::Settings, ctx),
            Action::HideElement => self.start_hide_mode(ctx),
            Action::HiddenPanel => self.toggle_panel(Panel::HiddenHere, ctx),
            Action::ToggleSidebar => {
                self.toggle_column(ctx)
            }
            Action::CopyAddress => self.copy_address(ctx),
            Action::PasteAndGo => self.paste_and_go(ctx),
            Action::ZoomIn => self.zoom_by(0.1, ctx),
            Action::ZoomOut => self.zoom_by(-0.1, ctx),
            Action::ZoomReset => self.zoom_reset(ctx),
            Action::NextTab => self.cycle_tab(1, ctx),
            Action::PrevTab => self.cycle_tab(-1, ctx),
            Action::Back => self.go_back(ctx),
            Action::Forward => self.go_forward(ctx),
            Action::DevTools => {
                if let Some(wv) = self.tabs[self.active].webview() {
                    wv.open_devtools();
                }
            }
            Action::Print => self.print_page(ctx),
            Action::Fullscreen => self.toggle_fullscreen(ctx),
        }
    }

    // ------------------------------------------------------------------
    // Field / suggestions
    // ------------------------------------------------------------------

    pub fn refresh_suggestions(&mut self) {
        // A leading ">" is the command palette, unless the field is the tab
        // switcher, where every word is a tab.
        if !self.field.tab_switch {
            if let Some(query) = logic::palette_query(&self.field.text) {
                self.field.suggestions = logic::filter_commands(query)
                    .into_iter()
                    .map(|c| Suggestion {
                        title: crate::i18n::tr(c.label).to_string(),
                        detail: if c.keys.is_empty() {
                            crate::i18n::tr(c.hint).to_string()
                        } else {
                            c.keys.to_string()
                        },
                        icon: Icon::Prompt,
                        action: SuggestionAction::Command(c.id),
                    })
                    .collect();
                if self.field.picked >= self.field.suggestions.len() {
                    self.field.picked = 0;
                }
                self.field.last_text = self.field.text.clone();
                self.field.last_mode = Some(self.field_mode());
                return;
            }
        }
        let briefs: Vec<logic::TabBrief> = self
            .tabs
            .iter()
            .map(|t| logic::TabBrief {
                id: t.id,
                title: if t.title().trim().is_empty() {
                    logic::title_from_url(t.url())
                } else {
                    t.title().to_string()
                },
                url: t.url().to_string(),
                private: t.private,
            })
            .collect();
        let history = rank_history(&self.history, now_unix());
        let bookmarks: Vec<logic::PageBrief> = self
            .bookmarks
            .iter()
            .rev()
            .map(|b| logic::PageBrief {
                title: b.title.clone(),
                url: b.url.clone(),
            })
            .collect();
        let engine_rows: &[String] = if self.prefs.engine_suggestions
            && self.engine_query == self.field.text.trim()
        {
            &self.engine_suggestions
        } else {
            &[]
        };
        let rows = logic::suggest(logic::SuggestInput {
            text: &self.field.text,
            tab_switch: self.field.tab_switch,
            engine: self.prefs.engine,
            suggestions_on: self.prefs.suggestions,
            active_tab: self.tabs.get(self.active).map(|t| t.id),
            tabs: &briefs,
            history: &history,
            bookmarks: &bookmarks,
            engine_suggestions: engine_rows,
            max: MAX_SUGGESTIONS,
        });
        self.field.suggestions = rows
            .into_iter()
            .map(|s| Suggestion {
                title: s.title,
                detail: s.detail,
                icon: match s.kind {
                    logic::SuggKind::DirectUrl => Icon::Globe,
                    logic::SuggKind::DirectSearch => Icon::Search,
                    logic::SuggKind::Tab => {
                        if s.private {
                            Icon::Private
                        } else {
                            Icon::Tab
                        }
                    }
                    logic::SuggKind::History => Icon::Clock,
                    logic::SuggKind::Bookmark => Icon::Star,
                    logic::SuggKind::Engine => Icon::Search,
                },
                action: match s.target {
                    logic::SuggTarget::Url(u) => SuggestionAction::Navigate(u),
                    logic::SuggTarget::Tab(id) => SuggestionAction::SwitchTab(id),
                },
            })
            .collect();
        if self.field.picked >= self.field.suggestions.len() {
            self.field.picked = 0;
        }
        self.field.last_text = self.field.text.clone();
        self.field.last_mode = Some(self.field_mode());
    }

    pub fn apply_suggestion(&mut self, index: usize, ctx: &egui::Context) {
        let Some(s) = self.field.suggestions.get(index).cloned() else {
            return;
        };
        match s.action {
            SuggestionAction::SwitchTab(id) => {
                if let Some(idx) = self.tab_index_by_id(id) {
                    self.activate_tab(idx, ctx);
                }
            }
            SuggestionAction::Navigate(url) => {
                let text = self.field.text.clone();
                self.navigate_active(&url, &text, ctx);
            }
            SuggestionAction::Command(id) => {
                if let Some(act) = palette_action(id) {
                    self.run_palette_action(act, ctx);
                }
            }
        }
    }

    pub fn submit_field(&mut self, ctx: &egui::Context) {
        if !self.field.tab_switch && logic::palette_query(&self.field.text).is_some() {
            if !self.field.suggestions.is_empty() {
                let i = self.field.picked.min(self.field.suggestions.len() - 1);
                self.apply_suggestion(i, ctx);
            }
            return;
        }
        let action = logic::submit_action(
            self.is_blank_active(),
            self.field.tab_switch,
            &self.field.text,
            self.field.picked,
            self.field.suggestions.len(),
            self.prefs.engine,
        );
        match action {
            logic::Submit::Navigate(url) => {
                let typed = self.field.text.clone();
                self.navigate_active(&url, &typed, ctx);
            }
            logic::Submit::SwitchTo(i) => self.apply_suggestion(i, ctx),
            logic::Submit::Dismiss => self.dismiss_field(ctx),
            logic::Submit::Nothing => {}
        }
    }

    pub fn dismiss_field(&mut self, ctx: &egui::Context) {
        let was_open = self.field.open || self.field.tab_switch;
        self.field.open = false;
        self.field.tab_switch = false;
        self.field.text.clear();
        self.field.picked = 0;
        self.field.suggestions.clear();
        self.field.last_text.clear();
        self.field.last_mode = None;
        let field_id = egui::Id::unique("search_field_input");
        ctx.memory_mut(|m| {
            if m.has_focus(field_id) {
                m.surrender_focus(field_id);
            }
        });
        if was_open && !self.is_blank_active() && self.panel == Panel::None {
            self.pending_focus_webview = true;
        }
    }

    pub fn open_field(&mut self, tab_switch: bool, ctx: &egui::Context) {
        let blank = self.is_blank_active();
        self.panel = Panel::None;
        self.close_find_bar_silent();
        self.cancel_hide_silent();
        if tab_switch {
            self.field.tab_switch = true;
            self.field.open = true;
            self.field.text.clear();
            self.field.select_all = false;
            self.field.picked = 0;
        } else {
            self.field.tab_switch = false;
            self.field.open = !blank;
            if blank {
                self.field.text.clear();
                self.field.select_all = false;
            } else {
                let url = self.current_url();
                if !url.is_empty() {
                    self.field.text = url;
                }
                self.field.select_all = true;
            }
            self.field.picked = 0;
        }
        self.field.focus_pending = true;
        self.field.last_text.clear();
        self.field.last_mode = None;
        self.field.suggestions.clear();
        self.repaint.send_viewport_cmd(ViewportCommand::Focus);
        // The page holds the keyboard after a click or a load; it must let go
        // or the field only blinks and typing stays in the page.
        if let Some(wv) = self.tabs[self.active].webview() {
            let _ = wv.focus_parent();
        }
        ctx.memory_mut(|m| m.request_focus(egui::Id::unique("search_field_input")));
    }

    pub fn after_field_text_changed(&mut self) {
        if self.field.text != self.field.last_text || Some(self.field_mode()) != self.field.last_mode
        {
            self.field.picked = 0;
            self.suggest_changed_at = Instant::now();
            self.refresh_suggestions();
        }
    }

    // ------------------------------------------------------------------
    // Navigation
    // ------------------------------------------------------------------

    pub fn navigate_active(&mut self, url: &str, _typed: &str, ctx: &egui::Context) {
        let idx = self.active;
        self.close_find_bar_silent();
        self.cancel_hide_silent();
        self.panel = Panel::None;
        {
            let pane = self.tabs[idx].focused_mut();
            pane.url = url.to_string();
            pane.reading = false;
            pane.loading = true;
            if pane.title == "New Tab" || pane.title.trim().is_empty() {
                pane.title = logic::title_from_url(url);
            }
        }
        self.update_window_title();
        self.ensure_focused_webview();
        if let Some(wv) = self.tabs[idx].webview() {
            let _ = wv.load_url(url);
        }
        self.field.open = false;
        self.field.tab_switch = false;
        self.field.text.clear();
        self.field.picked = 0;
        self.field.suggestions.clear();
        self.field.last_text.clear();
        self.field.last_mode = None;
        let field_id = egui::Id::unique("search_field_input");
        ctx.memory_mut(|m| {
            if m.has_focus(field_id) {
                m.surrender_focus(field_id);
            }
        });
        self.pending_focus_webview = true;
        self.session_dirty = true;
        ctx.request_repaint();
    }

    pub fn add_tab(
        &mut self,
        url: Option<String>,
        title: Option<String>,
        private: bool,
        pinned: bool,
        activate: bool,
        index: Option<usize>,
    ) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        let pane_id = self.next_pane_id;
        self.next_pane_id += 1;
        let pane = match url {
            Some(u) if !u.is_empty() => {
                Pane::restored(pane_id, &u, title.as_deref().unwrap_or(""))
            }
            _ => Pane::new(pane_id),
        };
        let tab = Tab {
            id,
            pinned,
            private,
            panes: vec![pane],
            focused: pane_id,
            layout: PaneNode::Leaf(pane_id),
            space: self.active_space,
            group: None,
            window: self.drawing_window,
        };
        let at = index.unwrap_or(self.tabs.len()).min(self.tabs.len());
        self.tabs.insert(at, tab);
        self.session_dirty = true;
        if activate {
            self.active = at;
            self.scroll_active_into_view = true;
        } else if at <= self.active {
            self.active += 1;
        }
        at
    }

    pub fn open_url_in_new_tab(&mut self, url: String, private: bool) {
        let ctx = self.repaint.clone();
        self.navigate_new_tab(url, private, &ctx);
    }

    pub fn navigate_new_tab(&mut self, url: String, private: bool, ctx: &egui::Context) {
        self.close_find_bar_silent();
        self.cancel_hide_silent();
        self.panel = Panel::None;
        let idx = self.add_tab(Some(url.clone()), None, private, false, true, None);
        self.activate_blank_field_reset();
        self.ensure_focused_webview();
        if let Some(wv) = self.tabs[idx].webview() {
            let _ = wv.load_url(&url);
        }
        self.pending_focus_webview = true;
        self.update_window_title();
        ctx.request_repaint();
    }

    fn activate_blank_field_reset(&mut self) {
        self.field.open = false;
        self.field.tab_switch = false;
        self.field.text.clear();
        self.field.picked = 0;
        self.field.suggestions.clear();
        self.field.last_text.clear();
        self.field.last_mode = None;
    }

    pub fn new_blank_tab(&mut self, private: bool, ctx: &egui::Context) {
        self.close_find_bar_silent();
        self.cancel_hide_silent();
        self.panel = Panel::None;
        self.activate_blank_field_reset();
        let idx = self.add_tab(None, None, private, false, true, None);
        self.active = idx;
        self.scroll_active_into_view = true;
        self.field.focus_pending = true;
        self.pending_focus_webview = false;
        self.update_window_title();
        ctx.request_repaint();
        ctx.memory_mut(|m| m.request_focus(egui::Id::unique("search_field_input")));
    }

    pub fn activate_tab(&mut self, idx: usize, ctx: &egui::Context) {
        if idx >= self.tabs.len() {
            return;
        }
        self.session_dirty = true;
        // On a narrow window, picking a tab goes back to the page.
        if self.is_compact(ctx) {
            self.compact_open = false;
        }
        // A music screen belongs to its tab; going elsewhere puts its page back.
        if self
            .music_view
            .and_then(|id| self.pane_position(id))
            .map(|(tab, _)| tab != idx)
            .unwrap_or(false)
        {
            self.close_music_view();
        }
        // A tab summoned out of a collapsed group brings the group open.
        if let Some(gid) = self.tabs[idx].group {
            if let Some(g) = self.groups.iter_mut().find(|g| g.id == gid) {
                if g.collapsed {
                    g.collapsed = false;
                    self.session_dirty = true;
                }
            }
        }
        self.active = idx;
        // A tab can only be on screen in one window: take it from the others.
        let window = self.drawing_window;
        self.claim_tab(window, idx);
        self.active_space = self.tabs[idx].space;
        self.panel = Panel::None;
        self.close_find_bar_silent();
        self.cancel_hide_silent();
        self.activate_blank_field_reset();
        self.scroll_active_into_view = true;
        self.confirm_clear_history = false;
        self.confirm_clear_data = false;
        if self.tabs[idx].is_blank() {
            self.field.focus_pending = true;
            self.pending_focus_webview = false;
        } else {
            self.ensure_tab_panes(idx);
            self.pending_focus_webview = true;
        }
        self.update_window_title();
        ctx.request_repaint();
    }

    pub fn cycle_tab(&mut self, delta: i32, ctx: &egui::Context) {
        // Within the workspace in front: the other workspaces are one click
        // away in the column, not one tab-step.
        let indices = self.tabs_in_space(self.active_space);
        if indices.len() < 2 {
            return;
        }
        let pos = indices.iter().position(|i| *i == self.active).unwrap_or(0);
        let next = indices[wrap_index(pos, delta, indices.len())];
        if next != self.active {
            self.activate_tab(next, ctx);
        }
    }

    pub fn jump_to_tab_number(&mut self, n: usize, ctx: &egui::Context) {
        let indices = self.tabs_in_space(self.active_space);
        if let Some(target) = tab_number_target(n, indices.len()) {
            self.activate_tab(indices[target], ctx);
        }
    }

    pub fn close_tab(&mut self, idx: usize, ctx: &egui::Context) {
        if idx >= self.tabs.len() {
            return;
        }
        let was_private = self.tabs[idx].private;
        let closed_space = self.tabs[idx].space;
        let tab = self.tabs.remove(idx);
        let focused_url = tab.focused().url.clone();
        let focused_title = tab.focused().title.clone();
        let pane_ids: Vec<u64> = tab.panes.iter().map(|p| p.id).collect();
        if !was_private && store::is_restorable_address(&focused_url) && focused_url != "about:blank" {
            self.closed.push(ClosedTab {
                url: focused_url,
                title: focused_title,
                pinned: tab.pinned,
            });
            if self.closed.len() > 20 {
                let drop_n = self.closed.len() - 20;
                self.closed.drain(0..drop_n);
            }
        }
        // Dropping the webviews closes their WebView2 controllers.
        for pane in tab.panes {
            drop(pane.webview);
        }
        self.web_shown.retain(|(id, _)| !pane_ids.contains(id));
        // A music screen whose pane is gone goes too.
        if self.music_view.map(|id| self.pane_position(id).is_none()).unwrap_or(false) {
            self.music_view = None;
        }
        // A group whose last tab just closed goes away too.
        self.prune_groups();
        self.session_dirty = true;
        self.close_find_bar_silent();
        self.cancel_hide_silent();

        if self.tabs.is_empty() {
            self.active = 0;
            self.activate_blank_field_reset();
            self.add_tab(None, None, false, false, true, None);
            self.field.focus_pending = self.panel == Panel::None;
            self.pending_focus_webview = false;
            self.update_window_title();
            ctx.request_repaint();
            return;
        }
        self.active = next_active_after_close(self.active, idx, self.tabs.len());
        // A workspace with no tabs left goes away, the way herdr closes one
        // with its last pane; the neighbour takes its place.
        if self.tabs_in_space(closed_space).is_empty() && self.spaces.len() > 1 {
            let pos = self.space_index(closed_space).unwrap_or(0);
            self.spaces.remove(pos);
            let next = self.spaces[pos.min(self.spaces.len() - 1)].id;
            if let Some(&first) = self.tabs_in_space(next).first() {
                self.active = first;
            }
        }
        self.active_space = self.tabs[self.active].space;
        self.activate_blank_field_reset();
        self.scroll_active_into_view = true;
        if self.tabs[self.active].is_blank() {
            self.field.focus_pending = self.panel == Panel::None;
            self.pending_focus_webview = false;
        } else {
            self.ensure_tab_panes(self.active);
            self.pending_focus_webview = self.panel == Panel::None;
        }
        self.fix_other_windows();
        self.update_window_title();
        ctx.request_repaint();
    }

    pub fn reopen_closed_tab(&mut self, ctx: &egui::Context) {
        let Some(closed) = self.closed.pop() else {
            self.toast(crate::i18n::tr("No closed tab to reopen"), Icon::Tab);
            return;
        };
        self.close_find_bar_silent();
        self.cancel_hide_silent();
        self.panel = Panel::None;
        self.activate_blank_field_reset();
        let insert_at = (self.active + 1).min(self.tabs.len());
        let idx = self.add_tab(
            Some(closed.url.clone()),
            Some(closed.title),
            false,
            closed.pinned,
            true,
            Some(insert_at),
        );
        self.active = idx;
        self.scroll_active_into_view = true;
        self.ensure_focused_webview();
        self.pending_focus_webview = true;
        self.update_window_title();
        ctx.request_repaint();
    }

    pub fn duplicate_tab(&mut self, idx: usize, ctx: &egui::Context) {
        if idx >= self.tabs.len() {
            return;
        }
        if self.tabs[idx].is_blank() {
            self.new_blank_tab(self.tabs[idx].private, ctx);
            return;
        }
        let url = if idx == self.active {
            self.current_url()
        } else {
            self.tabs[idx].url().to_string()
        };
        let title = self.tabs[idx].title().to_string();
        let private = self.tabs[idx].private;
        let pinned = self.tabs[idx].pinned;
        let group = self.tabs[idx].group;
        let insert_at = (idx + 1).min(self.tabs.len());
        self.close_find_bar_silent();
        self.cancel_hide_silent();
        self.panel = Panel::None;
        self.activate_blank_field_reset();
        let new_idx = self.add_tab(Some(url), Some(title), private, pinned, true, Some(insert_at));
        self.tabs[new_idx].group = group;
        self.active = new_idx;
        self.scroll_active_into_view = true;
        self.ensure_focused_webview();
        self.pending_focus_webview = true;
        self.update_window_title();
        ctx.request_repaint();
    }

    pub fn move_tab(&mut self, id: u64, target_index: usize) {
        let Some(from) = self.tab_index_by_id(id) else {
            return;
        };
        let len = self.tabs.len();
        if len == 0 || from == target_index.min(len - 1) {
            return;
        }
        let to = move_tab_insert(from, target_index, len);
        let active_id = self.tabs.get(self.active).map(|t| t.id);
        move_item(&mut self.tabs, from, to);
        if let Some(aid) = active_id {
            if let Some(pos) = self.tabs.iter().position(|t| t.id == aid) {
                self.active = pos;
            }
        }
        self.session_dirty = true;
        self.tab_row_centers.clear();
    }

    pub fn set_pinned(&mut self, idx: usize, pinned: bool) {
        if let Some(t) = self.tabs.get_mut(idx) {
            if t.pinned != pinned {
                t.pinned = pinned;
                if pinned {
                    // Pinned tabs are tiles, outside the grouped list.
                    t.group = None;
                    self.prune_groups();
                }
                self.session_dirty = true;
                self.scroll_active_into_view = true;
            }
        }
    }

    pub fn reload_active(&mut self, hard: bool, ctx: &egui::Context) {
        if self.is_blank_active() {
            return;
        }
        {
            let pane = self.tabs[self.active].focused_mut();
            pane.reading = false;
            pane.loading = true;
        }
        self.ensure_focused_webview();
        if let Some(wv) = self.tabs[self.active].webview() {
            if hard {
                let url = self.tabs[self.active].url().to_string();
                let _ = wv.load_url(&url);
            } else {
                let _ = wv.reload();
            }
        }
        if self.find.open && self.find.query.is_empty() {
            self.find.current = 0;
            self.find.total = 0;
        }
        self.pending_focus_webview = self.panel == Panel::None;
        ctx.request_repaint();
    }

    pub fn go_back(&mut self, ctx: &egui::Context) {
        if self.is_blank_active() {
            return;
        }
        if let Some(wv) = self.tabs[self.active].webview() {
            let _ = wv.go_back();
            self.pending_focus_webview = self.panel == Panel::None;
            ctx.request_repaint();
        }
    }

    pub fn go_forward(&mut self, ctx: &egui::Context) {
        if self.is_blank_active() {
            return;
        }
        if let Some(wv) = self.tabs[self.active].webview() {
            let _ = wv.go_forward();
            self.pending_focus_webview = self.panel == Panel::None;
            ctx.request_repaint();
        }
    }

    pub fn can_go_back(&self) -> bool {
        self.tabs[self.active]
            .webview()
            .and_then(|w| w.can_go_back().ok())
            .unwrap_or(false)
    }

    pub fn can_go_forward(&self) -> bool {
        self.tabs[self.active]
            .webview()
            .and_then(|w| w.can_go_forward().ok())
            .unwrap_or(false)
    }

    pub fn copy_address(&mut self, ctx: &egui::Context) {
        if self.is_blank_active() {
            self.toast(crate::i18n::tr("Nothing to copy on a new tab"), Icon::Copy);
            return;
        }
        let url = self.current_url();
        if !url.is_empty() {
            ctx.copy_text(url);
            self.toast(crate::i18n::tr("Address copied"), Icon::Copy);
        }
    }

    pub fn paste_and_go(&mut self, ctx: &egui::Context) {
        match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
            Ok(text) => {
                let raw = text.trim().to_string();
                if raw.is_empty() {
                    self.toast(crate::i18n::tr("Clipboard is empty"), Icon::Warning);
                    return;
                }
                if let Some(resolved) = logic::resolve_input(&raw, self.prefs.engine) {
                    let url = match resolved {
                        Resolved::Url(u) => u,
                        Resolved::Search(q) => self.prefs.engine.search_url(&q),
                    };
                    self.navigate_active(&url, &raw, ctx);
                }
            }
            Err(_) => self.toast(crate::i18n::tr("Couldn't read the clipboard"), Icon::Warning),
        }
    }

    pub fn zoom_by(&mut self, delta: f64, ctx: &egui::Context) {
        if self.is_blank_active() {
            return;
        }
        let pane = self.tabs[self.active].focused_mut();
        let z = (pane.zoom + delta).clamp(0.5, 3.0);
        pane.zoom = z;
        if let Some(wv) = &self.tabs[self.active].focused().webview {
            let _ = wv.zoom(z);
        }
        self.toast(format!("{} {}%", crate::i18n::tr("Zoom"), (z * 100.0).round() as i32), Icon::Search);
        ctx.request_repaint();
    }

    pub fn zoom_reset(&mut self, ctx: &egui::Context) {
        if self.is_blank_active() {
            return;
        }
        self.tabs[self.active].focused_mut().zoom = 1.0;
        if let Some(wv) = &self.tabs[self.active].focused().webview {
            let _ = wv.zoom(1.0);
        }
        self.toast(crate::i18n::tr("Zoom 100%"), Icon::Search);
        ctx.request_repaint();
    }
}

impl App {
    // ------------------------------------------------------------------
    // Sidebar / panels
    // ------------------------------------------------------------------

    pub fn set_sidebar_visible(&mut self, visible: bool, ctx: &egui::Context) {
        if self.prefs.sidebar_visible == visible {
            return;
        }
        self.prefs.sidebar_visible = visible;
        self.store.save_prefs(&self.prefs);
        ctx.request_repaint();
    }

    /// Whether the window is narrow enough to lay out like a phone.
    pub fn is_compact(&self, ctx: &egui::Context) -> bool {
        ctx.input(|i| {
            i.viewport()
                .inner_rect
                .map(|r| r.width())
                .unwrap_or(f32::INFINITY)
        }) < COMPACT_W
    }

    /// Whether the column is open right now: the compact screen state in a
    /// narrow window, the saved preference otherwise.
    pub fn column_open(&self, ctx: &egui::Context) -> bool {
        if self.is_compact(ctx) {
            self.compact_open
        } else {
            self.prefs.sidebar_visible
        }
    }

    /// Tab and the logo: open or fold the column in whichever layout is in
    /// use. On a narrow window that is a screen of its own, not a slice.
    pub fn toggle_column(&mut self, ctx: &egui::Context) {
        if self.is_compact(ctx) {
            self.compact_open = !self.compact_open;
            ctx.request_repaint();
        } else {
            let visible = self.prefs.sidebar_visible;
            self.set_sidebar_visible(!visible, ctx);
        }
    }

    /// Drop every live webview and make them again, for changes that only
    /// apply when a view is created (theme, extensions). Pages reload in
    /// place; only the tab in front gets its views back at once.
    pub fn rebuild_webviews(&mut self) {
        for tab in &mut self.tabs {
            for pane in &mut tab.panes {
                if let Some(wv) = pane.webview.take() {
                    drop(wv);
                }
                pane.reading = false;
                pane.loading = true;
            }
        }
        self.web_shown.clear();
        self.find.open = false;
        self.find.query.clear();
        self.find.current = 0;
        self.find.total = 0;
        self.hide.active = false;
        if !self.is_blank_active() {
            self.ensure_tab_panes(self.active);
            self.pending_focus_webview = self.panel == Panel::None;
        }
    }

    pub fn refresh_extensions(&mut self) {
        self.extensions = extensions::list_extensions(&self.store.extensions_dir);
    }

    /// Tell every live page the current key combinations, so a rebound key
    /// works in a page without reloading it.
    pub fn push_combos_to_pages(&self) {
        let combos = keys::all_combos(&self.prefs.shortcuts);
        let pip = keys::combo_for(keys::Action::FloatVideo, &self.prefs.shortcuts);
        let script = scripts::combos_script(&combos, &pip);
        for tab in &self.tabs {
            for pane in &tab.panes {
                if let Some(wv) = &pane.webview {
                    let _ = wv.evaluate_script(&script);
                }
            }
        }
    }

    pub fn is_extension_enabled(&self, id: &str) -> bool {
        !self.prefs.extensions_disabled.iter().any(|x| x == id)
    }

    /// Switch one extension on or off; pages reload with the change.
    pub fn set_extension_enabled(&mut self, id: &str, on: bool, ctx: &egui::Context) {
        let changed = if on {
            let before = self.prefs.extensions_disabled.len();
            self.prefs.extensions_disabled.retain(|x| x != id);
            self.prefs.extensions_disabled.len() != before
        } else if self.prefs.extensions_disabled.iter().any(|x| x == id) {
            false
        } else {
            self.prefs.extensions_disabled.push(id.to_string());
            true
        };
        if changed {
            self.store.save_prefs(&self.prefs);
            self.rebuild_webviews();
            ctx.request_repaint();
        }
    }

    /// Install the extension whose Chrome Web Store link is on the clipboard:
    /// download, check the signature, unpack - on a worker thread.
    pub fn install_extension_from_link(&mut self, ctx: &egui::Context) {
        if self.extension_install_rx.is_some() {
            self.toast(crate::i18n::tr("An extension is already being installed"), Icon::Warning);
            return;
        }
        let text = arboard::Clipboard::new()
            .and_then(|mut c| c.get_text())
            .unwrap_or_default();
        let Some(id) = crate::webstore::extension_id_from_url(&text) else {
            self.toast(
                crate::i18n::tr("Copy a Chrome Web Store extension link first"),
                Icon::Warning,
            );
            return;
        };
        self.start_extension_install(id, ctx);
    }

    /// The chrome-extension:// address of one of an extension's pages. None
    /// until WebView2 has loaded it and named its runtime id.
    pub fn extension_page_url(&self, folder: &str, page: &str) -> Option<String> {
        let ids = self.extension_runtime_ids.lock().ok()?;
        let id = ids.get(folder)?;
        Some(format!("chrome-extension://{id}/{page}"))
    }

    /// Where a popup window should open: beside the sidebar near the
    /// bottom-left extensions button, on the main window's screen.
    fn popup_anchor_now(&self, w: f32, h: f32) -> [f32; 2] {
        let ppp = self.repaint.pixels_per_point();
        let (x, y) = self
            .window
            .outer_position()
            .map(|p| (p.x as f32 / ppp, p.y as f32 / ppp))
            .unwrap_or((80.0, 80.0));
        let inner = self.window.inner_size();
        let main_w = inner.width as f32 / self.window.scale_factor() as f32;
        let main_h = inner.height as f32 / self.window.scale_factor() as f32;
        let sidebar = if self.prefs.sidebar_visible && !self.is_compact(&self.repaint) {
            236.0
        } else {
            0.0
        };
        popup_anchor(x, y, main_w, main_h, sidebar, w, h)
    }

    /// Open an extension: its popup as a small window of its own sized to the
    /// page, or its options page in a tab when it has no popup.
    pub fn open_extension(&mut self, ext: &ExtensionInfo, ctx: &egui::Context) {
        if !self.is_extension_enabled(&ext.id) {
            self.toast(crate::i18n::tr("Turn the extension on first"), Icon::Warning);
            return;
        }
        if let Some(page) = ext.popup.clone() {
            self.open_extension_popup(ext, page, ctx);
            return;
        }
        let Some(page) = ext.options.clone() else {
            self.toast(
                crate::i18n::tr("This extension has no page to open"),
                Icon::Warning,
            );
            return;
        };
        if let Some(url) = self.extension_page_url(&ext.id, &page) {
            self.navigate_new_tab(url, false, ctx);
            return;
        }
        // No webview has loaded extensions yet (the home tab is drawn by
        // egui alone). A blank page view starts WebView2's extension loader;
        // the poll opens the page as soon as it has its runtime id.
        self.pending_extension_open = Some(PendingExtensionOpen {
            folder: ext.id.clone(),
            page,
            name: ext.name.clone(),
            popup_id: None,
        });
        let has_live = self
            .tabs
            .iter()
            .any(|t| t.panes.iter().any(|p| p.webview.is_some()));
        if !has_live {
            self.navigate_new_tab("about:blank".into(), false, ctx);
        }
        self.toast(crate::i18n::tr("Opening the extension…"), Icon::Puzzle);
        ctx.request_repaint();
    }

    /// Show an extension popup in its own small window. Opening the same
    /// extension again closes the popup, like a toolbar button.
    fn open_extension_popup(&mut self, ext: &ExtensionInfo, page: String, ctx: &egui::Context) {
        if let Some(existing) = self.extension_popups.iter().find(|p| p.folder == ext.id) {
            let id = existing.id;
            self.close_extension_popup(id, ctx);
            return;
        }
        let id = self.next_popup_id;
        self.next_popup_id += 1;
        let known = self.extension_page_url(&ext.id, &page);
        let size = (POPUP_INITIAL_W, POPUP_INITIAL_H);
        let position = self.popup_anchor_now(size.0, size.1);
        self.extension_popups.push(ExtensionPopup {
            id,
            folder: ext.id.clone(),
            name: ext.name.clone(),
            page: page.clone(),
            url: known.clone().unwrap_or_default(),
            position,
            hwnd: None,
            webview: None,
            measured: Arc::new(std::sync::Mutex::new(None)),
            applied_size: size,
            last_bounds: None,
            loading_page: known.is_none(),
            placed: false,
        });
        if known.is_none() {
            self.pending_extension_open = Some(PendingExtensionOpen {
                folder: ext.id.clone(),
                page,
                name: ext.name.clone(),
                popup_id: Some(id),
            });
            self.toast(crate::i18n::tr("Opening the extension…"), Icon::Puzzle);
        }
        ctx.request_repaint();
    }

    /// Close a popup window and forget its page.
    pub fn close_extension_popup(&mut self, id: u64, ctx: &egui::Context) {
        ctx.send_viewport_cmd_to(
            extension_popup_viewport_id(id),
            ViewportCommand::Close,
        );
        self.extension_popups.retain(|p| p.id != id);
        if self
            .pending_extension_open
            .as_ref()
            .and_then(|p| p.popup_id)
            == Some(id)
        {
            self.pending_extension_open = None;
        }
        ctx.request_repaint();
    }

    /// Open an extension page once WebView2 has told us its runtime id.
    fn poll_pending_extension_open(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_extension_open.clone() else {
            return;
        };
        let id = self
            .extension_runtime_ids
            .lock()
            .ok()
            .and_then(|map| map.get(&pending.folder).cloned());
        let Some(id) = id else {
            // Keep frames coming while the loader runs.
            ctx.request_repaint_after(Duration::from_millis(80));
            return;
        };
        self.pending_extension_open = None;
        let url = format!("chrome-extension://{id}/{}", pending.page);
        if let Some(popup_id) = pending.popup_id {
            if let Some(popup) = self.extension_popups.iter_mut().find(|p| p.id == popup_id) {
                popup.url = url.clone();
                popup.loading_page = false;
                if let Some(wv) = &popup.webview {
                    let _ = wv.load_url(&url);
                } else {
                    popup.loading_page = true;
                }
            }
            ctx.request_repaint();
            return;
        }
        let idx = self.active;
        if let Some(tab) = self.tabs.get_mut(idx) {
            let pane = tab.focused_mut();
            pane.url = url.clone();
            pane.title = if pending.name.trim().is_empty() {
                logic::title_from_url(&url)
            } else {
                pending.name.clone()
            };
            pane.reading = false;
            pane.loading = true;
        }
        if let Some(wv) = self.tabs[idx].webview() {
            let _ = wv.load_url(&url);
        }
        self.ensure_focused_webview();
        self.update_window_title();
        ctx.request_repaint();
    }

    /// Build the page engine inside a popup window. It loads extensions into
    /// the shared WebView2 profile just like a tab's view, so a popup works
    /// even when it is the first view in the process.
    fn create_popup_webview(&mut self, id: u64, hwnd: isize, area: Rect) -> Option<WebView> {
        let popup = self.extension_popups.iter().find(|p| p.id == id)?;
        let url = popup.url.clone();
        let measured = popup.measured.clone();
        let theme = self.wv_theme();
        let bus = self.bus.clone();
        let ctx = self.repaint.clone();
        let measure_ctx = ctx.clone();
        let ipc = move |req: wry::http::Request<String>| {
            let Ok(value) = serde_json::from_str::<Value>(req.body()) else {
                return;
            };
            if value.get("type").and_then(|v| v.as_str()) != Some("inzone-popup-size") {
                return;
            }
            let w = value.get("w").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let h = value.get("h").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            if w > 0.0 && h > 0.0 {
                if let Ok(mut slot) = measured.lock() {
                    *slot = Some((w, h));
                }
                measure_ctx.request_repaint();
                measure_ctx.request_repaint_after(Duration::from_millis(120));
            }
        };
        let new_window = {
            let bus = bus.clone();
            let ctx = ctx.clone();
            move |url: String, _features: wry::NewWindowFeatures| {
                push_event(&bus, &ctx, UiEvent::NewWindow(url));
                NewWindowResponse::Deny
            }
        };
        let mut initial = String::from(POPUP_MEASURE_SCRIPT);
        initial.push('\n');
        initial.push_str(&scripts::init_script(
            self.prefs.adblock,
            &self.prefs.shield_paused,
            &keys::all_combos(&self.prefs.shortcuts),
            &keys::combo_for(keys::Action::FloatVideo, &self.prefs.shortcuts),
        ));
        let mut builder = WebViewBuilder::new_with_web_context(&mut self.web_context)
            .with_bounds(wv_rect(area))
            .with_visible(false)
            .with_browser_extensions_enabled(true)
            .with_theme(theme)
            .with_browser_accelerator_keys(false)
            .with_autoplay(true)
            .with_devtools(true)
            .with_initialization_script(initial)
            .with_ipc_handler(ipc)
            .with_new_window_req_handler(new_window)
            .with_navigation_handler(|_url| true);
        if let Ok(Some(proxy)) = logic::parse_proxy(&self.prefs.proxy) {
            let endpoint = wry::ProxyEndpoint {
                host: proxy.host,
                port: proxy.port,
            };
            builder = builder.with_proxy_config(if proxy.socks {
                wry::ProxyConfig::Socks5(endpoint)
            } else {
                wry::ProxyConfig::Http(endpoint)
            });
        }
        if !self.prefs.user_agent.trim().is_empty() {
            builder = builder.with_user_agent(self.prefs.user_agent.trim().to_string());
        }
        let wv = match builder.build_as_child(&RawHwnd(hwnd)) {
            Ok(wv) => wv,
            Err(_) => {
                return None;
            }
        };
        // Register extensions before loading a chrome-extension:// page.
        let _ = extensions::load_into(
            &wv,
            &self.store.extensions_dir,
            &self.prefs.extensions_disabled,
            self.extension_errors.clone(),
            self.extension_runtime_ids.clone(),
        );
        let _ = wv.load_url(&url);
        let _ = wv.set_visible(true);
        let _ = wv.focus();
        Some(wv)
    }

    /// Draw every extension popup window: just the page, with the OS frame
    /// for moving and closing it. Each changes size when its page reports a
    /// new content size.
    pub fn draw_popup_windows(&mut self, ctx: &egui::Context) {
        let ids: Vec<u64> = self.extension_popups.iter().map(|p| p.id).collect();
        for id in ids {
            self.draw_popup_window(ctx, id);
        }
    }

    fn draw_popup_window(&mut self, ctx: &egui::Context, id: u64) {
        let Some(popup) = self.extension_popups.iter().find(|p| p.id == id) else {
            return;
        };
        let title = format!("{} · {}", popup.name, APP_NAME);
        let position = popup.position;
        let initial = popup.applied_size;
        let placed = popup.placed;
        let viewport_id = extension_popup_viewport_id(id);
        let mut builder = egui::ViewportBuilder::default()
            .with_title(title.clone())
            .with_min_inner_size([POPUP_MIN_W, POPUP_MIN_H])
            .with_max_inner_size([POPUP_MAX_W, POPUP_MAX_H]);
        if !placed {
            builder = builder
                .with_inner_size([initial.0, initial.1])
                .with_position(position);
        }
        let mut close = false;
        ctx.show_viewport_immediate(viewport_id, builder, |ui, class| {
            if class == egui::ViewportClass::EmbeddedWindow {
                return;
            }
            let vctx = ui.ctx().clone();
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, self.pal.ground);
            let Some(index) = self.extension_popups.iter().position(|p| p.id == id) else {
                return;
            };
            if !self.extension_popups[index].placed && full.width() > 1.0 {
                self.extension_popups[index].placed = true;
            }
            if self.extension_popups[index].hwnd.is_none() {
                if let Some(hwnd) = find_window(&title) {
                    self.extension_popups[index].hwnd = Some(hwnd);
                }
            }
            let hwnd = self.extension_popups[index].hwnd;
            if self.extension_popups[index].webview.is_none() {
                if let Some(hwnd) = hwnd {
                    if let Some(wv) = self.create_popup_webview(id, hwnd, full) {
                        if let Some(p) = self.extension_popups.iter_mut().find(|p| p.id == id) {
                            p.webview = Some(wv);
                            p.last_bounds = Some(full);
                        }
                    }
                }
            } else {
                let needs_bounds = self.extension_popups[index].last_bounds != Some(full);
                if let Some(wv) = &self.extension_popups[index].webview {
                    if needs_bounds {
                        let _ = wv.set_bounds(wv_rect(full));
                    }
                    let _ = wv.set_visible(true);
                }
                if needs_bounds {
                    self.extension_popups[index].last_bounds = Some(full);
                }
            }
            // A freshly loaded page can replace its initial state once it
            // has its runtime id.
            if self.extension_popups[index].loading_page {
                if let Some(url) = self.extension_page_url(
                    &self.extension_popups[index].folder.clone(),
                    &self.extension_popups[index].page.clone(),
                ) {
                    if let Some(p) = self.extension_popups.iter_mut().find(|p| p.id == id) {
                        p.url = url.clone();
                        p.loading_page = false;
                        if let Some(wv) = &p.webview {
                            let _ = wv.load_url(&url);
                        }
                    }
                }
            }
            // Fit the window to the content size the page reported.
            let measured = self
                .extension_popups
                .iter()
                .find(|p| p.id == id)
                .and_then(|p| p.measured.lock().ok().and_then(|mut m| m.take()));
            if let Some((w, h)) = measured {
                let (w, h) = clamp_popup_size(w, h);
                let current = self
                    .extension_popups
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.applied_size)
                    .unwrap_or((w, h));
                if (w - current.0).abs() > 0.5 || (h - current.1).abs() > 0.5 {
                    if let Some(p) = self.extension_popups.iter_mut().find(|p| p.id == id) {
                        p.applied_size = (w, h);
                    }
                    vctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(w, h)));
                }
            }
            if vctx.input(|i| i.viewport().close_requested()) {
                close = true;
            }
            // Keep frames coming while waiting for the window handle or a
            // fresh measurement from the page.
            vctx.request_repaint_after(Duration::from_millis(150));
        });
        if close {
            self.close_extension_popup(id, ctx);
        }
    }

    /// Download, check and install a Store extension by its id, on a worker
    /// thread. The page's own "Add to Chrome" click lands here too.
    pub fn start_extension_install(&mut self, id: String, ctx: &egui::Context) {
        if self.extension_install_rx.is_some() {
            self.toast(crate::i18n::tr("An extension is already being installed"), Icon::Warning);
            return;
        }
        let root = self.store.extensions_dir.clone();
        let remembered_id = id.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = crate::webstore::fetch_crx(&id)
                .and_then(|crx| crate::webstore::verify_crx_with_key(&crx))
                .and_then(|(zip, key)| {
                    crate::webstore::install_zip_with_key(&zip, &root, Some(&key))
                });
            let _ = tx.send(result);
        });
        self.extension_install_rx = Some(rx);
        self.extension_install_store = Some(remembered_id);
        self.toast(crate::i18n::tr("Downloading the extension from the Web Store…"), Icon::Download);
        ctx.request_repaint();
    }

    /// Save the proxy and user-agent lines from Settings and remake the views
    /// so they take effect.
    pub fn apply_network(&mut self, ctx: &egui::Context) {
        if let Err(err) = logic::parse_proxy(&self.proxy_text) {
            self.toast(err, Icon::Warning);
            return;
        }
        self.prefs.proxy = self.proxy_text.trim().to_string();
        self.prefs.user_agent = self.ua_text.trim().to_string();
        self.store.save_prefs(&self.prefs);
        self.rebuild_webviews();
        self.toast(crate::i18n::tr("Network settings applied · pages reload"), Icon::Globe);
        ctx.request_repaint();
    }

    /// Check every Store extension for a newer release and replace what is
    /// older, on a worker thread. Each download is signature-checked first.
    pub fn update_extensions(&mut self, ctx: &egui::Context) {
        if self.extension_update_rx.is_some() {
            self.toast(crate::i18n::tr("Extensions are already being updated"), Icon::Warning);
            return;
        }
        let plan = update_plan(&self.extension_meta, &self.extensions);
        if plan.is_empty() {
            self.toast(crate::i18n::tr("No Store extensions to update"), Icon::Check);
            return;
        }
        let root = self.store.extensions_dir.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut outcome = ExtensionUpdate {
                checked: 0,
                updated: 0,
                errors: 0,
                versions: Vec::new(),
            };
            for (folder, store_id, installed_version) in plan {
                outcome.checked += 1;
                let result = crate::webstore::fetch_crx(&store_id)
                    .and_then(|crx| crate::webstore::verify_crx_with_key(&crx))
                    .and_then(|(zip, key)| {
                        crate::webstore::install_zip_into_with_key(
                            &zip,
                            &root.join(&folder),
                            Some(&key),
                        )
                    });
                match result {
                    Ok(info) => {
                        if crate::update::is_newer(&installed_version, &info.version) {
                            outcome.updated += 1;
                            outcome.versions.push((folder, info.version));
                        }
                    }
                    Err(_) => outcome.errors += 1,
                }
            }
            let _ = tx.send(outcome);
        });
        self.extension_update_rx = Some(rx);
        self.toast(
            crate::i18n::tr("Checking the Chrome Web Store for extension updates…"),
            Icon::Download,
        );
        ctx.request_repaint();
    }

    /// Fetch Brave's filter lists into the Filters folder on a worker thread,
    /// then load them.
    pub fn update_filter_lists(&mut self, ctx: &egui::Context) {
        if self.filter_update_rx.is_some() {
            self.toast(
                crate::i18n::tr("Filter lists are already being updated"),
                Icon::Warning,
            );
            return;
        }
        let dir = self.store.filters_dir.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::filters::download_brave_lists(&dir));
        });
        self.filter_update_rx = Some(rx);
        self.toast(
            crate::i18n::tr("Downloading filter lists…"),
            Icon::Download,
        );
        ctx.request_repaint();
    }

    /// Ask where the proxy text leads, on a worker thread: the exit address
    /// and country, so a VPN or Tor can be seen to be working.
    pub fn check_proxy(&mut self, ctx: &egui::Context) {
        if self.proxy_check_rx.is_some() {
            return;
        }
        let proxy = self.proxy_text.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::net::exit_address(&proxy));
        });
        self.proxy_check_rx = Some(rx);
        self.toast(crate::i18n::tr("Checking the connection…"), Icon::Globe);
        ctx.request_repaint();
    }

    pub fn set_agent_control(&mut self, on: bool, ctx: &egui::Context) {
        if self.prefs.agent_control == on {
            return;
        }
        self.prefs.agent_control = on;
        self.store.save_prefs(&self.prefs);
        if !on {
            // A request already waiting loses its turn.
            if let Some(call) = self.pending_consent.take() {
                let _ = call
                    .reply
                    .send(control::Response::err("agent control was turned off"));
            }
        }
        ctx.request_repaint();
    }

    /// Bring an unpacked extension in from a folder the person picks.
    pub fn add_extension(&mut self, ctx: &egui::Context) {
        let Some(folder) = rfd::FileDialog::new()
            .set_title("Choose an unpacked extension folder")
            .pick_folder()
        else {
            return;
        };
        let Some(info) = extensions::read_extension(&folder) else {
            self.toast(
                crate::i18n::tr("That folder isn't an unpacked extension (no usable manifest.json)"),
                Icon::Warning,
            );
            ctx.request_repaint();
            return;
        };
        let name = extensions::extension_folder_name(&self.store.extensions_dir, &info.id);
        let dest = self.store.extensions_dir.join(&name);
        if let Err(err) = extensions::copy_tree(&folder, &dest) {
            self.toast(format!("{}: {err}", crate::i18n::tr("Couldn't copy the extension")), Icon::Warning);
            ctx.request_repaint();
            return;
        }
        self.refresh_extensions();
        self.rebuild_webviews();
        self.toast(format!("{} {} · {}", crate::i18n::tr("Added"), info.name, crate::i18n::tr("pages reload with it")), Icon::Check);
        ctx.request_repaint();
    }

    pub fn remove_extension(&mut self, id: &str, ctx: &egui::Context) {
        let dir = self.store.extensions_dir.join(id);
        if std::fs::remove_dir_all(&dir).is_ok() {
            self.refresh_extensions();
            self.rebuild_webviews();
            self.toast(crate::i18n::tr("Extension removed"), Icon::Check);
        }
        ctx.request_repaint();
    }

    pub fn toggle_panel(&mut self, panel: Panel, ctx: &egui::Context) {
        if self.panel == panel {
            self.close_panel(ctx);
            return;
        }
        self.open_panel(panel, ctx);
    }

    pub fn open_panel(&mut self, panel: Panel, ctx: &egui::Context) {
        if panel == Panel::None {
            self.close_panel(ctx);
            return;
        }
        self.close_find_bar_silent();
        self.cancel_hide_silent();
        self.field.open = false;
        self.field.tab_switch = false;
        self.field.suggestions.clear();
        self.field.last_mode = None;
        let field_id = egui::Id::unique("search_field_input");
        ctx.memory_mut(|m| {
            if m.has_focus(field_id) {
                m.surrender_focus(field_id);
            }
        });
        let changed = self.panel != panel;
        self.panel = panel;
        if changed {
            self.panel_query.clear();
            self.panel_query_focus_pending = false;
        }
        self.confirm_clear_history = false;
        self.confirm_clear_data = false;
        self.pending_focus_webview = false;
        ctx.request_repaint();
    }

    pub fn close_panel(&mut self, ctx: &egui::Context) {
        if self.panel == Panel::None {
            return;
        }
        self.panel = Panel::None;
        self.panel_query.clear();
        self.confirm_clear_history = false;
        self.confirm_clear_data = false;
        let pid = egui::Id::unique("panel_query_input");
        ctx.memory_mut(|m| {
            if m.has_focus(pid) {
                m.surrender_focus(pid);
            }
        });
        if self.is_blank_active() {
            self.field.focus_pending = true;
            self.field.last_mode = None;
            self.field.last_text.clear();
            ctx.memory_mut(|m| m.request_focus(egui::Id::unique("search_field_input")));
        } else {
            self.pending_focus_webview = true;
        }
        ctx.request_repaint();
    }

    // ------------------------------------------------------------------
    // Find in page
    // ------------------------------------------------------------------

    pub fn open_find(&mut self, ctx: &egui::Context) {
        if self.is_blank_active() {
            self.toast(crate::i18n::tr("Find works on a page, not a new tab"), Icon::Search);
            return;
        }
        self.panel = Panel::None;
        self.cancel_hide_silent();
        self.field.open = false;
        self.field.tab_switch = false;
        self.field.suggestions.clear();
        self.field.last_mode = None;
        self.find.open = true;
        self.find.focus_pending = true;
        self.find.select_all = !self.find.query.is_empty();
        self.find.last_sent.clear();
        self.pending_focus_webview = false;
        // The find bar lies beside the live webview, which keeps the OS
        // keyboard focus until it is handed back, so pull it to egui.
        self.repaint.send_viewport_cmd(ViewportCommand::Focus);
        if let Some(wv) = self.tabs[self.active].webview() {
            let _ = wv.focus_parent();
        }
        ctx.memory_mut(|m| m.request_focus(egui::Id::unique("find_input")));
        ctx.request_repaint();
    }

    pub fn close_find(&mut self, ctx: &egui::Context) {
        self.close_find_bar_silent();
        let fid = egui::Id::unique("find_input");
        ctx.memory_mut(|m| {
            if m.has_focus(fid) {
                m.surrender_focus(fid);
            }
        });
        self.pending_focus_webview = self.panel == Panel::None && !self.is_blank_active();
        ctx.request_repaint();
    }

    pub fn close_find_bar_silent(&mut self) {
        if self.find.open || !self.find.query.is_empty() {
            self.clear_find_highlights();
        }
        self.find.open = false;
        self.find.query.clear();
        self.find.current = 0;
        self.find.total = 0;
        self.find.last_sent.clear();
        self.find.focus_pending = false;
    }

    pub fn run_find_query(&mut self, query: &str) {
        self.find.last_sent = query.to_string();
        if let Some(wv) = self.tabs[self.active].webview() {
            let _ = wv.evaluate_script(&scripts::find_run_script(query));
        }
    }

    pub fn find_step(&mut self, delta: i32) {
        if let Some(wv) = self.tabs[self.active].webview() {
            let _ = wv.evaluate_script(&scripts::find_step_script(delta));
        }
    }

    // ------------------------------------------------------------------
    // Hide picker & hidden rules
    // ------------------------------------------------------------------

    pub fn start_hide_mode(&mut self, ctx: &egui::Context) {
        if self.is_blank_active() || self.tabs[self.active].webview().is_none() {
            self.toast(crate::i18n::tr("Open a page before hiding something"), Icon::Hide);
            return;
        }
        self.panel = Panel::None;
        self.close_find_bar_silent();
        self.field.open = false;
        self.field.tab_switch = false;
        self.field.suggestions.clear();
        self.field.last_mode = None;
        let fid = egui::Id::unique("search_field_input");
        ctx.memory_mut(|m| {
            if m.has_focus(fid) {
                m.surrender_focus(fid);
            }
        });
        self.hide.active = true;
        if let Some(wv) = self.tabs[self.active].webview() {
            let _ = wv.evaluate_script(&scripts::hide_start_script());
            let _ = wv.focus();
        }
        self.pending_focus_webview = false;
        ctx.request_repaint();
    }

    pub fn cancel_hide(&mut self, focus_page: bool, ctx: &egui::Context) {
        let was_active = self.hide.active;
        self.hide.active = false;
        if was_active {
            if let Some(wv) = self.tabs[self.active].webview() {
                let _ = wv.evaluate_script(&scripts::hide_cancel_script());
            }
        }
        if focus_page && self.panel == Panel::None && !self.is_blank_active() {
            self.pending_focus_webview = true;
        }
        ctx.request_repaint();
    }

    fn cancel_hide_silent(&mut self) {
        self.hide.active = false;
    }

    fn hide_picked(&mut self, selector: &str, ctx: &egui::Context) {
        let selector = selector.trim().to_string();
        self.hide.active = false;
        if selector.is_empty() {
            self.pending_focus_webview = true;
            return;
        }
        let tab = &mut self.tabs[self.active];
        let Some(host) = tab.host() else {
            self.pending_focus_webview = true;
            return;
        };
        let site = logic::site_key(&host);
        let private = tab.private;
        if private {
            let local = &mut tab.focused_mut().local_hidden;
            if !local.contains(&selector) {
                local.push(selector.clone());
            }
        } else {
            let exists = self
                .hidden_rules
                .iter()
                .any(|r| logic::site_matches(&r.host, &host) && r.selector == selector);
            if !exists {
                self.hidden_rules.push(HiddenRule {
                    host: site.clone(),
                    selector: selector.clone(),
                    created_at: now_unix(),
                });
                self.store.save_hidden(&self.hidden_rules);
            }
        }
        self.apply_page_scripts(self.active);
        self.pending_focus_webview = true;
        if private {
            self.toast(crate::i18n::tr("Hidden in this private tab only"), Icon::Hide);
        } else {
            self.toast(
                format!("{} {site} · Ctrl+Shift+U {}", crate::i18n::tr("Hidden on"), crate::i18n::tr("to review")),
                Icon::Hide,
            );
        }
        ctx.request_repaint();
    }

    pub fn hidden_selectors_here(&self) -> (Option<String>, Vec<String>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return (None, Vec::new());
        };
        let Some(host) = tab.host() else {
            return (None, Vec::new());
        };
        let out = hidden_for_site(&self.hidden_rules, &tab.focused().local_hidden, &host);
        (Some(logic::site_key(&host)), out)
    }

    pub fn remove_hidden_rule(&mut self, selector: &str, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let host = tab.host().unwrap_or_default();
        let before = self.hidden_rules.len();
        self.hidden_rules.retain(|r| {
            !(r.selector == selector && (host.is_empty() || logic::site_matches(&r.host, &host)))
        });
        if self.hidden_rules.len() != before {
            self.store.save_hidden(&self.hidden_rules);
        }
        self.tabs[self.active]
            .focused_mut()
            .local_hidden
            .retain(|s| s != selector);
        self.apply_page_scripts(self.active);
        self.toast(crate::i18n::tr("Shown again"), Icon::Check);
        ctx.request_repaint();
    }

    // ------------------------------------------------------------------
    // Reading mode
    // ------------------------------------------------------------------

    pub fn toggle_reader(&mut self, ctx: &egui::Context) {        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if tab.is_blank() || tab.webview().is_none() {
            self.toast(crate::i18n::tr("Reading mode works on an open page"), Icon::Reader);
            return;
        }
        let reading = tab.focused().reading;
        let url = tab.focused().url.clone();
        if reading {
            self.tabs[self.active].focused_mut().reading = false;
            self.reload_active(false, ctx);
            return;
        }
        if !is_loadable(&url) {
            self.toast(crate::i18n::tr("Reading mode works on web pages"), Icon::Reader);
            return;
        }
        self.close_find_bar_silent();
        self.field.open = false;
        self.field.tab_switch = false;
        if let Some(wv) = self.tabs[self.active].webview() {
            let _ = wv.evaluate_script(&scripts::reader_script());
            let tune = scripts::reader_tune_script(
                self.prefs.reader_width.px(),
                self.prefs.reader_size.px(),
            );
            let _ = wv.evaluate_script(&tune);
        }
        if self.panel != Panel::None {
            self.panel = Panel::None;
        }
        self.pending_focus_webview = true;
        ctx.request_repaint();
    }

    /// Apply the chosen reading width and text size to every open article.
    pub fn tune_reader(&mut self) {
        let script = scripts::reader_tune_script(
            self.prefs.reader_width.px(),
            self.prefs.reader_size.px(),
        );
        for tab in &self.tabs {
            for pane in &tab.panes {
                if pane.reading {
                    if let Some(wv) = &pane.webview {
                        let _ = wv.evaluate_script(&script);
                    }
                }
            }
        }
    }
}

impl App {
    // ------------------------------------------------------------------
    // Bookmarks, history, settings
    // ------------------------------------------------------------------

    pub fn is_current_bookmarked(&self) -> bool {
        if self.is_blank_active() {
            return false;
        }
        let url = self.current_url();
        !url.is_empty() && self.bookmarks.iter().any(|b| b.url == url)
    }

    pub fn toggle_bookmark_current(&mut self, ctx: &egui::Context) {
        if self.is_blank_active() {
            self.toast(crate::i18n::tr("Nothing to bookmark on a new tab"), Icon::Bookmark);
            return;
        }
        let url = self.current_url();
        if url.is_empty() || !is_loadable(&url) {
            self.toast(crate::i18n::tr("Only web pages can be bookmarked"), Icon::Bookmark);
            return;
        }
        if let Some(pos) = self.bookmarks.iter().position(|b| b.url == url) {
            let removed = self.bookmarks.remove(pos);
            self.store.save_bookmarks(&self.bookmarks);
            self.toast(format!("{} {}", crate::i18n::tr("Removed"), removed.title), Icon::Bookmark);
        } else {
            let title = {
                let t = self.tabs[self.active].title().trim();
                if t.is_empty() || t == "New Tab" {
                    logic::title_from_url(&url)
                } else {
                    t.to_string()
                }
            };
            let folder_id = self
                .bookmark_folder
                .filter(|id| self.folders.iter().any(|f| f.id == *id));
            let b = Bookmark {
                id: self.next_bookmark_id,
                url: url.clone(),
                title: title.clone(),
                added_at: now_unix(),
                folder_id,
                tags: Vec::new(),
            };
            self.next_bookmark_id += 1;
            self.bookmarks.push(b);
            self.store.save_bookmarks(&self.bookmarks);
            self.toast(format!("{} {title}", crate::i18n::tr("Bookmarked")), Icon::BookmarkFilled);
        }
        ctx.request_repaint();
    }

    pub fn remove_bookmark(&mut self, id: u64) {
        self.bookmarks.retain(|b| b.id != id);
        if self.editing_bookmark.as_ref().map(|e| e.id) == Some(id) {
            self.editing_bookmark = None;
        }
        self.store.save_bookmarks(&self.bookmarks);
    }

    /// Folder names from the top level down to `id`.
    pub fn folder_path(&self, id: Option<u64>) -> Vec<String> {
        let mut path = Vec::new();
        let mut current = id;
        let mut guard = 0;
        while let Some(cid) = current {
            guard += 1;
            if guard > 64 {
                break; // a corrupt parent loop must not hang the app
            }
            match self.folders.iter().find(|f| f.id == cid) {
                Some(f) => {
                    path.push(f.name.clone());
                    current = f.parent_id;
                }
                None => break,
            }
        }
        path.reverse();
        path
    }

    /// The folders from the top level down to `id`, with their ids.
    pub fn folder_chain(&self, id: Option<u64>) -> Vec<(u64, String)> {
        let mut chain = Vec::new();
        let mut current = id;
        let mut guard = 0;
        while let Some(cid) = current {
            guard += 1;
            if guard > 64 {
                break;
            }
            match self.folders.iter().find(|f| f.id == cid) {
                Some(f) => {
                    chain.push((f.id, f.name.clone()));
                    current = f.parent_id;
                }
                None => break,
            }
        }
        chain.reverse();
        chain
    }

    pub fn bookmarks_in(&self, folder: Option<u64>) -> Vec<&Bookmark> {
        self.bookmarks
            .iter()
            .filter(|b| b.folder_id == folder)
            .collect()
    }

    pub fn folders_in(&self, parent: Option<u64>) -> Vec<&Folder> {
        self.folders.iter().filter(|f| f.parent_id == parent).collect()
    }

    pub fn bookmarks_in_folder(&self, id: u64) -> usize {
        self.bookmarks
            .iter()
            .filter(|b| b.folder_id == Some(id))
            .count()
    }

    pub fn add_folder(&mut self, parent: Option<u64>, name: &str) -> u64 {
        let id = self.next_folder_id;
        self.next_folder_id += 1;
        let name = if name.trim().is_empty() {
            crate::i18n::tr("New folder").to_string()
        } else {
            name.trim().to_string()
        };
        self.folders.push(Folder {
            id,
            name,
            parent_id: parent,
        });
        self.store.save_folders(&self.folders);
        id
    }

    pub fn rename_folder(&mut self, id: u64, name: &str) {
        if let Some(f) = self.folders.iter_mut().find(|f| f.id == id) {
            if !name.trim().is_empty() {
                f.name = name.trim().to_string();
            }
        }
        self.store.save_folders(&self.folders);
    }

    /// A folder goes, its subfolders and bookmarks moving up one level.
    pub fn delete_folder(&mut self, id: u64) {
        let Some(folder) = self.folders.iter().find(|f| f.id == id).cloned() else {
            return;
        };
        let parent = folder.parent_id;
        for child in &mut self.folders {
            if child.parent_id == Some(id) {
                child.parent_id = parent;
            }
        }
        for b in &mut self.bookmarks {
            if b.folder_id == Some(id) {
                b.folder_id = parent;
            }
        }
        self.folders.retain(|f| f.id != id);
        if self.bookmark_folder == Some(id) {
            self.bookmark_folder = parent;
        }
        if self.renaming_folder.as_ref().map(|(r, _)| *r) == Some(id) {
            self.renaming_folder = None;
        }
        self.store.save_folders(&self.folders);
        self.store.save_bookmarks(&self.bookmarks);
    }

    /// Save a bookmark's new title and folder. An empty title keeps the old
    /// one; a folder that no longer exists means the top level.
    /// Move a bookmark to a folder (None is the top level) and save it.
    pub fn move_bookmark(&mut self, id: u64, folder: Option<u64>) {
        if place_bookmark(&mut self.bookmarks, &self.folders, id, folder) {
            self.store.save_bookmarks(&self.bookmarks);
        }
    }

    /// Save a bookmark's new title, folder and tags. An empty title keeps
    /// the old one; a folder that no longer exists means the top level.
    pub fn edit_bookmark(&mut self, id: u64, title: &str, folder: Option<u64>, tags: &[String]) {
        let folder = folder.filter(|f| self.folders.iter().any(|x| x.id == *f));
        if let Some(b) = self.bookmarks.iter_mut().find(|b| b.id == id) {
            if !title.trim().is_empty() {
                b.title = title.trim().to_string();
            }
            b.folder_id = folder;
            b.tags = tags.to_vec();
        }
        self.store.save_bookmarks(&self.bookmarks);
    }

    /// The folders a bookmark can go to, as (id, "Dev / Rust") with the top
    /// level first, in path order. A folder whose parent is missing still
    /// shows, by its own name.
    pub fn folder_choices(&self) -> Vec<(Option<u64>, String)> {
        folder_choices(&self.folders)
    }

    pub fn export_items(&self) -> Vec<logic::ExportBookmark> {
        self.bookmarks
            .iter()
            .map(|b| logic::ExportBookmark {
                url: b.url.clone(),
                title: if b.title.trim().is_empty() {
                    logic::title_from_url(&b.url)
                } else {
                    b.title.clone()
                },
                folder: self.folder_path(b.folder_id),
            })
            .collect()
    }

    pub fn import_bookmarks(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Bookmarks (HTML)", &["html", "htm"])
            .set_title(crate::i18n::tr("Import bookmarks"))
            .pick_file()
        else {
            return;
        };
        let html = match std::fs::read_to_string(&path) {
            Ok(html) => html,
            Err(e) => {
                self.toast(format!("{}: {e}", crate::i18n::tr("Couldn't read the file")), Icon::Warning);
                return;
            }
        };
        let items = logic::parse_bookmarks_html(&html);
        if items.is_empty() {
            self.toast(crate::i18n::tr("No bookmarks found in that file"), Icon::Warning);
            return;
        }
        let mut added = 0;
        for item in items {
            // Find or make the folder path.
            let mut parent: Option<u64> = None;
            for name in &item.folder {
                let existing = self
                    .folders
                    .iter()
                    .find(|f| f.parent_id == parent && f.name == *name)
                    .map(|f| f.id);
                parent = Some(match existing {
                    Some(id) => id,
                    None => {
                        let id = self.next_folder_id;
                        self.next_folder_id += 1;
                        self.folders.push(Folder {
                            id,
                            name: name.clone(),
                            parent_id: parent,
                        });
                        id
                    }
                });
            }
            if self
                .bookmarks
                .iter()
                .any(|b| b.url == item.url && b.folder_id == parent)
            {
                continue;
            }
            self.bookmarks.push(Bookmark {
                id: self.next_bookmark_id,
                url: item.url,
                title: item.title,
                added_at: now_unix(),
                folder_id: parent,
                tags: Vec::new(),
            });
            self.next_bookmark_id += 1;
            added += 1;
        }
        self.store.save_folders(&self.folders);
        self.store.save_bookmarks(&self.bookmarks);
        self.toast(format!("{} {added} {}", crate::i18n::tr("Imported"), crate::i18n::tr("bookmarks")), Icon::Check);
        ctx.request_repaint();
    }

    pub fn export_bookmarks(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Bookmarks (HTML)", &["html"])
            .set_file_name("bookmarks.html")
            .set_title(crate::i18n::tr("Export bookmarks"))
            .save_file()
        else {
            return;
        };
        let html = logic::bookmarks_html_export(&self.export_items());
        match std::fs::write(&path, html) {
            Ok(()) => self.toast(crate::i18n::tr("Bookmarks exported"), Icon::Check),
            Err(e) => self.toast(format!("{}: {e}", crate::i18n::tr("Couldn't write the file")), Icon::Warning),
        }
        ctx.request_repaint();
    }

    pub fn open_history_url(&mut self, url: &str, ctx: &egui::Context) {
        self.panel = Panel::None;
        self.close_find_bar_silent();
        self.cancel_hide_silent();
        self.activate_blank_field_reset();
        self.navigate_active(url, "", ctx);
    }

    pub fn remove_history_entry(&mut self, index: usize) {
        if index < self.history.len() {
            self.history.remove(index);
            self.store.save_history(&self.history);
        }
    }

    /// Clear what the history panel is showing: everything, or just the rows
    /// matching its search.
    pub fn clear_history_matching(&mut self, tokens: &[String]) {
        let removed = retain_history(&mut self.history, tokens);
        self.store.save_history(&self.history);
        self.confirm_clear_history = false;
        if removed == 0 {
            self.toast(crate::i18n::tr("Nothing to clear"), Icon::History);
        } else if tokens.is_empty() {
            self.toast(crate::i18n::tr("History cleared"), Icon::History);
        } else {
            self.toast(format!("{} {removed} {}", crate::i18n::tr("Cleared"), crate::i18n::tr("matching pages")), Icon::History);
        }
    }

    pub fn clear_finished_downloads(&mut self) {
        let removed = retain_unfinished_downloads(&mut self.downloads);
        if removed > 0 {
            self.store.save_downloads(&self.downloads);
            self.toast(format!("{} {removed} {}", crate::i18n::tr("Removed"), crate::i18n::tr("from the list")), Icon::Download);
        }
    }

    pub fn clear_browsing_data(&mut self, ctx: &egui::Context) {
        // Cookies and site data live in WebView2's profile. Clearing it from
        // the live views keeps open tabs working, and wipes the profile.
        self.history.clear();
        self.store.clear_history();
        self.find.open = false;
        for tab in &self.tabs {
            for pane in &tab.panes {
                if let Some(wv) = &pane.webview {
                    let _ = wv.clear_all_browsing_data();
                }
            }
        }
        self.confirm_clear_data = false;
        self.toast(crate::i18n::tr("Browsing data cleared"), Icon::Check);
        ctx.request_repaint();
    }

    pub fn resume_shield(&mut self, site: &str, ctx: &egui::Context) {
        self.prefs.shield_paused.retain(|s| s != site);
        self.store.save_prefs(&self.prefs);
        self.refresh_blocking();
        for i in 0..self.tabs.len() {
            if let Some(h) = self.tabs[i].host() {
                if logic::site_matches(site, &h) {
                    self.apply_page_scripts(i);
                }
            }
        }
        self.toast(format!("{} {site}", crate::i18n::tr("Ad blocking resumed on")), Icon::Shield);
        ctx.request_repaint();
    }

    pub fn set_adblock_here(&mut self, on: bool, ctx: &egui::Context) {
        let Some(host) = self.tabs[self.active].host() else {
            return;
        };
        let site = logic::site_key(&host);
        if on {
            self.prefs
                .shield_paused
                .retain(|s| !logic::site_matches(s, &host) && s != &site);
        } else if !self.is_shield_paused(&site) {
            self.prefs.shield_paused.push(site.clone());
            self.prefs.shield_paused.sort();
            self.prefs.shield_paused.dedup();
        }
        self.store.save_prefs(&self.prefs);
        self.refresh_blocking();
        self.apply_page_scripts(self.active);
        ctx.request_repaint();
    }

    /// Save the choice now; the frame's `maybe_apply_theme` rebuilds the
    /// palette (and the webviews, which pick their colour scheme when they
    /// are made) on the next pass.
    pub fn set_theme_pref(&mut self, pref: ThemePref, ctx: &egui::Context) {
        if self.prefs.theme == pref {
            return;
        }
        self.prefs.theme = pref;
        self.store.save_prefs(&self.prefs);
        ctx.request_repaint();
    }

    pub fn set_engine(&mut self, engine: SearchEngine, ctx: &egui::Context) {
        if self.prefs.engine != engine {
            self.prefs.engine = engine;
            self.store.save_prefs(&self.prefs);
            // The cached answers came from the engine that just went away.
            self.suggest_cache.clear();
            self.engine_query.clear();
            self.engine_suggestions.clear();
            self.field.last_text.clear();
            self.field.last_mode = None;
            ctx.request_repaint();
        }
    }

    /// Let WebView2 save and fill passwords (and remember form fields), or
    /// stop it. Live views change at once; the setting also decides for the
    /// ones made later.
    pub fn set_passwords(&mut self, on: bool, ctx: &egui::Context) {
        if self.prefs.passwords == on {
            return;
        }
        self.prefs.passwords = on;
        self.store.save_prefs(&self.prefs);
        for tab in &self.tabs {
            for pane in &tab.panes {
                if let Some(wv) = &pane.webview {
                    let _ = crate::wvsettings::apply(wv, on, on);
                }
            }
        }
        ctx.request_repaint();
    }

    pub fn set_engine_suggestions(&mut self, on: bool, ctx: &egui::Context) {
        if self.prefs.engine_suggestions != on {
            self.prefs.engine_suggestions = on;
            self.store.save_prefs(&self.prefs);
            if !on {
                self.engine_suggestions.clear();
                self.engine_query.clear();
            }
            self.field.last_text.clear();
            self.field.last_mode = None;
            ctx.request_repaint();
        }
    }

    pub fn set_suggestions(&mut self, on: bool, ctx: &egui::Context) {
        if self.prefs.suggestions != on {
            self.prefs.suggestions = on;
            self.store.save_prefs(&self.prefs);
            self.field.last_text.clear();
            self.field.last_mode = None;
            ctx.request_repaint();
        }
    }

    pub fn set_adblock_global(&mut self, on: bool, ctx: &egui::Context) {
        if self.prefs.adblock != on {
            self.prefs.adblock = on;
            self.store.save_prefs(&self.prefs);
            self.refresh_blocking();
            for i in 0..self.tabs.len() {
                if self.tabs[i].webview().is_some() {
                    self.apply_page_scripts(i);
                }
            }
            ctx.request_repaint();
        }
    }

    pub fn set_restore_session(&mut self, on: bool, ctx: &egui::Context) {
        if self.prefs.restore_session != on {
            self.prefs.restore_session = on;
            self.store.save_prefs(&self.prefs);
            ctx.request_repaint();
        }
    }

    /// Run one of the palette's commands; the palette puts itself away after.
    pub fn run_palette_action(&mut self, act: PaletteAct, ctx: &egui::Context) {
        match act {
            PaletteAct::NewTab => self.new_blank_tab(false, ctx),
            PaletteAct::NewPrivate => self.new_blank_tab(true, ctx),
            PaletteAct::CloseTab => self.close_tab(self.active, ctx),
            PaletteAct::ReopenTab => self.reopen_closed_tab(ctx),
            PaletteAct::DuplicateTab => self.duplicate_tab(self.active, ctx),
            PaletteAct::PinTab => {
                let cur = self.tabs[self.active].pinned;
                self.set_pinned(self.active, !cur);
            }
            PaletteAct::Reload => self.reload_active(false, ctx),
            PaletteAct::Back => self.go_back(ctx),
            PaletteAct::Forward => self.go_forward(ctx),
            PaletteAct::Find => self.open_find(ctx),
            PaletteAct::Reading => self.toggle_reader(ctx),
            PaletteAct::FloatVideo => self.float_video(ctx),
            PaletteAct::Hide => self.start_hide_mode(ctx),
            PaletteAct::Hidden => self.open_panel(Panel::HiddenHere, ctx),
            PaletteAct::Bookmark => self.toggle_bookmark_current(ctx),
            PaletteAct::Bookmarks => self.open_panel(Panel::Bookmarks, ctx),
            PaletteAct::History => self.open_panel(Panel::History, ctx),
            PaletteAct::Downloads => self.open_panel(Panel::Downloads, ctx),
            PaletteAct::Settings => self.open_panel(Panel::Settings, ctx),
            PaletteAct::ThemeLight => self.set_theme_pref(ThemePref::Light, ctx),
            PaletteAct::ThemeDark => self.set_theme_pref(ThemePref::Dark, ctx),
            PaletteAct::ThemeSystem => self.set_theme_pref(ThemePref::System, ctx),
            PaletteAct::ZoomIn => self.zoom_by(0.1, ctx),
            PaletteAct::ZoomOut => self.zoom_by(-0.1, ctx),
            PaletteAct::ZoomReset => self.zoom_reset(ctx),
            PaletteAct::ToggleSidebar => {
                self.toggle_column(ctx)
            }
            PaletteAct::DownloadsFolder => {
                let dir = self.store.downloads_dir.to_string_lossy().to_string();
                self.open_external_path(&dir, false, ctx);
            }
            PaletteAct::CopyAddress => self.copy_address(ctx),
            PaletteAct::InstallUpdate => self.install_update(ctx),
            PaletteAct::NewSpace => self.new_space(ctx),
            PaletteAct::NextSpace => self.cycle_space(1, ctx),
            PaletteAct::CloseSpace => {
                let id = self.active_space;
                self.close_space(id, ctx)
            }
            PaletteAct::ImportBookmarks => self.import_bookmarks(ctx),
            PaletteAct::ExportBookmarks => self.export_bookmarks(ctx),
            PaletteAct::ReloadFilters => {
                self.filters = Arc::new(crate::filters::load_folder(&self.store.filters_dir));
                self.rebuild_webviews();
                if self.filters.is_empty() {
                    self.toast(crate::i18n::tr("No filter lists in the Filters folder"), Icon::Shield);
                } else {
                    self.toast(
                        format!("{} · {} {}", crate::i18n::tr("Filters reloaded"), self.filters.rule_count(), crate::i18n::tr("rules")),
                        Icon::Shield,
                    );
                }
            }
            PaletteAct::UpdateFilterLists => self.update_filter_lists(ctx),
            PaletteAct::MusicView => self.toggle_music_view(ctx),
            PaletteAct::MusicCard => self.toggle_music_card(ctx),
            PaletteAct::InstallExtension => self.install_extension_from_link(ctx),
            PaletteAct::UpdateExtensions => self.update_extensions(ctx),
            PaletteAct::Extensions => self.open_panel(Panel::Extensions, ctx),
            PaletteAct::PrintPage => self.print_page(ctx),
            PaletteAct::ToggleFullscreen => self.toggle_fullscreen(ctx),
        }
        // The palette puts itself away once a command has run, on a blank
        // tab (where the field is always drawn) as much as over a page.
        if self.field.open || self.field.tab_switch || !self.field.text.is_empty() {
            self.dismiss_field(ctx);
        }
    }

    pub fn open_external_path(&mut self, path: &str, select: bool, ctx: &egui::Context) {
        let _ = ctx;
        if path.is_empty() {
            return;
        }
        #[cfg(target_os = "windows")]
        {
            let mut cmd = std::process::Command::new("explorer.exe");
            if select {
                cmd.arg(format!("/select,{}", path));
            } else {
                cmd.arg(path);
            }
            let _ = cmd.spawn();
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (path, select);
        }
    }

    // ------------------------------------------------------------------
    // Persistence
    // ------------------------------------------------------------------

    pub fn save_session(&mut self) {
        let active_id = self.tabs.get(self.active).map(|t| t.id);
        let sources: Vec<(u64, String, bool)> = self
            .tabs
            .iter()
            .map(|t| (t.id, t.url().to_string(), t.private))
            .collect();
        let (keep, saved_active) = session_selection(&sources, active_id);
        let saved_tabs: Vec<SessionTab> = keep
            .into_iter()
            .map(|i| {
                let tab = &self.tabs[i];
                SessionTab {
                    url: tab.url().to_string(),
                    title: tab.title().to_string(),
                    pinned: tab.pinned,
                    panes: tab
                        .panes
                        .iter()
                        .map(|p| store::SessionPane {
                            url: p.url.clone(),
                            title: p.title.clone(),
                        })
                        .collect(),
                    focused: tab.focus_index(),
                    layout: Some(to_session_node(&tab.layout, &tab.panes)),
                    space: tab.space,
                    group: tab.group.unwrap_or(0),
                    window: tab.window,
                }
            })
            .collect();
        let closed: Vec<SessionTab> = self
            .closed
            .iter()
            .rev()
            .take(20)
            .rev()
            .map(|c| SessionTab {
                url: c.url.clone(),
                title: c.title.clone(),
                pinned: c.pinned,
                panes: Vec::new(),
                focused: 0,
                layout: None,
                space: 0,
                group: 0,
                window: 0,
            })
            .collect();
        let spaces: Vec<store::SessionSpace> = self
            .spaces
            .iter()
            .map(|s| store::SessionSpace {
                id: s.id,
                name: s.name.clone(),
            })
            .collect();
        let windows: Vec<store::SessionWindow> = self
            .extra_windows
            .iter()
            .filter_map(|w| {
                let state = self.window_states.get(&w.id)?;
                Some(store::SessionWindow {
                    id: w.id,
                    x: w.position[0],
                    y: w.position[1],
                    active: state.active_id,
                    active_space: state.active_space,
                })
            })
            .collect();
        let session = SessionData {
            tabs: saved_tabs,
            active: saved_active,
            closed,
            spaces,
            active_space: self.active_space,
            groups: self
                .groups
                .iter()
                .map(|g| store::SessionGroup {
                    id: g.id,
                    space: g.space,
                    name: g.name.clone(),
                    color: g.color,
                    collapsed: g.collapsed,
                    parent: g.parent.unwrap_or(0),
                })
                .collect(),
            windows,
        };
        self.store.save_session(&session);
        self.session_dirty = false;
        self.last_session_save = Instant::now();
    }

    fn capture_window_prefs(&mut self, ctx: &egui::Context) {
        let (inner, outer, maximized) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.inner_rect, vp.outer_rect, vp.maximized.unwrap_or(false))
        });
        let scale = ctx.pixels_per_point();
        if let Some(outer) = outer {
            self.prefs.window.x = Some(outer.left() / scale);
            self.prefs.window.y = Some(outer.top() / scale);
        }
        if let Some(inner) = inner {
            // While maximized keep the last restored size, so un-maximizing
            // next launch returns to something sensible.
            if !maximized {
                self.prefs.window.width = inner.width() / scale;
                self.prefs.window.height = inner.height() / scale;
            }
        }
        self.prefs.window.maximized = maximized;
    }

    fn maybe_save_window(&mut self, ctx: &egui::Context) {
        if self.last_window_save.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_window_save = Instant::now();
        let before = self.prefs.window.clone();
        self.capture_window_prefs(ctx);
        if self.prefs.window != before {
            self.store.save_prefs(&self.prefs);
        }
    }

    pub fn save_everything_now(&mut self, ctx: &egui::Context) {
        self.capture_window_prefs(ctx);
        self.store.save_prefs(&self.prefs);
        self.store.save_bookmarks(&self.bookmarks);
        self.store.save_folders(&self.folders);
        self.store.save_history(&self.history);
        self.store.save_downloads(&self.downloads);
        self.store.save_hidden(&self.hidden_rules);
        self.save_session();
    }

    pub fn save_and_close(&mut self, ctx: &egui::Context) {
        self.save_everything_now(ctx);
        self.saved_on_close = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    pub fn tick_persistence(&mut self, ctx: &egui::Context) {
        self.maybe_save_window(ctx);
        if self.session_dirty && self.last_session_save.elapsed() >= Duration::from_secs(1) {
            self.save_session();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.on_new_frame(&ctx);
        self.draw_window(ui);
        self.draw_extra_windows(&ctx);
        self.draw_popup_windows(&ctx);
        self.tick_persistence(&ctx);
    }
}

/// Ask the engine's suggestion service, on a worker thread. Any failure is
/// just "no suggestions" - the field must never wait on the network.
fn fetch_engine_suggestions(url: &str, engine: SearchEngine) -> Vec<String> {
    let agent = crate::net::agent(Duration::from_secs(3));
    match agent.get(url).call() {
        Ok(mut response) => {
            let body = response.body_mut().read_to_string().unwrap_or_default();
            logic::parse_engine_suggestions(engine, &body)
        }
        Err(_) => Vec::new(),
    }
}

fn wv_rect(area: Rect) -> WvRect {
    WvRect {
        position: LogicalPosition::new(area.left() as f64, area.top() as f64).into(),
        size: LogicalSize::new(
            area.width().max(1.0) as f64,
            area.height().max(1.0) as f64,
        )
        .into(),
    }
}

/// History ordered the way the field should offer it: pages visited often
/// first, recent ones breaking ties, each address once, titled by its latest
/// visit. Counts matter more than freshness, freshness more than the tail.
fn rank_history(entries: &[HistoryEntry], now: i64) -> Vec<logic::PageBrief> {
    struct Agg {
        count: u32,
        last: i64,
        title: String,
    }
    let mut map: std::collections::HashMap<&str, Agg> = std::collections::HashMap::new();
    for entry in entries {
        let agg = map.entry(entry.url.as_str()).or_insert(Agg {
            count: 0,
            last: i64::MIN,
            title: String::new(),
        });
        agg.count += 1;
        if entry.visited_at >= agg.last {
            agg.last = entry.visited_at;
            agg.title = entry.title.clone();
        }
    }
    let mut rows: Vec<(f64, i64, logic::PageBrief)> = map
        .into_iter()
        .map(|(url, agg)| {
            let age_days = ((now - agg.last).max(0) as f64) / 86_400.0;
            // A day-old visit is worth about one more visit; a year-old one
            // almost nothing.
            let recency = 1.0 / (1.0 + age_days);
            let score = agg.count as f64 + recency * 2.0;
            (
                score,
                agg.last,
                logic::PageBrief {
                    title: agg.title,
                    url: url.to_string(),
                },
            )
        })
        .collect();
    rows.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.1.cmp(&a.1))
            .then(b.2.url.cmp(&a.2.url))
    });
    rows.into_iter().map(|(_, _, brief)| brief).collect()
}

/// Add a visit to the log: repeats of the same address within two minutes
/// fold into the last entry (keeping its position), and the log stays capped.
fn push_visit(
    history: &mut Vec<HistoryEntry>,
    url: &str,
    title: &str,
    now: i64,
    limit: usize,
) {
    let title = if title.trim().is_empty() || title == "New Tab" {
        logic::title_from_url(url)
    } else {
        title.to_string()
    };
    if let Some(last) = history.last_mut() {
        if last.url == url && now - last.visited_at < 120 {
            last.visited_at = now;
            last.title = title;
            return;
        }
    }
    history.push(HistoryEntry {
        url: url.to_string(),
        title,
        visited_at: now,
    });
    if history.len() > limit {
        let excess = history.len() - limit;
        history.drain(0..excess);
    }
}

/// Which tabs a session keeps (in order) and where the active one lands among
/// them. Private tabs, blank tabs and anything that isn't a page are left out.
fn session_selection(tabs: &[(u64, String, bool)], active_id: Option<u64>) -> (Vec<usize>, usize) {
    let mut keep = Vec::new();
    let mut active = 0usize;
    for (i, (id, url, private)) in tabs.iter().enumerate() {
        if *private || !store::is_restorable_address(url) || url == "about:blank" {
            continue;
        }
        if Some(*id) == active_id {
            active = keep.len();
        }
        keep.push(i);
    }
    (keep, active)
}

/// The tab to bring forward after closing the one at `closed`, with
/// `remaining` tabs left.
fn next_active_after_close(active: usize, closed: usize, remaining: usize) -> usize {
    if remaining == 0 {
        return 0;
    }
    let next = if closed < active {
        active - 1
    } else if closed == active {
        closed.min(remaining - 1)
    } else {
        active
    };
    next.min(remaining - 1)
}

/// Which tab Ctrl+`n` means: 1–8 count from the start, 9 is always the last.
fn tab_number_target(n: usize, len: usize) -> Option<usize> {
    if n == 0 || len == 0 {
        return None;
    }
    Some(if n >= 9 { len - 1 } else { (n - 1).min(len - 1) })
}

/// Where a tab lands after a drag from `from` toward `target` (the row the
/// pointer is nearest), given the list length before the move.
fn move_tab_insert(_from: usize, target: usize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    // The target row's index is where the tab goes once it is removed from
    // the list, whether the drag goes up or down.
    target.min(len - 1)
}

/// Take an item out and put it back at `to`, as dragging a row does.
fn move_item<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from >= v.len() || from == to {
        return;
    }
    let item = v.remove(from);
    v.insert(to.min(v.len()), item);
}

/// Where a tab goes in the list once it joins `group`: right after the
/// group's last member, as an index in the list after the tab is taken out.
/// None when it is already that member, or the group has none.
fn group_insert_target(group_of: &[Option<u64>], from: usize, group: u64) -> Option<usize> {
    if from >= group_of.len() {
        return None;
    }
    let last = group_of.iter().rposition(|g| *g == Some(group))?;
    if last == from {
        return None;
    }
    Some(if from < last { last } else { last + 1 })
}

/// One line of the column's tab list: a group's header or a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideLine {
    Group { id: u64, depth: usize },
    Tab { id: u64, depth: usize },
}

/// The column's lines for one workspace: ungrouped tabs and groups, groups
/// nested inside groups, each in the order its first tab appears. A folded
/// group leaves its tabs and child groups out. Bad data (a missing parent, a
/// loop) is treated as top level instead of hanging.
pub fn side_lines(
    tabs: &[(u64, Option<u64>, bool)],
    groups: &[(u64, Option<u64>, bool)],
) -> Vec<SideLine> {
    let known = |g: u64| groups.iter().any(|(id, _, _)| *id == g);
    let parent_of = |g: u64| {
        groups
            .iter()
            .find(|(id, _, _)| *id == g)
            .and_then(|(_, p, _)| *p)
            .filter(|p| known(*p) && *p != g)
    };
    let root_of = |mut g: u64| {
        let mut seen = vec![g];
        loop {
            match parent_of(g) {
                Some(p) if !seen.contains(&p) => {
                    seen.push(p);
                    g = p;
                }
                _ => return g,
            }
        }
    };
    // Is `group` inside `ancestor` (or the same)?
    let inside = |mut group: u64, ancestor: u64| {
        let mut seen = Vec::new();
        loop {
            if group == ancestor {
                return true;
            }
            if seen.contains(&group) {
                return false;
            }
            seen.push(group);
            match parent_of(group) {
                Some(p) => group = p,
                None => return false,
            }
        }
    };
    let first_pos = |g: u64| {
        tabs.iter()
            .position(|(_, grp, pinned)| {
                !*pinned && grp.map(|x| inside(x, g)).unwrap_or(false)
            })
            .unwrap_or(usize::MAX)
    };

    fn emit(
        g: u64,
        depth: usize,
        tabs: &[(u64, Option<u64>, bool)],
        groups: &[(u64, Option<u64>, bool)],
        out: &mut Vec<SideLine>,
    ) {
        // A loop in the data must not loop here.
        if out
            .iter()
            .any(|l| matches!(l, SideLine::Group { id, .. } if *id == g))
        {
            return;
        }
        let collapsed = groups
            .iter()
            .find(|(id, _, _)| *id == g)
            .map(|(_, _, c)| *c)
            .unwrap_or(false);
        out.push(SideLine::Group { id: g, depth });
        if collapsed {
            return;
        }
        let mut items: Vec<(usize, SideLine)> = Vec::new();
        for (pos, (id, group, pinned)) in tabs.iter().enumerate() {
            if !*pinned && *group == Some(g) {
                items.push((pos, SideLine::Tab { id: *id, depth: depth + 1 }));
            }
        }
        for (child, parent, _) in groups {
            if *parent != Some(g) {
                continue;
            }
            let pos = tabs
                .iter()
                .position(|(_, grp, pinned)| {
                    !*pinned && grp.map(|x| {
                        let mut seen = Vec::new();
                        let mut cur = x;
                        loop {
                            if cur == *child { break true; }
                            if seen.contains(&cur) { break false; }
                            seen.push(cur);
                            match groups.iter().find(|(id, _, _)| *id == cur).and_then(|(_, p, _)| *p) {
                                Some(p) => cur = p,
                                None => break false,
                            }
                        }
                    }).unwrap_or(false)
                })
                .unwrap_or(usize::MAX);
            if pos != usize::MAX {
                items.push((pos, SideLine::Group { id: *child, depth: depth + 1 }));
            }
        }
        items.sort_by_key(|(pos, _)| *pos);
        for (_, line) in items {
            match line {
                SideLine::Group { id, depth } => emit(id, depth, tabs, groups, out),
                other => out.push(other),
            }
        }
    }

    let mut out = Vec::new();
    let mut roots: Vec<u64> = Vec::new();
    for (_, group, _) in tabs {
        if let Some(g) = group.filter(|g| known(*g)) {
            let root = root_of(g);
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
    }
    // Interleave top-level groups with ungrouped tabs by first position.
    let mut top: Vec<(usize, Option<u64>, Option<u64>)> = Vec::new(); // (pos, group, tab)
    for (pos, (id, group, pinned)) in tabs.iter().enumerate() {
        if *pinned {
            continue;
        }
        match group.filter(|g| known(*g)) {
            Some(g) => {
                let root = root_of(g);
                if !top.iter().any(|(_, grp, _)| *grp == Some(root)) {
                    top.push((first_pos(root), Some(root), None));
                }
            }
            None => top.push((pos, None, Some(*id))),
        }
    }
    top.sort_by_key(|(pos, _, _)| *pos);
    for (_, group, tab) in top {
        if let Some(g) = group {
            emit(g, 0, tabs, groups, &mut out);
        } else if let Some(id) = tab {
            out.push(SideLine::Tab { id, depth: 0 });
        }
    }
    out
}

/// The workspace row under the pointer, if any.
pub fn space_drop_target(rows: &[(u64, Rect)], pointer: Pos2) -> Option<u64> {
    rows.iter()
        .find(|(_, rect)| rect.contains(pointer))
        .map(|(id, _)| *id)
}

/// The bookmark folder under the pointer: folder rows and breadcrumb crumbs
/// are targets, `None` being the top level. The outer Option says whether
/// anything was hit at all.
pub fn bookmark_drop_target(
    targets: &[(Option<u64>, Rect)],
    pointer: Pos2,
) -> Option<Option<u64>> {
    targets
        .iter()
        .find(|(_, rect)| rect.contains(pointer))
        .map(|(id, _)| *id)
}

/// Put a bookmark in a folder (or the top level), if both still exist.
fn place_bookmark(
    bookmarks: &mut [Bookmark],
    folders: &[Folder],
    id: u64,
    folder: Option<u64>,
) -> bool {
    if let Some(f) = folder {
        if !folders.iter().any(|x| x.id == f) {
            return false;
        }
    }
    match bookmarks.iter_mut().find(|b| b.id == id) {
        Some(b) => {
            b.folder_id = folder;
            true
        }
        None => false,
    }
}

/// Where index `i` lands after moving `delta` places in a ring of `n`.
fn wrap_index(i: usize, delta: i32, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    let n = n as i32;
    (((i as i32 + delta) % n + n) % n) as usize
}

/// The gap between panes, where the frame and the focus mark are drawn.
pub const PANE_GAP: f32 = 4.0;

/// Split an area for one split: the two children with the gap between them.
fn split_area(area: Rect, dir: SplitDir, ratio: f32, gap: f32) -> (Rect, Rect) {
    let half = gap * 0.5;
    let ratio = sanitize_ratio(ratio);
    match dir {
        SplitDir::Row => {
            let x = area.left() + area.width() * ratio;
            (
                Rect::from_min_max(area.min, pos2(x - half, area.max.y)),
                Rect::from_min_max(pos2(x + half, area.min.y), area.max),
            )
        }
        SplitDir::Column => {
            let y = area.top() + area.height() * ratio;
            (
                Rect::from_min_max(area.min, pos2(area.max.x, y - half)),
                Rect::from_min_max(pos2(area.min.x, y + half), area.max),
            )
        }
    }
}

/// A rectangle for every pane leaf, in tree order (left/top first).
pub fn layout_rects(node: &PaneNode, area: Rect, gap: f32) -> Vec<(u64, Rect)> {
    match node {
        PaneNode::Leaf(id) => vec![(*id, area)],
        PaneNode::Split {
            dir,
            ratio,
            first,
            second,
        } => {
            let (a, b) = split_area(area, *dir, *ratio, gap);
            let mut out = layout_rects(first, a, gap);
            out.extend(layout_rects(second, b, gap));
            out
        }
    }
}

/// Where a split's divider is, so it can be grabbed: the node's place in a
/// pre-order walk, its direction, the area it splits and its share.
#[derive(Debug, Clone, Copy)]
pub struct DividerInfo {
    pub index: usize,
    pub dir: SplitDir,
    pub area: Rect,
    pub ratio: f32,
}

fn walk_dividers(
    node: &PaneNode,
    area: Rect,
    gap: f32,
    counter: &mut usize,
    out: &mut Vec<DividerInfo>,
) {
    let me = *counter;
    *counter += 1;
    if let PaneNode::Split {
        dir,
        ratio,
        first,
        second,
    } = node
    {
        out.push(DividerInfo {
            index: me,
            dir: *dir,
            area,
            ratio: *ratio,
        });
        let (a, b) = split_area(area, *dir, *ratio, gap);
        walk_dividers(first, a, gap, counter, out);
        walk_dividers(second, b, gap, counter, out);
    }
}

pub fn dividers(node: &PaneNode, area: Rect, gap: f32) -> Vec<DividerInfo> {
    let mut out = Vec::new();
    walk_dividers(node, area, gap, &mut 0, &mut out);
    out
}

/// The split node at a pre-order index, for dragging its divider.
pub fn node_at_mut(root: &mut PaneNode, index: usize) -> Option<&mut PaneNode> {
    fn rec<'a>(
        node: &'a mut PaneNode,
        target: usize,
        counter: &mut usize,
    ) -> Option<&'a mut PaneNode> {
        let me = *counter;
        *counter += 1;
        if me == target {
            return Some(node);
        }
        if let PaneNode::Split { first, second, .. } = node {
            if let Some(found) = rec(first, target, counter) {
                return Some(found);
            }
            return rec(second, target, counter);
        }
        None
    }
    rec(root, index, &mut 0)
}

/// Replace the leaf `target` with a split holding it and `new_pane`.
pub fn split_leaf(node: &mut PaneNode, target: u64, new_pane: u64, dir: SplitDir) -> bool {
    match node {
        PaneNode::Leaf(id) if *id == target => {
            let old = PaneNode::Leaf(*id);
            *node = PaneNode::Split {
                dir,
                ratio: 0.5,
                first: Box::new(old),
                second: Box::new(PaneNode::Leaf(new_pane)),
            };
            true
        }
        PaneNode::Leaf(_) => false,
        PaneNode::Split { first, second, .. } => {
            split_leaf(first, target, new_pane, dir) || split_leaf(second, target, new_pane, dir)
        }
    }
}

/// Take a leaf out; its sibling takes the split's place. False when the leaf
/// is the whole tree (there would be nothing left).
pub fn remove_leaf(node: &mut PaneNode, target: u64) -> bool {
    let replacement = match node {
        PaneNode::Leaf(_) => None,
        PaneNode::Split { first, second, .. } => {
            if matches!(first.as_ref(), PaneNode::Leaf(id) if *id == target) {
                Some((**second).clone())
            } else if matches!(second.as_ref(), PaneNode::Leaf(id) if *id == target) {
                Some((**first).clone())
            } else {
                None
            }
        }
    };
    if let Some(new_node) = replacement {
        *node = new_node;
        return true;
    }
    match node {
        PaneNode::Split { first, second, .. } => {
            remove_leaf(first, target) || remove_leaf(second, target)
        }
        PaneNode::Leaf(_) => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusDir {
    Left,
    Right,
    Up,
    Down,
}

/// The pane one step in a direction from `from`, by where the rectangles
/// actually are. Distance along the way counts first and being off the line
/// second, so "right" prefers the neighbour beside you over a diagonal one.
pub fn neighbor(rects: &[(u64, Rect)], from: u64, dir: FocusDir) -> Option<u64> {
    let (_, from_rect) = rects.iter().find(|(id, _)| *id == from)?;
    let fc = from_rect.center();
    let mut best: Option<(f32, u64)> = None;
    for (id, rect) in rects {
        if *id == from {
            continue;
        }
        let c = rect.center();
        let (dx, dy) = (c.x - fc.x, c.y - fc.y);
        let in_dir = match dir {
            FocusDir::Left => dx < -1.0,
            FocusDir::Right => dx > 1.0,
            FocusDir::Up => dy < -1.0,
            FocusDir::Down => dy > 1.0,
        };
        if !in_dir {
            continue;
        }
        let score = match dir {
            FocusDir::Left | FocusDir::Right => dx.abs() + dy.abs() * 2.0,
            FocusDir::Up | FocusDir::Down => dy.abs() + dx.abs() * 2.0,
        };
        if best.map(|(s, _)| score < s).unwrap_or(true) {
            best = Some((score, *id));
        }
    }
    best.map(|(_, id)| id)
}

/// The webview inside a pane's cell: inset by a pixel when there are several
/// panes, so the focus mark in the gap is never covered by a native view.
pub fn webview_rect(cell: Rect, pane_count: usize) -> Rect {
    if pane_count > 1 { cell.shrink(1.0) } else { cell }
}

/// A tree over `ids` in order, split side by side.
pub fn default_layout(ids: &[u64]) -> PaneNode {
    let mut iter = ids.iter();
    let Some(first) = iter.next() else {
        return PaneNode::Leaf(0);
    };
    let mut node = PaneNode::Leaf(*first);
    for id in iter {
        node = PaneNode::Split {
            dir: SplitDir::Row,
            ratio: 0.5,
            first: Box::new(node),
            second: Box::new(PaneNode::Leaf(*id)),
        };
    }
    node
}

fn to_session_node(node: &PaneNode, panes: &[Pane]) -> store::SessionPaneNode {
    match node {
        PaneNode::Leaf(id) => store::SessionPaneNode::Leaf {
            index: panes.iter().position(|p| p.id == *id).unwrap_or(0),
        },
        PaneNode::Split {
            dir,
            ratio,
            first,
            second,
        } => store::SessionPaneNode::Split {
            dir: match dir {
                SplitDir::Row => store::SessionSplitDir::Row,
                SplitDir::Column => store::SessionSplitDir::Column,
            },
            ratio: *ratio,
            first: Box::new(to_session_node(first, panes)),
            second: Box::new(to_session_node(second, panes)),
        },
    }
}

fn from_session_node(
    node: &store::SessionPaneNode,
    panes: &[Pane],
    used: &mut Vec<bool>,
) -> Option<PaneNode> {
    match node {
        store::SessionPaneNode::Leaf { index } => {
            let pane = panes.get(*index)?;
            if used[*index] {
                return None;
            }
            used[*index] = true;
            Some(PaneNode::Leaf(pane.id))
        }
        store::SessionPaneNode::Split {
            dir,
            ratio,
            first,
            second,
        } => Some(PaneNode::Split {
            dir: match dir {
                store::SessionSplitDir::Row => SplitDir::Row,
                store::SessionSplitDir::Column => SplitDir::Column,
            },
            ratio: sanitize_ratio(*ratio),
            first: Box::new(from_session_node(first, panes, used)?),
            second: Box::new(from_session_node(second, panes, used)?),
        }),
    }
}

/// The saved layout if it still fits these panes exactly, else a plain row.
fn restored_layout(saved: &Option<store::SessionPaneNode>, panes: &[Pane]) -> PaneNode {
    let ids: Vec<u64> = panes.iter().map(|p| p.id).collect();
    let Some(saved) = saved else {
        return default_layout(&ids);
    };
    let mut used = vec![false; panes.len()];
    match from_session_node(saved, panes, &mut used) {
        Some(tree) if used.iter().all(|u| *u) => tree,
        _ => default_layout(&ids),
    }
}

/// Every folder as a choice for a bookmark, as (id, "Dev / Rust"), the top
/// level first and the rest in path order. A folder whose parent is gone
/// still appears, by its own name.
pub fn folder_choices(folders: &[Folder]) -> Vec<(Option<u64>, String)> {
    fn path_of(folders: &[Folder], id: u64) -> Vec<String> {
        let mut path = Vec::new();
        let mut current = Some(id);
        let mut guard = 0;
        while let Some(cid) = current {
            guard += 1;
            if guard > 64 {
                break;
            }
            match folders.iter().find(|f| f.id == cid) {
                Some(f) => {
                    path.push(f.name.clone());
                    current = f.parent_id;
                }
                None => break,
            }
        }
        path.reverse();
        path
    }
    let mut out: Vec<(Option<u64>, String)> =
        vec![(None, crate::i18n::tr("All bookmarks").to_string())];
    let mut rows: Vec<(u64, String)> = folders
        .iter()
        .map(|f| (f.id, path_of(folders, f.id).join(" / ")))
        .collect();
    rows.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    out.extend(rows.into_iter().map(|(id, name)| (Some(id), name)));
    out
}

/// Drop the history entries matching a filter (everything when it is empty);
/// returns how many went.
fn retain_history(history: &mut Vec<HistoryEntry>, tokens: &[String]) -> usize {
    let before = history.len();
    if tokens.is_empty() {
        history.clear();
    } else {
        history.retain(|h| {
            !logic::text_matches_tokens(&format!("{} {}", h.title, h.url), tokens)
        });
    }
    before - history.len()
}

/// Drop the finished downloads from the list; the files stay on disk.
fn retain_unfinished_downloads(downloads: &mut Vec<DownloadRecord>) -> usize {
    let before = downloads.len();
    downloads.retain(|d| !d.finished);
    before - downloads.len()
}

/// Whether network blocking is on for a page: the global switch, minus the
/// sites the person excused.
fn blocking_on(adblock: bool, paused: &[String], host: Option<&str>) -> bool {
    if !adblock {
        return false;
    }
    match host {
        Some(host) => !paused.iter().any(|site| logic::site_matches(site, host)),
        None => true,
    }
}

/// The hidden selectors that apply to a host: the saved rules for the site
/// (including its subdomains) first, then rules local to this tab.
fn hidden_for_site(rules: &[HiddenRule], local: &[String], host: &str) -> Vec<String> {
    let mut out: Vec<String> = rules
        .iter()
        .filter(|r| logic::site_matches(&r.host, host))
        .map(|r| r.selector.clone())
        .collect();
    for s in local {
        if !out.contains(s) {
            out.push(s.clone());
        }
    }
    out
}

fn handle_ipc(pane_id: u64, body: &str, bus: &Rc<RefCell<Bus>>, ctx: &egui::Context) {
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return;
    };
    let kind = value.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match kind {
        "shortcut" => {
            if let Some(combo) = value.get("combo").and_then(|v| v.as_str()) {
                push_event(bus, ctx, UiEvent::Shortcut(combo.to_string()));
            }
        }
        "page-pointer" => push_event(bus, ctx, UiEvent::PagePointer(pane_id)),
        "page-focus" => push_event(bus, ctx, UiEvent::PageFocus(pane_id)),
        "hide" => {
            if let Some(selector) = value.get("selector").and_then(|v| v.as_str()) {
                if !selector.is_empty() {
                    push_event(bus, ctx, UiEvent::HidePicked(selector.to_string()));
                }
            }
        }
        "hide-cancel" => push_event(bus, ctx, UiEvent::HideCancel),
        "find" => {
            let current = value.get("current").and_then(|v| v.as_i64()).unwrap_or(0);
            let total = value.get("total").and_then(|v| v.as_i64()).unwrap_or(0);
            push_event(bus, ctx, UiEvent::FindResult { pane: pane_id, current, total });
        }
        "reader" => {
            let ok = value.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            let error = value
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            push_event(bus, ctx, UiEvent::ReaderResult { pane: pane_id, ok, error });
        }
        "pip" => {
            let ok = value.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            let off = value.get("off").and_then(|v| v.as_bool()).unwrap_or(false);
            push_event(bus, ctx, UiEvent::Pip { ok, off });
        }
        "music" => {
            let bars = value
                .get("bars")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_f64())
                        .map(|x| x.clamp(0.0, 255.0) as u8)
                        .collect()
                })
                .unwrap_or_default();
            push_event(bus, ctx, UiEvent::Music { pane: pane_id, bars });
        }
        "music-state" => {
            let paused = value.get("paused").and_then(|v| v.as_bool()).unwrap_or(false);
            let rate = value.get("rate").and_then(|v| v.as_f64()).unwrap_or(1.0);
            let volume = value.get("volume").and_then(|v| v.as_f64()).unwrap_or(1.0);
            let muted = value.get("muted").and_then(|v| v.as_bool()).unwrap_or(false);
            push_event(
                bus,
                ctx,
                UiEvent::MusicState {
                    paused,
                    rate_pct: (rate * 100.0).round() as u32,
                    volume_pct: (volume * 100.0).round() as u32,
                    muted,
                },
            );
        }
        "music-error" => {
            let error = value
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            push_event(bus, ctx, UiEvent::MusicError(error));
        }
        "music-card" => {
            let on = value.get("on").and_then(|v| v.as_bool()).unwrap_or(false);
            push_event(bus, ctx, UiEvent::MusicCard(on));
        }
        "webmcp-tools" => {
            let tools = value
                .get("tools")
                .map(|t| t.to_string())
                .unwrap_or_else(|| "[]".into());
            push_event(bus, ctx, UiEvent::PageTools { pane: pane_id, tools });
        }
        "webmcp-result" => {
            let id = value.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
            let ok = value.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            let result = value
                .get("result")
                .map(|v| v.to_string())
                .unwrap_or_else(|| "null".into());
            let error = value
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("the page tool failed")
                .to_string();
            push_event(bus, ctx, UiEvent::WebMcpResult { id, ok, result, error });
        }
        _ => {}
    }
}

impl App {
    // ------------------------------------------------------------------
    // Panes and the prefix key
    // ------------------------------------------------------------------

    /// Add a pane beside the focused one (herdr's split): `dir` says whether
    /// they sit side by side or stacked. The new pane is a fresh New Tab and
    /// takes the keyboard.
    pub fn split_pane(&mut self, dir: SplitDir, ctx: &egui::Context) {
        let pane_id = self.next_pane_id;
        let split = self.tabs[self.active].split(dir, Pane::new(pane_id));
        if !split {
            self.toast(
                format!("{} {MAX_PANES} {}", crate::i18n::tr("At most"), crate::i18n::tr("panes in a tab")),
                Icon::Warning,
            );
            return;
        }
        self.next_pane_id += 1;
        self.session_dirty = true;
        // The new pane is blank and has the keyboard: the pending focus pass
        // takes it from the pages and gives it to the field.
        self.pending_focus_webview = true;
        self.update_window_title();
        ctx.request_repaint();
    }

    /// Show the focused pane as a music screen, or put its page back. One is
    /// open at a time: asking again closes it wherever it is.
    pub fn toggle_music_view(&mut self, ctx: &egui::Context) {
        if self.music_view.is_some() {
            self.close_music_view();
            ctx.request_repaint();
            return;
        }
        if self.tabs[self.active].focused().webview.is_none() {
            self.toast(crate::i18n::tr("Open a page first"), Icon::Warning);
            return;
        }
        let pane = self.tabs[self.active].focused().id;
        self.music_view = Some(pane);
        self.music_error = None;
        self.music_history.clear();
        if let Some(wv) = self.tabs[self.active].webview() {
            let script = format!(
                "{}\n{}\n{}",
                scripts::music_bridge_script(),
                scripts::music_on_script(true),
                scripts::music_state_script()
            );
            let _ = wv.evaluate_script(&script);
        }
        self.pending_focus_webview = true;
        ctx.request_repaint();
    }

    /// Put the page back: stop the sound stream, forget the graph.
    fn close_music_view(&mut self) {
        let Some(open) = self.music_view.take() else {
            return;
        };
        self.music_history.clear();
        self.music_bars.clear();
        self.music_error = None;
        if let Some((tab, pane)) = self.pane_position(open) {
            if let Some(wv) = &self.tabs[tab].panes[pane].webview {
                let _ = wv.evaluate_script(&scripts::music_on_script(false));
            }
        }
        self.pending_focus_webview = true;
    }

    /// The webview of the pane on the music screen.
    fn music_webview(&self) -> Option<&WebView> {
        let pane_id = self.music_view?;
        let (tab_idx, pane_idx) = self.pane_position(pane_id)?;
        self.tabs[tab_idx].panes[pane_idx].webview.as_ref()
    }

    pub fn music_toggle(&mut self) {
        self.music_paused = !self.music_paused;
        if let Some(wv) = self.music_webview() {
            let _ = wv.evaluate_script(&scripts::music_toggle_script());
        }
    }

    pub fn music_set_rate(&mut self, rate: f32) {
        self.music_rate = rate;
        if let Some(wv) = self.music_webview() {
            let _ = wv.evaluate_script(&scripts::music_rate_script(rate));
        }
    }

    pub fn music_set_volume(&mut self, volume: f32) {
        self.music_volume = volume.clamp(0.0, 1.0);
        if let Some(wv) = self.music_webview() {
            let _ = wv.evaluate_script(&scripts::music_volume_script(self.music_volume));
        }
    }

    /// Show or hide the INZONE player card inside the page.
    pub fn toggle_music_card(&mut self, ctx: &egui::Context) {
        self.music_card_on = !self.music_card_on;
        if let Some(wv) = self.tabs[self.active].webview() {
            // The bridge and the command in one script: one can't race the other.
            let script = format!(
                "{}\n{}",
                scripts::music_bridge_script(),
                scripts::music_card_script(self.music_card_on)
            );
            let _ = wv.evaluate_script(&script);
        }
        ctx.request_repaint();
    }

    pub fn close_focused_pane(&mut self, ctx: &egui::Context) {        match self.tabs[self.active].close_focused() {
            Some(removed) => {
                drop(removed.webview);
                self.web_shown.retain(|(shown, _)| *shown != removed.id);
                if self.music_view == Some(removed.id) {
                    self.music_view = None;
                }
                self.session_dirty = true;
                self.pending_focus_webview = true;
                self.update_window_title();
                ctx.request_repaint();
            }
            None => self.close_tab(self.active, ctx),
        }
    }

    /// Print the page: WebView2's own print dialog.
    pub fn print_page(&mut self, ctx: &egui::Context) {
        if self.is_blank_active() {
            self.toast(crate::i18n::tr("Nothing to print on a new tab"), Icon::Warning);
            return;
        }
        if let Some(wv) = self.tabs[self.active].webview() {
            let _ = wv.print();
        }
        ctx.request_repaint();
    }

    /// Full screen, or back to the window.
    pub fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
        ctx.request_repaint();
    }

    /// Float the focused pane's video, or put it back if it is floating.
    pub fn float_video(&mut self, ctx: &egui::Context) {
        if self.is_blank_active() {
            self.toast(crate::i18n::tr("No video on a new tab"), Icon::Warning);
            return;
        }
        if let Some(wv) = self.tabs[self.active].webview() {
            let _ = wv.evaluate_script(&scripts::float_video_script());
        }
        ctx.request_repaint();
    }

    /// Move the keyboard to the pane in a direction, by where they are.
    pub fn focus_dir(&mut self, dir: FocusDir, ctx: &egui::Context) {
        let area = self.last_web_area.unwrap_or_else(|| self.initial_web_area());
        if self.tabs[self.active].focus_dir(dir, area) {
            self.pending_focus_webview = true;
            self.session_dirty = true;
            self.update_window_title();
            ctx.request_repaint();
        }
    }

    fn arm_prefix(&mut self, ctx: &egui::Context) {
        self.prefix = Some(Instant::now());
        // The next key has to reach egui, not the page.
        self.repaint.send_viewport_cmd(ViewportCommand::Focus);
        if let Some(wv) = self.tabs[self.active].webview() {
            let _ = wv.focus_parent();
        }
        ctx.request_repaint();
    }

    fn run_prefix_key(&mut self, key: Key, ctx: &egui::Context) {
        self.prefix = None;
        match key {
            // "|" arrives as Pipe on some layouts and as shifted Backslash.
            Key::S | Key::Pipe | Key::Backslash => self.split_pane(SplitDir::Row, ctx),
            Key::Minus => self.split_pane(SplitDir::Column, ctx),
            Key::X => self.close_focused_pane(ctx),
            Key::H | Key::ArrowLeft => self.focus_dir(FocusDir::Left, ctx),
            Key::L | Key::ArrowRight => self.focus_dir(FocusDir::Right, ctx),
            Key::K | Key::ArrowUp => self.focus_dir(FocusDir::Up, ctx),
            Key::J | Key::ArrowDown => self.focus_dir(FocusDir::Down, ctx),
            Key::C => self.new_blank_tab(false, ctx),
            Key::N => self.cycle_tab(1, ctx),
            Key::P => self.cycle_tab(-1, ctx),
            Key::W => self.close_tab(self.active, ctx),
            Key::M => self.toggle_music_view(ctx),
            Key::F => self.open_find(ctx),
            Key::Escape | Key::Q => {
                if !self.is_blank_active() {
                    self.pending_focus_webview = true;
                }
            }
            _ => {
                if !self.is_blank_active() {
                    self.pending_focus_webview = true;
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Workspaces
    // ------------------------------------------------------------------

    pub fn space_index(&self, id: u64) -> Option<usize> {
        self.spaces.iter().position(|s| s.id == id)
    }

    pub fn space_name(&self, id: u64) -> &str {
        self.spaces
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.name.as_str())
            .unwrap_or("main")
    }

    /// Tab indices of one workspace, in sidebar order.
    pub fn tabs_in_space(&self, space: u64) -> Vec<usize> {
        self.tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.space == space)
            .map(|(i, _)| i)
            .collect()
    }

    pub fn switch_space(&mut self, space: u64, ctx: &egui::Context) {
        if self.active_space == space || self.space_index(space).is_none() {
            return;
        }
        self.active_space = space;
        self.session_dirty = true;
        self.panel = Panel::None;
        match self.tabs_in_space(space).first() {
            Some(&first) => self.activate_tab(first, ctx),
            None => self.new_blank_tab(false, ctx),
        }
        ctx.request_repaint();
    }

    pub fn new_space(&mut self, ctx: &egui::Context) {
        let id = self.next_space_id;
        self.next_space_id += 1;
        let name = format!("space {}", self.spaces.len() + 1);
        self.spaces.push(Space { id, name });
        self.switch_space(id, ctx);
    }

    pub fn close_space(&mut self, id: u64, ctx: &egui::Context) {
        if self.spaces.len() <= 1 {
            return;
        }
        let Some(pos) = self.space_index(id) else {
            return;
        };
        let neighbour = self.spaces[if pos == 0 { 1 } else { pos - 1 }].id;
        for t in &mut self.tabs {
            if t.space == id {
                t.space = neighbour;
                t.group = None;
            }
        }
        self.spaces.remove(pos);
        // The groups lived in the workspace that just closed.
        self.groups.retain(|g| g.space != id);
        if self.active_space == id {
            self.active_space = neighbour;
            match self.tabs_in_space(neighbour).first() {
                Some(&first) => self.activate_tab(first, ctx),
                None => self.new_blank_tab(false, ctx),
            }
        }
        self.fix_other_windows();
        self.session_dirty = true;
        ctx.request_repaint();
    }

    /// Move a tab into another workspace. The one it leaves closes if it was
    /// its last tab, and the active workspace follows the tab when it was in
    /// front.
    pub fn move_tab_to_space(&mut self, tab_idx: usize, space_id: u64) {
        if tab_idx >= self.tabs.len() || self.space_index(space_id).is_none() {
            return;
        }
        let old_space = self.tabs[tab_idx].space;
        if old_space == space_id {
            return;
        }
        self.tabs[tab_idx].space = space_id;
        // Groups belong to one workspace: the tab leaves its group behind.
        self.tabs[tab_idx].group = None;
        self.prune_groups();
        if tab_idx == self.active {
            self.active_space = space_id;
        }
        if self.tabs_in_space(old_space).is_empty() && self.spaces.len() > 1 {
            if let Some(pos) = self.space_index(old_space) {
                self.spaces.remove(pos);
            }
            if self.active_space == old_space {
                self.active_space = space_id;
            }
        }
        self.session_dirty = true;
    }

    /// Put the workspace `id` where `target_id` is in the column's order.
    pub fn reorder_space(&mut self, id: u64, target_id: u64) {
        let (Some(from), Some(to)) = (self.space_index(id), self.space_index(target_id)) else {
            return;
        };
        move_item(&mut self.spaces, from, to);
        self.session_dirty = true;
    }

    pub fn cycle_space(&mut self, delta: i32, ctx: &egui::Context) {
        if self.spaces.len() <= 1 {
            return;
        }
        let i = self.space_index(self.active_space).unwrap_or(0);
        let next = wrap_index(i, delta, self.spaces.len());
        let id = self.spaces[next].id;
        self.switch_space(id, ctx);
    }

    // ------------------------------------------------------------------
    // Tab groups
    // ------------------------------------------------------------------

    pub fn group_name(&self, id: u64) -> &str {
        self.groups
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.name.as_str())
            .unwrap_or("group")
    }

    /// Put a tab in a group (`Some`) or take it out (`None`). A tab joining a
    /// group slides in after its last member, so the block stays together.
    pub fn set_tab_group(&mut self, tab_id: u64, group: Option<u64>) {
        let Some(idx) = self.tab_index_by_id(tab_id) else {
            return;
        };
        if let Some(gid) = group {
            if !self.groups.iter().any(|g| g.id == gid) {
                return;
            }
        }
        if self.tabs[idx].pinned || self.tabs[idx].group == group {
            return;
        }
        self.tabs[idx].group = group;
        if let Some(gid) = group {
            let group_of: Vec<Option<u64>> = self.tabs.iter().map(|t| t.group).collect();
            if let Some(to) = group_insert_target(&group_of, idx, gid) {
                let active_id = self.tabs.get(self.active).map(|t| t.id);
                move_item(&mut self.tabs, idx, to);
                if let Some(aid) = active_id {
                    if let Some(pos) = self.tabs.iter().position(|t| t.id == aid) {
                        self.active = pos;
                    }
                }
                self.scroll_active_into_view = true;
            }
        }
        self.session_dirty = true;
        self.tab_row_centers.clear();
    }

    /// Start a group with this tab as its first member.
    pub fn new_group_from_tab(&mut self, tab_id: u64) {
        let Some(idx) = self.tab_index_by_id(tab_id) else {
            return;
        };
        if self.tabs[idx].pinned {
            return;
        }
        let space = self.tabs[idx].space;
        let id = self.next_group_id;
        self.next_group_id += 1;
        self.groups.push(Group {
            id,
            space,
            name: format!("group {id}"),
            color: (id as usize).saturating_sub(1) % 6,
            collapsed: false,
            parent: None,
        });
        self.set_tab_group(tab_id, Some(id));
    }

    pub fn toggle_group(&mut self, id: u64) {
        if let Some(g) = self.groups.iter_mut().find(|g| g.id == id) {
            g.collapsed = !g.collapsed;
            self.session_dirty = true;
            self.tab_row_centers.clear();
        }
    }

    pub fn cycle_group_color(&mut self, id: u64) {
        if let Some(g) = self.groups.iter_mut().find(|g| g.id == id) {
            g.color = (g.color + 1) % 6;
            self.session_dirty = true;
        }
    }

    /// Delete a group, leaving its tabs open and ungrouped.
    pub fn ungroup(&mut self, id: u64) {
        for t in &mut self.tabs {
            if t.group == Some(id) {
                t.group = None;
            }
        }
        self.groups.retain(|g| g.id != id);
        self.session_dirty = true;
    }

    /// Whether `group` is `ancestor` or sits inside it.
    pub fn group_in_subtree(&self, mut group: u64, ancestor: u64) -> bool {
        let mut seen = Vec::new();
        loop {
            if group == ancestor {
                return true;
            }
            if seen.contains(&group) {
                return false;
            }
            seen.push(group);
            match self
                .groups
                .iter()
                .find(|g| g.id == group)
                .and_then(|g| g.parent)
            {
                Some(p) => group = p,
                None => return false,
            }
        }
    }

    /// How many tabs a group holds, its child groups included.
    pub fn group_tab_count(&self, id: u64) -> usize {
        self.tabs
            .iter()
            .filter(|t| t.group.map(|g| self.group_in_subtree(g, id)).unwrap_or(false))
            .count()
    }

    /// Put a group inside another (or back at the top). A loop is refused.
    pub fn set_group_parent(&mut self, child: u64, parent: Option<u64>) {
        let Some(g) = self.groups.iter().find(|g| g.id == child) else {
            return;
        };
        let space = g.space;
        if let Some(p) = parent {
            if p == child || self.group_in_subtree(p, child) {
                return;
            }
            if self.groups.iter().find(|g| g.id == p).map(|g| g.space) != Some(space) {
                return;
            }
        }
        if let Some(g) = self.groups.iter_mut().find(|g| g.id == child) {
            if g.parent == parent {
                return;
            }
            g.parent = parent;
        }
        self.session_dirty = true;
        self.tab_row_centers.clear();
    }

    /// Drop groups that lost their workspace or their last tab, and clear
    /// tab references to them.
    pub fn prune_groups(&mut self) {
        let space_ids: Vec<u64> = self.spaces.iter().map(|s| s.id).collect();
        let tab_groups: Vec<u64> = self.tabs.iter().filter_map(|t| t.group).collect();
        self.groups
            .retain(|g| space_ids.contains(&g.space) && tab_groups.contains(&g.id));
        let valid: Vec<u64> = self.groups.iter().map(|g| g.id).collect();
        for t in &mut self.tabs {
            if let Some(gid) = t.group {
                if !valid.contains(&gid) {
                    t.group = None;
                }
            }
        }
        // A parent that is gone, or a loop in the file, leaves the group at
        // the top level.
        for i in 0..self.groups.len() {
            if let Some(p) = self.groups[i].parent {
                if !valid.contains(&p) {
                    self.groups[i].parent = None;
                    continue;
                }
                let mut seen = vec![self.groups[i].id];
                let mut cur = Some(p);
                while let Some(c) = cur {
                    if seen.contains(&c) {
                        self.groups[i].parent = None;
                        break;
                    }
                    seen.push(c);
                    cur = self.groups.iter().find(|g| g.id == c).and_then(|g| g.parent);
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Windows
    // ------------------------------------------------------------------

    /// The native handle of the window being drawn, if Windows has made it.
    pub fn current_hwnd(&self) -> Option<isize> {
        self.window_hwnds.get(&self.drawing_window).copied()
    }

    /// Swap one window's UI state in for drawing. The state of whichever
    /// window was live before is kept in `window_states`.
    fn enter_window(&mut self, id: u64) {
        if id == 0 || self.drawing_window == id {
            return;
        }
        let live = WindowState::take_from(self);
        let target = self.window_states.remove(&id).unwrap_or_default();
        self.window_states.insert(self.drawing_window, live);
        target.put_into(self);
        self.drawing_window = id;
    }

    /// Swap the drawn window's state back out and the main window's in.
    fn leave_window(&mut self) {
        let id = self.drawing_window;
        if id == 0 {
            return;
        }
        let live = WindowState::take_from(self);
        self.window_states.insert(id, live);
        let root = self.window_states.remove(&0).unwrap_or_default();
        root.put_into(self);
        self.drawing_window = 0;
    }

    /// Give a tab to one window and move every other window off it: a page
    /// can only be shown in one window at a time.
    fn claim_tab(&mut self, claimer: u64, tab_idx: usize) {
        let Some(tab_id) = self.tabs.get(tab_idx).map(|t| t.id) else {
            return;
        };
        self.move_other_windows_off(tab_id, claimer);
    }

    /// Move every window but `keeper` off this tab, giving each a tab no
    /// other window shows.
    fn move_other_windows_off(&mut self, tab_id: u64, keeper: u64) {
        let tab_ids: Vec<u64> = self.tabs.iter().map(|t| t.id).collect();
        let tab_spaces: Vec<u64> = self.tabs.iter().map(|t| t.space).collect();
        // What every other window is showing, so a replacement is not a tab
        // one of them already has.
        let mut busy: Vec<u64> = self
            .window_states
            .iter()
            .filter(|(wid, _)| **wid != keeper)
            .map(|(_, s)| s.active_id)
            .collect();
        if self.drawing_window != keeper {
            if let Some(t) = self.tabs.get(self.active) {
                busy.push(t.id);
            }
        }
        busy.retain(|id| *id != tab_id);

        let mut by_space: HashMap<u64, Vec<usize>> = HashMap::new();
        for space in self.spaces.iter().map(|s| s.id) {
            let in_space: Vec<usize> = self
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, t)| t.space == space && t.id != tab_id)
                .map(|(i, _)| i)
                .collect();
            by_space.insert(space, in_space);
        }
        let all: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.id != tab_id)
            .map(|(i, _)| i)
            .collect();
        let free = |candidates: &[usize], busy: &[u64]| -> Option<usize> {
            candidates
                .iter()
                .copied()
                .find(|i| !busy.contains(&tab_ids[*i]))
        };

        for (wid, state) in self.window_states.iter_mut() {
            if *wid == keeper {
                continue;
            }
            if state.active_id == tab_id {
                let candidates = by_space
                    .get(&state.active_space)
                    .map(|v| v.as_slice())
                    .unwrap_or(&[]);
                if let Some(next) = free(candidates, &busy).or_else(|| free(&all, &busy)) {
                    state.active_id = tab_ids[next];
                    state.active_space = tab_spaces[next];
                    busy.push(tab_ids[next]);
                }
            }
        }
        if self.drawing_window != keeper
            && self.tabs.get(self.active).map(|t| t.id) == Some(tab_id)
        {
            let space = self.active_space;
            let candidates = by_space.get(&space).map(|v| v.as_slice()).unwrap_or(&[]);
            if let Some(next) = free(candidates, &busy).or_else(|| free(&all, &busy)) {
                self.active = next;
                self.active_space = tab_spaces[next];
            }
        }
    }

    /// Put a tab in another window's front, taking it from wherever it was.
    /// Its pages move with it when that window next draws.
    pub fn move_tab_to_window(&mut self, tab_id: u64, window: u64) {
        let Some(idx) = self.tab_index_by_id(tab_id) else {
            return;
        };
        if window != self.drawing_window && !self.window_states.contains_key(&window) {
            return;
        }
        let space = self.tabs[idx].space;
        self.move_other_windows_off(tab_id, window);
        if window == self.drawing_window {
            self.active = idx;
            self.active_space = space;
        } else if let Some(state) = self.window_states.get_mut(&window) {
            state.active_id = tab_id;
            state.active_space = space;
        }
        // The tab keeps saying where its pages are until the receiving
        // window draws; that draw moves them (see `sync_webview`).
        self.session_dirty = true;
        self.repaint.request_repaint();
    }

    /// The INZONE window at a screen point (in points), if any.
    pub fn window_at_screen(&self, ctx: &egui::Context, screen: Pos2) -> Option<u64> {
        let viewports = ctx.input(|i| i.raw.viewports.clone());
        let mut ids: Vec<u64> = self.window_states.keys().copied().collect();
        if !ids.contains(&self.drawing_window) {
            ids.push(self.drawing_window);
        }
        for id in ids {
            let vp = if id == 0 {
                egui::ViewportId::ROOT
            } else {
                egui::ViewportId::from_hash_of(("inzone-window", id))
            };
            if let Some(inner) = viewports.get(&vp).and_then(|info| info.inner_rect) {
                if inner.contains(screen) {
                    return Some(id);
                }
            }
        }
        None
    }

    /// Open a second (or third...) window showing this tab.
    pub fn open_window_for_tab(&mut self, tab_idx: usize) {
        if tab_idx >= self.tabs.len() {
            return;
        }
        if self.tabs.len() < 2 {
            self.toast(crate::i18n::tr("Open another tab first"), Icon::Tab);
            return;
        }
        if self.extra_windows.len() >= MAX_EXTRA_WINDOWS {
            self.toast(crate::i18n::tr("No more windows"), Icon::Warning);
            return;
        }
        let id = self.next_window_id;
        self.next_window_id += 1;
        let ppp = self.repaint.pixels_per_point();
        let (x, y) = self
            .window
            .outer_position()
            .map(|p| (p.x as f32 / ppp, p.y as f32 / ppp))
            .unwrap_or((80.0, 80.0));
        let space = self.tabs[tab_idx].space;
        let active_id = self.tabs[tab_idx].id;
        self.extra_windows.push(ExtraWindow {
            id,
            position: [x + 40.0 * id as f32, y + 40.0 * id as f32],
            hwnd: None,
        });
        self.window_states.insert(
            id,
            WindowState {
                active_id,
                active_space: space,
                ..WindowState::default()
            },
        );
        self.claim_tab(id, tab_idx);
        self.session_dirty = true;
        self.repaint.request_repaint();
    }

    /// Draw every extra window. Called from the main window's pass; each one
    /// runs its own egui pass and native window.
    pub fn draw_extra_windows(&mut self, ctx: &egui::Context) {
        let ids: Vec<u64> = self.extra_windows.iter().map(|w| w.id).collect();
        for id in ids {
            self.draw_extra_window(ctx, id);
        }
    }

    fn draw_extra_window(&mut self, ctx: &egui::Context, id: u64) {
        let Some(win) = self.extra_windows.iter().find(|w| w.id == id) else {
            return;
        };
        let position = win.position;
        let title = format!("{APP_NAME} · window {id}");
        let viewport_id = egui::ViewportId::from_hash_of(("inzone-window", id));
        let builder = egui::ViewportBuilder::default()
            .with_title(title.clone())
            .with_inner_size([1000.0, 760.0])
            .with_min_inner_size([520.0, 380.0])
            .with_position(position);
        let mut close = false;
        ctx.show_viewport_immediate(viewport_id, builder, |ui, class| {
            if class == egui::ViewportClass::EmbeddedWindow {
                return;
            }
            let vctx = ui.ctx().clone();
            // The native window exists now; note its handle once.
            if self
                .extra_windows
                .iter()
                .find(|w| w.id == id)
                .map(|w| w.hwnd.is_none())
                .unwrap_or(false)
            {
                if let Some(hwnd) = find_window(&title) {
                    if let Some(w) = self.extra_windows.iter_mut().find(|w| w.id == id) {
                        w.hwnd = Some(hwnd);
                    }
                    self.window_hwnds.insert(id, hwnd);
                }
            }
            self.enter_window(id);
            if vctx.input(|i| i.viewport().close_requested()) {
                close = true;
            } else {
                // A tab moved in here may never have been loaded in this
                // window: give its page a view.
                if !self.tabs[self.active].is_blank() {
                    self.ensure_tab_panes(self.active);
                }
                self.handle_egui_keys(&vctx);
                self.poll_active_url();
                self.poll_engine_suggestions();
                self.draw_window(ui);
            }
            self.leave_window();
            if close {
                vctx.send_viewport_cmd(ViewportCommand::Close);
            }
        });
        if close {
            self.close_extra_window(id);
        }
    }

    /// Draw and place one window's UI. Its state is already live.
    fn draw_window(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let web_area = crate::ui::render(self, ui);
        self.sync_webview(web_area, &ctx);
        let mut delay = Duration::from_millis(250);
        if self.tabs.iter().any(|t| t.panes.iter().any(|p| p.loading)) || self.hide.active {
            delay = Duration::from_millis(80);
        }
        // A toast's fade needs frames while it is fading, not for its whole life.
        if let Some(toast) = &self.toast {
            let age = toast.born.elapsed().as_secs_f32();
            let left = toast
                .until
                .saturating_duration_since(std::time::Instant::now())
                .as_secs_f32();
            if age < 0.15 || left < 0.25 {
                delay = Duration::from_millis(33);
            }
        }
        ctx.request_repaint_after(delay);
    }

    /// Forget pages in every window's placement list, so the window that
    /// loses them does not hide them after another window shows them.
    fn forget_shown(&mut self, ids: &[u64]) {
        self.web_shown.retain(|(id, _)| !ids.contains(id));
        for state in self.window_states.values_mut() {
            state.web_shown.retain(|(id, _)| !ids.contains(id));
        }
    }

    fn close_extra_window(&mut self, id: u64) {
        let root_hwnd = self.window_hwnds.get(&0).copied();
        // Its pages go back to the main window, hidden until it wants them.
        for tab in &mut self.tabs {
            if tab.window != id {
                continue;
            }
            if let Some(hwnd) = root_hwnd {
                for pane in &tab.panes {
                    if let Some(wv) = &pane.webview {
                        let _ = wv.reparent(hwnd);
                        let _ = wv.set_visible(false);
                    }
                }
            }
            tab.window = 0;
        }
        self.extra_windows.retain(|w| w.id != id);
        self.window_hwnds.remove(&id);
        self.window_states.remove(&id);
        self.session_dirty = true;
        self.repaint.request_repaint();
    }

    /// Make every restored window's tab unique and real: one tab is shown by
    /// one window, and a window whose tab is gone takes another.
    fn settle_windows(&mut self) {
        let tab_ids: Vec<u64> = self.tabs.iter().map(|t| t.id).collect();
        let tab_spaces: Vec<u64> = self.tabs.iter().map(|t| t.space).collect();
        let mut used: Vec<u64> = self.tabs.get(self.active).map(|t| t.id).into_iter().collect();
        let mut ids: Vec<u64> = self.window_states.keys().copied().collect();
        ids.sort();
        for id in ids {
            let Some(state) = self.window_states.get_mut(&id) else {
                continue;
            };
            if !tab_ids.contains(&state.active_id) || used.contains(&state.active_id) {
                if let Some(next) = (0..tab_ids.len()).find(|i| !used.contains(&tab_ids[*i])) {
                    state.active_id = tab_ids[next];
                    state.active_space = tab_spaces[next];
                }
            }
            used.push(state.active_id);
        }
    }

    /// Keep the other windows off a tab that just closed, and off workspaces
    /// that went away.
    fn fix_other_windows(&mut self) {
        let tab_spaces: Vec<(u64, u64)> = self.tabs.iter().map(|t| (t.id, t.space)).collect();
        let space_ids: Vec<u64> = self.spaces.iter().map(|s| s.id).collect();
        for state in self.window_states.values_mut() {
            let known = tab_spaces.iter().find(|(id, _)| *id == state.active_id);
            let space_ok = space_ids.contains(&state.active_space);
            if known.is_none() || !space_ok {
                let next = tab_spaces
                    .iter()
                    .find(|(_, space)| *space == state.active_space)
                    .or_else(|| tab_spaces.first());
                if let Some((id, space)) = next {
                    state.active_id = *id;
                    state.active_space = *space;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_sizes_follow_the_page_and_chrome_bounds() {
        assert_eq!(clamp_popup_size(250.2, 500.0), (251.0, 500.0));
        assert_eq!(clamp_popup_size(10.0, 10.0), (POPUP_MIN_W, POPUP_MIN_H));
        assert_eq!(clamp_popup_size(2000.0, 2000.0), (POPUP_MAX_W, POPUP_MAX_H));
        // Missing or broken measurements keep a usable default.
        assert_eq!(clamp_popup_size(0.0, f32::NAN), (POPUP_INITIAL_W, POPUP_INITIAL_H));
    }

    #[test]
    fn a_popup_opens_beside_the_sidebar_and_stays_on_screen() {
        let p = popup_anchor(100.0, 80.0, 1400.0, 900.0, 236.0, 250.0, 500.0);
        assert_eq!(p, [352.0, 424.0]);
        // A window smaller than the popup still gives a sane top-left.
        let p = popup_anchor(0.0, 0.0, 200.0, 200.0, 0.0, 360.0, 480.0);
        assert_eq!(p, [8.0, 8.0]);
    }

    #[test]
    fn older_store_installs_without_a_key_are_repaired() {
        let root = std::env::temp_dir().join(format!(
            "inzone-repair-{}-{}",
            std::process::id(),
            now_unix()
        ));
        std::fs::create_dir_all(root.join("with-key")).unwrap();
        std::fs::create_dir_all(root.join("no-key")).unwrap();
        std::fs::create_dir_all(root.join("stale-key")).unwrap();
        std::fs::write(
            root.join("with-key").join("manifest.json"),
            r#"{"manifest_version":3,"name":"A","key":"abc"}"#,
        )
        .unwrap();
        std::fs::write(root.join("with-key").join(".inzone-store-key-v2"), b"1").unwrap();
        std::fs::write(
            root.join("no-key").join("manifest.json"),
            r#"{"manifest_version":3,"name":"B"}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("stale-key").join("manifest.json"),
            r#"{"manifest_version":3,"name":"C","key":"abc"}"#,
        )
        .unwrap();
        let mut meta = store::ExtensionMeta::default();
        meta.by_folder.insert(
            "with-key".into(),
            store::ExtensionRecord { store_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(), version: "1".into() },
        );
        meta.by_folder.insert(
            "no-key".into(),
            store::ExtensionRecord { store_id: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(), version: "1".into() },
        );
        meta.by_folder.insert(
            "stale-key".into(),
            store::ExtensionRecord { store_id: "cccccccccccccccccccccccccccccccc".into(), version: "1".into() },
        );
        meta.by_folder.insert(
            "hand-added".into(),
            store::ExtensionRecord { store_id: String::new(), version: "1".into() },
        );
        let mut plan = extension_key_repairs(&meta, &root);
        plan.sort();
        assert_eq!(
            plan,
            vec![
                ("no-key".to_string(), "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string()),
                ("stale-key".to_string(), "cccccccccccccccccccccccccccccccc".to_string()),
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ipc_messages_become_events() {
        let bus = Rc::new(RefCell::new(Bus::default()));
        let ctx = egui::Context::default();
        handle_ipc(7, r#"{"type":"shortcut","combo":"ctrl+l"}"#, &bus, &ctx);
        handle_ipc(7, r#"{"type":"find","current":2,"total":9}"#, &bus, &ctx);
        handle_ipc(7, r#"{"type":"reader","ok":false,"error":"no article"}"#, &bus, &ctx);
        handle_ipc(7, r#"{"type":"hide","selector":"div.ad"}"#, &bus, &ctx);
        handle_ipc(7, "not json", &bus, &ctx);
        let events: Vec<UiEvent> = bus.borrow_mut().events.drain(..).collect();
        assert_eq!(events.len(), 4);
        assert_eq!(events[0], UiEvent::Shortcut("ctrl+l".into()));
        assert_eq!(events[1], UiEvent::FindResult { pane: 7, current: 2, total: 9 });
        assert_eq!(
            events[2],
            UiEvent::ReaderResult { pane: 7, ok: false, error: "no article".into() }
        );
        assert_eq!(events[3], UiEvent::HidePicked("div.ad".into()));
    }

    #[test]
    fn history_is_offered_by_how_often_and_how_recently() {
        let now = 1_000_000_000i64;
        let day = 86_400i64;
        let entry = |url: &str, title: &str, at: i64| HistoryEntry {
            url: url.into(),
            title: title.into(),
            visited_at: at,
        };
        let entries = vec![
            // Once, long ago.
            entry("https://rare.test/", "Rare", now - 300 * day),
            // Five times, a month ago.
            entry("https://often.test/", "Often v1", now - 30 * day),
            entry("https://often.test/", "Often v2", now - 29 * day),
            entry("https://often.test/", "Often v3", now - 28 * day),
            entry("https://often.test/", "Often v4", now - 27 * day),
            entry("https://often.test/", "Often latest", now - 26 * day),
            // Once, just now.
            entry("https://fresh.test/", "Fresh", now - 60),
            // Twice, a year ago.
            entry("https://oldpair.test/", "Old pair", now - 364 * day),
            entry("https://oldpair.test/", "Old pair 2", now - 363 * day),
        ];
        let ranked = rank_history(&entries, now);
        let urls: Vec<&str> = ranked.iter().map(|b| b.url.as_str()).collect();
        assert_eq!(
            urls,
            vec![
                "https://often.test/",
                "https://fresh.test/",
                "https://oldpair.test/",
                "https://rare.test/"
            ]
        );
        // One row per address, titled by its latest visit.
        assert_eq!(ranked[0].title, "Often latest");
        assert_eq!(ranked.len(), 4);
        assert!(rank_history(&[], now).is_empty());
    }

    #[test]
    fn visits_fold_repeats_and_stay_capped() {
        let mut history: Vec<HistoryEntry> = Vec::new();
        push_visit(&mut history, "https://a.test/", "A", 1000, 10);
        push_visit(&mut history, "https://a.test/", "A better title", 1100, 10);
        assert_eq!(history.len(), 1, "a repeat within two minutes folds in");
        assert_eq!(history[0].title, "A better title");
        assert_eq!(history[0].visited_at, 1100);
        push_visit(&mut history, "https://a.test/", "A", 1400, 10);
        assert_eq!(history.len(), 2, "after two minutes it is a new visit");
        push_visit(&mut history, "https://b.test/", "", 1500, 10);
        assert_eq!(history.last().unwrap().title, "b.test", "an empty title falls back to the address");
        for i in 0..20 {
            push_visit(&mut history, &format!("https://x{i}.test/"), "X", 2000 + i, 5);
        }
        assert_eq!(history.len(), 5);
        assert!(history.last().unwrap().url.ends_with("x19.test/"));
    }

    #[test]
    fn session_keeps_real_tabs_and_remembers_the_active_one() {
        let tabs = vec![
            (1, "https://a.test/".to_string(), false),
            (2, "https://private.test/".to_string(), true),
            (3, String::new(), false),
            (4, "https://b.test/".to_string(), false),
            (5, "about:blank".to_string(), false),
        ];
        let (keep, active) = session_selection(&tabs, Some(4));
        assert_eq!(keep, vec![0, 3]);
        assert_eq!(active, 1);
        let (keep, active) = session_selection(&tabs, Some(2));
        assert_eq!(keep, vec![0, 3]);
        assert_eq!(active, 0, "a private active tab leaves the first kept tab active");
        let (keep, _) = session_selection(&tabs[1..2], Some(2));
        assert!(keep.is_empty());
    }

    #[test]
    fn closing_a_tab_picks_the_right_neighbour() {
        // 4 tabs, active is 1.
        assert_eq!(next_active_after_close(1, 0, 3), 0, "closing left of active shifts it");
        assert_eq!(next_active_after_close(1, 1, 3), 1, "closing the active one brings the next forward");
        assert_eq!(next_active_after_close(3, 3, 3), 2, "closing the last falls back to the new last");
        assert_eq!(next_active_after_close(1, 2, 3), 1, "closing right of active keeps it");
        assert_eq!(next_active_after_close(0, 0, 0), 0);
    }

    #[test]
    fn tab_numbers_one_to_eight_then_last() {
        assert_eq!(tab_number_target(0, 5), None);
        assert_eq!(tab_number_target(1, 0), None);
        assert_eq!(tab_number_target(1, 5), Some(0));
        assert_eq!(tab_number_target(3, 5), Some(2));
        assert_eq!(tab_number_target(8, 5), Some(4), "beyond the end means the last");
        assert_eq!(tab_number_target(9, 5), Some(4), "9 is always the last");
    }

    #[test]
    fn moving_an_item_reorders_both_ways() {
        let mut v = vec!['A', 'B', 'C', 'D'];
        move_item(&mut v, 0, 2);
        assert_eq!(v, vec!['B', 'C', 'A', 'D']);
        move_item(&mut v, 3, 0);
        assert_eq!(v, vec!['D', 'B', 'C', 'A']);
        move_item(&mut v, 1, 1);
        assert_eq!(v, vec!['D', 'B', 'C', 'A']);
        move_item(&mut v, 9, 0);
        assert_eq!(v, vec!['D', 'B', 'C', 'A']);
        let mut empty: Vec<u8> = Vec::new();
        move_item(&mut empty, 0, 0);
        assert!(empty.is_empty());
    }

    #[test]
    fn moving_a_tab_lands_where_the_pointer_was() {
        // [A,B,C]: A dragged onto C ends after C; C onto A ends first.
        let from = 0;
        let to = move_tab_insert(from, 2, 3);
        let mut v = vec!['A', 'B', 'C'];
        let item = v.remove(from);
        v.insert(to.min(v.len()), item);
        assert_eq!(v, vec!['B', 'C', 'A']);
        let from = 2;
        let to = move_tab_insert(from, 0, 3);
        let mut v = vec!['A', 'B', 'C'];
        let item = v.remove(from);
        v.insert(to.min(v.len()), item);
        assert_eq!(v, vec!['C', 'A', 'B']);
        // Dropping on itself changes nothing.
        assert_eq!(move_tab_insert(1, 1, 3), 1);
    }

    #[test]
    fn only_store_extensions_that_still_exist_are_checked() {
        let info = |id: &str| ExtensionInfo {
            id: id.into(),
            name: id.into(),
            version: "1.0".into(),
            manifest_version: 3,
            description: String::new(),
            popup: None,
            options: None,
        };
        let installed = vec![info("A"), info("B"), info("C")];
        let mut meta = store::ExtensionMeta::default();
        meta.by_folder.insert(
            "A".into(),
            store::ExtensionRecord { store_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(), version: "1.0".into() },
        );
        meta.by_folder.insert(
            "B".into(),
            store::ExtensionRecord { store_id: String::new(), version: "1.0".into() },
        );
        meta.by_folder.insert(
            "Gone".into(),
            store::ExtensionRecord { store_id: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(), version: "1.0".into() },
        );
        let plan = update_plan(&meta, &installed);
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].0, "A");
        assert_eq!(plan[0].2, "1.0");
        assert!(update_plan(&store::ExtensionMeta::default(), &installed).is_empty());
    }

    #[test]
    fn context_menus_offer_what_the_target_can_do() {
        let tab_rows = context_rows(MenuTarget::Tab(3), false, 1, false, false);
        let acts: Vec<CtxAct> = tab_rows.iter().map(|(a, _, _)| *a).collect();
        assert_eq!(
            acts,
            vec![
                CtxAct::NewTab,
                CtxAct::DuplicateTab,
                CtxAct::TogglePin,
                CtxAct::NewGroup,
                CtxAct::NewWindow,
                CtxAct::CloseTab
            ]
        );
        assert_eq!(tab_rows[2].1, "Pin tab");
        // With a second workspace, moving becomes an option.
        let with_spaces = context_rows(MenuTarget::Tab(3), true, 2, false, false);
        assert!(with_spaces.iter().any(|(a, _, _)| *a == CtxAct::MoveSpace));
        assert_eq!(with_spaces[2].1, "Unpin tab");
        // A grouped tab is offered the way out instead.
        let grouped = context_rows(MenuTarget::Tab(3), false, 1, true, false);
        assert!(grouped.iter().any(|(a, _, _)| *a == CtxAct::RemoveGroup));
        assert!(!grouped.iter().any(|(a, _, _)| *a == CtxAct::NewGroup));

        let space_rows = context_rows(MenuTarget::Space(1), false, 1, false, false);
        let acts: Vec<CtxAct> = space_rows.iter().map(|(a, _, _)| *a).collect();
        assert_eq!(acts, vec![CtxAct::NewSpace, CtxAct::RenameSpace]);
        let with_more = context_rows(MenuTarget::Space(1), false, 3, false, false);
        assert!(with_more.iter().any(|(a, _, _)| *a == CtxAct::CloseSpace));

        let group_rows = context_rows(MenuTarget::Group(1), false, 1, false, false);
        let acts: Vec<CtxAct> = group_rows.iter().map(|(a, _, _)| *a).collect();
        assert_eq!(
            acts,
            vec![
                CtxAct::ToggleGroup,
                CtxAct::RenameGroup,
                CtxAct::GroupColor,
                CtxAct::Ungroup
            ]
        );
        // A nested group can come back out.
        let nested = context_rows(MenuTarget::Group(1), false, 1, false, true);
        assert!(nested.iter().any(|(a, _, _)| *a == CtxAct::MoveOutGroup));
    }

    #[test]
    fn groups_nest_in_the_column() {
        // Tab 1 in group 10, tab 2 in group 11 inside 10, tab 4 in 10, tab 3 loose.
        let tabs = vec![
            (1u64, Some(10u64), false),
            (2, Some(11), false),
            (4, Some(10), false),
            (3, None, false),
        ];
        let groups = vec![(10u64, None, false), (11, Some(10), false)];
        assert_eq!(
            side_lines(&tabs, &groups),
            vec![
                SideLine::Group { id: 10, depth: 0 },
                SideLine::Tab { id: 1, depth: 1 },
                SideLine::Group { id: 11, depth: 1 },
                SideLine::Tab { id: 2, depth: 2 },
                SideLine::Tab { id: 4, depth: 1 },
                SideLine::Tab { id: 3, depth: 0 },
            ]
        );
        // Folding the outer group takes the child with it.
        let folded = vec![(10u64, None, true), (11, Some(10), false)];
        assert_eq!(
            side_lines(&tabs, &folded),
            vec![SideLine::Group { id: 10, depth: 0 }, SideLine::Tab { id: 3, depth: 0 }]
        );
        // A loop in bad data ends somewhere instead of hanging.
        let looped = vec![(10u64, Some(11), false), (11, Some(10), false)];
        let lines = side_lines(&[(1, Some(10), false)], &looped);
        assert!(!lines.is_empty());
    }

    #[test]
    fn a_group_name_is_trimmed_and_never_blank() {
        let mut groups = vec![Group {
            id: 3,
            space: 1,
            name: "docs".into(),
            color: 0,
            collapsed: false,
            parent: None,
        }];
        assert!(apply_group_name(&mut groups, 3, "  rust notes "));
        assert_eq!(groups[0].name, "rust notes");
        assert!(!apply_group_name(&mut groups, 3, "   "));
        assert_eq!(groups[0].name, "rust notes", "a blank field keeps the name");
        assert!(!apply_group_name(&mut groups, 9, "other"), "no such group");
    }

    #[test]
    fn a_tab_joining_a_group_lands_after_its_last_member() {
        // Read after the tab's own group is set, so it counts itself.
        let mut order = vec![Some(7u64), Some(7), None, Some(7), None];
        order[2] = Some(7);
        assert_eq!(group_insert_target(&order, 2, 7), Some(3));
        move_item(&mut order, 2, 3);
        assert_eq!(order, vec![Some(7), Some(7), Some(7), Some(7), None]);
        // Already the last member: nothing to move.
        assert_eq!(group_insert_target(&order, 3, 7), None);
        // A group whose members are all before it is already whole.
        let mut earlier = vec![Some(7u64), Some(7), None];
        earlier[2] = Some(7);
        assert_eq!(group_insert_target(&earlier, 2, 7), None);
        // No group, no target.
        assert_eq!(group_insert_target(&[None, None], 0, 7), None);
        assert_eq!(group_insert_target(&[], 0, 7), None);
    }

    #[test]
    fn a_dragged_tab_drops_on_the_workspace_row_under_it() {
        let rows = vec![
            (10u64, Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(200.0, 24.0))),
            (20u64, Rect::from_min_size(pos2(0.0, 24.0), egui::vec2(200.0, 24.0))),
        ];
        assert_eq!(space_drop_target(&rows, pos2(100.0, 10.0)), Some(10));
        assert_eq!(space_drop_target(&rows, pos2(100.0, 30.0)), Some(20));
        assert_eq!(space_drop_target(&rows, pos2(100.0, 60.0)), None);
        assert_eq!(space_drop_target(&[], pos2(0.0, 0.0)), None);
    }

    #[test]
    fn sound_marks_show_only_when_there_is_sound() {
        assert_eq!(audio_mark(false, false), AudioMark::None);
        assert_eq!(audio_mark(true, false), AudioMark::Playing);
        assert_eq!(audio_mark(true, true), AudioMark::Muted);
        // A muted tab keeps its mark even between sounds, so it can be unmuted.
        assert_eq!(audio_mark(false, true), AudioMark::Muted);
    }

    #[test]
    fn ring_moves_wrap_both_ways() {
        assert_eq!(wrap_index(0, 1, 3), 1);
        assert_eq!(wrap_index(2, 1, 3), 0);
        assert_eq!(wrap_index(0, -1, 3), 2);
        assert_eq!(wrap_index(1, -2, 3), 2);
        assert_eq!(wrap_index(0, 5, 4), 1);
        assert_eq!(wrap_index(3, 0, 4), 3);
        assert_eq!(wrap_index(3, 1, 1), 0);
        assert_eq!(wrap_index(0, 1, 0), 0);
    }

    #[test]
    fn the_split_tree_lays_out_every_pane() {
        let area = Rect::from_min_max(pos2(10.0, 20.0), pos2(1010.0, 820.0));
        let mut tree = PaneNode::Leaf(1);
        assert!(split_leaf(&mut tree, 1, 2, SplitDir::Row));
        assert!(split_leaf(&mut tree, 2, 3, SplitDir::Column));
        assert!(split_leaf(&mut tree, 3, 4, SplitDir::Row));
        assert!(!split_leaf(&mut tree, 99, 5, SplitDir::Row));
        assert_eq!(tree.leaves(), vec![1, 2, 3, 4]);
        let rects = layout_rects(&tree, area, PANE_GAP);
        assert_eq!(rects.len(), 4);
        let mut total = 0.0;
        for (_, cell) in &rects {
            assert!(area.contains_rect(*cell));
            total += cell.width() * cell.height();
        }
        assert!(total < area.width() * area.height());
        for i in 0..rects.len() {
            for j in i + 1..rects.len() {
                assert!(!rects[i].1.intersects(rects[j].1));
            }
        }
        // The first split gives half the width.
        let left = rects.iter().find(|(id, _)| *id == 1).unwrap().1;
        assert!((left.width() - (area.width() / 2.0 - PANE_GAP / 2.0)).abs() < 0.01);
        // The webview sits inside a shared pane, and exactly fills a lone one.
        assert_eq!(webview_rect(left, 2), left.shrink(1.0));
        assert_eq!(webview_rect(area, 1), area);
    }

    #[test]
    fn removing_a_pane_gives_its_room_to_the_sibling() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0));
        let mut tree = PaneNode::Leaf(1);
        split_leaf(&mut tree, 1, 2, SplitDir::Row);
        split_leaf(&mut tree, 2, 3, SplitDir::Column);
        assert!(remove_leaf(&mut tree, 3));
        assert_eq!(tree.leaves(), vec![1, 2]);
        assert!(remove_leaf(&mut tree, 2));
        assert_eq!(tree.leaves(), vec![1]);
        assert!(!remove_leaf(&mut tree, 1), "the last pane is the whole tree");
        assert_eq!(layout_rects(&tree, area, PANE_GAP), vec![(1, area)]);
    }

    #[test]
    fn dividers_know_their_split_and_can_be_found_again() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0));
        let mut tree = PaneNode::Leaf(1);
        split_leaf(&mut tree, 1, 2, SplitDir::Row);
        split_leaf(&mut tree, 2, 3, SplitDir::Column);
        let list = dividers(&tree, area, PANE_GAP);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].dir, SplitDir::Row);
        assert_eq!(list[1].dir, SplitDir::Column);
        assert_eq!(list[0].area, area);
        // The root is index 0 and can be found again to change its ratio.
        if let Some(PaneNode::Split { ratio, .. }) = node_at_mut(&mut tree, 0) {
            *ratio = 0.7;
        } else {
            panic!("root is a split");
        }
        let moved = dividers(&tree, area, PANE_GAP);
        assert!((moved[0].ratio - 0.7).abs() < 0.001);
        assert!(node_at_mut(&mut tree, 9).is_none());
    }

    #[test]
    fn focus_moves_by_where_panes_are() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 800.0));
        let mut tree = PaneNode::Leaf(1);
        split_leaf(&mut tree, 1, 2, SplitDir::Row); // 1 left, 2 right
        split_leaf(&mut tree, 2, 3, SplitDir::Column); // 2 top right, 3 bottom right
        let rects = layout_rects(&tree, area, PANE_GAP);
        assert_eq!(neighbor(&rects, 1, FocusDir::Right), Some(2));
        assert_eq!(neighbor(&rects, 2, FocusDir::Left), Some(1));
        assert_eq!(neighbor(&rects, 2, FocusDir::Down), Some(3));
        assert_eq!(neighbor(&rects, 3, FocusDir::Up), Some(2));
        assert_eq!(neighbor(&rects, 1, FocusDir::Left), None);
        assert_eq!(neighbor(&rects, 2, FocusDir::Up), None);
    }

    fn test_tab() -> Tab {
        Tab {
            id: 1,
            pinned: false,
            private: false,
            panes: vec![Pane::new(1)],
            focused: 1,
            layout: PaneNode::Leaf(1),
            space: 1,
            group: None,
            window: 0,
        }
    }

    #[test]
    fn splitting_and_closing_keep_the_tree_and_the_list_in_step() {
        let mut tab = test_tab();
        assert!(tab.split(SplitDir::Row, Pane::new(2)));
        assert!(tab.split(SplitDir::Column, Pane::new(3)));
        assert!(tab.split(SplitDir::Row, Pane::new(4)));
        assert_eq!(tab.panes.len(), 4);
        assert_eq!(tab.focused, 4, "the new pane takes the keyboard");
        let mut leaves = tab.layout.leaves();
        assert_eq!(leaves.len(), 4, "one leaf per pane, no more");
        leaves.sort();
        assert_eq!(leaves, vec![1, 2, 3, 4]);
        assert!(!tab.split(SplitDir::Row, Pane::new(5)), "the cap holds");
        assert_eq!(tab.panes.len(), 4);

        let removed = tab.close_focused().unwrap();
        assert_eq!(removed.id, 4);
        assert_eq!(tab.panes.len(), 3);
        assert_eq!(tab.layout.leaves().len(), 3);
        assert!(tab.panes.iter().any(|p| p.id == tab.focused));
        assert!(tab.close_focused().is_some());
        assert!(tab.close_focused().is_some());
        assert_eq!(tab.panes.len(), 1);
        assert!(
            tab.close_focused().is_none(),
            "the last pane means the whole tab closes"
        );
        assert_eq!(tab.layout.leaves(), vec![tab.focused]);
    }

    #[test]
    fn focus_moves_between_real_panes() {
        let mut tab = test_tab();
        tab.split(SplitDir::Row, Pane::new(2)); // 1 | 2
        tab.split(SplitDir::Column, Pane::new(3)); // right side: 2 over 3
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0));
        tab.focused = 1;
        assert!(tab.focus_dir(FocusDir::Right, area));
        assert!(tab.focus_dir(FocusDir::Down, area));
        assert!(!tab.focus_dir(FocusDir::Down, area), "nothing below");
        assert!(tab.focus_dir(FocusDir::Up, area));
        assert!(tab.focus_dir(FocusDir::Left, area));
        assert_eq!(tab.focused, 1);
        assert!(!tab.focus_dir(FocusDir::Left, area));
    }

    #[test]
    fn default_layout_keeps_the_order() {
        let tree = default_layout(&[7, 8, 9]);
        assert_eq!(tree.leaves(), vec![7, 8, 9]);
        let rects = layout_rects(
            &tree,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(900.0, 600.0)),
            PANE_GAP,
        );
        assert_eq!(
            rects.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![7, 8, 9]
        );
        // Shares are clamped when a file carries nonsense.
        assert_eq!(sanitize_ratio(0.0), 0.5);
        assert_eq!(sanitize_ratio(f32::NAN), 0.5);
        assert_eq!(sanitize_ratio(2.0), 0.5);
        assert_eq!(sanitize_ratio(0.2), 0.2);
        assert_eq!(sanitize_ratio(0.95), 0.85);
    }

    #[test]
    fn dropping_a_bookmark_moves_it_only_to_something_real() {
        let folders = vec![
            Folder { id: 1, name: "Dev".into(), parent_id: None },
            Folder { id: 2, name: "Rust".into(), parent_id: Some(1) },
        ];
        let make = |id: u64| Bookmark {
            id,
            url: "https://x.test/".into(),
            title: "X".into(),
            added_at: 1,
            folder_id: None,
            tags: Vec::new(),
        };
        let mut bookmarks = vec![make(5), make(6)];
        assert!(place_bookmark(&mut bookmarks, &folders, 5, Some(2)));
        assert_eq!(bookmarks[0].folder_id, Some(2));
        assert!(place_bookmark(&mut bookmarks, &folders, 5, None));
        assert_eq!(bookmarks[0].folder_id, None);
        // A folder that isn't there, or a bookmark that isn't there: no move.
        assert!(!place_bookmark(&mut bookmarks, &folders, 5, Some(99)));
        assert_eq!(bookmarks[0].folder_id, None);
        assert!(!place_bookmark(&mut bookmarks, &folders, 99, Some(1)));
        assert_eq!(bookmarks[1].folder_id, None);

        let targets = vec![
            (None, Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(100.0, 20.0))),
            (Some(7), Rect::from_min_size(pos2(0.0, 30.0), egui::vec2(100.0, 20.0))),
        ];
        assert_eq!(bookmark_drop_target(&targets, pos2(50.0, 5.0)), Some(None));
        assert_eq!(bookmark_drop_target(&targets, pos2(50.0, 35.0)), Some(Some(7)));
        assert_eq!(bookmark_drop_target(&targets, pos2(50.0, 60.0)), None);
        assert_eq!(bookmark_drop_target(&[], pos2(0.0, 0.0)), None);
    }

    #[test]
    fn folder_choices_read_as_paths_in_order() {
        let folders = vec![
            Folder { id: 1, name: "Dev".into(), parent_id: None },
            Folder { id: 2, name: "Rust".into(), parent_id: Some(1) },
            Folder { id: 3, name: "Art".into(), parent_id: None },
            // A folder whose parent vanished still shows.
            Folder { id: 4, name: "Orphan".into(), parent_id: Some(99) },
        ];
        let choices = folder_choices(&folders);
        assert_eq!(choices[0], (None, "All bookmarks".to_string()));
        let names: Vec<&str> = choices[1..].iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(names, vec!["Art", "Dev", "Dev / Rust", "Orphan"]);
        assert_eq!(choices[3].0, Some(2));
        // No folders: just the top level.
        assert_eq!(folder_choices(&[]).len(), 1);
    }

    #[test]
    fn bulk_clears_respect_their_filters() {
        let entry = |url: &str, title: &str| HistoryEntry {
            url: url.into(),
            title: title.into(),
            visited_at: 1,
        };
        let mut history = vec![
            entry("https://a.test/one", "Alpha one"),
            entry("https://b.test/two", "Beta two"),
            entry("https://a.test/three", "Alpha three"),
        ];
        assert_eq!(retain_history(&mut history, &["alpha".to_string()]), 2);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].url, "https://b.test/two");
        assert_eq!(retain_history(&mut history, &["b.test".to_string()]), 1);
        assert!(history.is_empty());
        assert_eq!(retain_history(&mut history, &[]), 0);
        let mut more = vec![entry("https://c.test/", "Gamma")];
        assert_eq!(retain_history(&mut more, &[]), 1);
        assert!(more.is_empty());

        let dl = |id: u64, finished: bool| DownloadRecord {
            id,
            url: "https://x.test/f".into(),
            filename: format!("f{id}"),
            path: String::new(),
            started_at: 1,
            finished,
            success: finished,
            received: 0,
            total: 0,
            paused: false,
            op: None,
        };
        let mut downloads = vec![dl(1, true), dl(2, false), dl(3, true)];
        assert_eq!(retain_unfinished_downloads(&mut downloads), 2);
        assert_eq!(downloads.len(), 1);
        assert_eq!(downloads[0].id, 2);
        assert_eq!(retain_unfinished_downloads(&mut downloads), 0);
    }

    #[test]
    fn network_blocking_follows_the_setting_and_the_excused_sites() {
        let paused = vec!["shop.test".to_string(), "example.com".to_string()];
        assert!(blocking_on(true, &paused, Some("docs.rs")));
        assert!(blocking_on(true, &paused, None), "a new tab has no site");
        assert!(!blocking_on(true, &paused, Some("shop.test")));
        assert!(!blocking_on(true, &paused, Some("www.shop.test")), "subdomains count");
        assert!(!blocking_on(false, &[], Some("docs.rs")), "the switch wins");
        assert!(!blocking_on(false, &paused, None));
        assert!(blocking_on(true, &paused, Some("notshop.test")), "lookalikes are not excused");
    }

    #[test]
    fn every_palette_command_has_an_action() {
        for c in logic::COMMANDS {
            assert!(
                palette_action(c.id).is_some(),
                "palette command {} has no action",
                c.id
            );
        }
        assert!(palette_action("no-such-command").is_none());
    }

    #[test]
    fn hidden_selectors_merge_site_rules_and_tab_rules() {
        let rules = vec![
            HiddenRule { host: "example.com".into(), selector: "div.ad".into(), created_at: 1 },
            HiddenRule { host: "other.test".into(), selector: "aside".into(), created_at: 2 },
        ];
        let local = vec!["div.ad".to_string(), "footer.promo".to_string()];
        let list = hidden_for_site(&rules, &local, "www.example.com");
        assert_eq!(list, vec!["div.ad", "footer.promo"]);
        assert!(hidden_for_site(&rules, &[], "unrelated.test").is_empty());
    }
}
