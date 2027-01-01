//! The status line along the bottom of the window, herdr-style: the current
//! mode in a filled chip, the focused page, then the small facts on the right.

use eframe::egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Rect, Stroke, Ui, pos2, vec2,
};

use crate::app::{App, Panel};
use crate::i18n;
use crate::logic;
use crate::theme::{Palette, family_semibold};
use crate::widgets::{self, Icon};

pub const STATUS_H: f32 = 26.0;

fn mode_of(app: &App, pal: &Palette) -> (&'static str, Color32) {
    if app.prefix.is_some() {
        ("PREFIX", pal.warning)
    } else if app.hide.active {
        (i18n::tr("HIDE"), pal.warning)
    } else if app.field.tab_switch {
        (i18n::tr("TABS"), pal.mauve)
    } else if app.field.open {
        if logic::palette_query(&app.field.text).is_some() {
            ("CMD", pal.mauve)
        } else {
            (i18n::tr("FIELD"), pal.accent)
        }
    } else if app.find.open {
        (i18n::tr("FIND"), pal.warning)
    } else {
        match app.panel {
            Panel::None => ("NORMAL", pal.accent),
            Panel::Menu => ("MENU", pal.accent),
            Panel::Bookmarks => (i18n::tr("BOOKMARKS"), pal.accent),
            Panel::History => (i18n::tr("HISTORY"), pal.accent),
            Panel::Downloads => (i18n::tr("DOWNLOADS"), pal.accent),
            Panel::Settings => (i18n::tr("SETTINGS"), pal.accent),
            Panel::HiddenHere => (i18n::tr("HIDDEN"), pal.accent),
            Panel::Extensions => (i18n::tr("EXTENSIONS"), pal.accent),
        }
    }
}

pub fn draw(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    ui.painter().rect_filled(rect, 0, pal.frame);
    ui.painter().line_segment(
        [pos2(rect.left(), rect.top() + 0.5), pos2(rect.right(), rect.top() + 0.5)],
        Stroke::new(1.0, pal.hairline),
    );
    let cy = rect.center().y;

    // Mode chip.
    let (mode, color) = mode_of(app, pal);
    let chip_w = 16.0 + mode.chars().count() as f32 * 7.0;
    let chip = Rect::from_min_size(pos2(rect.left() + 8.0, cy - 9.0), vec2(chip_w, 18.0));
    ui.painter().rect_filled(chip, CornerRadius::same(3), color);
    ui.painter().text(
        chip.center(),
        Align2::CENTER_CENTER,
        mode,
        FontId::new(10.5, family_semibold()),
        pal.on_ink,
    );

    // The workspace in front, then the page, or what the armed prefix key is
    // waiting for.
    let pane_count = app.tabs.get(app.active).map(|t| t.panes.len()).unwrap_or(1);
    let focused = app
        .tabs
        .get(app.active)
        .map(|t| t.focus_index() + 1)
        .unwrap_or(1);
    let mut left = chip.right() + 8.0;
    {
        let space = app.space_name(app.active_space).to_string();
        let font = FontId::new(11.0, family_semibold());
        let w = ui
            .painter()
            .layout_no_wrap(space.clone(), font.clone(), pal.mauve)
            .rect
            .width();
        ui.painter()
            .text(pos2(left, cy), Align2::LEFT_CENTER, space, font, pal.mauve);
        left += w + 7.0;
        ui.painter().text(
            pos2(left, cy),
            Align2::LEFT_CENTER,
            "›",
            FontId::new(11.0, FontFamily::Proportional),
            pal.faint,
        );
        left += 10.0;
    }
    if app.is_private_active() {
        widgets::draw_icon(ui.painter(), pos2(left + 6.0, cy), 12.0, Icon::Private, pal.mauve);
        left += 16.0;
    }
    if pane_count > 1 {
        let badge = format!("{focused}/{pane_count}");
        let badge_rect = Rect::from_min_size(pos2(left, cy - 8.0), vec2(26.0, 16.0));
        ui.painter().rect_stroke(
            badge_rect,
            CornerRadius::same(3),
            Stroke::new(1.0, pal.hairline),
            eframe::egui::StrokeKind::Inside,
        );
        ui.painter().text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            badge,
            FontId::new(10.0, family_semibold()),
            pal.accent,
        );
        left = badge_rect.right() + 8.0;
    }
    let url_font = FontId::new(11.5, FontFamily::Proportional);
    let right_reserved = 220.0;
    let url_max = (rect.right() - right_reserved - left).max(20.0);
    let (text, color) = if app.prefix.is_some() {
        (
            i18n::tr("| split right · - split down · h/j/k/l focus · x close pane · c new tab · w close tab · m music · esc")
                .to_string(),
            pal.warning,
        )
    } else {
        let url = if app.is_blank_active() {
            i18n::tr("new tab").to_string()
        } else {
            app.current_url()
        };
        (url, pal.muted)
    };
    let url_text = widgets::truncate_to_width(ui.painter(), &text, &url_font, color, url_max);
    ui.painter().text(
        pos2(left, cy),
        Align2::LEFT_CENTER,
        url_text,
        url_font,
        color,
    );

    // Right side: zoom, shield, clock, from the edge inward.
    let clock = chrono::Local::now().format("%H:%M").to_string();
    ui.painter().text(
        pos2(rect.right() - 10.0, cy),
        Align2::RIGHT_CENTER,
        clock,
        FontId::new(11.5, FontFamily::Proportional),
        pal.faint,
    );
    let mut right = rect.right() - 52.0;
    let zoom = app.tabs.get(app.active).map(|t| t.focused().zoom).unwrap_or(1.0);
    if (zoom - 1.0).abs() > 0.001 {
        let text = format!("{}%", (zoom * 100.0).round() as i32);
        let font = FontId::new(11.5, FontFamily::Proportional);
        let w = ui
            .painter()
            .layout_no_wrap(text.clone(), font.clone(), pal.muted)
            .rect
            .width();
        ui.painter().text(pos2(right, cy), Align2::RIGHT_CENTER, text, font, pal.muted);
        right -= w + 14.0;
    }
    let site = app
        .tabs
        .get(app.active)
        .and_then(|t| t.host())
        .map(|h| logic::site_key(&h));
    let shield_on = app.prefs.adblock && site.as_deref().map(|s| !app.is_shield_paused(s)).unwrap_or(true);
    let shield_color = if shield_on { pal.safe } else { pal.faint };
    widgets::draw_icon(ui.painter(), pos2(right - 5.0, cy), 12.0, Icon::Shield, shield_color);
    let blocked = app
        .tabs
        .get(app.active)
        .map(|t| t.focused().blocker.count())
        .unwrap_or(0);
    if blocked > 0 {
        ui.painter().text(
            pos2(right - 16.0, cy),
            Align2::RIGHT_CENTER,
            blocked.to_string(),
            FontId::new(10.0, family_semibold()),
            pal.muted,
        );
    }
    right -= 24.0;

    // Work in flight: downloads still running, pages still loading.
    let downloading = app.downloads.iter().filter(|d| !d.finished).count();
    if downloading > 0 {
        widgets::draw_icon(ui.painter(), pos2(right - 2.0, cy), 11.0, Icon::Download, pal.mauve);
        ui.painter().text(
            pos2(right + 8.0, cy),
            Align2::LEFT_CENTER,
            downloading.to_string(),
            FontId::new(10.5, family_semibold()),
            pal.mauve,
        );
        right -= 26.0;
    }
    let loading: usize = app
        .tabs
        .iter()
        .flat_map(|t| t.panes.iter())
        .filter(|p| p.loading)
        .count();
    if loading > 0 {
        draw_spinner(ui, pos2(right - 4.0, cy), 4.0, pal.warning);
        right -= 16.0;
    }
    let _ = right;
}

fn draw_spinner(ui: &Ui, center: eframe::egui::Pos2, radius: f32, color: Color32) {
    let time = ui.input(|i| i.time) as f32;
    let start = time * 4.0;
    let pts: Vec<eframe::egui::Pos2> = (0..=12)
        .map(|i| {
            let a = start + i as f32 / 12.0 * std::f32::consts::TAU * 0.72;
            pos2(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect();
    ui.painter()
        .add(eframe::egui::Shape::line(pts, Stroke::new(1.5, color)));
}
