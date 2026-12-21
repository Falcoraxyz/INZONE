//! The music screen: a pane turned into an INZONE player, with the sound's
//! spectrum as a line and the page's own controls under it.

use eframe::egui::{
    Align2, FontFamily, FontId, Rect, Sense, Stroke, Ui, pos2, vec2,
};

use crate::app::App;
use crate::i18n;
use crate::theme::{Palette, family_semibold};
use crate::widgets::{self, Icon};

/// How the rate reads: "1", "1.25", "0.5".
fn format_rate(rate: f32) -> String {
    if (rate - rate.round()).abs() < 0.01 {
        format!("{rate:.0}")
    } else {
        format!("{rate:.2}").trim_end_matches('0').to_string()
    }
}

pub fn draw(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    let pad = 16.0;
    let left = rect.left() + pad;
    let right = (rect.right() - pad).max(left + 120.0);
    let w = right - left;
    let mut y = rect.top() + pad;

    // The mark, the name and the way back.
    widgets::draw_app_logo(
        ui.painter(),
        pos2(left + 9.0, y + 9.0),
        18.0,
        app.logo.as_ref(),
        pal.muted,
    );
    ui.painter().text(
        pos2(left + 24.0, y + 9.0),
        Align2::LEFT_CENTER,
        "INZONE",
        FontId::new(12.5, family_semibold()),
        pal.ink,
    );
    let close = Rect::from_center_size(pos2(right - 9.0, y + 9.0), vec2(22.0, 22.0));
    let close_hit = widgets::hit_button(ui, close, "music_close", true);
    if close_hit.hovered() {
        ui.painter()
            .rect_filled(close, eframe::egui::CornerRadius::same(4), pal.hover);
    }
    widgets::draw_icon(ui.painter(), close.center(), 12.0, Icon::Close, pal.muted);
    if close_hit.on_hover_text(i18n::tr("Back to the page")).clicked() {
        let ctx = ui.ctx().clone();
        app.toggle_music_view(&ctx);
        return;
    }
    y += 28.0;

    // What is playing.
    let title = app
        .tabs
        .get(app.active)
        .map(|t| t.title().to_string())
        .unwrap_or_default();
    let title_font = FontId::new(12.0, FontFamily::Proportional);
    let title = widgets::truncate_to_width(ui.painter(), &title, &title_font, pal.muted, w - 4.0);
    ui.painter().text(
        pos2(left + 2.0, y + 6.0),
        Align2::LEFT_CENTER,
        title,
        title_font,
        pal.muted,
    );
    y += 18.0;

    // The line: the sound's spectrum, low notes left, high right.
    let controls_h = 44.0;
    let graph_h = (rect.bottom() - pad - controls_h - y).clamp(40.0, 170.0);
    let graph = Rect::from_min_size(pos2(left, y), vec2(w, graph_h));
    ui.painter()
        .rect_filled(graph, eframe::egui::CornerRadius::same(8), pal.wash);
    ui.painter().line_segment(
        [
            pos2(graph.left() + 6.0, graph.center().y),
            pos2(graph.right() - 6.0, graph.center().y),
        ],
        Stroke::new(1.0, pal.hairline),
    );
    if app.music_bars.len() > 1 {
        let n = app.music_bars.len();
        let points: Vec<eframe::egui::Pos2> = app
            .music_bars
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let x = graph.left() + 6.0 + (graph.width() - 12.0) * i as f32 / (n - 1) as f32;
                let v = (*b as f32 / 255.0).powf(0.8);
                pos2(x, graph.bottom() - 6.0 - v * (graph.height() - 12.0))
            })
            .collect();
        let mut area = points.clone();
        area.push(pos2(graph.right() - 6.0, graph.bottom() - 6.0));
        area.push(pos2(graph.left() + 6.0, graph.bottom() - 6.0));
        ui.painter().add(eframe::egui::Shape::convex_polygon(
            area,
            pal.accent.gamma_multiply(0.16),
            Stroke::NONE,
        ));
        ui.painter().add(eframe::egui::Shape::line(
            points,
            Stroke::new(1.5, pal.accent),
        ));
    } else {
        ui.painter().text(
            graph.center(),
            Align2::CENTER_CENTER,
            i18n::tr("waiting for sound"),
            FontId::new(11.5, FontFamily::Proportional),
            pal.faint,
        );
    }
    if let Some(err) = app.music_error.clone() {
        let font = FontId::new(10.5, FontFamily::Proportional);
        let err = widgets::truncate_to_width(ui.painter(), &err, &font, pal.warning, w - 16.0);
        ui.painter().text(
            pos2(graph.left() + 8.0, graph.bottom() - 8.0),
            Align2::LEFT_BOTTOM,
            err,
            font,
            pal.warning,
        );
    }
    y = graph.bottom() + 12.0;

    // Controls: play, speed, volume.
    let play = Rect::from_min_size(pos2(left, y), vec2(34.0, 30.0));
    let play_hit = widgets::hit_button(ui, play, "music_play", true);
    ui.painter().rect_filled(
        play,
        eframe::egui::CornerRadius::same(7),
        if play_hit.hovered() { pal.hover } else { pal.wash },
    );
    if app.music_paused {
        ui.painter().add(eframe::egui::Shape::convex_polygon(
            vec![
                pos2(play.center().x - 3.0, play.center().y - 6.0),
                pos2(play.center().x - 3.0, play.center().y + 6.0),
                pos2(play.center().x + 6.0, play.center().y),
            ],
            pal.ink,
            Stroke::NONE,
        ));
    } else {
        for dx in [-3.0f32, 2.0] {
            ui.painter().rect_filled(
                Rect::from_center_size(
                    pos2(play.center().x + dx, play.center().y),
                    vec2(3.0, 12.0),
                ),
                eframe::egui::CornerRadius::same(1),
                pal.ink,
            );
        }
    }
    if play_hit.on_hover_text(i18n::tr("Play or pause")).clicked() {
        app.music_toggle();
    }

    let rate = Rect::from_min_size(pos2(play.right() + 8.0, y), vec2(52.0, 30.0));
    let rate_hit = widgets::hit_button(ui, rate, "music_rate", true);
    ui.painter().rect_filled(
        rate,
        eframe::egui::CornerRadius::same(7),
        if rate_hit.hovered() { pal.hover } else { pal.wash },
    );
    let rate_text = format!("{}×", format_rate(app.music_rate));
    ui.painter().text(
        rate.center(),
        Align2::CENTER_CENTER,
        rate_text,
        FontId::new(11.5, family_semibold()),
        pal.ink,
    );
    if rate_hit.on_hover_text(i18n::tr("Playback speed")).clicked() {
        const RATES: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
        let next = RATES
            .iter()
            .find(|r| **r > app.music_rate + 0.01)
            .copied()
            .unwrap_or(RATES[0]);
        app.music_set_rate(next);
    }

    // Volume: a track you can drag, with a speaker that mutes.
    let vol_left = rate.right() + 10.0;
    let speaker = Rect::from_center_size(pos2(vol_left + 8.0, y + 15.0), vec2(20.0, 20.0));
    let sp_hit = widgets::hit_button(ui, speaker, "music_mute", true);
    widgets::draw_icon(
        ui.painter(),
        speaker.center(),
        12.0,
        if app.music_volume <= 0.0 {
            Icon::SpeakerMuted
        } else {
            Icon::Speaker
        },
        if sp_hit.hovered() { pal.ink } else { pal.muted },
    );
    if sp_hit.on_hover_text(i18n::tr("Mute")).clicked() {
        let v = if app.music_volume <= 0.0 { 0.6 } else { 0.0 };
        app.music_set_volume(v);
    }
    let track = Rect::from_min_max(pos2(speaker.right() + 4.0, y + 13.0), pos2(right, y + 17.0));
    if track.width() > 10.0 {
        let hit = ui.interact(
            track.expand2(vec2(0.0, 9.0)),
            ui.scope_id().with("music_volume"),
            Sense::click_and_drag(),
        );
        if hit.dragged() || hit.clicked() {
            if let Some(p) = hit.interact_pointer_pos() {
                app.music_set_volume((p.x - track.left()) / track.width());
            }
        }
        ui.painter()
            .rect_filled(track, eframe::egui::CornerRadius::same(2), pal.tile);
        let filled = Rect::from_min_max(
            track.min,
            pos2(track.left() + track.width() * app.music_volume, track.max.y),
        );
        ui.painter()
            .rect_filled(filled, eframe::egui::CornerRadius::same(2), pal.accent);
        ui.painter()
            .circle_filled(pos2(filled.right(), track.center().y), 4.5, pal.ink);
    }
}
