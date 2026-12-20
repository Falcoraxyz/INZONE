//! Root layout: the column on the left, the page on the right, and the
//! collapsed rail when the column is folded away.

pub mod content;
pub mod panels;
pub mod sidebar;
pub mod status;

use eframe::egui::{Rect, Ui, pos2, vec2};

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

    let web_area = if app.prefs.sidebar_visible {
        let side_w = SIDEBAR_W.min(upper.width() * 0.46);
        let side = Rect::from_min_size(upper.min, vec2(side_w, upper.height()));
        let content_rect = Rect::from_min_max(pos2(side.right(), upper.top()), upper.max);
        sidebar::draw(app, ui, side, &pal);
        widgets::hairline_v(ui, side.right() - 0.5, upper.top(), upper.bottom(), pal.hairline);
        content::draw(app, ui, content_rect, &pal)
    } else {
        let top = Rect::from_min_size(upper.min, vec2(upper.width(), COLLAPSED_TOP_H));
        sidebar::draw_collapsed(app, ui, top, &pal);
        widgets::hairline_h(ui, upper.left(), upper.right(), top.bottom() - 0.5, pal.hairline);
        let content_rect = Rect::from_min_max(pos2(upper.left(), top.bottom()), upper.max);
        content::draw(app, ui, content_rect, &pal)
    };

    status::draw(app, ui, status_rect, &pal);
    web_area
}


