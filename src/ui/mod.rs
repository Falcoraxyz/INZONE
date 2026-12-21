//! Root layout: the column on the left, the page on the right, and the
//! collapsed rail when the column is folded away.

pub mod content;
pub mod panels;
pub mod sidebar;
pub mod status;

use eframe::egui::{self, Rect, Ui, pos2, vec2};

use crate::app::App;
use crate::widgets;

pub const SIDEBAR_W: f32 = 236.0;
pub const TITLE_ROW_H: f32 = 38.0;
pub const COLLAPSED_TOP_H: f32 = 40.0;
pub const BOTTOM_BAR_H: f32 = 46.0;

/// Draw the whole window and return the region the live webview should occupy,
/// if a page is in front and nothing is covering it.
pub fn render(app: &mut App, ui: &mut Ui) -> Option<Rect> {
    let pal = app.pal;
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0, pal.ground);

    // The status line owns the very bottom of the window, under both the
    // column and the page.
    let status_rect = Rect::from_min_max(
        pos2(full.left(), full.bottom() - status::STATUS_H),
        full.max,
    );
    let upper = Rect::from_min_max(full.min, pos2(full.right(), status_rect.top()));

    // Folding is animated: the column's width and the rail's height trade
    // places, so it slides into the rail instead of vanishing.
    // A narrow window lays out like a phone: the column is a rail, and when
    // opened it is the whole screen rather than a slice of it.
    let compact = app.is_compact(ui.ctx());
    let open = app.column_open(ui.ctx());
    let full_side_w = if compact {
        upper.width()
    } else {
        SIDEBAR_W.min(upper.width() * 0.46)
    };
    let t = ui.ctx().animate_bool_with_time_and_easing(
        egui::Id::unique("sidebar_fold"),
        open,
        0.16,
        egui::emath::easing::cubic_out,
    );
    let (side_w, rail_h) = fold_metrics(t, full_side_w);

    if rail_h > 0.5 {
        let rail = Rect::from_min_size(upper.min, vec2(upper.width(), rail_h));
        ui.painter().rect_filled(rail, 0, pal.frame);
        // Its contents fade in as the rail opens, and are clipped to it.
        let mut rail_ui =
            widgets::child_ui(ui, rail, egui::Layout::left_to_right(egui::Align::Center));
        rail_ui.set_opacity((1.0 - t).clamp(0.0, 1.0));
        // Its own id space: the column below draws the same captions.
        rail_ui.push_id("rail", |ui| {
            sidebar::draw_collapsed(app, ui, rail, &pal);
        });
        widgets::hairline_h(ui, upper.left(), upper.right(), rail.bottom() - 0.5, pal.hairline);
    }

    if side_w > 0.5 {
        // The column keeps its full layout and is clipped to the part still
        // out, so its rows slide away rather than squeezing.
        let side = Rect::from_min_size(upper.min, vec2(full_side_w, upper.height()));
        let mut side_ui =
            widgets::child_ui(ui, side, egui::Layout::top_down(egui::Align::Min));
        side_ui.set_clip_rect(Rect::from_min_size(
            upper.min,
            vec2(side_w, upper.height()),
        ));
        sidebar::draw(app, &mut side_ui, side, &pal);
        widgets::hairline_v(ui, side_w - 0.5, upper.top() + rail_h, upper.bottom(), pal.hairline);
    }

    let content_rect = Rect::from_min_max(
        pos2(upper.left() + side_w, upper.top() + rail_h),
        upper.max,
    );
    let web_area = content::draw(app, ui, content_rect, &pal);

    status::draw(app, ui, status_rect, &pal);
    web_area
}

/// How a fold at `t` sits: 1 is the column fully out, 0 fully away. The
/// column's width and the rail's height trade places.
fn fold_metrics(t: f32, full_side_w: f32) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    (full_side_w * t, COLLAPSED_TOP_H * (1.0 - t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_trades_the_column_for_the_rail() {
        assert_eq!(fold_metrics(1.0, 236.0), (236.0, 0.0));
        assert_eq!(fold_metrics(0.0, 236.0), (0.0, COLLAPSED_TOP_H));
        let (w, h) = fold_metrics(0.5, 236.0);
        assert!((w - 118.0).abs() < 0.01);
        assert!((h - COLLAPSED_TOP_H / 2.0).abs() < 0.01);
        // Nonsense values are clamped.
        assert_eq!(fold_metrics(-1.0, 236.0), (0.0, COLLAPSED_TOP_H));
        assert_eq!(fold_metrics(2.0, 236.0), (236.0, 0.0));
    }
}


