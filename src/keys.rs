//! The keyboard: every browser action, its default combination, and how a
//! person's changes layer over them.
//!
//! A combination is written canonically: modifiers in the order
//! `ctrl+shift+alt`, then the key's name (`ctrl+shift+p`, `alt+left`, `f11`).
//! The same spelling is used by the settings page and by the script in the
//! page that forwards keys back to the browser.

use eframe::egui::{Key, Modifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    AddressField,
    SwitchTabField,
    NewTab,
    NewPrivateTab,
    CloseTab,
    ReopenTab,
    Reload,
    ReloadHard,
    ReadingMode,
    FloatVideo,
    DuplicateTab,
    Prefix,
    Bookmark,
    BookmarksPanel,
    Find,
    HistoryPanel,
    DownloadsPanel,
    SettingsPanel,
    HideElement,
    HiddenPanel,
    ToggleSidebar,
    CopyAddress,
    PasteAndGo,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    NextTab,
    PrevTab,
    Back,
    Forward,
    DevTools,
    Print,
    Fullscreen,
}

impl Action {
    pub const ALL: &'static [Action] = &[
        Action::AddressField,
        Action::SwitchTabField,
        Action::NewTab,
        Action::NewPrivateTab,
        Action::CloseTab,
        Action::ReopenTab,
        Action::Reload,
        Action::ReloadHard,
        Action::ReadingMode,
        Action::FloatVideo,
        Action::DuplicateTab,
        Action::Prefix,
        Action::Bookmark,
        Action::BookmarksPanel,
        Action::Find,
        Action::HistoryPanel,
        Action::DownloadsPanel,
        Action::SettingsPanel,
        Action::HideElement,
        Action::HiddenPanel,
        Action::ToggleSidebar,
        Action::CopyAddress,
        Action::PasteAndGo,
        Action::ZoomIn,
        Action::ZoomOut,
        Action::ZoomReset,
        Action::NextTab,
        Action::PrevTab,
        Action::Back,
        Action::Forward,
        Action::DevTools,
        Action::Print,
        Action::Fullscreen,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Action::AddressField => "address-field",
            Action::SwitchTabField => "switch-tab-field",
            Action::NewTab => "new-tab",
            Action::NewPrivateTab => "new-private-tab",
            Action::CloseTab => "close-tab",
            Action::ReopenTab => "reopen-tab",
            Action::Reload => "reload",
            Action::ReloadHard => "reload-hard",
            Action::ReadingMode => "reading-mode",
            Action::FloatVideo => "float-video",
            Action::DuplicateTab => "duplicate-tab",
            Action::Prefix => "prefix",
            Action::Bookmark => "bookmark",
            Action::BookmarksPanel => "bookmarks-panel",
            Action::Find => "find",
            Action::HistoryPanel => "history-panel",
            Action::DownloadsPanel => "downloads-panel",
            Action::SettingsPanel => "settings-panel",
            Action::HideElement => "hide-element",
            Action::HiddenPanel => "hidden-panel",
            Action::ToggleSidebar => "toggle-sidebar",
            Action::CopyAddress => "copy-address",
            Action::PasteAndGo => "paste-and-go",
            Action::ZoomIn => "zoom-in",
            Action::ZoomOut => "zoom-out",
            Action::ZoomReset => "zoom-reset",
            Action::NextTab => "next-tab",
            Action::PrevTab => "prev-tab",
            Action::Back => "back",
            Action::Forward => "forward",
            Action::DevTools => "devtools",
            Action::Print => "print",
            Action::Fullscreen => "fullscreen",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::AddressField => "Address field",
            Action::SwitchTabField => "Switch tab field",
            Action::NewTab => "New tab",
            Action::NewPrivateTab => "New private tab",
            Action::CloseTab => "Close tab",
            Action::ReopenTab => "Reopen closed tab",
            Action::Reload => "Reload",
            Action::ReloadHard => "Reload from origin",
            Action::ReadingMode => "Reading mode",
            Action::FloatVideo => "Float the video",
            Action::DuplicateTab => "Duplicate tab",
            Action::Prefix => "Prefix key",
            Action::Bookmark => "Bookmark this page",
            Action::BookmarksPanel => "Bookmarks panel",
            Action::Find => "Find in page",
            Action::HistoryPanel => "History panel",
            Action::DownloadsPanel => "Downloads panel",
            Action::SettingsPanel => "Settings",
            Action::HideElement => "Hide something",
            Action::HiddenPanel => "What is hidden here",
            Action::ToggleSidebar => "Fold the column",
            Action::CopyAddress => "Copy address",
            Action::PasteAndGo => "Paste and go",
            Action::ZoomIn => "Zoom in",
            Action::ZoomOut => "Zoom out",
            Action::ZoomReset => "Zoom reset",
            Action::NextTab => "Next tab",
            Action::PrevTab => "Previous tab",
            Action::Back => "Back",
            Action::Forward => "Forward",
            Action::DevTools => "Developer tools",
            Action::Print => "Print page",
            Action::Fullscreen => "Fullscreen",
        }
    }

    /// The first is the one Settings shows and edits; the rest are extra
    /// ways in that stay as they are.
    pub fn default_combos(self) -> &'static [&'static str] {
        match self {
            Action::AddressField => &["ctrl+l"],
            Action::SwitchTabField => &["ctrl+k"],
            Action::NewTab => &["ctrl+t"],
            Action::NewPrivateTab => &["ctrl+shift+n"],
            Action::CloseTab => &["ctrl+w"],
            Action::ReopenTab => &["ctrl+shift+t"],
            Action::Reload => &["ctrl+r", "f5"],
            Action::ReloadHard => &["ctrl+f5", "ctrl+shift+f5"],
            Action::ReadingMode => &["ctrl+shift+r"],
            Action::FloatVideo => &["ctrl+shift+p"],
            Action::DuplicateTab => &["ctrl+d"],
            Action::Prefix => &["ctrl+b"],
            Action::Bookmark => &["ctrl+shift+b"],
            Action::BookmarksPanel => &["ctrl+shift+o"],
            Action::Find => &["ctrl+f"],
            Action::HistoryPanel => &["ctrl+h", "ctrl+y"],
            Action::DownloadsPanel => &["ctrl+j", "ctrl+shift+j"],
            Action::SettingsPanel => &["ctrl+comma"],
            Action::HideElement => &["ctrl+shift+h"],
            Action::HiddenPanel => &["ctrl+shift+u"],
            Action::ToggleSidebar => &["ctrl+s"],
            Action::CopyAddress => &["ctrl+shift+c"],
            Action::PasteAndGo => &["ctrl+shift+v"],
            Action::ZoomIn => &["ctrl+plus", "ctrl+equals"],
            Action::ZoomOut => &["ctrl+minus"],
            Action::ZoomReset => &["ctrl+0"],
            Action::NextTab => &["ctrl+tab"],
            Action::PrevTab => &["ctrl+shift+tab"],
            Action::Back => &["alt+left"],
            Action::Forward => &["alt+right"],
            Action::DevTools => &["f12"],
            Action::Print => &["ctrl+p"],
            Action::Fullscreen => &["f11"],
        }
    }

    #[allow(dead_code)] // part of the keymap API, read by tests
    pub fn from_id(id: &str) -> Option<Action> {
        Action::ALL.iter().copied().find(|a| a.id() == id)
    }
}

/// The name of a key in a combination.
pub fn key_name(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::ArrowLeft => "left",
        Key::ArrowRight => "right",
        Key::ArrowUp => "up",
        Key::ArrowDown => "down",
        Key::Tab => "tab",
        Key::Enter => "enter",
        Key::Escape => "escape",
        Key::Backspace => "backspace",
        Key::Delete => "delete",
        Key::Space => "space",
        Key::Minus => "minus",
        Key::Plus => "plus",
        Key::Equals => "equals",
        Key::Comma => "comma",
        Key::Period => "period",
        Key::Pipe => "pipe",
        Key::Backslash => "backslash",
        Key::OpenBracket => "openbracket",
        Key::CloseBracket => "closebracket",
        Key::Semicolon => "semicolon",
        Key::Quote => "quote",
        Key::Slash => "slash",
        Key::F1 => "f1",
        Key::F2 => "f2",
        Key::F3 => "f3",
        Key::F4 => "f4",
        Key::F5 => "f5",
        Key::F6 => "f6",
        Key::F7 => "f7",
        Key::F8 => "f8",
        Key::F9 => "f9",
        Key::F10 => "f10",
        Key::F11 => "f11",
        Key::F12 => "f12",
        Key::A => "a",
        Key::B => "b",
        Key::C => "c",
        Key::D => "d",
        Key::E => "e",
        Key::F => "f",
        Key::G => "g",
        Key::H => "h",
        Key::I => "i",
        Key::J => "j",
        Key::K => "k",
        Key::L => "l",
        Key::M => "m",
        Key::N => "n",
        Key::O => "o",
        Key::P => "p",
        Key::Q => "q",
        Key::R => "r",
        Key::S => "s",
        Key::T => "t",
        Key::U => "u",
        Key::V => "v",
        Key::W => "w",
        Key::X => "x",
        Key::Y => "y",
        Key::Z => "z",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        _ => return None,
    })
}

pub fn key_from_name(name: &str) -> Option<Key> {
    Some(match name {
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        "tab" => Key::Tab,
        "enter" => Key::Enter,
        "escape" => Key::Escape,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "space" => Key::Space,
        "minus" => Key::Minus,
        "plus" => Key::Plus,
        "equals" => Key::Equals,
        "comma" => Key::Comma,
        "period" => Key::Period,
        "pipe" => Key::Pipe,
        "backslash" => Key::Backslash,
        "openbracket" => Key::OpenBracket,
        "closebracket" => Key::CloseBracket,
        "semicolon" => Key::Semicolon,
        "quote" => Key::Quote,
        "slash" => Key::Slash,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        "a" => Key::A,
        "b" => Key::B,
        "c" => Key::C,
        "d" => Key::D,
        "e" => Key::E,
        "f" => Key::F,
        "g" => Key::G,
        "h" => Key::H,
        "i" => Key::I,
        "j" => Key::J,
        "k" => Key::K,
        "l" => Key::L,
        "m" => Key::M,
        "n" => Key::N,
        "o" => Key::O,
        "p" => Key::P,
        "q" => Key::Q,
        "r" => Key::R,
        "s" => Key::S,
        "t" => Key::T,
        "u" => Key::U,
        "v" => Key::V,
        "w" => Key::W,
        "x" => Key::X,
        "y" => Key::Y,
        "z" => Key::Z,
        "0" => Key::Num0,
        "1" => Key::Num1,
        "2" => Key::Num2,
        "3" => Key::Num3,
        "4" => Key::Num4,
        "5" => Key::Num5,
        "6" => Key::Num6,
        "7" => Key::Num7,
        "8" => Key::Num8,
        "9" => Key::Num9,
        _ => return None,
    })
}

/// The canonical spelling of a combination.
pub fn format_combo(modifiers: Modifiers, key: Key) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    if modifiers.ctrl {
        parts.push("ctrl");
    }
    if modifiers.shift {
        parts.push("shift");
    }
    if modifiers.alt {
        parts.push("alt");
    }
    parts.push(key_name(key)?);
    Some(parts.join("+"))
}

/// Parse the canonical spelling back into egui's modifiers and key.
pub fn parse_combo(combo: &str) -> Option<(Modifiers, Key)> {
    let mut modifiers = Modifiers::NONE;
    let mut parts = combo.split('+').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            let key = key_from_name(part)?;
            return Some((modifiers, key));
        }
        match part {
            "ctrl" => modifiers.ctrl = true,
            "shift" => modifiers.shift = true,
            "alt" => modifiers.alt = true,
            _ => return None,
        }
    }
    None
}

/// The combination a person has for an action: their own if they set one,
/// else the default.
pub fn combo_for(action: Action, overrides: &std::collections::BTreeMap<String, String>) -> String {
    overrides.get(action.id()).cloned()
        .unwrap_or_else(|| action.default_combos()[0].to_string())
}

/// Every combination in effect (an override replaces the primary one; the
/// extra ways in stay), for the page's key forwarding.
pub fn all_combos(overrides: &std::collections::BTreeMap<String, String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for action in Action::ALL {
        let primary = combo_for(*action, overrides);
        if !out.contains(&primary) {
            out.push(primary);
        }
        for extra in action.default_combos().iter().skip(1) {
            if !out.contains(&extra.to_string()) {
                out.push(extra.to_string());
            }
        }
    }
    // The tab-number family is handled by the app itself, but the page still
    // has to forward it.
    for n in 1..=9 {
        let combo = format!("ctrl+{n}");
        if !out.contains(&combo) {
            out.push(combo);
        }
    }
    out
}

/// The action a combination runs, if any.
pub fn action_for(combo: &str, overrides: &std::collections::BTreeMap<String, String>) -> Option<Action> {
    Action::ALL
        .iter()
        .copied()
        .find(|a| combo_for(*a, overrides) == combo || a.default_combos()[1..].contains(&combo))
}

/// Which other action already uses a combination, if any: a new binding may
/// not take one away silently.
pub fn conflict(combo: &str, for_action: Action, overrides: &std::collections::BTreeMap<String, String>) -> Option<Action> {
    Action::ALL.iter().copied().find(|a| {
        *a != for_action
            && (combo_for(*a, overrides) == combo || a.default_combos()[1..].contains(&combo))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_default_parses_and_round_trips() {
        for action in Action::ALL {
            for combo in action.default_combos() {
                let (mods, key) = parse_combo(combo).expect(combo);
                assert_eq!(format_combo(mods, key).as_deref(), Some(*combo));
            }
        }
    }

    #[test]
    fn ids_are_unique_and_find_their_action() {
        let mut ids: Vec<&str> = Action::ALL.iter().map(|a| a.id()).collect();
        let count = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), count);
        for action in Action::ALL {
            assert_eq!(Action::from_id(action.id()), Some(*action));
        }
        assert_eq!(Action::from_id("nope"), None);
    }

    #[test]
    fn no_two_defaults_collide() {
        let overrides = std::collections::BTreeMap::new();
        let mut seen: Vec<String> = Vec::new();
        for combo in all_combos(&overrides) {
            assert!(!seen.contains(&combo), "{combo} is used twice");
            seen.push(combo);
        }
        for action in Action::ALL {
            for combo in action.default_combos() {
                let found = action_for(combo, &overrides);
                assert!(found.is_some(), "{combo} runs nothing");
            }
        }
    }

    #[test]
    fn overrides_replace_the_primary_and_keep_the_extras() {
        let overrides = std::collections::BTreeMap::from([("address-field".to_string(), "ctrl+shift+space".to_string()), ("reload".to_string(), "ctrl+alt+r".to_string())]);
        assert_eq!(combo_for(Action::AddressField, &overrides), "ctrl+shift+space");
        assert_eq!(action_for("ctrl+shift+space", &overrides), Some(Action::AddressField));
        assert_eq!(action_for("ctrl+l", &overrides), None, "the old one is gone");
        assert_eq!(combo_for(Action::Reload, &overrides), "ctrl+alt+r");
        // The extra way in (F5) is untouched.
        assert_eq!(action_for("f5", &overrides), Some(Action::Reload));
        // Untouched actions keep their defaults.
        assert_eq!(combo_for(Action::NewTab, &overrides), "ctrl+t");
        assert!(all_combos(&overrides).contains(&"ctrl+alt+r".to_string()));
    }

    #[test]
    fn a_taken_combination_is_a_conflict() {
        let overrides = std::collections::BTreeMap::from([("address-field".to_string(), "ctrl+shift+space".to_string())]);
        // Taken by another action, by default or by override.
        assert_eq!(conflict("ctrl+t", Action::Find, &overrides), Some(Action::NewTab));
        assert_eq!(conflict("ctrl+shift+space", Action::NewTab, &overrides), Some(Action::AddressField));
        assert_eq!(conflict("f5", Action::Find, &overrides), Some(Action::Reload));
        // Free, or the action's own.
        assert_eq!(conflict("ctrl+alt+z", Action::NewTab, &overrides), None);
        assert_eq!(conflict("ctrl+t", Action::NewTab, &overrides), None);
        // The old default of an overridden action is free again.
        assert_eq!(conflict("ctrl+l", Action::NewTab, &overrides), None);
    }

    #[test]
    fn only_real_combinations_parse() {
        assert!(parse_combo("ctrl+").is_none());
        assert!(parse_combo("hyper+x").is_none());
        assert!(parse_combo("ctrl+nokey").is_none());
        assert!(parse_combo("").is_none());
        let (mods, key) = parse_combo("ctrl+shift+alt+left").unwrap();
        assert!(mods.ctrl && mods.shift && mods.alt);
        assert_eq!(key, Key::ArrowLeft);
        assert_eq!(format_combo(Modifiers::NONE, Key::Escape).as_deref(), Some("escape"));
    }
}
