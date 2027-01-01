//! The column: title row with window buttons, pinned tiles, tabs, the bottom
//! icon row, and toasts. Nothing here is covered by a webview.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Layout, Pos2,
    Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::app::{
    App, ContextMenu, CtxAct, MenuTarget, Panel, context_rows, group_color,
};
use crate::i18n;
use crate::logic;
use crate::theme::{self, Palette, family_semibold};
use crate::ui::{BOTTOM_BAR_H, TITLE_ROW_H};
use crate::widgets::{self, Icon};

const ROW_H: f32 = 34.0;
const ROW_GAP: f32 = 2.0;
const GROUP_H: f32 = 24.0;
const CAPTION_W: f32 = 40.0;

enum SpaceAction {
    New,
    Switch(u64),
    Close(u64),
}

#[derive(Clone)]
struct RowInfo {
    id: u64,
    number: usize,
    title: String,
    private: bool,
    loading: bool,
    pane_count: usize,
    playing_audio: bool,
    muted: bool,
    /// The group's colour, when the tab is in one: the row is indented and
    /// carries a small bar in that colour.
    group_color: Option<Color32>,
    /// How deep it sits: 0 outside a group, 1 in one, more in a nested one.
    depth: usize,
}

#[derive(Clone)]
struct GroupRow {
    id: u64,
    name: String,
    color: usize,
    collapsed: bool,
    count: usize,
    depth: usize,
}

/// One line of the tab list: a group's header or a tab.
enum SideRow {
    Group(GroupRow),
    Tab(RowInfo),
}

impl SideRow {
    fn tab_id(&self) -> Option<u64> {
        match self {
            SideRow::Tab(info) => Some(info.id),
            SideRow::Group(_) => None,
        }
    }
}

/// The standard window buttons, drawn in the app's own quiet style. They sit
/// at the right edge of the column's title row (or the collapsed rail).
fn draw_captions(app: &mut App, ui: &mut Ui, right: f32, top: f32, height: f32, pal: &Palette) {
    let maxed = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
    let items = [
        ("caption-min", Icon::Minus, "Minimize", 0usize),
        (
            "caption-max",
            if maxed { Icon::Restore } else { Icon::Maximize },
            if maxed { "Restore" } else { "Maximize" },
            1,
        ),
        ("caption-close", Icon::Close, "Close", 2),
    ];
    for (salt, icon, tip, slot) in items {
        let x1 = right - (2 - slot) as f32 * CAPTION_W - 4.0;
        let r = Rect::from_min_size(pos2(x1 - CAPTION_W, top), vec2(CAPTION_W, height));
        let hit = widgets::hit_button(ui, r, salt, true);
        let is_close = slot == 2;
        if hit.hovered() {
            let bg = if is_close {
                pal.danger
            } else {
                theme::mix(pal.frame, pal.ink, if pal.dark { 0.10 } else { 0.07 })
            };
            ui.painter()
                .rect_filled(r.shrink2(vec2(2.0, 5.0)), CornerRadius::same(7), bg);
        }
        let color = if hit.hovered() && is_close {
            Color32::WHITE
        } else if hit.hovered() {
            pal.ink
        } else {
            pal.muted
        };
        widgets::draw_icon(ui.painter(), r.center(), 15.0, icon, color);
        let hit = widgets::with_label(hit.on_hover_text(i18n::tr(tip)), i18n::tr(tip));
        if hit.clicked() {
            match slot {
                0 => ui
                    .ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                1 => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!maxed)),
                _ => {
                    if app.drawing_window == 0 {
                        app.save_and_close(ui.ctx());
                    } else {
                        // An extra window closes alone, without ending the app.
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        }
    }
}

fn drag_title_area(app: &App, ui: &mut Ui, rect: Rect, salt: &'static str) {
    let resp = ui.interact(rect, ui.scope_id().with(salt), Sense::click_and_drag());
    if resp.double_clicked() {
        let maxed = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Maximized(!maxed));
    } else if resp.dragged() || resp.drag_started() {
        if app.drawing_window == 0 {
            let _ = app.window.drag_window();
        } else if resp.drag_started() {
            // Move the window that is actually being dragged.
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
    }
}

pub fn draw(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    ui.painter().rect_filled(rect, 0, pal.frame);

    let title_rect = Rect::from_min_size(rect.min, vec2(rect.width(), TITLE_ROW_H));
    let caption_left = title_rect.right() - CAPTION_W * 3.0 - 4.0;
    let drag_rect = Rect::from_min_max(
        pos2(title_rect.left() + 40.0, title_rect.top()),
        pos2(caption_left, title_rect.bottom()),
    );
    drag_title_area(app, ui, drag_rect, "side_title_drag");

    // A small wordmark at the left of the title row identifies the window
    // without adding a toolbar. Clicking the mark folds the column, as Tab
    // does.
    let center_y = title_rect.center().y;
    let logo_rect = Rect::from_center_size(pos2(rect.left() + 20.0, center_y), vec2(26.0, 26.0));
    let logo_hit = widgets::hit_button(ui, logo_rect, "title_logo", true);
    if logo_hit.hovered() {
        ui.painter()
            .rect_filled(logo_rect, CornerRadius::same(6), pal.hover);
    }
    widgets::draw_app_logo(
        ui.painter(),
        logo_rect.center(),
        15.0,
        app.logo.as_ref(),
        if logo_hit.hovered() { pal.ink } else { pal.muted },
    );
    let logo_hit = logo_hit.on_hover_text(i18n::tr("Fold the column (Tab)"));
    if logo_hit.clicked() {
        let ctx = ui.ctx().clone();
        app.toggle_column(&ctx);
    }
    ui.painter().text(
        pos2(rect.left() + 32.0, center_y),
        Align2::LEFT_CENTER,
        "INZONE",
        FontId::new(12.5, family_semibold()),
        pal.muted,
    );
    draw_captions(app, ui, rect.right(), title_rect.top(), TITLE_ROW_H, pal);

    let bottom_bar_top = rect.bottom() - BOTTOM_BAR_H;
    let mut y = title_rect.bottom() + 4.0;
    let x0 = rect.left() + 10.0;
    let inner_w = rect.width() - 20.0;

    // ---- Workspaces: a numbered list at the top, herdr's first level. ----
    let mut space_action: Option<SpaceAction> = None;
    {
        let spaces = app.spaces.clone();
        let active_space = app.active_space;
        let label = Rect::from_min_size(pos2(x0, y), vec2(inner_w, 18.0));
        ui.painter().text(
            pos2(label.left() + 4.0, label.center().y),
            Align2::LEFT_CENTER,
            i18n::tr("workspaces"),
            FontId::new(9.5, family_semibold()),
            pal.faint,
        );
        let plus_rect = Rect::from_center_size(
            pos2(label.right() - 10.0, label.center().y),
            vec2(22.0, 16.0),
        );
        let plus_hit = widgets::hit_button(ui, plus_rect, "space_add", true);
        if plus_hit.hovered() {
            ui.painter()
                .rect_filled(plus_rect, CornerRadius::same(3), pal.hover);
        }
        widgets::draw_icon(
            ui.painter(),
            plus_rect.center(),
            11.0,
            Icon::Plus,
            if plus_hit.hovered() { pal.ink } else { pal.muted },
        );
        let plus_hit = plus_hit.on_hover_text(i18n::tr("New workspace"));
        if plus_hit.clicked() {
            space_action = Some(SpaceAction::New);
        }
        y += 18.0;
        let name_font = FontId::new(12.0, FontFamily::Proportional);
        let mut rename_commit = false;
        app.space_row_rects.clear();
        for (i, space) in spaces.iter().enumerate() {
            let row = Rect::from_min_size(pos2(x0, y), vec2(inner_w, 24.0));
            app.space_row_rects.push((space.id, row));
            let is_active = space.id == active_space;
            let hit = ui.interact(
                row,
                ui.scope_id().with(("space_row", space.id)),
                Sense::click_and_drag(),
            );
            let hit = widgets::with_label(hit, format!("{} {}", i18n::tr("Workspace"), space.name));
            if hit.drag_started() {
                app.drag_space = Some(space.id);
            }
            if hit.secondary_clicked() {
                if let Some(p) = ui.ctx().pointer_interact_pos() {
                    app.context_menu = Some(ContextMenu {
                        target: MenuTarget::Space(space.id),
                        pos: p,
                    });
                }
            }
            if is_active {
                ui.painter()
                    .rect_filled(row, CornerRadius::same(3), pal.wash);
                ui.painter().rect_filled(
                    Rect::from_min_size(row.min, vec2(2.0, row.height())),
                    CornerRadius::same(1),
                    pal.accent,
                );
            } else if hit.hovered() {
                ui.painter()
                    .rect_filled(row, CornerRadius::same(3), pal.hover);
            }
            // A tab dragged over the row would land in this workspace; a
            // workspace dragged over it would take its place.
            let drop_hover = (app.drag_tab.is_some() || app.drag_space.is_some())
                && ui
                    .ctx()
                    .pointer_interact_pos()
                    .map(|p| row.contains(p))
                    .unwrap_or(false);
            if drop_hover {
                ui.painter().rect_stroke(
                    row,
                    CornerRadius::same(3),
                    Stroke::new(1.0, pal.accent),
                    StrokeKind::Inside,
                );
            }
            let close_rect = Rect::from_center_size(
                pos2(row.right() - 12.0, row.center().y),
                vec2(20.0, 20.0),
            );
            let count = app.tabs.iter().filter(|t| t.space == space.id).count();
            ui.painter().text(
                pos2(row.left() + 22.0, row.center().y),
                Align2::RIGHT_CENTER,
                (i + 1).to_string(),
                FontId::new(10.5, family_semibold()),
                if is_active { pal.accent } else { pal.faint },
            );
            let name_left = row.left() + 28.0;
            let name_max = (close_rect.left() - 8.0 - name_left - 22.0).max(20.0);
            let renaming = app
                .renaming_space
                .as_mut()
                .filter(|(id, _)| *id == space.id);
            if let Some((_, text)) = renaming {
                let edit_rect = Rect::from_min_max(
                    pos2(name_left, row.top() + 2.0),
                    pos2(close_rect.left() - 26.0, row.bottom() - 2.0),
                );
                let mut child =
                    widgets::child_ui(ui, edit_rect, Layout::left_to_right(Align::Center));
                let id = egui::Id::unique("space_rename_input");
                let _ = egui::TextEdit::singleline(text)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .font(FontId::new(12.0, FontFamily::Proportional))
                    .text_color(pal.ink)
                    .margin(egui::Margin::symmetric(2, 0))
                    .show(&mut child);
                if child
                    .ctx()
                    .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
                {
                    rename_commit = true;
                }
            } else {
                let name = widgets::truncate_to_width(
                    ui.painter(),
                    &space.name,
                    &name_font,
                    if is_active { pal.ink } else { pal.muted },
                    name_max,
                );
                ui.painter().text(
                    pos2(name_left, row.center().y),
                    Align2::LEFT_CENTER,
                    name,
                    name_font.clone(),
                    if is_active { pal.ink } else { pal.muted },
                );
            }
            if app.renaming_space.is_none() {
                ui.painter().text(
                    pos2(close_rect.left() - 6.0, row.center().y),
                    Align2::RIGHT_CENTER,
                    count.to_string(),
                    FontId::new(10.5, FontFamily::Proportional),
                    pal.faint,
                );
            }
            let mut handled = false;
            if hit.double_clicked() {
                let id = egui::Id::unique("space_rename_input");
                ui.ctx().memory_mut(|m| m.request_focus(id));
                widgets::select_all_text(ui.ctx(), id, &space.name);
                app.renaming_space = Some((space.id, space.name.clone()));
                handled = true;
            }
            if !handled && hit.hovered() && spaces.len() > 1 && app.renaming_space.is_none() {
                let close_hit =
                    widgets::hit_button(ui, close_rect, ("space_close", space.id), true);
                if close_hit.hovered() {
                    ui.painter()
                        .rect_filled(close_rect, CornerRadius::same(3), pal.hover);
                }
                widgets::draw_icon(
                    ui.painter(),
                    close_rect.center(),
                    10.0,
                    Icon::Close,
                    if close_hit.hovered() { pal.ink } else { pal.muted },
                );
                let close_hit = close_hit.on_hover_text(i18n::tr("Close workspace"));
                if close_hit.clicked() {
                    space_action = Some(SpaceAction::Close(space.id));
                    handled = true;
                }
            }
            if !handled
                && hit.clicked()
                && app.renaming_space.is_none()
                && app.drag_space.is_none()
            {
                space_action = Some(SpaceAction::Switch(space.id));
            }
            y += 24.0;
        }
        if let Some(drag_id) = app.drag_space {
            let released = ui.input(|i| i.pointer.any_released() || !i.pointer.primary_down());
            if released {
                app.drag_space = None;
                if let Some(p) = ui.ctx().pointer_interact_pos() {
                    let rows = app.space_row_rects.clone();
                    if let Some(target) = crate::app::space_drop_target(&rows, p) {
                        app.reorder_space(drag_id, target);
                    }
                }
            }
        }
        if rename_commit {
            if let Some((id, text)) = app.renaming_space.take() {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    if let Some(sp) = app.spaces.iter_mut().find(|s| s.id == id) {
                        sp.name = trimmed.to_string();
                    }
                }
                app.session_dirty = true;
            }
        }
        y += 6.0;
        widgets::hairline_h(
            ui,
            rect.left() + 10.0,
            rect.right() - 12.0,
            y - 3.0,
            pal.hairline,
        );
    }
    match space_action {
        Some(SpaceAction::New) => app.new_space(ui.ctx()),
        Some(SpaceAction::Switch(id)) => app.switch_space(id, ui.ctx()),
        Some(SpaceAction::Close(id)) => app.close_space(id, ui.ctx()),
        None => {}
    }

    // ---- Pinned tiles: a compact row of letters at the top. ----
    let pinned: Vec<usize> = app
        .tabs
        .iter()
        .enumerate()
        .filter(|(_, t)| t.pinned && t.space == app.active_space)
        .map(|(i, _)| i)
        .collect();
    if !pinned.is_empty() {
        let tile_w = 32.0;
        let tile_h = 30.0;
        let gap = 6.0;
        let per_row = (((inner_w + gap) / (tile_w + gap)).floor() as usize).max(1);
        for (slot, &idx) in pinned.iter().enumerate() {
            let row = slot / per_row;
            let col = slot % per_row;
            let tr = Rect::from_min_size(
                pos2(x0 + col as f32 * (tile_w + gap), y + row as f32 * (tile_h + gap)),
                vec2(tile_w, tile_h),
            );
            let is_active = idx == app.active;
            let hit = widgets::hit_button(ui, tr, ("pinned_tab", app.tabs[idx].id), true);
            let bg = if is_active {
                pal.wash
            } else if hit.hovered() {
                pal.hover
            } else {
                pal.frame
            };
            ui.painter().rect_filled(tr, CornerRadius::same(3), bg);
            ui.painter().rect_stroke(
                tr,
                CornerRadius::same(3),
                Stroke::new(1.0, if is_active { pal.accent } else { pal.hairline }),
                StrokeKind::Inside,
            );
            draw_tab_tile(
                ui.painter(),
                Rect::from_center_size(tr.center(), vec2(19.0, 19.0)),
                &app.tabs[idx],
                pal,
            );
            let title = app.tabs[idx].title().to_string();
            let hit = hit.on_hover_text(title);
            if hit.clicked() {
                app.activate_tab(idx, ui.ctx());
            }
        }
        let rows = pinned.len().div_ceil(per_row);
        y += rows as f32 * (tile_h + gap) + 6.0;
    }

    // ---- Activity: what is moving right now, under the tabs. ----
    let activity = activity_items(app, pal);
    let activity_h = if activity.is_empty() {
        0.0
    } else {
        18.0 + activity.len() as f32 * 18.0 + 8.0
    };

    // ---- Regular tabs in a scroll area, then the New tab row. ----
    let tabs_area = Rect::from_min_max(
        pos2(rect.left() + 8.0, y),
        pos2(rect.right() - 2.0, bottom_bar_top - activity_h - 4.0),
    );
    // Groups are headers in the same list; their tabs follow, indented, and
    // a collapsed group keeps its tabs and child groups out of the column.
    let tabs_in: Vec<usize> = app
        .tabs_in_space(app.active_space)
        .into_iter()
        .filter(|&i| !app.tabs[i].pinned)
        .collect();
    let number_of: std::collections::HashMap<u64, usize> = tabs_in
        .iter()
        .enumerate()
        .map(|(n, &i)| (app.tabs[i].id, n + 1))
        .collect();
    let tab_specs: Vec<(u64, Option<u64>, bool)> = tabs_in
        .iter()
        .map(|&i| (app.tabs[i].id, app.tabs[i].group, app.tabs[i].pinned))
        .collect();
    let group_specs: Vec<(u64, Option<u64>, bool)> = app
        .groups
        .iter()
        .filter(|g| g.space == app.active_space)
        .map(|g| (g.id, g.parent, g.collapsed))
        .collect();
    let mut rows: Vec<SideRow> = Vec::new();
    for line in crate::app::side_lines(&tab_specs, &group_specs) {
        match line {
            crate::app::SideLine::Group { id, depth } => {
                if let Some(g) = app.groups.iter().find(|g| g.id == id) {
                    rows.push(SideRow::Group(GroupRow {
                        id,
                        name: g.name.clone(),
                        color: g.color,
                        collapsed: g.collapsed,
                        count: app.group_tab_count(id),
                        depth,
                    }));
                }
            }
            crate::app::SideLine::Tab { id, depth } => {
                let Some(i) = app.tab_index_by_id(id) else {
                    continue;
                };
                let t = &app.tabs[i];
                let group = t
                    .group
                    .and_then(|gid| app.groups.iter().find(|g| g.id == gid));
                rows.push(SideRow::Tab(RowInfo {
                    id: t.id,
                    number: number_of.get(&id).copied().unwrap_or(0),
                    title: if t.is_blank() {
                        i18n::tr("New Tab").to_string()
                    } else if t.title().trim().is_empty() {
                        logic::title_from_url(t.url())
                    } else {
                        t.title().to_string()
                    },
                    private: t.private,
                    // A tab whose page has never been made has nothing to spin for.
                    loading: t.focused().loading && t.webview().is_some(),
                    pane_count: t.panes.len(),
                    playing_audio: t.focused().playing_audio,
                    muted: t.focused().muted,
                    group_color: group.map(|g| group_color(pal, g.color)),
                    depth,
                }));
            }
        }
    }
    let active_id = app.tabs[app.active].id;
    app.tab_row_centers.clear();
    app.group_row_rects.clear();

    if tabs_area.height() > 10.0 {
        let mut tab_ui = widgets::child_ui(ui, tabs_area, Layout::top_down(Align::Min));
        tab_ui.spacing_mut().item_spacing.y = ROW_GAP;
        let area_h = tabs_area.height();
        ScrollArea::vertical()
            .id_salt("tab_scroll")
            .max_height(area_h)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .animated(false)
            .show(&mut tab_ui, |ui| {
                let row_w = ui.available_width().max(40.0);
                if app.scroll_active_into_view {
                    if let Some(pos) = rows.iter().position(|r| r.tab_id() == Some(active_id)) {
                        // A rough row rect is enough for ScrollArea to centre it.
                        let approx = Rect::from_min_size(
                            pos2(tabs_area.left(), tabs_area.top() + pos as f32 * (ROW_H + ROW_GAP)),
                            vec2(row_w, ROW_H),
                        );
                        ui.scroll_to_rect(approx, Some(Align::Center));
                    }
                }
                for row in &rows {
                    match row {
                        SideRow::Group(g) => {
                            let (alloc_rect, response) = ui
                                .allocate_exact_size(vec2(row_w, GROUP_H), Sense::click_and_drag());
                            app.group_row_rects.push((g.id, alloc_rect));
                            draw_group_row(app, ui, alloc_rect, g, &response, pal);
                        }
                        SideRow::Tab(info) => {
                            let (alloc_rect, response) =
                                ui.allocate_exact_size(vec2(row_w, ROW_H), Sense::click_and_drag());
                            let response = widgets::with_label(response, info.title.clone());
                            let is_active = info.id == active_id;
                            app.tab_row_centers.push((info.id, alloc_rect.center().y));
                            draw_tab_row(app, ui, alloc_rect, info, is_active, &response, pal);
                            if app.tabs.iter().all(|t| t.id != info.id) {
                                // Closing this row mutated the list; stop drawing stale rows.
                                break;
                            }
                        }
                    }
                }
                // New tab row, always after the last tab.
                let (nt_rect, nt_resp) = ui.allocate_exact_size(vec2(row_w, ROW_H), Sense::click());
                let nt_resp = widgets::with_label(nt_resp, i18n::tr("New tab"));
                if nt_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    ui.painter().rect_filled(
                        nt_rect.shrink2(vec2(0.0, 1.0)),
                        CornerRadius::same(8),
                        pal.hover,
                    );
                }
                widgets::draw_icon(
                    ui.painter(),
                    pos2(nt_rect.left() + 18.0, nt_rect.center().y),
                    14.0,
                    Icon::Plus,
                    pal.muted,
                );
                ui.painter().text(
                    pos2(nt_rect.left() + 36.0, nt_rect.center().y),
                    Align2::LEFT_CENTER,
                    i18n::tr("New tab"),
                    FontId::new(13.0, FontFamily::Proportional),
                    pal.muted,
                );
                if nt_resp.clicked() {
                    let ctx = ui.ctx().clone();
                    app.new_blank_tab(false, &ctx);
                }
            });
    }
    app.scroll_active_into_view = false;

    if !activity.is_empty() {
        draw_activity(ui, rect, bottom_bar_top - activity_h, &activity, pal);
    }

    // Drop a dragged tab wherever it was released.
    drop_dragged_tab(app, ui);
    drop_dragged_group(app, ui);

    // ---- Toast, just above the bottom icons. ----
    draw_toast(app, ui, rect, bottom_bar_top, pal);

    // ---- Bottom bar. ----
    widgets::hairline_h(ui, rect.left(), rect.right(), bottom_bar_top - 0.5, pal.hairline);
    let bar_center_y = bottom_bar_top + BOTTOM_BAR_H * 0.5;
    draw_bottom_bar(app, ui, rect, bar_center_y, pal);

    draw_context_menu(app, ui, rect, pal);
}

/// The right-click menu. It is drawn inside the column's own rect, never as a
/// free popup: a popup reaching over the page would be covered by the native
/// webview.
fn draw_context_menu(app: &mut App, ui: &mut Ui, side: Rect, pal: &Palette) {
    // The value is advanced even when closed, so each opening fades in.
    let open = app.context_menu.is_some();
    let t = crate::motion::eased(ui.ctx(), "menu_fade", open, crate::motion::FAST);
    let Some(menu) = app.context_menu else {
        return;
    };
    if let MenuTarget::Space(id) = menu.target {
        if app
            .renaming_space
            .as_ref()
            .map(|(r, _)| *r == id)
            .unwrap_or(false)
        {
            app.context_menu = None;
            return;
        }
    }
    let pinned = match menu.target {
        MenuTarget::Tab(id) => app
            .tab_index_by_id(id)
            .map(|i| app.tabs[i].pinned)
            .unwrap_or(false),
        MenuTarget::Space(_) | MenuTarget::Group(_) => false,
    };
    let grouped = match menu.target {
        MenuTarget::Tab(id) => app
            .tab_index_by_id(id)
            .map(|i| app.tabs[i].group.is_some())
            .unwrap_or(false),
        _ => false,
    };
    let nested = match menu.target {
        MenuTarget::Group(id) => app
            .groups
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.parent.is_some())
            .unwrap_or(false),
        _ => false,
    };
    let rows = context_rows(menu.target, pinned, app.spaces.len(), grouped, nested);
    let row_h = 27.0;
    let w = 196.0;
    let h = rows.len() as f32 * row_h + 12.0;
    let x = menu.pos.x.min(side.right() - w - 8.0).max(side.left() + 8.0);
    let y = menu.pos.y.min(side.bottom() - h - 8.0).max(side.top() + 8.0);
    let mut chosen: Option<CtxAct> = None;
    let area = egui::Area::new(egui::Id::unique("side_context_menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(x, y))
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(pal.ground)
                .stroke(Stroke::new(1.0, pal.hairline))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.set_width(w - 12.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.set_opacity(t);
                    for (act, label, keys) in &rows {
                        let (r, resp) =
                            ui.allocate_exact_size(vec2(w - 12.0, row_h), Sense::click());
                        let resp = widgets::with_label(resp, *label);
                        if resp.hovered() {
                            ui.painter()
                                .rect_filled(r, CornerRadius::same(3), pal.hover);
                        }
                        ui.painter().text(
                            pos2(r.left() + 8.0, r.center().y),
                            Align2::LEFT_CENTER,
                            *label,
                            FontId::new(12.0, FontFamily::Proportional),
                            pal.ink,
                        );
                        if !keys.is_empty() {
                            ui.painter().text(
                                pos2(r.right() - 8.0, r.center().y),
                                Align2::RIGHT_CENTER,
                                *keys,
                                FontId::new(10.5, FontFamily::Proportional),
                                pal.faint,
                            );
                        }
                        if resp.clicked() {
                            chosen = Some(*act);
                        }
                    }
                });
        });
    if let Some(act) = chosen {
        app.context_menu = None;
        run_ctx_action(app, act, menu.target, ui.ctx());
        return;
    }
    // A left click anywhere else puts it away.
    if ui.input(|i| i.pointer.primary_clicked()) {
        if let Some(p) = ui.ctx().pointer_interact_pos() {
            if !area.response.rect.contains(p) {
                app.context_menu = None;
            }
        }
    }
}

fn run_ctx_action(app: &mut App, act: CtxAct, target: MenuTarget, ctx: &egui::Context) {
    let tab_idx = match target {
        MenuTarget::Tab(id) => app.tab_index_by_id(id),
        MenuTarget::Space(_) | MenuTarget::Group(_) => None,
    };
    let group_id = match target {
        MenuTarget::Group(id) => Some(id),
        _ => None,
    };
    match act {
        CtxAct::NewTab => app.new_blank_tab(false, ctx),
        CtxAct::DuplicateTab => {
            if let Some(i) = tab_idx {
                app.duplicate_tab(i, ctx)
            }
        }
        CtxAct::TogglePin => {
            if let Some(i) = tab_idx {
                let pinned = app.tabs[i].pinned;
                app.set_pinned(i, !pinned);
            }
        }
        CtxAct::MoveSpace => {
            if let Some(i) = tab_idx {
                let current = app.space_index(app.tabs[i].space).unwrap_or(0);
                let next = app.spaces[(current + 1) % app.spaces.len()].id;
                app.move_tab_to_space(i, next);
            }
        }
        CtxAct::CloseTab => {
            if let Some(i) = tab_idx {
                app.close_tab(i, ctx)
            }
        }
        CtxAct::NewSpace => app.new_space(ctx),
        CtxAct::RenameSpace => {
            if let MenuTarget::Space(id) = target {
                let name = app.space_name(id).to_string();
                let field = egui::Id::unique("space_rename_input");
                ctx.memory_mut(|m| m.request_focus(field));
                widgets::select_all_text(ctx, field, &name);
                app.renaming_space = Some((id, name));
            }
        }
        CtxAct::CloseSpace => {
            if let MenuTarget::Space(id) = target {
                app.close_space(id, ctx)
            }
        }
        CtxAct::NewGroup => {
            if let Some(i) = tab_idx {
                let id = app.tabs[i].id;
                app.new_group_from_tab(id);
            }
        }
        CtxAct::RemoveGroup => {
            if let Some(i) = tab_idx {
                let id = app.tabs[i].id;
                app.set_tab_group(id, None);
            }
        }
        CtxAct::ToggleGroup => {
            if let Some(id) = group_id {
                app.toggle_group(id);
            }
        }
        CtxAct::RenameGroup => {
            if let Some(id) = group_id {
                let name = app.group_name(id).to_string();
                let field = egui::Id::unique("group_rename_input");
                ctx.memory_mut(|m| m.request_focus(field));
                widgets::select_all_text(ctx, field, &name);
                app.renaming_group = Some((id, name));
                app.group_rename_focus = true;
            }
        }
        CtxAct::GroupColor => {
            if let Some(id) = group_id {
                app.cycle_group_color(id);
            }
        }
        CtxAct::Ungroup => {
            if let Some(id) = group_id {
                app.ungroup(id);
            }
        }
        CtxAct::MoveOutGroup => {
            if let Some(id) = group_id {
                app.set_group_parent(id, None);
            }
        }
        CtxAct::NewWindow => {
            if let Some(i) = tab_idx {
                app.open_window_for_tab(i);
            }
        }
    }
}

fn drop_dragged_group(app: &mut App, ui: &Ui) {
    let Some(drag_id) = app.drag_group else {
        return;
    };
    let released = ui.input(|i| i.pointer.any_released() || !i.pointer.primary_down());
    if !released {
        return;
    }
    app.drag_group = None;
    let Some(pointer) = ui.ctx().pointer_interact_pos() else {
        return;
    };
    // Let go on another group's header: it goes inside.
    let rows = app.group_row_rects.clone();
    if let Some(target) = crate::app::space_drop_target(&rows, pointer) {
        if target != drag_id {
            app.set_group_parent(drag_id, Some(target));
        }
    }
}

fn drop_dragged_tab(app: &mut App, ui: &Ui) {
    let Some(drag_id) = app.drag_tab else {
        return;
    };
    let released = ui.input(|i| i.pointer.any_released() || !i.pointer.primary_down());
    if !released {
        return;
    }
    app.drag_tab = None;
    let Some(pointer) = ui.ctx().pointer_interact_pos() else {
        return;
    };
    // Let go over another window: that window takes the tab.
    if let Some(inner) = ui.ctx().input(|i| i.viewport().inner_rect) {
        let screen = pos2(inner.min.x + pointer.x, inner.min.y + pointer.y);
        if let Some(target) = app.window_at_screen(ui.ctx(), screen) {
            if target != app.drawing_window {
                app.move_tab_to_window(drag_id, target);
                return;
            }
        }
    }
    // Dropped on a workspace row: the tab moves into that workspace.
    let rows = app.space_row_rects.clone();
    if let Some(space_id) = crate::app::space_drop_target(&rows, pointer) {
        if let Some(from_idx) = app.tab_index_by_id(drag_id) {
            if app.tabs[from_idx].space != space_id {
                app.move_tab_to_space(from_idx, space_id);
                return;
            }
        }
    }
    // Dropped on a group header: the tab joins that group.
    let group_rows = app.group_row_rects.clone();
    if let Some(group_id) = crate::app::space_drop_target(&group_rows, pointer) {
        app.set_tab_group(drag_id, Some(group_id));
        return;
    }
    let py = pointer.y;
    let centers = app.tab_row_centers.clone();
    if centers.is_empty() || centers.iter().all(|(id, _)| *id != drag_id) {
        return;
    }
    let mut target = 0usize;
    let mut best = f32::INFINITY;
    for (i, (_, cy)) in centers.iter().enumerate() {
        let d = (cy - py).abs();
        if d < best {
            best = d;
            target = i;
        }
    }
    let target_id = centers.get(target).map(|(id, _)| *id).unwrap_or(drag_id);
    // A tab takes the group of the row it lands on, or leaves its own when
    // dropped among ungrouped tabs.
    let target_group = app
        .tab_index_by_id(target_id)
        .and_then(|i| app.tabs[i].group);
    let drag_group = app
        .tab_index_by_id(drag_id)
        .and_then(|i| app.tabs[i].group);
    if target_group != drag_group {
        app.set_tab_group(drag_id, target_group);
        if target_group.is_some() {
            // set_tab_group already placed it after the group's last tab.
            return;
        }
    }
    if let (Some(from_idx), Some(to_idx)) = (app.tab_index_by_id(drag_id), app.tab_index_by_id(target_id)) {
        if from_idx != to_idx && to_idx < app.tabs.len() {
            app.move_tab(drag_id, to_idx);
        }
    }
}

/// The rows of the activity list: pages still loading and downloads still
/// running, in that order, at most four.
fn activity_items(app: &App, pal: &Palette) -> Vec<(Icon, String, Color32)> {
    let mut out = Vec::new();
    for t in &app.tabs {
        if out.len() >= 4 {
            break;
        }
        for pane in &t.panes {
            if pane.loading && pane.webview.is_some() {
                let title = if pane.title.trim().is_empty() {
                    logic::title_from_url(&pane.url)
                } else {
                    pane.title.clone()
                };
                out.push((Icon::Globe, format!("{title} · loading"), pal.warning));
            }
        }
    }
    for d in app.downloads.iter().rev() {
        if out.len() >= 4 {
            break;
        }
        if !d.finished {
            out.push((Icon::Download, format!("{} · downloading", d.filename), pal.mauve));
        }
    }
    out
}

fn draw_activity(
    ui: &mut Ui,
    rect: Rect,
    top: f32,
    items: &[(Icon, String, Color32)],
    pal: &Palette,
) {
    let x0 = rect.left() + 14.0;
    let x1 = rect.right() - 12.0;
    ui.painter().text(
        pos2(x0, top + 8.0),
        Align2::LEFT_CENTER,
        i18n::tr("activity"),
        FontId::new(9.5, family_semibold()),
        pal.faint,
    );
    let font = FontId::new(11.0, FontFamily::Proportional);
    for (i, (icon, text, color)) in items.iter().enumerate() {
        let cy = top + 18.0 + 9.0 + i as f32 * 18.0;
        widgets::draw_icon(ui.painter(), pos2(x0 + 4.0, cy), 10.0, *icon, *color);
        let truncated = widgets::truncate_to_width(
            ui.painter(),
            text,
            &font,
            pal.muted,
            (x1 - x0 - 16.0).max(20.0),
        );
        ui.painter().text(
            pos2(x0 + 16.0, cy),
            Align2::LEFT_CENTER,
            truncated,
            font.clone(),
            pal.muted,
        );
    }
}

fn draw_tab_tile(painter: &egui::Painter, rect: Rect, tab: &crate::app::Tab, pal: &Palette) {
    let radius = CornerRadius::same(3);
    if tab.is_blank() {
        painter.rect_filled(rect, radius, pal.tile);
        widgets::draw_icon(painter, rect.center(), 11.0, Icon::Plus, pal.muted);
        return;
    }
    let tint = logic::site_tint(tab.url(), pal.dark);
    let tint = Color32::from_rgb(tint[0], tint[1], tint[2]);
    let fill = if pal.dark {
        theme::mix(pal.tile, tint, 0.32)
    } else {
        theme::mix(pal.ground, tint, 0.62)
    };
    painter.rect_filled(rect, radius, fill);
    if tab.private {
        widgets::draw_icon(painter, rect.center(), 12.0, Icon::Private, pal.ink);
    } else {
        let letter = logic::tab_letter(tab.title(), tab.url());
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            letter,
            FontId::new(11.5, family_semibold()),
            pal.ink,
        );
    }
}

fn draw_spinner(painter: &egui::Painter, center: Pos2, radius: f32, time: f64, color: Color32) {
    let start = (time * 4.0) as f32;
    let pts: Vec<Pos2> = (0..=14)
        .map(|i| {
            let a = start + i as f32 / 14.0 * std::f32::consts::TAU * 0.72;
            pos2(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect();
    painter.add(egui::Shape::line(pts, egui::Stroke::new(1.5, color)));
}

/// A group's header: a chevron, a colour dot, its name (double-click to
/// rename) and how many tabs it holds. A right click opens its menu.
fn draw_group_row(
    app: &mut App,
    ui: &mut Ui,
    alloc_rect: Rect,
    g: &GroupRow,
    response: &egui::Response,
    pal: &Palette,
) {
    let row = alloc_rect.shrink2(vec2(0.0, 1.0));
    if response.hovered() {
        ui.painter()
            .rect_filled(row, CornerRadius::same(3), pal.hover);
    }
    if response.secondary_clicked() {
        if let Some(p) = ui.ctx().pointer_interact_pos() {
            app.context_menu = Some(ContextMenu {
                target: MenuTarget::Group(g.id),
                pos: p,
            });
        }
    }
    // Dragging a header nests it in the group it is let go on.
    if response.drag_started() {
        app.drag_group = Some(g.id);
    }
    // A click folds or unfolds; a double click renames instead.
    if app.renaming_group.as_ref().map(|(id, _)| *id) != Some(g.id) {
        if response.double_clicked() {
            let field = egui::Id::unique("group_rename_input");
            ui.ctx().memory_mut(|m| m.request_focus(field));
            widgets::select_all_text(ui.ctx(), field, &g.name);
            app.renaming_group = Some((g.id, g.name.clone()));
            app.group_rename_focus = true;
        } else if response.clicked() {
            app.toggle_group(g.id);
        }
    }

    let cy = row.center().y;
    let shift = g.depth as f32 * 10.0;
    let chevron_x = row.left() + 15.0 + shift;
    let pts = if g.collapsed {
        vec![
            pos2(chevron_x - 2.5, cy - 4.0),
            pos2(chevron_x - 2.5, cy + 4.0),
            pos2(chevron_x + 3.0, cy),
        ]
    } else {
        vec![
            pos2(chevron_x - 4.0, cy - 2.0),
            pos2(chevron_x + 4.0, cy - 2.0),
            pos2(chevron_x, cy + 3.0),
        ]
    };
    ui.painter()
        .add(egui::Shape::convex_polygon(pts, pal.muted, Stroke::NONE));
    let tint = group_color(pal, g.color);
    ui.painter()
        .circle_filled(pos2(row.left() + 27.0 + shift, cy), 3.0, tint);

    let name_left = row.left() + 34.0 + shift;
    let count_right = row.right() - 12.0;
    let mut commit = false;
    {
        let renaming = app.renaming_group.as_mut().filter(|(id, _)| *id == g.id);
        if let Some((_, text)) = renaming {
            let edit_rect = Rect::from_min_max(
                pos2(name_left, row.top() + 1.0),
                pos2(count_right - 18.0, row.bottom() - 1.0),
            );
            let mut child = widgets::child_ui(ui, edit_rect, Layout::left_to_right(Align::Center));
            let id = egui::Id::unique("group_rename_input");
            let _ = egui::TextEdit::singleline(text)
                .id(id)
                .frame(egui::Frame::NONE)
                .font(FontId::new(11.5, FontFamily::Proportional))
                .text_color(pal.ink)
                .margin(egui::Margin::symmetric(2, 0))
                .show(&mut child);
            // The field only exists now: take the keyboard once it has drawn.
            if app.group_rename_focus {
                child.ctx().memory_mut(|m| m.request_focus(id));
                app.group_rename_focus = false;
            }
            if child
                .ctx()
                .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
            {
                commit = true;
            }
        } else {
            let font = FontId::new(11.5, family_semibold());
            let color = if g.collapsed { pal.muted } else { pal.ink };
            let name = widgets::truncate_to_width(
                ui.painter(),
                &g.name,
                &font,
                color,
                (count_right - 18.0 - name_left).max(10.0),
            );
            ui.painter().text(
                pos2(name_left, cy),
                Align2::LEFT_CENTER,
                name,
                font,
                color,
            );
            ui.painter().text(
                pos2(count_right, cy),
                Align2::RIGHT_CENTER,
                g.count.to_string(),
                FontId::new(10.0, FontFamily::Proportional),
                pal.faint,
            );
        }
    }
    if commit {
        if let Some((id, text)) = app.renaming_group.take() {
            crate::app::apply_group_name(&mut app.groups, id, &text);
            app.session_dirty = true;
        }
    }
}

fn draw_tab_row(
    app: &mut App,
    ui: &mut Ui,
    alloc_rect: Rect,
    info: &RowInfo,
    is_active: bool,
    response: &egui::Response,
    pal: &Palette,
) {
    let row = alloc_rect.shrink2(vec2(0.0, 1.0));
    let hovered = response.hovered();
    let dragging = app.drag_tab == Some(info.id);
    if is_active {
        ui.painter().rect_filled(row, CornerRadius::same(3), pal.wash);
        let bar = Rect::from_min_size(
            pos2(row.left(), row.top() + 4.0),
            vec2(2.0, row.height() - 8.0),
        );
        ui.painter().rect_filled(bar, CornerRadius::same(1), pal.accent);
    } else if hovered || dragging {
        ui.painter().rect_filled(row, CornerRadius::same(3), pal.hover);
    }
    if hovered {
        ui.ctx().set_cursor_icon(if dragging {
            CursorIcon::Grabbing
        } else {
            CursorIcon::PointingHand
        });
    }
    if response.drag_started() {
        app.drag_tab = Some(info.id);
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    if response.secondary_clicked() {
        if let Some(p) = ui.ctx().pointer_interact_pos() {
            app.context_menu = Some(ContextMenu {
                target: MenuTarget::Tab(info.id),
                pos: p,
            });
        }
    }

    // A grouped tab is indented by its group's depth and wears the group's
    // colour.
    let indent = info.depth as f32 * 10.0;
    if let Some(tint) = info.group_color {
        let bar = Rect::from_min_size(
            pos2(row.left() + 7.0, row.center().y - 6.0),
            vec2(2.0, 12.0),
        );
        ui.painter().rect_filled(bar, CornerRadius::same(1), tint);
    }

    // herdr's rows lead with the workspace number; the live one is in the
    // accent colour, the rest recede.
    ui.painter().text(
        pos2(row.left() + 30.0 + indent, row.center().y),
        Align2::RIGHT_CENTER,
        info.number.to_string(),
        FontId::new(11.5, family_semibold()),
        if is_active { pal.accent } else { pal.faint },
    );

    let show_close = is_active || hovered || dragging;
    let close_rect = Rect::from_center_size(
        pos2(row.right() - 16.0, row.center().y),
        vec2(24.0, 24.0),
    );
    let icons_left = if show_close {
        close_rect.left()
    } else {
        row.right() - 4.0
    };

    let text_left = row.left() + 40.0 + indent;
    let mut text_right = icons_left - 4.0;
    if info.loading {
        let spinner_x = icons_left - 9.0;
        draw_spinner(
            ui.painter(),
            pos2(spinner_x, row.center().y),
            4.5,
            ui.input(|i| i.time),
            pal.warning,
        );
        text_right -= 18.0;
    } else if info.private {
        widgets::draw_icon(
            ui.painter(),
            pos2(icons_left - 9.0, row.center().y),
            12.0,
            Icon::Private,
            pal.mauve,
        );
        text_right -= 18.0;
    }
    if info.pane_count > 1 {
        let badge = Rect::from_center_size(
            pos2(text_right - 10.0, row.center().y),
            vec2(19.0, 14.0),
        );
        ui.painter().rect_stroke(
            badge,
            CornerRadius::same(3),
            Stroke::new(1.0, pal.hairline),
            StrokeKind::Inside,
        );
        ui.painter().text(
            badge.center(),
            Align2::CENTER_CENTER,
            info.pane_count.to_string(),
            FontId::new(9.5, family_semibold()),
            pal.muted,
        );
        text_right -= 25.0;
    }
    // The sound mark keeps its own slice of the row.
    let mark = crate::app::audio_mark(info.playing_audio, info.muted);
    let mark_rect = if mark == crate::app::AudioMark::None {
        None
    } else {
        let r = Rect::from_center_size(pos2(text_right - 8.0, row.center().y), vec2(18.0, 18.0));
        text_right -= 22.0;
        Some(r)
    };

    let font = if is_active {
        FontId::new(13.0, family_semibold())
    } else {
        FontId::new(13.0, FontFamily::Proportional)
    };
    let color = if is_active { pal.ink } else { pal.muted };
    let title = widgets::truncate_to_width(
        ui.painter(),
        &info.title,
        &font,
        color,
        (text_right - text_left).max(10.0),
    );
    ui.painter().text(
        pos2(text_left, row.center().y),
        Align2::LEFT_CENTER,
        title,
        font,
        color,
    );

    if let Some(mark_rect) = mark_rect {
        let hit = widgets::hit_button(ui, mark_rect, ("tab_mute", info.id), true);
        if hit.hovered() {
            ui.painter()
                .rect_filled(mark_rect, CornerRadius::same(3), pal.hover);
        }
        let (icon, color) = match mark {
            crate::app::AudioMark::Muted => (Icon::SpeakerMuted, pal.faint),
            _ => (Icon::Speaker, pal.mauve),
        };
        widgets::draw_icon(
            ui.painter(),
            mark_rect.center(),
            12.0,
            icon,
            if hit.hovered() { pal.ink } else { color },
        );
        let tip = if info.muted { "Unmute tab" } else { "Mute tab" };
        let hit = widgets::with_label(hit.on_hover_text(i18n::tr(tip)), i18n::tr(tip));
        if hit.clicked() {
            let ctx = ui.ctx().clone();
            if let Some(idx) = app.tab_index_by_id(info.id) {
                app.set_tab_muted(idx, !info.muted, &ctx);
            }
            return;
        }
    }

    // The whole row is the click target; the close button is layered above.
    let pointer_in_close = ui
        .ctx()
        .pointer_interact_pos()
        .map(|p| close_rect.contains(p))
        .unwrap_or(false);
    if response.clicked() && !pointer_in_close {
        let ctx = ui.ctx().clone();
        if let Some(idx) = app.tab_index_by_id(info.id) {
            app.activate_tab(idx, &ctx);
        }
        return;
    }

    if show_close {
        let close_hit = widgets::hit_button(ui, close_rect, ("tab_close", info.id), true);
        if close_hit.hovered() {
            ui.painter()
                .rect_filled(close_rect, CornerRadius::same(6), pal.hover);
        }
        widgets::draw_icon(
            ui.painter(),
            close_rect.center(),
            12.0,
            Icon::Close,
            if close_hit.hovered() { pal.ink } else { pal.muted },
        );
        let close_hit = widgets::with_label(close_hit.on_hover_text(i18n::tr("Close tab")), i18n::tr("Close tab"));
        if close_hit.clicked() {
            let ctx = ui.ctx().clone();
            if let Some(idx) = app.tab_index_by_id(info.id) {
                app.close_tab(idx, &ctx);
            }
        }
    }
}

fn side_icon(
    ui: &mut Ui,
    center: Pos2,
    salt: &'static str,
    icon: Icon,
    active: bool,
    pal: &Palette,
    tooltip: &str,
) -> egui::Response {
    let r = Rect::from_center_size(center, vec2(30.0, 30.0));
    let hit = widgets::hit_button(ui, r, salt, true);
    if active {
        ui.painter()
            .rect_filled(r, CornerRadius::same(8), pal.wash);
    } else if hit.hovered() {
        ui.painter()
            .rect_filled(r, CornerRadius::same(8), pal.hover);
    }
    widgets::draw_icon(
        ui.painter(),
        center,
        16.5,
        icon,
        if active || hit.hovered() { pal.ink } else { pal.muted },
    );
    widgets::with_label(hit.on_hover_text(tooltip), tooltip)
}

fn draw_bottom_bar(app: &mut App, ui: &mut Ui, rect: Rect, cy: f32, pal: &Palette) {
    let menu_center = pos2(rect.left() + 28.0, cy);
    let menu_hit = side_icon(
        ui,
        menu_center,
        "side_menu",
        Icon::Menu,
        app.panel == Panel::Menu,
        pal,
        i18n::tr("Menu"),
    );
    if menu_hit.clicked() {
        let ctx = ui.ctx().clone();
        app.toggle_panel(Panel::Menu, &ctx);
    }

    // Settings, Downloads, History, Bookmarks from the right edge inward.
    let slots = [
        ("side_settings", 0usize),
        ("side_downloads", 1),
        ("side_history", 2),
        ("side_bookmarks", 3),
        ("side_extensions", 4),
    ];
    let mut clicked: Option<Panel> = None;
    for (salt, slot) in slots {
        let cx = rect.right() - 26.0 - slot as f32 * 33.0;
        let center = pos2(cx, cy);
        let active = match salt {
            "side_settings" => app.panel == Panel::Settings,
            "side_downloads" => app.panel == Panel::Downloads,
            "side_history" => app.panel == Panel::History,
            "side_bookmarks" => app.panel == Panel::Bookmarks,
            "side_extensions" => app.panel == Panel::Extensions,
            _ => false,
        };
        let (icon, tip, panel) = match salt {
            "side_settings" => (Icon::Settings, i18n::tr("Settings (Ctrl+,)"), Panel::Settings),
            "side_downloads" => (Icon::Download, i18n::tr("Downloads (Ctrl+J)"), Panel::Downloads),
            "side_history" => (Icon::History, i18n::tr("History (Ctrl+H)"), Panel::History),
            "side_extensions" => (Icon::Puzzle, i18n::tr("Extensions"), Panel::Extensions),
            _ => (
                if app.is_current_bookmarked() {
                    Icon::BookmarkFilled
                } else {
                    Icon::Bookmark
                },
                i18n::tr("Bookmarks"),
                Panel::Bookmarks,
            ),
        };
        let hit = side_icon(ui, center, salt, icon, active, pal, tip);
        if hit.clicked() {
            clicked = Some(panel);
        }
    }
    if let Some(panel) = clicked {
        let ctx = ui.ctx().clone();
        app.toggle_panel(panel, &ctx);
    }
}

fn draw_toast(app: &mut App, ui: &mut Ui, rect: Rect, bottom_bar_top: f32, pal: &Palette) {
    let Some(toast) = app.toast.clone() else {
        return;
    };
    // It fades in and out rather than appearing and vanishing.
    let age = toast.born.elapsed().as_secs_f32();
    let left = toast
        .until
        .saturating_duration_since(std::time::Instant::now())
        .as_secs_f32();
    let alpha = crate::motion::toast_alpha(age, left);
    let ink = pal.ink.gamma_multiply(alpha);
    let on_ink = pal.on_ink.gamma_multiply(alpha);
    let font = FontId::new(12.0, FontFamily::Proportional);
    let max_text_w = rect.width() - 20.0 - 34.0;
    let lines = widgets::wrap_text(ui.painter(), &toast.text, &font, on_ink, max_text_w);
    let lines = if lines.is_empty() {
        vec![String::new()]
    } else {
        lines
    };
    let line_h = 16.0;
    let h = lines.len() as f32 * line_h + 20.0;
    let toast_rect = Rect::from_min_max(
        pos2(rect.left() + 10.0, bottom_bar_top - 10.0 - h),
        pos2(rect.right() - 10.0, bottom_bar_top - 10.0),
    );
    let hit = widgets::hit_button(ui, toast_rect, "toast", true);
    ui.painter()
        .rect_filled(toast_rect, CornerRadius::same(10), ink);
    widgets::draw_icon(
        ui.painter(),
        pos2(toast_rect.left() + 18.0, toast_rect.top() + 18.0),
        14.0,
        toast.icon,
        on_ink,
    );
    let mut ty = toast_rect.top() + 10.0 + line_h * 0.5;
    for line in &lines {
        ui.painter().text(
            pos2(toast_rect.left() + 32.0, ty),
            Align2::LEFT_CENTER,
            line,
            font.clone(),
            on_ink,
        );
        ty += line_h;
    }
    if hit.clicked() {
        app.toast = None;
    }
}

/// The thin strip across the top when the column is folded away. It keeps the
/// window draggable and its buttons reachable, and shows the live tab's title.
pub fn draw_collapsed(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    ui.painter().rect_filled(rect, 0, pal.frame);
    let cy = rect.center().y;

    // The folded column keeps a boxed mark: the logo is the way back in.
    let logo_rect = Rect::from_center_size(pos2(rect.left() + 24.0, cy), vec2(28.0, 28.0));
    let logo_hit = widgets::hit_button(ui, logo_rect, "rail_logo", true);
    ui.painter().rect_filled(
        logo_rect,
        CornerRadius::same(6),
        if logo_hit.hovered() { pal.hover } else { pal.wash },
    );
    ui.painter().rect_stroke(
        logo_rect,
        CornerRadius::same(6),
        Stroke::new(
            1.0,
            if logo_hit.hovered() { pal.accent } else { pal.hairline },
        ),
        StrokeKind::Inside,
    );
    widgets::draw_app_logo(
        ui.painter(),
        logo_rect.center(),
        17.0,
        app.logo.as_ref(),
        if logo_hit.hovered() { pal.ink } else { pal.muted },
    );
    let logo_hit = logo_hit.on_hover_text(i18n::tr("Show the column (Tab)"));
    if logo_hit.clicked() {
        let ctx = ui.ctx().clone();
        app.toggle_column(&ctx);
    }

    // Nothing else lives here: the strip is the mark, the name and the page.
    let drag_rect = Rect::from_min_max(
        pos2(rect.left() + 44.0, rect.top()),
        pos2(rect.right(), rect.bottom()),
    );
    drag_title_area(app, ui, drag_rect, "rail_title_drag");

    // The name beside the mark, then the page it is on.
    let text_left = rect.left() + 48.0;
    ui.painter().text(
        pos2(text_left, cy),
        Align2::LEFT_CENTER,
        "INZONE",
        FontId::new(12.5, family_semibold()),
        pal.ink,
    );
    let page_left = text_left + 62.0;
    let text_right = rect.right() - 12.0;
    if let Some(toast) = app.toast.clone() {
        let pill = Rect::from_min_max(
            pos2(page_left, cy - 13.0),
            pos2(text_right.min(page_left + 460.0), cy + 13.0),
        );
        let hit = widgets::hit_button(ui, pill, "rail_toast", true);
        if pill.width() > 40.0 {
            ui.painter().rect_filled(pill, CornerRadius::same(8), pal.ink);
            widgets::draw_icon(
                ui.painter(),
                pos2(pill.left() + 14.0, cy),
                12.0,
                toast.icon,
                pal.on_ink,
            );
            let font = FontId::new(12.0, FontFamily::Proportional);
            let text = widgets::truncate_to_width(
                ui.painter(),
                &toast.text,
                &font,
                pal.on_ink,
                pill.width() - 34.0,
            );
            ui.painter().text(
                pos2(pill.left() + 26.0, cy),
                Align2::LEFT_CENTER,
                text,
                font,
                pal.on_ink,
            );
        }
        if hit.clicked() {
            app.toast = None;
        }
    } else {
        let title = app
            .tabs
            .get(app.active)
            .map(|t| {
                if t.is_blank() {
                    i18n::tr("New Tab").to_string()
                } else {
                    t.title().to_string()
                }
            })
            .unwrap_or_else(|| "INZONE".into());
        let font = FontId::new(12.5, FontFamily::Proportional);
        let text = widgets::truncate_to_width(
            ui.painter(),
            &title,
            &font,
            pal.muted,
            (text_right - page_left).max(10.0),
        );
        ui.painter().text(
            pos2(page_left, cy),
            Align2::LEFT_CENTER,
            text,
            font,
            pal.muted,
        );
    }
}
