//! Colours, type and system fonts. Every colour is a light/dark pair resolved
//! once per frame; the rest of the app only sees a `Palette`.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Theme,
    ThemePreference, Visuals,
};

use crate::store::ThemePref;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    /// The page: pure ground behind everything.
    pub ground: Color32,
    /// The column and the frame beside the page card.
    pub frame: Color32,
    /// Primary text.
    pub ink: Color32,
    /// Secondary text: inactive tabs, hints.
    pub muted: Color32,
    /// Quietest text: New tab, placeholders.
    pub faint: Color32,
    /// One-pixel rules.
    pub hairline: Color32,
    /// The live tab's grey.
    pub wash: Color32,
    /// Hover grey.
    pub hover: Color32,
    /// Tile grey behind tab letters.
    pub tile: Color32,
    /// A quiet link / focus accent.
    pub accent: Color32,
    /// The second accent: branch names, marks, palette highlights.
    pub mauve: Color32,
    /// Working / attention.
    pub warning: Color32,
    pub safe: Color32,
    pub danger: Color32,
    pub selection: Color32,
    /// Text/icon colour on a primary (ink-filled) button.
    pub on_ink: Color32,
}

/// Catppuccin, the flavours herdr uses: Mocha when dark, Latte when light.
pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            dark,
            ground: Color32::from_rgb(30, 30, 46),    // base
            frame: Color32::from_rgb(24, 24, 37),     // mantle
            ink: Color32::from_rgb(205, 214, 244),    // text
            muted: Color32::from_rgb(166, 173, 200),  // subtext0
            faint: Color32::from_rgb(108, 112, 134),  // overlay0
            hairline: Color32::from_rgb(49, 50, 68),  // surface0
            wash: Color32::from_rgb(30, 30, 46),      // active row: base over mantle
            hover: Color32::from_rgb(49, 50, 68),     // surface0
            tile: Color32::from_rgb(69, 71, 90),      // surface1
            accent: Color32::from_rgb(137, 180, 250), // blue
            mauve: Color32::from_rgb(203, 166, 247),
            warning: Color32::from_rgb(249, 226, 175),
            safe: Color32::from_rgb(166, 227, 161),
            danger: Color32::from_rgb(243, 139, 168),
            selection: Color32::from_rgba_unmultiplied(137, 180, 250, 70),
            on_ink: Color32::from_rgb(24, 24, 37),
        }
    } else {
        Palette {
            dark,
            ground: Color32::from_rgb(239, 241, 245), // base
            frame: Color32::from_rgb(230, 233, 239),  // mantle
            ink: Color32::from_rgb(76, 79, 105),      // text
            // Catppuccin's subtext0 and overlay0 are tuned for a dark
            // background; on Latte they fell under the readable contrast, so
            // both are a step darker here.
            muted: Color32::from_rgb(92, 95, 119),   // subtext1
            faint: Color32::from_rgb(124, 128, 145),
            hairline: Color32::from_rgb(204, 208, 218), // surface0
            wash: Color32::from_rgb(239, 241, 245),
            hover: Color32::from_rgb(220, 224, 232),
            tile: Color32::from_rgb(188, 192, 204),   // surface1
            // A touch under Catppuccin's Latte blue, which was just short of
            // readable as text on the Latte ground.
            accent: Color32::from_rgb(21, 86, 214),
            mauve: Color32::from_rgb(136, 57, 239),
            warning: Color32::from_rgb(223, 142, 29),
            safe: Color32::from_rgb(51, 138, 32),
            danger: Color32::from_rgb(210, 15, 57),
            selection: Color32::from_rgba_unmultiplied(30, 102, 245, 60),
            on_ink: Color32::from_rgb(239, 241, 245),
        }
    }
}

pub fn resolve_dark(pref: ThemePref, ctx: &egui::Context) -> bool {
    resolve_dark_from(pref, ctx.system_theme().map(|t| t == Theme::Dark))
}

/// The pure mapping from a preference and what the system says (`None` when
/// it hasn't said anything yet) to "is this frame dark".
pub fn resolve_dark_from(pref: ThemePref, system_dark: Option<bool>) -> bool {
    match pref {
        ThemePref::Light => false,
        ThemePref::Dark => true,
        ThemePref::System => system_dark.unwrap_or(false),
    }
}

const FONT_SEMIBOLD: &str = "Search Semibold";

pub fn family_semibold() -> FontFamily {
    FontFamily::Name(FONT_SEMIBOLD.into())
}

fn read_font(path: &std::path::Path) -> Option<Vec<u8>> {
    std::fs::read(path).ok().filter(|b| b.len() > 1000)
}

/// Where Windows keeps fonts: the system folder and the per-user one.
fn font_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(
            std::path::PathBuf::from(local)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
    }
    if let Some(win) = std::env::var_os("WINDIR") {
        dirs.push(std::path::PathBuf::from(win).join("Fonts"));
    } else {
        dirs.push(std::path::PathBuf::from(r"C:\Windows\Fonts"));
    }
    dirs
}

fn find_font(names: &[&str]) -> Option<(String, Vec<u8>)> {
    let dirs = font_dirs();
    for name in names {
        for dir in &dirs {
            if let Some(bytes) = read_font(&dir.join(name)) {
                return Some(((*name).to_string(), bytes));
            }
        }
    }
    None
}

/// Everything Search draws is monospace, the way a terminal workspace is.
/// JetBrains Mono (with a real semibold) is preferred, then Cascadia Mono,
/// then Consolas. Microsoft YaHei joins as a fallback so CJK titles don't turn
/// into boxes. Missing files degrade quietly to egui's bundled fonts.
pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();

    let regular = find_font(&[
        "JetBrainsMono-Regular.ttf",
        "CascadiaMono.ttf",
        "consola.ttf",
    ]);
    let semibold = find_font(&["JetBrainsMono-SemiBold.ttf", "consolab.ttf"]);

    let mut proportional: Vec<String> = Vec::new();
    if let Some((_, bytes)) = regular {
        defs.font_data
            .insert("mono-regular".into(), Arc::new(FontData::from_owned(bytes)));
        proportional.push("mono-regular".into());
    }
    if let Some((_, bytes)) = find_font(&["seguisym.ttf"]) {
        defs.font_data
            .insert("symbols".into(), Arc::new(FontData::from_owned(bytes)));
        proportional.push("symbols".into());
    }
    if let Some((_, bytes)) = find_font(&["msyh.ttc"]) {
        defs.font_data
            .insert("cjk".into(), Arc::new(FontData::from_owned(bytes)));
        proportional.push("cjk".into());
    }

    let mut semibold_family = Vec::new();
    if let Some((_, bytes)) = semibold {
        defs.font_data
            .insert("mono-semibold".into(), Arc::new(FontData::from_owned(bytes)));
        semibold_family.push("mono-semibold".to_string());
        semibold_family.extend(proportional.iter().cloned());
        defs.families
            .insert(FontFamily::Name(FONT_SEMIBOLD.into()), semibold_family);
    }

    if !proportional.is_empty() {
        // Every family is the same mono: nothing in the app asks for a
        // proportional face and gets a surprise.
        defs.families
            .insert(FontFamily::Proportional, proportional.clone());
    }

    ctx.set_fonts(defs);
}

pub fn apply_style(ctx: &egui::Context, pal: &Palette) {
    let family = egui::FontFamily::Proportional;
    let semibold = family_semibold();
    ctx.set_theme(if pal.dark {
        ThemePreference::Dark
    } else {
        ThemePreference::Light
    });
    let vis = visuals(pal);
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(10.5, family.clone()),
        );
        style.text_styles.insert(
            TextStyle::Body,
            FontId::new(12.5, family.clone()),
        );
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(12.0, family.clone()),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(12.0, egui::FontFamily::Monospace),
        );
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(19.0, semibold.clone()),
        );
        style.spacing.item_spacing = egui::vec2(6.0, 6.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.spacing.scroll = egui::style::ScrollStyle::thin();
        style.spacing.scroll.floating = true;
        style.visuals = vis.clone();
    });
}

fn visuals(pal: &Palette) -> Visuals {
    let mut v = if pal.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.override_text_color = Some(pal.ink);
    v.panel_fill = pal.ground;
    v.window_fill = pal.ground;
    v.window_stroke = Stroke::new(1.0, pal.hairline);
    v.window_corner_radius = egui::CornerRadius::same(6);
    v.menu_corner_radius = egui::CornerRadius::same(4);
    v.extreme_bg_color = pal.ground;
    v.text_edit_bg_color = Some(Color32::TRANSPARENT);
    v.faint_bg_color = pal.wash;
    v.hyperlink_color = pal.accent;
    v.selection.bg_fill = pal.selection;
    v.selection.stroke = Stroke::new(1.0, pal.accent);
    v.text_cursor.stroke = Stroke::new(2.0, pal.ink);
    v.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal.hairline);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, pal.ink);
    v.widgets.inactive.bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.weak_bg_fill = pal.wash;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, pal.hairline);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, pal.ink);
    v.widgets.hovered.bg_fill = pal.hover;
    v.widgets.hovered.weak_bg_fill = pal.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, pal.hairline);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, pal.ink);
    v.widgets.active.bg_fill = pal.wash;
    v.widgets.active.weak_bg_fill = pal.wash;
    v.widgets.active.bg_stroke = Stroke::new(1.0, pal.faint);
    v.widgets.active.fg_stroke = Stroke::new(1.0, pal.ink);
    v.widgets.open.bg_fill = pal.wash;
    v.widgets.open.weak_bg_fill = pal.wash;
    v.widgets.open.bg_stroke = Stroke::new(1.0, pal.hairline);
    v.widgets.open.fg_stroke = Stroke::new(1.0, pal.ink);
    // A terminal workspace is square: keep every surface nearly unrounded.
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = egui::CornerRadius::same(3);
    }
    v
}

/// WCAG relative luminance of an opaque colour.
fn luminance(c: Color32) -> f32 {
    let channel = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// WCAG contrast of two opaque colours: 1 (none) to 21 (black on white).
#[allow(dead_code)] // read by the palette test, kept as part of the theme API
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// A slight tint of `color` over `base`, used for hover/selected surfaces.
pub fn mix(base: Color32, top: Color32, top_alpha: f32) -> Color32 {
    let a = top_alpha.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (x as f32 * (1.0 - a) + y as f32 * a).round() as u8;
    Color32::from_rgb(
        lerp(base.r(), top.r()),
        lerp(base.g(), top.g()),
        lerp(base.b(), top.b()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_stays_readable() {
        for dark in [true, false] {
            let p = palette(dark);
            let pairs = [
                ("ink on ground", p.ink, p.ground, 7.0),
                ("muted on ground", p.muted, p.ground, 4.5),
                ("accent on ground", p.accent, p.ground, 4.5),
                ("faint on ground", p.faint, p.ground, 3.0),
                ("ink on hover", p.ink, p.hover, 6.0),
                ("on_ink on ink", p.on_ink, p.ink, 4.5),
                ("danger on ground", p.danger, p.ground, 3.0),
                ("safe on ground", p.safe, p.ground, 3.0),
                ("mauve on ground", p.mauve, p.ground, 3.0),
            ];
            for (what, fg, bg, min) in pairs {
                let ratio = contrast_ratio(fg, bg);
                assert!(
                    ratio >= min,
                    "{what} is {ratio:.2}, under {min} (dark={dark})"
                );
            }
        }
    }

    #[test]
    fn theme_preference_resolves() {
        assert!(!resolve_dark_from(ThemePref::Light, Some(true)));
        assert!(resolve_dark_from(ThemePref::Dark, Some(false)));
        assert!(resolve_dark_from(ThemePref::System, Some(true)));
        assert!(!resolve_dark_from(ThemePref::System, Some(false)));
        assert!(!resolve_dark_from(ThemePref::System, None));
    }
}
