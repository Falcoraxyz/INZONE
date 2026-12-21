//! The right-hand side: the new tab page with the field, the field drawer over
//! a page with its suggestions, the find strip and the hide picker's hint.
//! Panels are handed to `ui::panels`.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Key, Modifiers, Rect, Sense, Stroke,
    StrokeKind, Ui, pos2, vec2,
};

use crate::app::{
    App, FieldMode, PANE_GAP, PaneNode, Panel, SplitDir, dividers, layout_rects, node_at_mut,
};
use crate::i18n;
use crate::theme::{self, Palette, family_semibold};
use crate::ui::panels;
use crate::widgets::{self, FieldLook, Icon};

const FIELD_HOME_H: f32 = 48.0;
const FIELD_DRAWER_H: f32 = 46.0;
const SUGG_ROW_H: f32 = 36.0;
const SUGG_PAD: f32 = 6.0;
const FIND_BAR_H: f32 = 48.0;
const HIDE_BAR_H: f32 = 48.0;

pub fn draw(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) -> Option<Rect> {
    // Motion values advance every frame, open or closed, so the next opening
    // starts from nothing.
    let panel_open = app.panel != Panel::None;
    let panel_t = crate::motion::eased(ui.ctx(), "panel_fade", panel_open, crate::motion::SLOW);
    let drawer_open = app.field.open || app.field.tab_switch;
    let _ = crate::motion::eased(ui.ctx(), "drawer_fade", drawer_open, crate::motion::BASE);
    let strip_open = app.hide.active || app.find.open;
    let strip_t = crate::motion::eased(ui.ctx(), "strip_fade", strip_open, crate::motion::BASE);

    if panel_open {
        ui.set_opacity(panel_t);
        panels::draw(app, ui, rect, pal);
        ui.set_opacity(1.0);
        return None;
    }

    // The field, over a page, is a drawer on the ground: the native webview
    // always floats above egui, so anything that overlaps it is drawn with the
    // webview out of the way for that frame.
    if drawer_open {
        let t = crate::motion::eased(ui.ctx(), "drawer_fade", true, crate::motion::BASE);
        ui.set_opacity(t);
        draw_field_drawer(app, ui, rect, pal);
        ui.set_opacity(1.0);
        return None;
    }

    let mut top_extra = 0.0f32;
    if app.pending_consent.is_some() {
        top_extra += draw_consent_strip(app, ui, rect, pal);
    }
    if app.hide.active {
        ui.set_opacity(strip_t);
        top_extra += draw_hide_strip(app, ui, rect.translate(vec2(0.0, top_extra)), pal);
        ui.set_opacity(1.0);
    } else if app.find.open {
        ui.set_opacity(strip_t);
        top_extra += draw_find_strip(app, ui, rect.translate(vec2(0.0, top_extra)), pal);
        ui.set_opacity(1.0);
    }
    if top_extra > 0.0 {
        widgets::hairline_h(
            ui,
            rect.left(),
            rect.right(),
            rect.top() + top_extra - 0.5,
            pal.hairline,
        );
    }

    let web_area = Rect::from_min_max(pos2(rect.left(), rect.top() + top_extra), rect.max);
    if web_area.width() <= 2.0 || web_area.height() <= 2.0 {
        return None;
    }

    handle_dividers(app, ui, web_area);

    let cells = layout_rects(&app.tabs[app.active].layout, web_area, PANE_GAP);
    let pane_count = cells.len();
    let focused_id = app.tabs[app.active].focused;
    // What each cell needs, read before anything is drawn mutably.
    let cells: Vec<(u64, Rect, bool, bool, String)> = cells
        .into_iter()
        .map(|(id, cell)| {
            let pane = app.tabs[app.active].panes.iter().find(|p| p.id == id);
            (
                id,
                cell,
                pane.map(|p| p.webview.is_some()).unwrap_or(false),
                pane.map(|p| p.is_blank()).unwrap_or(true),
                pane.map(|p| p.title.clone()).unwrap_or_default(),
            )
        })
        .collect();

    // A pane with nothing loaded yet is egui's to draw: the field page when it
    // has the keyboard, and a quiet title tile when it doesn't.
    let mut activate: Option<u64> = None;
    for (id, cell, pane_has_view, blank, title) in &cells {
        if app.music_view == Some(*id) {
            crate::ui::music::draw(app, ui, *cell, pal);
            continue;
        }
        if *id == focused_id {
            if *blank {
                draw_home(app, ui, *cell, pal);
            }
            continue;
        }
        if *pane_has_view {
            continue;
        }
        let hit = ui.interact(
            *cell,
            ui.scope_id().with(("empty_pane", *id)),
            Sense::click(),
        );
        if hit.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter()
                .rect_filled(*cell, CornerRadius::same(2), pal.hover);
        }
        let font = FontId::new(12.0, FontFamily::Proportional);
        let text = widgets::truncate_to_width(
            ui.painter(),
            title,
            &font,
            pal.muted,
            (cell.width() - 24.0).max(20.0),
        );
        ui.painter().text(
            cell.center(),
            Align2::CENTER_CENTER,
            text,
            font,
            pal.muted,
        );
        if hit.clicked() {
            activate = Some(*id);
        }
    }
    if let Some(id) = activate {
        app.tabs[app.active].focused = id;
        app.ensure_focused_webview();
        app.pending_focus_webview = true;
    }

    // The focused pane carries a mark in the one-pixel ring its webview leaves
    // uncovered, since a native view covers the rest of its own cell.
    if pane_count > 1 {
        if let Some((_, cell, ..)) = cells.iter().find(|(id, ..)| *id == focused_id) {
            ui.painter().rect_stroke(
                *cell,
                CornerRadius::same(2),
                Stroke::new(1.0, pal.accent),
                StrokeKind::Inside,
            );
        }
    }

    Some(web_area)
}

/// Every split's divider is grabbable: dragging one moves that split's ratio.
/// The bands belong to egui (the native views leave the gaps uncovered), so
/// the pointer can be caught there.
fn handle_dividers(app: &mut App, ui: &mut Ui, area: Rect) {
    let list = dividers(&app.tabs[app.active].layout, area, PANE_GAP);
    for d in list {
        let band = match d.dir {
            SplitDir::Row => {
                let x = d.area.left() + d.area.width() * d.ratio;
                Rect::from_min_max(pos2(x - 3.0, d.area.top()), pos2(x + 3.0, d.area.bottom()))
            }
            SplitDir::Column => {
                let y = d.area.top() + d.area.height() * d.ratio;
                Rect::from_min_max(pos2(d.area.left(), y - 3.0), pos2(d.area.right(), y + 3.0))
            }
        };
        let hit = ui.interact(
            band,
            ui.scope_id().with(("divider", d.index)),
            Sense::drag(),
        );
        if hit.hovered() || hit.dragged() {
            ui.ctx().set_cursor_icon(match d.dir {
                SplitDir::Row => egui::CursorIcon::ResizeHorizontal,
                SplitDir::Column => egui::CursorIcon::ResizeVertical,
            });
        }
        if hit.dragged() {
            if let Some(p) = ui.ctx().pointer_interact_pos() {
                let share = match d.dir {
                    SplitDir::Row => (p.x - d.area.left()) / d.area.width().max(1.0),
                    SplitDir::Column => (p.y - d.area.top()) / d.area.height().max(1.0),
                };
                if let Some(PaneNode::Split { ratio, .. }) =
                    node_at_mut(&mut app.tabs[app.active].layout, d.index)
                {
                    *ratio = share.clamp(0.15, 0.85);
                    app.session_dirty = true;
                }
            }
        }
    }
}

fn field_look(pal: &Palette, corner: u8, pad_left: f32, pad_right: f32) -> FieldLook {
    FieldLook {
        bg: pal.ground,
        border: pal.hairline,
        border_hover: theme::mix(pal.hairline, pal.ink, 0.34),
        text: pal.ink,
        hint: pal.faint,
        corner,
        inner_pad_left: pad_left,
        inner_pad_right: pad_right,
    }
}

fn list_height(rows: usize) -> f32 {
    if rows == 0 {
        0.0
    } else {
        rows as f32 * SUGG_ROW_H + SUGG_PAD * 2.0
    }
}

/// The field and the list under it. Returns the list's bottom edge.
fn draw_field_ui(
    app: &mut App,
    ui: &mut Ui,
    pal: &Palette,
    field_rect: Rect,
    hint: &str,
    corner: u8,
    limit_bottom: f32,
) -> Option<f32> {
    let ctx = ui.ctx().clone();
    let id = egui::Id::unique("search_field_input");

    if app.field.focus_pending {
        ctx.memory_mut(|m| m.request_focus(id));
        app.field.focus_pending = false;
    }
    if app.field.select_all {
        widgets::select_all_text(&ctx, id, &app.field.text);
        app.field.select_all = false;
    }
    let focused = ctx.memory(|m| m.has_focus(id));

    // Ensure the list matches what is in the field before keys act on it.
    app.after_field_text_changed();

    // Keep the list inside the pane: a native webview next door would cover
    // anything that spills out of it.
    let list_top = field_rect.bottom() + 8.0;
    let room = (limit_bottom - list_top - SUGG_PAD * 2.0).max(SUGG_ROW_H);
    let max_rows = ((room / SUGG_ROW_H).floor() as usize).max(1);
    if app.field.suggestions.len() > max_rows {
        app.field.suggestions.truncate(max_rows);
    }

    // Keys first: the text edit would otherwise eat the arrows (cursor moves)
    // and Return (it surrenders focus).
    if focused {
        let count = app.field.suggestions.len();
        let down = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
        let up = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
        if count > 0 {
            if down {
                app.field.picked = (app.field.picked + 1) % count;
            }
            if up {
                app.field.picked = (app.field.picked + count - 1) % count;
            }
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            app.submit_field(&ctx);
            if app.field.suggestions.is_empty() {
                return None;
            }
        }
    }

    // Soft lift so the field reads above the ground without a heavy border.
    let shadow = if pal.dark {
        Color32::from_black_alpha(70)
    } else {
        Color32::from_black_alpha(16)
    };
    ui.painter().rect_filled(
        field_rect.expand(2.0).translate(vec2(0.0, 2.0)),
        CornerRadius::same(corner + 2),
        shadow,
    );

    let look = field_look(pal, corner, 18.0, 16.0);
    let (_response, output) = widgets::text_field_id(
        ui,
        id,
        field_rect,
        &mut app.field.text,
        hint,
        &look,
        Some(Icon::Prompt),
        focused,
    );

    if output.response.changed() {
        app.field.last_text.clear();
        app.field.last_mode = None;
        app.field.picked = 0;
        app.after_field_text_changed();
    }

    let suggestions = app.field.suggestions.clone();
    if suggestions.is_empty() {
        return None;
    }

    let h = list_height(suggestions.len());
    let list_rect = Rect::from_min_size(
        pos2(field_rect.left(), list_top),
        vec2(field_rect.width(), h),
    );
    let list_shadow = if pal.dark {
        Color32::from_black_alpha(90)
    } else {
        Color32::from_black_alpha(22)
    };
    ui.painter().rect_filled(
        list_rect.expand(2.0).translate(vec2(0.0, 3.0)),
        CornerRadius::same(5),
        list_shadow,
    );
    ui.painter()
        .rect_filled(list_rect, CornerRadius::same(4), pal.ground);
    ui.painter().rect_stroke(
        list_rect,
        CornerRadius::same(4),
        Stroke::new(1.0, pal.hairline),
        StrokeKind::Inside,
    );

    let mut clicked: Option<usize> = None;
    let row_left = list_rect.left() + SUGG_PAD;
    let row_w = list_rect.width() - SUGG_PAD * 2.0;
    for (i, s) in suggestions.iter().enumerate() {
        let row = Rect::from_min_size(
            pos2(row_left, list_rect.top() + SUGG_PAD + i as f32 * SUGG_ROW_H),
            vec2(row_w, SUGG_ROW_H),
        );
        let hit = widgets::hit_button(ui, row, ("suggestion", i), true);
        let hit = widgets::with_label(hit, s.title.clone());
        if hit.hovered() && app.field.picked != i {
            app.field.picked = i;
        }
        if hit.clicked() {
            clicked = Some(i);
        }
        let picked = app.field.picked == i;
        if picked {
            ui.painter()
                .rect_filled(row, CornerRadius::same(3), pal.hover);
            ui.painter().rect_filled(
                Rect::from_min_size(row.min, vec2(2.0, row.height())),
                CornerRadius::same(1),
                pal.accent,
            );
        } else if hit.hovered() {
            ui.painter()
                .rect_filled(row, CornerRadius::same(3), pal.hover);
        }
        let icon_center = pos2(row.left() + 18.0, row.center().y);
        let icon_color = if picked { pal.ink } else { pal.muted };
        widgets::draw_icon(ui.painter(), icon_center, 15.0, s.icon, icon_color);

        let detail_font = FontId::new(11.5, FontFamily::Proportional);
        let detail_w = ui
            .painter()
            .layout_no_wrap(s.detail.clone(), detail_font.clone(), pal.muted)
            .rect
            .width();
        let title_left = row.left() + 38.0;
        let title_max = (row.right() - 10.0 - detail_w - 14.0 - title_left).max(20.0);
        let title_font = if picked {
            FontId::new(13.5, family_semibold())
        } else {
            FontId::new(13.5, FontFamily::Proportional)
        };
        let title = widgets::truncate_to_width(
            ui.painter(),
            &s.title,
            &title_font,
            pal.ink,
            title_max,
        );
        ui.painter().text(
            pos2(title_left, row.center().y),
            Align2::LEFT_CENTER,
            title,
            title_font,
            pal.ink,
        );
        let detail = widgets::truncate_to_width(
            ui.painter(),
            &s.detail,
            &detail_font,
            pal.muted,
            (row_w * 0.42).max(40.0),
        );
        ui.painter().text(
            pos2(row.right() - 10.0, row.center().y),
            Align2::RIGHT_CENTER,
            detail,
            detail_font,
            pal.muted,
        );
    }

    if let Some(i) = clicked {
        app.apply_suggestion(i, &ctx);
    }

    Some(list_rect.bottom())
}

fn draw_home(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    // A split pane is often much narrower than the window: lay it out like a
    // phone there, not like a desktop page squeezed.
    let compact = rect.height() < 320.0 || rect.width() < 480.0;
    let w = (rect.width() - 40.0).clamp(200.0, 620.0);
    let x = rect.center().x - w * 0.5;
    let top = if compact {
        rect.top() + 44.0
    } else {
        (rect.top() + rect.height() * 0.32 - 24.0)
            .clamp(rect.top() + 86.0, (rect.bottom() - 190.0).max(rect.top() + 86.0))
    };
    let field_rect = Rect::from_min_size(pos2(x, top), vec2(w, FIELD_HOME_H));

    let private = app.is_private_active();
    let word = if private { i18n::tr("PRIVATE") } else { "INZONE" };
    let tagline = if private {
        i18n::tr("leaves nothing in your history · closes clean")
    } else {
        i18n::tr("a quiet browser · type an address or a few words")
    };
    let head_size = if compact { 18.0 } else { 24.0 };
    let head_font = FontId::new(head_size, family_semibold());
    let head_galley = ui
        .painter()
        .layout_no_wrap(word.to_string(), head_font.clone(), pal.ink);
    let head_w = head_galley.rect.width();
    let head_left = rect.center().x - (head_w + 14.0) * 0.5;
    // In a narrow pane the field sits near the top, so the name is placed
    // from the pane's edge; on a wide one it hangs above the field.
    let head_top = if compact {
        rect.top() + 12.0
    } else {
        top - head_size - 34.0
    };
    ui.painter().galley(pos2(head_left, head_top), head_galley, pal.ink);
    // A block cursor after the name, blinking like a terminal's.
    let on = ((ui.input(|i| i.time) * 2.0) as u64).is_multiple_of(2);
    if on {
        let cursor_h = head_size * 0.72;
        ui.painter().rect_filled(
            Rect::from_min_size(
                pos2(head_left + head_w + 5.0, head_top + head_size - cursor_h - 3.0),
                vec2(cursor_h * 0.55, cursor_h),
            ),
            0,
            pal.accent,
        );
    }
    if private {
        widgets::draw_icon(
            ui.painter(),
            pos2(head_left - 14.0, head_top + head_size * 0.5),
            16.0,
            Icon::Private,
            pal.mauve,
        );
    }
    if !compact {
        ui.painter().text(
            pos2(rect.center().x, top - 18.0),
            Align2::CENTER_CENTER,
            tagline,
            FontId::new(11.5, FontFamily::Proportional),
            pal.muted,
        );
    }

    let hint = if app.field_mode() == FieldMode::TabSwitch {
        i18n::tr("switch to a tab")
    } else {
        i18n::tr("search or enter address")
    };
    let _ = draw_field_ui(app, ui, pal, field_rect, hint, 4, rect.bottom() - 6.0);
    if app.field_mode() == FieldMode::TabSwitch && app.field.suggestions.is_empty() {
        ui.painter().text(
            pos2(field_rect.center().x, field_rect.bottom() + 24.0),
            Align2::CENTER_CENTER,
            i18n::tr("no tabs to switch to"),
            FontId::new(11.5, FontFamily::Proportional),
            pal.faint,
        );
    }

    // Shortcut hints along the bottom, terminal-style. They need the room.
    if rect.height() > 400.0 && rect.width() > 560.0 {
        let hint_font = FontId::new(11.0, FontFamily::Proportional);
        let lines: [&str; 2] = if private {
            [
                i18n::tr("[ctrl+t] new tab   [ctrl+l] address   [ctrl+shift+t] reopen closed"),
                i18n::tr("[ctrl+k] switch tab   [ctrl+,] settings"),
            ]
        } else {
            [
                i18n::tr("[ctrl+t] new tab   [ctrl+shift+n] private   [ctrl+l] address"),
                i18n::tr("[ctrl+k] switch tab   [ctrl+shift+h] hide something   [ctrl+,] settings"),
            ]
        };
        for (i, line) in lines.iter().enumerate() {
            ui.painter().text(
                pos2(rect.center().x, rect.bottom() - 44.0 + i as f32 * 17.0),
                Align2::CENTER_CENTER,
                *line,
                hint_font.clone(),
                pal.faint,
            );
        }
    }
}

fn draw_field_drawer(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    // A solid ground: the webview is hidden while the drawer is open.
    ui.painter().rect_filled(rect, 0, pal.ground);
    let w = (rect.width() - 56.0).clamp(260.0, 660.0);
    let x = rect.center().x - w * 0.5;
    let top = (rect.top() + rect.height() * 0.22).clamp(rect.top() + 24.0, (rect.bottom() - 120.0).max(rect.top() + 24.0));
    let field_rect = Rect::from_min_size(pos2(x, top), vec2(w, FIELD_DRAWER_H));

    let hint = if app.field_mode() == FieldMode::TabSwitch {
        i18n::tr("switch to a tab")
    } else {
        i18n::tr("search or enter address")
    };
    draw_field_ui(app, ui, pal, field_rect, hint, 4, rect.bottom() - 6.0);

    // A quiet line under the drawer says how to leave it.
    let font = FontId::new(11.0, FontFamily::Proportional);
    let note = if app.field_mode() == FieldMode::TabSwitch {
        i18n::tr("[enter] switch to the tab   [esc] put it away")
    } else {
        i18n::tr("[enter] open   [esc] put it away")
    };
    ui.painter().text(
        pos2(field_rect.center().x, field_rect.bottom() + 14.0 + list_height(app.field.suggestions.len())),
        Align2::CENTER_TOP,
        note,
        font,
        pal.faint,
    );
}

const CONSENT_H: f32 = 46.0;

/// An agent's request, in words, with Allow and Deny: nothing that touches
/// your tabs runs without this.
fn draw_consent_strip(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) -> f32 {
    let what = {
        let Some(call) = &app.pending_consent else {
            return 0.0;
        };
        match &call.request {
            crate::control::Request::OpenUrl { url } => {
                format!("{} {url}", i18n::tr("open"))
            }
            crate::control::Request::SwitchTab { id } => {
                format!("{} {id}", i18n::tr("switch to tab"))
            }
            crate::control::Request::CloseTab { id } => {
                format!("{} {id}", i18n::tr("close tab"))
            }
            crate::control::Request::ClickElement { selector } => {
                format!("{} {selector}", i18n::tr("click"))
            }
            crate::control::Request::TypeText { selector, text } => format!(
                "{} \"{}\" {} {selector}",
                i18n::tr("type"),
                text.chars().take(40).collect::<String>(),
                i18n::tr("into")
            ),
            crate::control::Request::ScrollPage { down } => format!(
                "{} {} {}",
                i18n::tr("scroll"),
                i18n::tr("the page"),
                i18n::tr(if *down { "down" } else { "up" })
            ),
            crate::control::Request::PageToolCall { name, .. } => {
                format!("{} {name}", i18n::tr("run page tool"))
            }
            _ => i18n::tr("read the page").to_string(),
        }
    };
    ui.painter().rect_filled(
        Rect::from_min_size(rect.min, vec2(rect.width(), CONSENT_H)),
        0,
        pal.frame,
    );
    let cy = rect.top() + CONSENT_H * 0.5;
    widgets::draw_icon(
        ui.painter(),
        pos2(rect.left() + 26.0, cy),
        16.0,
        Icon::Warning,
        pal.warning,
    );
    let title = i18n::tr("An agent asks to");
    let title_font = FontId::new(12.5, family_semibold());
    ui.painter().text(
        pos2(rect.left() + 44.0, cy),
        Align2::LEFT_CENTER,
        title,
        title_font.clone(),
        pal.ink,
    );
    let title_w = ui
        .painter()
        .layout_no_wrap(title.to_string(), title_font, pal.ink)
        .rect
        .width();
    let deny_rect = Rect::from_center_size(pos2(rect.right() - 52.0, cy), vec2(76.0, 26.0));
    let allow_rect =
        Rect::from_center_size(pos2(deny_rect.left() - 8.0 - 38.0, cy), vec2(76.0, 26.0));
    let detail_left = rect.left() + 44.0 + title_w + 10.0;
    let detail = widgets::truncate_to_width(
        ui.painter(),
        &what,
        &FontId::new(12.0, FontFamily::Proportional),
        pal.muted,
        (allow_rect.left() - 12.0 - detail_left).max(20.0),
    );
    ui.painter().text(
        pos2(detail_left, cy),
        Align2::LEFT_CENTER,
        detail,
        FontId::new(12.0, FontFamily::Proportional),
        pal.muted,
    );
    if widgets::quiet_button(ui, deny_rect, "consent_deny", i18n::tr("Deny"), pal).clicked() {
        app.allow_pending_consent(false, ui.ctx());
    }
    if widgets::quiet_button(ui, allow_rect, "consent_allow", i18n::tr("Allow"), pal).clicked() {
        app.allow_pending_consent(true, ui.ctx());
    }
    CONSENT_H
}

fn draw_find_strip(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) -> f32 {
    let ctx = ui.ctx().clone();
    ui.painter().rect_filled(
        Rect::from_min_size(rect.min, vec2(rect.width(), FIND_BAR_H)),
        0,
        pal.frame,
    );

    let pill_w = (rect.width() - 48.0).clamp(220.0, 540.0);
    let group_w = pill_w + 100.0;
    let start_x = rect.center().x - group_w * 0.5;
    let field_rect = Rect::from_min_size(pos2(start_x, rect.top() + 8.0), vec2(pill_w, 32.0));
    let id = egui::Id::unique("find_input");

    if app.find.focus_pending {
        ctx.memory_mut(|m| m.request_focus(id));
        app.find.focus_pending = false;
    }
    if app.find.select_all {
        widgets::select_all_text(&ctx, id, &app.find.query);
        app.find.select_all = false;
    }
    let focused = ctx.memory(|m| m.has_focus(id));

    // Return steps through matches; consume it before the text edit does.
    if focused {
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            app.find_step(1);
        } else if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Enter)) {
            app.find_step(-1);
        }
    }

    let look = field_look(pal, 4, 14.0, 66.0);
    let (_resp, _output) = widgets::text_field_id(
        ui,
        id,
        field_rect,
        &mut app.find.query,
        i18n::tr("Find in page"),
        &look,
        Some(Icon::Search),
        focused,
    );

    // Count on the right inside the pill.
    let count_text = if app.find.query.is_empty() {
        String::new()
    } else if app.find.total > 0 {
        let cur = app.find.current.clamp(1, app.find.total);
        format!("{cur} / {}", app.find.total)
    } else {
        "0 / 0".to_string()
    };
    if !count_text.is_empty() {
        let count_color = if app.find.total > 0 { pal.muted } else { pal.faint };
        ui.painter().text(
            pos2(field_rect.right() - 14.0, field_rect.center().y),
            Align2::RIGHT_CENTER,
            count_text,
            FontId::new(12.0, FontFamily::Proportional),
            count_color,
        );
    }

    let query = app.find.query.clone();
    if query != app.find.last_sent {
        app.find.current = 0;
        app.find.total = 0;
        app.run_find_query(&query);
    }

    // Previous, next, close.
    let btn_cy = rect.top() + FIND_BAR_H * 0.5;
    let bx = field_rect.right() + 6.0;
    let prev_color = if app.find.total > 0 { pal.ink } else { pal.faint };
    let prev = widgets::icon_button(
        ui,
        Rect::from_center_size(pos2(bx + 14.0, btn_cy), vec2(28.0, 28.0)),
        "find_prev",
        Icon::ChevronUp,
        pal,
        prev_color,
        15.0,
        Some(i18n::tr("Previous match (Shift+Enter)")),
    );
    if prev.clicked() {
        app.find_step(-1);
    }
    let next_color = if app.find.total > 0 { pal.ink } else { pal.faint };
    let next = widgets::icon_button(
        ui,
        Rect::from_center_size(pos2(bx + 42.0, btn_cy), vec2(28.0, 28.0)),
        "find_next",
        Icon::ChevronDown,
        pal,
        next_color,
        15.0,
        Some(i18n::tr("Next match (Enter)")),
    );
    if next.clicked() {
        app.find_step(1);
    }
    let close = widgets::icon_button(
        ui,
        Rect::from_center_size(pos2(bx + 74.0, btn_cy), vec2(28.0, 28.0)),
        "find_close",
        Icon::Close,
        pal,
        pal.muted,
        14.0,
        Some(i18n::tr("Close find (Esc)")),
    );
    if close.clicked() {
        app.close_find(&ctx);
    }

    FIND_BAR_H
}

fn draw_hide_strip(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) -> f32 {
    let ctx = ui.ctx().clone();
    ui.painter().rect_filled(
        Rect::from_min_size(rect.min, vec2(rect.width(), HIDE_BAR_H)),
        0,
        pal.frame,
    );
    let cy = rect.top() + HIDE_BAR_H * 0.5;

    widgets::draw_icon(
        ui.painter(),
        pos2(rect.left() + 26.0, cy),
        17.0,
        Icon::Hide,
        pal.ink,
    );
    let title = i18n::tr("Hide something");
    let title_font = FontId::new(13.5, family_semibold());
    ui.painter().text(
        pos2(rect.left() + 44.0, cy),
        Align2::LEFT_CENTER,
        title,
        title_font.clone(),
        pal.ink,
    );
    let title_w = ui
        .painter()
        .layout_no_wrap(title.to_string(), title_font, pal.ink)
        .rect
        .width();
    let detail = i18n::tr("Click anything on the page to make it gone from this site, before it can appear again.");
    let detail_font = FontId::new(12.5, FontFamily::Proportional);
    let cancel_rect = Rect::from_center_size(pos2(rect.right() - 48.0, cy), vec2(70.0, 28.0));
    let detail_left = rect.left() + 44.0 + title_w + 14.0;
    let detail_max = (cancel_rect.left() - 26.0 - detail_left).max(0.0);
    if detail_max > 30.0 {
        let detail_text = widgets::truncate_to_width(ui.painter(), detail, &detail_font, pal.muted, detail_max);
        ui.painter().text(
            pos2(detail_left, cy),
            Align2::LEFT_CENTER,
            detail_text,
            detail_font,
            pal.muted,
        );
    }
    let cancel = widgets::quiet_button(ui, cancel_rect, "hide_cancel", i18n::tr("Cancel"), pal);
    if cancel.clicked() {
        app.cancel_hide(true, &ctx);
    }
    HIDE_BAR_H
}
