//! The panels that take the page's place while open: menu, bookmarks, history,
//! downloads, what is hidden here, and settings. All of them are drawn by egui
//! beside the column, so they never sit under a native webview.

use chrono::{DateTime, Days, Local};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Rect, ScrollArea,
    Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::app::{APP_NAME, App, Panel, VERSION};
use crate::i18n::{self, Lang};
use crate::logic::SearchEngine;
use crate::store::{ReaderSize, ReaderWidth, ThemePref};
use crate::theme::{self, Palette, family_semibold};
use crate::widgets::{self, FieldLook, Icon};

const PAD_X: f32 = 40.0;
const SEARCH_H: f32 = 36.0;

// ----------------------------------------------------------------------
// Shared pieces
// ----------------------------------------------------------------------

fn panel_header(
    app: &mut App,
    ui: &mut Ui,
    x: f32,
    y: f32,
    close_right: f32,
    title: &str,
    subtitle: &str,
    pal: &Palette,
) -> f32 {
    let ctx = ui.ctx().clone();
    let title = i18n::tr_any(title);
    let subtitle = i18n::tr_any(subtitle);
    ui.painter().text(
        pos2(x, y + 36.0),
        Align2::LEFT_CENTER,
        title,
        FontId::new(23.0, family_semibold()),
        pal.ink,
    );
    if !subtitle.is_empty() {
        let font = FontId::new(12.5, FontFamily::Proportional);
        let max_w = (close_right - 48.0 - x).max(40.0);
        let text = widgets::truncate_to_width(ui.painter(), subtitle, &font, pal.muted, max_w);
        ui.painter().text(
            pos2(x, y + 62.0),
            Align2::LEFT_CENTER,
            text,
            font,
            pal.muted,
        );
    }
    let close_rect = Rect::from_center_size(pos2(close_right - 34.0, y + 36.0), vec2(34.0, 34.0));
    let hit = widgets::hit_button(ui, close_rect, "panel_close", true);
    if hit.hovered() {
        ui.painter()
            .rect_filled(close_rect, CornerRadius::same(8), pal.hover);
    }
    widgets::draw_icon(
        ui.painter(),
        close_rect.center(),
        15.0,
        Icon::Close,
        if hit.hovered() { pal.ink } else { pal.muted },
    );
    let hit = hit.on_hover_text(i18n::tr("Close (Esc)"));
    if hit.clicked() {
        app.close_panel(&ctx);
    }
    y + 92.0
}

struct SearchOut {
    enter: bool,
}

fn search_box(
    ui: &mut Ui,
    rect: Rect,
    pal: &Palette,
    query: &mut String,
    hint: &'static str,
    focus_pending: &mut bool,
) -> SearchOut {
    let ctx = ui.ctx().clone();
    let id = egui::Id::unique("panel_query_input");
    if *focus_pending {
        ctx.memory_mut(|m| m.request_focus(id));
        *focus_pending = false;
    }
    let focused = ctx.memory(|m| m.has_focus(id));
    // Return first: the text edit would consume it itself.
    let enter = focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    let look = FieldLook {
        bg: pal.ground,
        border: pal.hairline,
        border_hover: theme::mix(pal.hairline, pal.ink, 0.30),
        text: pal.ink,
        hint: pal.faint,
        corner: 4,
        inner_pad_left: 14.0,
        inner_pad_right: 12.0,
    };
    let (_resp, _output) = widgets::text_field_id(
        ui,
        id,
        rect,
        query,
        i18n::tr(hint),
        &look,
        Some(Icon::Search),
        focused,
    );
    SearchOut { enter }
}

fn tokens_of(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split_whitespace()
        .map(|s| s.to_string())
        .collect()
}

fn matches_tokens(hay: &str, tokens: &[String]) -> bool {
    crate::logic::text_matches_tokens(hay, tokens)
}

fn list_body_ui<'a>(ui: &'a mut Ui, rect: Rect, top: f32, bottom_pad: f32) -> (Ui, Rect) {
    let body_rect = Rect::from_min_max(
        pos2(rect.left() + PAD_X, top),
        pos2(rect.right() - PAD_X, rect.bottom() - bottom_pad),
    );
    let body = widgets::child_ui(ui, body_rect, Layout::top_down(Align::Min));
    (body, body_rect)
}

fn draw_empty(ui: &mut Ui, rect: Rect, icon: Icon, title: &'static str, body: &'static str, pal: &Palette) {
    let title = i18n::tr(title);
    let body = i18n::tr(body);
    let cx = rect.center().x;
    let cy = rect.top() + (rect.height() * 0.40).max(120.0);
    widgets::draw_icon(ui.painter(), pos2(cx, cy - 46.0), 30.0, icon, pal.faint);
    ui.painter().text(
        pos2(cx, cy - 8.0),
        Align2::CENTER_CENTER,
        title,
        FontId::new(15.0, family_semibold()),
        pal.ink,
    );
    let font = FontId::new(12.5, FontFamily::Proportional);
    let lines = widgets::wrap_text(ui.painter(), body, &font, pal.muted, 360.0);
    let mut y = cy + 16.0;
    for line in lines {
        ui.painter().text(
            pos2(cx, y),
            Align2::CENTER_CENTER,
            line,
            font.clone(),
            pal.muted,
        );
        y += 18.0;
    }
}

fn fmt_dt(ts: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp(ts, 0).map(|d| d.with_timezone(&Local))
}

fn date_group(ts: i64) -> String {
    let Some(dt) = fmt_dt(ts) else {
        return i18n::tr("Earlier").into();
    };
    let today = Local::now().date_naive();
    let date = dt.date_naive();
    if date == today {
        i18n::tr("Today").into()
    } else if today.checked_sub_days(Days::new(1)) == Some(date) {
        i18n::tr("Yesterday").into()
    } else {
        dt.format("%b %-d, %Y").to_string()
    }
}

fn time_short(ts: i64) -> String {
    fmt_dt(ts)
        .map(|d| d.format("%H:%M").to_string())
        .unwrap_or_default()
}

fn time_full(ts: i64) -> String {
    fmt_dt(ts)
        .map(|d| d.format("%b %-d, %H:%M").to_string())
        .unwrap_or_default()
}

// ----------------------------------------------------------------------
// Dispatcher
// ----------------------------------------------------------------------

pub fn draw(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    match app.panel {
        Panel::Menu => draw_menu(app, ui, rect, pal),
        Panel::Bookmarks => draw_bookmarks(app, ui, rect, pal),
        Panel::History => draw_history(app, ui, rect, pal),
        Panel::Downloads => draw_downloads(app, ui, rect, pal),
        Panel::HiddenHere => draw_hidden(app, ui, rect, pal),
        Panel::Extensions => draw_extensions(app, ui, rect, pal),
        Panel::Settings => draw_settings(app, ui, rect, pal),
        Panel::None => {}
    }
}

// ----------------------------------------------------------------------
// Menu
// ----------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuAct {
    NewTab,
    NewPrivate,
    Back,
    Forward,
    Reload,
    Find,
    Reading,
    FloatVideo,
    Hide,
    HiddenHere,
    Bookmark,
    Pin,
    Duplicate,
    CloseTab,
    BookmarksPanel,
    HistoryPanel,
    DownloadsPanel,
    ExtensionsPanel,
    SettingsPanel,
    OpenDownloadsFolder,
}

struct MenuRow {
    icon: Icon,
    label: String,
    shortcut: &'static str,
    enabled: bool,
    act: MenuAct,
    sep_after: bool,
}

fn draw_menu(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    let inner_w = (rect.width() - PAD_X * 2.0).min(620.0);
    let x0 = rect.center().x - inner_w * 0.5;
    let close_right = rect.right() - PAD_X;
    let header_bottom = panel_header(
        app,
        ui,
        x0,
        rect.top() + 6.0,
        close_right,
        "Menu",
        "Commands for the window and the page in front",
        pal,
    );

    let has_page = !app.is_blank_active();
    let can_back = app.can_go_back();
    let can_forward = app.can_go_forward();
    let reading = app.tabs[app.active].focused().reading;
    let bookmarked = app.is_current_bookmarked();
    let pinned = app.tabs[app.active].pinned;

    let rows = vec![
        MenuRow { icon: Icon::Plus, label: i18n::tr("New tab").into(), shortcut: "Ctrl+T", enabled: true, act: MenuAct::NewTab, sep_after: false },
        MenuRow { icon: Icon::Private, label: i18n::tr("New private tab").into(), shortcut: "Ctrl+Shift+N", enabled: true, act: MenuAct::NewPrivate, sep_after: true },
        MenuRow { icon: Icon::Back, label: i18n::tr("Back").into(), shortcut: "Alt+←", enabled: can_back, act: MenuAct::Back, sep_after: false },
        MenuRow { icon: Icon::Forward, label: i18n::tr("Forward").into(), shortcut: "Alt+→", enabled: can_forward, act: MenuAct::Forward, sep_after: false },
        MenuRow { icon: Icon::Search, label: i18n::tr("Reload").into(), shortcut: "Ctrl+R", enabled: has_page, act: MenuAct::Reload, sep_after: false },
        MenuRow { icon: Icon::Search, label: i18n::tr("Find in page").into(), shortcut: "Ctrl+F", enabled: has_page, act: MenuAct::Find, sep_after: false },
        MenuRow { icon: Icon::Reader, label: if reading { i18n::tr("Exit reading mode").into() } else { i18n::tr("Reading mode").into() }, shortcut: "Ctrl+Shift+R", enabled: has_page, act: MenuAct::Reading, sep_after: false },
        MenuRow { icon: Icon::External, label: i18n::tr("Float the video").into(), shortcut: "Ctrl+Shift+P", enabled: has_page, act: MenuAct::FloatVideo, sep_after: false },
        MenuRow { icon: Icon::Hide, label: i18n::tr("Hide something").into(), shortcut: "Ctrl+Shift+H", enabled: has_page, act: MenuAct::Hide, sep_after: false },
        MenuRow { icon: Icon::Shield, label: i18n::tr("What is hidden here").into(), shortcut: "Ctrl+Shift+U", enabled: has_page, act: MenuAct::HiddenHere, sep_after: true },
        MenuRow { icon: if bookmarked { Icon::BookmarkFilled } else { Icon::Bookmark }, label: if bookmarked { i18n::tr("Remove bookmark").into() } else { i18n::tr("Bookmark this page").into() }, shortcut: "Ctrl+B", enabled: has_page, act: MenuAct::Bookmark, sep_after: false },
        MenuRow { icon: Icon::Tab, label: if pinned { i18n::tr("Unpin tab").into() } else { i18n::tr("Pin tab").into() }, shortcut: "", enabled: has_page, act: MenuAct::Pin, sep_after: false },
        MenuRow { icon: Icon::Copy, label: i18n::tr("Duplicate tab").into(), shortcut: "Ctrl+D", enabled: has_page, act: MenuAct::Duplicate, sep_after: false },
        MenuRow { icon: Icon::Close, label: i18n::tr("Close tab").into(), shortcut: "Ctrl+W", enabled: true, act: MenuAct::CloseTab, sep_after: true },
        MenuRow { icon: Icon::Bookmark, label: i18n::tr("Bookmarks").into(), shortcut: "", enabled: true, act: MenuAct::BookmarksPanel, sep_after: false },
        MenuRow { icon: Icon::History, label: i18n::tr("History").into(), shortcut: "Ctrl+H", enabled: true, act: MenuAct::HistoryPanel, sep_after: false },
        MenuRow { icon: Icon::Download, label: i18n::tr("Downloads").into(), shortcut: "Ctrl+J", enabled: true, act: MenuAct::DownloadsPanel, sep_after: false },
        MenuRow { icon: Icon::Puzzle, label: i18n::tr("Extensions").into(), shortcut: "", enabled: true, act: MenuAct::ExtensionsPanel, sep_after: false },
        MenuRow { icon: Icon::Settings, label: i18n::tr("Settings").into(), shortcut: "Ctrl+,", enabled: true, act: MenuAct::SettingsPanel, sep_after: true },
        MenuRow { icon: Icon::Folder, label: i18n::tr("Open downloads folder").into(), shortcut: "", enabled: true, act: MenuAct::OpenDownloadsFolder, sep_after: false },
    ];

    let body_rect = Rect::from_min_max(
        pos2(x0, header_bottom),
        pos2(x0 + inner_w, rect.bottom() - 14.0),
    );
    let mut body = widgets::child_ui(ui, body_rect, Layout::top_down(Align::Min));
    body.spacing_mut().item_spacing.y = 0.0;
    let mut chosen: Option<MenuAct> = None;

    ScrollArea::vertical()
        .id_salt("menu_scroll")
        .max_height(body_rect.height())
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(&mut body, |ui| {
            for row in &rows {
                let row_w = ui.available_width().max(120.0);
                let (alloc, _) = ui.allocate_exact_size(vec2(row_w, 36.0), Sense::hover());
                let r = alloc.shrink2(vec2(0.0, 1.0));
                let hit = widgets::hit_button(ui, r, ("menu_row", row.act as u8), row.enabled);
                if row.enabled && hit.hovered() {
                    ui.painter()
                        .rect_filled(r, CornerRadius::same(8), pal.wash);
                }
                let color = if row.enabled {
                    if hit.hovered() { pal.ink } else { pal.muted }
                } else {
                    pal.faint
                };
                widgets::draw_icon(
                    ui.painter(),
                    pos2(r.left() + 20.0, r.center().y),
                    17.0,
                    row.icon,
                    color,
                );
                ui.painter().text(
                    pos2(r.left() + 44.0, r.center().y),
                    Align2::LEFT_CENTER,
                    &row.label,
                    FontId::new(13.5, FontFamily::Proportional),
                    if row.enabled { pal.ink } else { pal.faint },
                );
                if !row.shortcut.is_empty() {
                    ui.painter().text(
                        pos2(r.right() - 12.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        row.shortcut,
                        FontId::new(11.5, FontFamily::Proportional),
                        if row.enabled { pal.muted } else { pal.faint },
                    );
                }
                if hit.clicked() && row.enabled {
                    chosen = Some(row.act);
                }
                if row.sep_after {
                    let (sep_alloc, _) = ui.allocate_exact_size(vec2(row_w, 11.0), Sense::hover());
                    let sy = sep_alloc.center().y;
                    ui.painter().line_segment(
                        [pos2(sep_alloc.left() + 6.0, sy), pos2(sep_alloc.right() - 6.0, sy)],
                        Stroke::new(1.0, pal.hairline),
                    );
                }
            }
            let _ = ui.allocate_exact_size(vec2(ui.available_width().max(120.0), 14.0), Sense::hover());
        });

    if let Some(act) = chosen {
        run_menu_action(app, act, ui.ctx());
    }
}

fn run_menu_action(app: &mut App, act: MenuAct, ctx: &egui::Context) {
    match act {
        MenuAct::NewTab => app.new_blank_tab(false, ctx),
        MenuAct::NewPrivate => app.new_blank_tab(true, ctx),
        MenuAct::Back => {
            app.close_panel(ctx);
            app.go_back(ctx);
        }
        MenuAct::Forward => {
            app.close_panel(ctx);
            app.go_forward(ctx);
        }
        MenuAct::Reload => {
            app.close_panel(ctx);
            app.reload_active(false, ctx);
        }
        MenuAct::Find => {
            app.close_panel(ctx);
            app.open_find(ctx);
        }
        MenuAct::Reading => {
            app.close_panel(ctx);
            app.toggle_reader(ctx);
        }
        MenuAct::FloatVideo => {
            app.close_panel(ctx);
            app.float_video(ctx);
        }
        MenuAct::Hide => {
            app.close_panel(ctx);
            app.start_hide_mode(ctx);
        }
        MenuAct::HiddenHere => app.open_panel(Panel::HiddenHere, ctx),
        MenuAct::Bookmark => {
            app.close_panel(ctx);
            app.toggle_bookmark_current(ctx);
        }
        MenuAct::Pin => {
            let cur = app.tabs[app.active].pinned;
            app.set_pinned(app.active, !cur);
            app.close_panel(ctx);
        }
        MenuAct::Duplicate => {
            let idx = app.active;
            app.close_panel(ctx);
            app.duplicate_tab(idx, ctx);
        }
        MenuAct::CloseTab => {
            let idx = app.active;
            app.close_tab(idx, ctx);
        }
        MenuAct::BookmarksPanel => app.open_panel(Panel::Bookmarks, ctx),
        MenuAct::HistoryPanel => app.open_panel(Panel::History, ctx),
        MenuAct::DownloadsPanel => app.open_panel(Panel::Downloads, ctx),
        MenuAct::ExtensionsPanel => app.open_panel(Panel::Extensions, ctx),
        MenuAct::SettingsPanel => app.open_panel(Panel::Settings, ctx),
        MenuAct::OpenDownloadsFolder => {
            let dir = app.store.downloads_dir.to_string_lossy().to_string();
            app.open_external_path(&dir, false, ctx);
            app.close_panel(ctx);
        }
    }
}

// ----------------------------------------------------------------------
// Bookmarks
// ----------------------------------------------------------------------

fn site_tint(url: &str, dark: bool) -> Color32 {
    let t = crate::logic::site_tint(url, dark);
    let c = Color32::from_rgb(t[0], t[1], t[2]);
    if dark {
        theme::mix(Color32::from_rgb(54, 54, 61), c, 0.40)
    } else {
        theme::mix(Color32::from_rgb(255, 255, 255), c, 0.68)
    }
}

fn draw_bookmarks(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    let ctx = ui.ctx().clone();
    let sub = match app.bookmarks.len() {
        0 => i18n::tr("Nothing saved yet").to_string(),
        1 => i18n::tr("1 saved page").to_string(),
        n => format!("{n} {}", i18n::tr("saved pages")),
    };
    let header_bottom = panel_header(
        app,
        ui,
        rect.left() + PAD_X,
        rect.top() + 6.0,
        rect.right() - PAD_X,
        "Bookmarks",
        &sub,
        pal,
    );
    let search_rect = Rect::from_min_size(
        pos2(rect.left() + PAD_X, header_bottom + 2.0),
        vec2(rect.width() - PAD_X * 2.0, SEARCH_H),
    );
    let _ = search_box(
        ui,
        search_rect,
        pal,
        &mut app.panel_query,
        "Search bookmarks",
        &mut app.panel_query_focus_pending,
    );

    // The row under the search field: where you are, and what you can do.
    let tools = Rect::from_min_size(
        pos2(rect.left() + PAD_X, search_rect.bottom() + 6.0),
        vec2(rect.width() - PAD_X * 2.0, 26.0),
    );
    let btn_h = 24.0;
    let btn_y = tools.center().y - btn_h * 0.5;
    let export_rect = Rect::from_min_size(pos2(tools.right() - 74.0, btn_y), vec2(74.0, btn_h));
    let import_rect = Rect::from_min_size(pos2(export_rect.left() - 80.0, btn_y), vec2(76.0, btn_h));
    let folder_rect = Rect::from_min_size(pos2(import_rect.left() - 90.0, btn_y), vec2(86.0, btn_h));
    let mut make_folder = false;
    if widgets::quiet_button(ui, folder_rect, "new_folder", i18n::tr("New folder"), pal).clicked() {
        make_folder = true;
    }
    if widgets::quiet_button(ui, import_rect, "import_bookmarks", i18n::tr("Import"), pal).clicked() {
        app.import_bookmarks(&ctx);
    }
    if widgets::quiet_button(ui, export_rect, "export_bookmarks", i18n::tr("Export"), pal).clicked() {
        app.export_bookmarks(&ctx);
    }

    // Where a dragged bookmark may land: the breadcrumb and every folder row.
    let mut drop_targets: Vec<(Option<u64>, Rect)> = Vec::new();

    // Breadcrumb: All › folder › folder.
    let chain = app.folder_chain(app.bookmark_folder);
    let crumb_font = FontId::new(12.0, FontFamily::Proportional);
    let mut crumb_click: Option<Option<u64>> = None;
    let crumb_max = folder_rect.left() - 12.0;
    let mut crumb_x = tools.left() + 2.0;
    {
        let mut draw_crumb = |ui: &mut Ui,
                              x: f32,
                              label: &str,
                              target: Option<u64>,
                              last: bool,
                              key: u64|
         -> f32 {
            if x > crumb_max {
                return x;
            }
            let galley = ui
                .painter()
                .layout_no_wrap(label.to_string(), crumb_font.clone(), pal.ink);
            let w = galley.rect.width();
            let r = Rect::from_min_size(pos2(x, tools.top()), vec2(w, tools.height()));
            let hit = widgets::hit_button(ui, r, ("crumb", key), true);
            drop_targets.push((target, r));
            let color = if hit.hovered() {
                pal.accent
            } else if last {
                pal.ink
            } else {
                pal.muted
            };
            ui.painter().galley(
                pos2(x, tools.center().y - galley.rect.height() * 0.5),
                galley,
                color,
            );
            if hit.clicked() {
                crumb_click = Some(target);
            }
            x + w + 3.0
        };
        crumb_x = draw_crumb(ui, crumb_x, i18n::tr("All"), None, chain.is_empty(), 0);
        for (i, (id, name)) in chain.iter().enumerate() {
            if crumb_x > crumb_max {
                break;
            }
            ui.painter().text(
                pos2(crumb_x, tools.center().y),
                Align2::LEFT_CENTER,
                "›",
                FontId::new(11.0, FontFamily::Proportional),
                pal.faint,
            );
            crumb_x += 9.0;
            crumb_x = draw_crumb(ui, crumb_x, name, Some(*id), i + 1 == chain.len(), *id);
        }
    }
    if let Some(target) = crumb_click {
        app.bookmark_folder = target;
        app.panel_query.clear();
    }

    let (mut body, body_rect) = list_body_ui(ui, rect, tools.bottom() + 10.0, 18.0);
    let tokens = tokens_of(&app.panel_query);
    let searching = !tokens.is_empty();
    let folders: Vec<crate::store::Folder> = if searching {
        Vec::new()
    } else {
        app.folders_in(app.bookmark_folder)
            .into_iter()
            .cloned()
            .collect()
    };
    let items: Vec<crate::store::Bookmark> = if searching {
        app.bookmarks
            .iter()
            .rev()
            .filter(|b| crate::logic::bookmark_matches(&b.title, &b.url, &b.tags, &tokens))
            .cloned()
            .collect()
    } else {
        app.bookmarks_in(app.bookmark_folder)
            .into_iter()
            .rev()
            .cloned()
            .collect()
    };

    if folders.is_empty() && items.is_empty() {
        if searching {
            draw_empty(&mut body, body_rect, Icon::Search, "Nothing matches", "Try fewer or different words.", pal);
        } else if app.bookmarks.is_empty() {
            draw_empty(&mut body, body_rect, Icon::Star, "No bookmarks yet", "Press Ctrl+Shift+B on a page you want to come back to.", pal);
        } else {
            draw_empty(&mut body, body_rect, Icon::Folder, "This folder is empty", "Bookmarks and folders you add here show up here.", pal);
        }
        return;
    }

    let mut open_url: Option<String> = None;
    let mut enter_folder: Option<u64> = None;
    let mut delete_bookmark: Option<u64> = None;
    let mut delete_folder: Option<u64> = None;
    let mut start_edit: Option<u64> = None;
    let mut commit_edit: Option<(u64, String, Option<u64>, String)> = None;
    let mut cancel_edit = false;
    let mut commit_rename: Option<(u64, String)> = None;

    body.spacing_mut().item_spacing.y = 0.0;
    ScrollArea::vertical()
        .id_salt("bookmarks_scroll")
        .max_height(body_rect.height())
        .auto_shrink([false, false])
        .show(&mut body, |ui| {
            // ---- Folders ----
            for f in &folders {
                let row_w = ui.available_width().max(120.0);
                let (alloc, _) = ui.allocate_exact_size(vec2(row_w, 30.0), Sense::hover());
                let r = alloc.shrink2(vec2(0.0, 1.0));
                let hit = widgets::hit_button(ui, r, ("folder_row", f.id), true);
                drop_targets.push((Some(f.id), r));
                let drop_hover = app.dragging_bookmark.is_some()
                    && ui
                        .ctx()
                        .pointer_interact_pos()
                        .map(|p| r.contains(p))
                        .unwrap_or(false);
                if drop_hover {
                    ui.painter().rect_stroke(
                        r,
                        CornerRadius::same(3),
                        Stroke::new(1.0, pal.accent),
                        StrokeKind::Inside,
                    );
                }
                let del_rect = Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(28.0, 28.0));
                let pen_rect = Rect::from_center_size(pos2(r.right() - 46.0, r.center().y), vec2(28.0, 28.0));
                let del_hit = widgets::hit_button(ui, del_rect, ("folder_del", f.id), true);
                let pen_hit = widgets::hit_button(ui, pen_rect, ("folder_pen", f.id), true);
                let pointer_in_buttons = ui
                    .ctx()
                    .pointer_interact_pos()
                    .map(|p| del_rect.contains(p) || pen_rect.contains(p))
                    .unwrap_or(false);
                if hit.hovered() {
                    ui.painter().rect_filled(r, CornerRadius::same(3), pal.hover);
                }
                widgets::draw_icon(ui.painter(), pos2(r.left() + 16.0, r.center().y), 14.0, Icon::Folder, pal.muted);
                let renaming = app
                    .renaming_folder
                    .as_mut()
                    .filter(|(rid, _)| *rid == f.id);
                if let Some((_, text)) = renaming {
                    let edit_rect = Rect::from_min_max(
                        pos2(r.left() + 30.0, r.top() + 2.0),
                        pos2(pen_rect.left() - 6.0, r.bottom() - 2.0),
                    );
                    let mut child =
                        widgets::child_ui(ui, edit_rect, Layout::left_to_right(Align::Center));
                    let id = egui::Id::unique("folder_rename_input");
                    // Return first: the text edit would take it for itself.
                    let enter = child.ctx().memory(|m| m.has_focus(id))
                        && child
                            .ctx()
                            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                    let _ = egui::TextEdit::singleline(text)
                        .id(id)
                        .frame(egui::Frame::NONE)
                        .font(FontId::new(12.5, FontFamily::Proportional))
                        .text_color(pal.ink)
                        .margin(egui::Margin::symmetric(2, 0))
                        .show(&mut child);
                    if enter {
                        commit_rename = Some((f.id, text.clone()));
                    }
                } else {
                    let font = FontId::new(12.5, FontFamily::Proportional);
                    let name_max = (pen_rect.left() - 8.0 - (r.left() + 30.0)).max(20.0);
                    let name = widgets::truncate_to_width(ui.painter(), &f.name, &font, pal.ink, name_max);
                    ui.painter().text(pos2(r.left() + 30.0, r.center().y), Align2::LEFT_CENTER, name, font, pal.ink);
                    ui.painter().text(
                        pos2(pen_rect.left() - 8.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        app.bookmarks_in_folder(f.id).to_string(),
                        FontId::new(10.5, FontFamily::Proportional),
                        pal.faint,
                    );
                }
                widgets::draw_icon(ui.painter(), pen_rect.center(), 12.0, Icon::Pencil, if pen_hit.hovered() { pal.ink } else { pal.muted });
                if del_hit.hovered() {
                    ui.painter().rect_filled(del_rect, CornerRadius::same(3), theme::mix(pal.ground, pal.danger, 0.12));
                    widgets::draw_icon(ui.painter(), del_rect.center(), 12.0, Icon::Trash, pal.danger);
                } else {
                    widgets::draw_icon(ui.painter(), del_rect.center(), 12.0, Icon::Trash, pal.muted);
                }
                if let Some((_, text)) = app
                    .renaming_folder
                    .as_mut()
                    .filter(|(rid, _)| *rid == f.id)
                {
                    // Focus lands once the field has been drawn at least
                    // once; asking in the same frame it appears is too early.
                    if app.rename_focus {
                        let _ = text;
                        let id = egui::Id::unique("folder_rename_input");
                        ui.ctx().memory_mut(|m| m.request_focus(id));
                        let name = app
                            .renaming_folder
                            .as_ref()
                            .map(|(_, t)| t.clone())
                            .unwrap_or_default();
                        widgets::select_all_text(ui.ctx(), id, &name);
                        app.rename_focus = false;
                    }
                }
                if del_hit.clicked() {
                    delete_folder = Some(f.id);
                } else if pen_hit.clicked() {
                    app.renaming_folder = Some((f.id, f.name.clone()));
                    app.rename_focus = true;
                } else if hit.clicked() && !pointer_in_buttons {
                    enter_folder = Some(f.id);
                }
            }

            // ---- Bookmarks ----
            for b in &items {
                let editing = app.editing_bookmark.as_ref().map(|e| e.id) == Some(b.id);
                let row_h = if editing { 62.0 } else { 46.0 };
                let row_w = ui.available_width().max(120.0);
                let sense = if editing { Sense::hover() } else { Sense::click_and_drag() };
                let (alloc, row_hit) = ui.allocate_exact_size(vec2(row_w, row_h), sense);
                let r = alloc.shrink2(vec2(0.0, 1.0));
                if row_hit.drag_started() {
                    app.dragging_bookmark = Some(b.id);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                if editing {
                    let title_id = egui::Id::unique("bookmark_edit_input");
                    let tags_id = egui::Id::unique("bookmark_tags_input");
                    let focused = ui.ctx().memory(|m| m.has_focus(title_id) || m.has_focus(tags_id));
                    let enter = focused
                        && ui
                            .ctx()
                            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                    let line1 = Rect::from_min_max(r.min, pos2(r.right(), r.top() + 32.0));
                    let line2 = Rect::from_min_max(pos2(r.left(), r.top() + 32.0), r.max);
                    let ok_rect = Rect::from_center_size(pos2(line1.right() - 18.0, line1.center().y), vec2(28.0, 28.0));
                    let cancel_rect = Rect::from_center_size(pos2(ok_rect.left() - 30.0, line1.center().y), vec2(28.0, 28.0));
                    let combo_w = (r.width() * 0.36).clamp(120.0, 200.0);
                    let combo_rect = Rect::from_min_max(
                        pos2((cancel_rect.left() - 8.0 - combo_w).max(r.left() + 120.0), line1.top() + 3.0),
                        pos2(cancel_rect.left() - 8.0, line1.bottom() - 3.0),
                    );
                    let title_rect = Rect::from_min_max(
                        pos2(r.left() + 8.0, line1.top() + 3.0),
                        pos2(combo_rect.left() - 6.0, line1.bottom() - 3.0),
                    );
                    let tags_rect = Rect::from_min_max(
                        pos2(r.left() + 8.0, line2.top() + 3.0),
                        pos2(r.right() - 8.0, line2.bottom() - 3.0),
                    );
                    let (mut title, mut chosen, mut tags) = app
                        .editing_bookmark
                        .as_ref()
                        .map(|e| (e.title.clone(), e.folder, e.tags.clone()))
                        .unwrap_or_default();
                    let mut child =
                        widgets::child_ui(ui, title_rect, Layout::left_to_right(Align::Center));
                    let _ = egui::TextEdit::singleline(&mut title)
                        .id(title_id)
                        .frame(egui::Frame::NONE)
                        .font(FontId::new(12.5, FontFamily::Proportional))
                        .text_color(pal.ink)
                        .margin(egui::Margin::symmetric(2, 0))
                        .show(&mut child);
                    // Where it lives: any folder, or the top level.
                    let choices = app.folder_choices();
                    let selected = choices
                        .iter()
                        .find(|(id, _)| *id == chosen)
                        .map(|(_, name)| name.clone())
                        .unwrap_or_else(|| i18n::tr("All bookmarks").to_string());
                    let mut combo_child = widgets::child_ui(
                        ui,
                        combo_rect,
                        Layout::left_to_right(Align::Center),
                    );
                    let combo_font = FontId::new(11.0, FontFamily::Proportional);
                    let shown = widgets::truncate_to_width(
                        combo_child.painter(),
                        &selected,
                        &combo_font,
                        pal.ink,
                        (combo_rect.width() - 28.0).max(20.0),
                    );
                    egui::ComboBox::from_id_salt(("bm_folder", b.id))
                        .selected_text(shown)
                        .width(combo_rect.width())
                        .show_ui(&mut combo_child, |ui| {
                            for (id, name) in &choices {
                                ui.selectable_value(&mut chosen, *id, name);
                            }
                        });
                    // The tags, on their own line.
                    let mut tags_child =
                        widgets::child_ui(ui, tags_rect, Layout::left_to_right(Align::Center));
                    let _ = egui::TextEdit::singleline(&mut tags)
                        .id(tags_id)
                        .hint_text(i18n::tr("tags, comma separated"))
                        .frame(egui::Frame::NONE)
                        .font(FontId::new(11.5, FontFamily::Proportional))
                        .text_color(pal.mauve)
                        .margin(egui::Margin::symmetric(2, 0))
                        .show(&mut tags_child);
                    if let Some(e) = app.editing_bookmark.as_mut() {
                        e.title = title.clone();
                        e.folder = chosen;
                        e.tags = tags.clone();
                    }
                    if widgets::icon_button(ui, ok_rect, "bm_edit_ok", Icon::Check, pal, pal.safe, 14.0, Some(i18n::tr("Save"))).clicked() || enter {
                        commit_edit = Some((b.id, title, chosen, tags));
                    }
                    if widgets::icon_button(ui, cancel_rect, "bm_edit_cancel", Icon::Close, pal, pal.muted, 13.0, Some(i18n::tr("Cancel"))).clicked() {
                        cancel_edit = true;
                    }
                    continue;
                }
                let hit = row_hit;
                let del_rect = Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(28.0, 28.0));
                let pen_rect = Rect::from_center_size(pos2(r.right() - 46.0, r.center().y), vec2(28.0, 28.0));
                let del_hit = widgets::hit_button(ui, del_rect, ("bookmark_del", b.id), true);
                let pen_hit = widgets::hit_button(ui, pen_rect, ("bookmark_pen", b.id), true);
                let pointer_in_buttons = ui
                    .ctx()
                    .pointer_interact_pos()
                    .map(|p| del_rect.contains(p) || pen_rect.contains(p))
                    .unwrap_or(false);
                if hit.hovered() || del_hit.hovered() || pen_hit.hovered() {
                    ui.painter().rect_filled(
                        r,
                        CornerRadius::same(3),
                        if hit.hovered() { pal.hover } else { pal.wash },
                    );
                }
                let icon_center = pos2(r.left() + 18.0, r.center().y);
                ui.painter().rect_filled(
                    Rect::from_center_size(icon_center, vec2(22.0, 22.0)),
                    CornerRadius::same(4),
                    site_tint(&b.url, pal.dark),
                );
                widgets::draw_icon(ui.painter(), icon_center, 12.0, Icon::Star, pal.ink);
                let title_font = FontId::new(12.5, FontFamily::Proportional);
                let url_font = FontId::new(11.0, FontFamily::Proportional);
                let max_text_w = (pen_rect.left() - 10.0 - (r.left() + 40.0)).max(30.0);
                let title = widgets::truncate_to_width(ui.painter(), &b.title, &title_font, pal.ink, max_text_w);
                // The address line carries the tags too, so a search for one
                // shows why the row is here.
                let mut detail = b.url.clone();
                for tag in &b.tags {
                    detail.push_str("  #");
                    detail.push_str(tag);
                }
                let url = widgets::truncate_to_width(ui.painter(), &detail, &url_font, pal.muted, max_text_w);
                ui.painter().text(pos2(r.left() + 40.0, r.center().y - 8.0), Align2::LEFT_CENTER, title, title_font, pal.ink);
                ui.painter().text(pos2(r.left() + 40.0, r.center().y + 9.0), Align2::LEFT_CENTER, url, url_font, pal.muted);
                widgets::draw_icon(ui.painter(), pen_rect.center(), 12.0, Icon::Pencil, if pen_hit.hovered() { pal.ink } else { pal.muted });
                if del_hit.hovered() {
                    ui.painter().rect_filled(del_rect, CornerRadius::same(3), theme::mix(pal.ground, pal.danger, 0.12));
                    widgets::draw_icon(ui.painter(), del_rect.center(), 12.0, Icon::Trash, pal.danger);
                } else {
                    widgets::draw_icon(ui.painter(), del_rect.center(), 12.0, Icon::Trash, pal.muted);
                }
                if del_hit.clicked() {
                    delete_bookmark = Some(b.id);
                } else if pen_hit.clicked() {
                    start_edit = Some(b.id);
                } else if hit.clicked() && !pointer_in_buttons {
                    open_url = Some(b.url.clone());
                }
            }
            let _ = ui.allocate_exact_size(vec2(ui.available_width().max(120.0), 8.0), Sense::hover());
        });

    // A dragged bookmark lands on whatever target it was let go over.
    if let Some(drag_id) = app.dragging_bookmark {
        let released = ui.input(|i| i.pointer.any_released() || !i.pointer.primary_down());
        if released {
            app.dragging_bookmark = None;
            if let Some(pointer) = ui.ctx().pointer_interact_pos() {
                if let Some(target) = crate::app::bookmark_drop_target(&drop_targets, pointer)
                {
                    app.move_bookmark(drag_id, target);
                }
            }
        }
    }

    if let Some(id) = enter_folder {
        app.bookmark_folder = Some(id);
        app.panel_query.clear();
    } else if let Some(id) = delete_folder {
        app.delete_folder(id);
    } else if let Some(id) = delete_bookmark {
        app.remove_bookmark(id);
    } else if let Some((id, text, folder, tags)) = commit_edit {
        app.edit_bookmark(id, &text, folder, &crate::logic::parse_tags(&tags));
        app.editing_bookmark = None;
    } else if cancel_edit {
        app.editing_bookmark = None;
    } else if let Some((id, text)) = commit_rename {
        app.rename_folder(id, &text);
        app.renaming_folder = None;
    } else if let Some(url) = open_url {
        app.open_history_url(&url, &ctx);
    }
    if let Some(id) = start_edit {
        let (title, folder, tags) = app
            .bookmarks
            .iter()
            .find(|b| b.id == id)
            .map(|b| (b.title.clone(), b.folder_id, b.tags.join(", ")))
            .unwrap_or_default();
        let field = egui::Id::unique("bookmark_edit_input");
        ctx.memory_mut(|m| m.request_focus(field));
        widgets::select_all_text(&ctx, field, &title);
        app.editing_bookmark = Some(crate::app::BookmarkEdit {
            id,
            title,
            folder,
            tags,
        });
    }
    if make_folder {
        let parent = app.bookmark_folder;
        let name = i18n::tr("New folder");
        let id = app.add_folder(parent, name);
        app.renaming_folder = Some((id, name.into()));
        app.rename_focus = true;
    }
}

// ----------------------------------------------------------------------
// History
// ----------------------------------------------------------------------

fn draw_history(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    let ctx = ui.ctx().clone();
    let count = app.history.len();
    let sub = match count {
        0 => i18n::tr("No pages visited yet").to_string(),
        1 => i18n::tr("1 page").to_string(),
        n => format!("{n} {}", i18n::tr("pages")),
    };

    // What the search says, before its field is drawn: the Clear action
    // follows it.
    let tokens = tokens_of(&app.panel_query);
    let searching = !tokens.is_empty();

    // Header with the Clear action inset from the close button.
    let clear_w = if app.confirm_clear_history { 164.0 } else if searching { 118.0 } else { 104.0 };
    let close_right = rect.right() - PAD_X;
    let clear_rect = Rect::from_center_size(
        pos2(close_right - 48.0 - clear_w * 0.5, rect.top() + 6.0 + 36.0),
        vec2(clear_w, 30.0),
    );
    let need_clear = count > 0;
    let header_bottom = panel_header(
        app,
        ui,
        rect.left() + PAD_X,
        rect.top() + 6.0,
        close_right,
        "History",
        &sub,
        pal,
    );
    if need_clear {
        let hit = widgets::hit_button(ui, clear_rect, "history_clear", true);
        if hit.hovered() || app.confirm_clear_history {
            ui.painter().rect_filled(
                clear_rect,
                CornerRadius::same(7),
                theme::mix(pal.ground, pal.danger, if app.confirm_clear_history { 0.16 } else { 0.08 }),
            );
        }
        let label = if app.confirm_clear_history {
            i18n::tr("Click again to clear")
        } else if searching {
            i18n::tr("Clear matching")
        } else {
            i18n::tr("Clear history")
        };
        ui.painter().text(
            clear_rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::new(12.0, FontFamily::Proportional),
            if app.confirm_clear_history { pal.danger } else { pal.muted },
        );
        if hit.clicked() {
            if app.confirm_clear_history {
                app.clear_history_matching(&tokens);
            } else {
                app.confirm_clear_history = true;
            }
        }
    }

    let search_rect = Rect::from_min_size(
        pos2(rect.left() + PAD_X, header_bottom + 2.0),
        vec2(rect.width() - PAD_X * 2.0, SEARCH_H),
    );
    let out = search_box(
        ui,
        search_rect,
        pal,
        &mut app.panel_query,
        "Search history",
        &mut app.panel_query_focus_pending,
    );
    let rows: Vec<(usize, crate::store::HistoryEntry)> = app
        .history
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, h)| tokens.is_empty() || matches_tokens(&format!("{} {}", h.title, h.url), &tokens))
        .map(|(i, h)| (i, h.clone()))
        .collect();

    if out.enter {
        if let Some((_, first)) = rows.first() {
            app.open_history_url(&first.url, &ctx);
            return;
        }
    }

    let (mut body, body_rect) = list_body_ui(ui, rect, search_rect.bottom() + 12.0, 18.0);
    if rows.is_empty() {
        if app.history.is_empty() {
            draw_empty(&mut body, body_rect, Icon::History, "No history yet", "Pages you visit show up here. Private tabs never do.", pal);
        } else {
            draw_empty(&mut body, body_rect, Icon::Search, "Nothing matches", "Try fewer or different words.", pal);
        }
        return;
    }

    let mut open_url: Option<String> = None;
    let mut delete_idx: Option<usize> = None;
    body.spacing_mut().item_spacing.y = 0.0;
    ScrollArea::vertical()
        .id_salt("history_scroll")
        .max_height(body_rect.height())
        .auto_shrink([false, false])
        .show(&mut body, |ui| {
            let mut last_group = String::new();
            for (idx, h) in &rows {
                let group = date_group(h.visited_at);
                if group != last_group {
                    if !last_group.is_empty() {
                        let _ = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
                    }
                    let (head, _) = ui.allocate_exact_size(vec2(ui.available_width().max(120.0), 30.0), Sense::hover());
                    ui.painter().text(
                        pos2(head.left() + 4.0, head.center().y),
                        Align2::LEFT_CENTER,
                        &group,
                        FontId::new(12.0, family_semibold()),
                        pal.muted,
                    );
                    last_group = group;
                }
                let row_w = ui.available_width().max(120.0);
                let (alloc, _) = ui.allocate_exact_size(vec2(row_w, 50.0), Sense::hover());
                let r = alloc.shrink2(vec2(0.0, 1.0));
                let hit = widgets::hit_button(ui, r, ("history_row", *idx), true);
                let del_rect = Rect::from_center_size(pos2(r.right() - 22.0, r.center().y), vec2(32.0, 32.0));
                let del_hit = widgets::hit_button(ui, del_rect, ("history_del", *idx), true);
                let pointer_in_del = ui.ctx().pointer_interact_pos().map(|p| del_rect.contains(p)).unwrap_or(false);
                if hit.hovered() || del_hit.hovered() {
                    ui.painter().rect_filled(
                        r,
                        CornerRadius::same(8),
                        if hit.hovered() { pal.hover } else { pal.wash },
                    );
                }
                widgets::draw_icon(ui.painter(), pos2(r.left() + 18.0, r.center().y), 15.0, Icon::Clock, pal.muted);
                let title_font = FontId::new(13.5, FontFamily::Proportional);
                let url_font = FontId::new(11.5, FontFamily::Proportional);
                let time_font = FontId::new(11.5, FontFamily::Proportional);
                let time_text = time_short(h.visited_at);
                let time_w = ui.painter().layout_no_wrap(time_text.clone(), time_font.clone(), pal.muted).rect.width();
                let text_left = r.left() + 40.0;
                let text_max = (del_rect.left() - 12.0 - time_w - 12.0 - text_left).max(30.0);
                let title_text = if h.title.trim().is_empty() { h.url.clone() } else { h.title.clone() };
                let title = widgets::truncate_to_width(ui.painter(), &title_text, &title_font, pal.ink, text_max);
                let url = widgets::truncate_to_width(ui.painter(), &h.url, &url_font, pal.muted, text_max);
                ui.painter().text(pos2(text_left, r.center().y - 9.0), Align2::LEFT_CENTER, title, title_font, pal.ink);
                ui.painter().text(pos2(text_left, r.center().y + 10.0), Align2::LEFT_CENTER, url, url_font, pal.muted);
                ui.painter().text(pos2(del_rect.left() - 12.0, r.center().y), Align2::RIGHT_CENTER, time_text, time_font, pal.faint);
                if del_hit.hovered() {
                    ui.painter().rect_filled(del_rect, CornerRadius::same(7), theme::mix(pal.ground, pal.danger, 0.12));
                }
                widgets::draw_icon(ui.painter(), del_rect.center(), 15.0, Icon::Trash, if del_hit.hovered() { pal.danger } else { pal.muted });
                if del_hit.clicked() {
                    delete_idx = Some(*idx);
                } else if hit.clicked() && !pointer_in_del {
                    open_url = Some(h.url.clone());
                }
            }
            let _ = ui.allocate_exact_size(vec2(ui.available_width().max(120.0), 10.0), Sense::hover());
        });

    if let Some(idx) = delete_idx {
        app.remove_history_entry(idx);
    } else if let Some(url) = open_url {
        app.open_history_url(&url, &ctx);
    }
}

// ----------------------------------------------------------------------
// Downloads
// ----------------------------------------------------------------------

fn draw_downloads(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    let ctx = ui.ctx().clone();
    let sub = match app.downloads.len() {
        0 => i18n::tr("Files land in your Downloads folder").to_string(),
        1 => i18n::tr("1 download").to_string(),
        n => format!("{n} {}", i18n::tr("downloads")),
    };
    let open_w = 108.0;
    let close_right = rect.right() - PAD_X;
    let open_rect = Rect::from_center_size(
        pos2(close_right - 48.0 - open_w * 0.5, rect.top() + 6.0 + 36.0),
        vec2(open_w, 30.0),
    );
    let header_bottom = panel_header(
        app,
        ui,
        rect.left() + PAD_X,
        rect.top() + 6.0,
        close_right,
        "Downloads",
        &sub,
        pal,
    );
    let open_hit = widgets::quiet_button(ui, open_rect, "open_downloads_folder", i18n::tr("Open folder"), pal);
    if open_hit.clicked() {
        let dir = app.store.downloads_dir.to_string_lossy().to_string();
        app.open_external_path(&dir, false, &ctx);
    }
    let finished = app.downloads.iter().filter(|d| d.finished).count();
    if finished > 0 {
        let clear_rect = Rect::from_center_size(
            pos2(open_rect.left() - 8.0 - 55.0, open_rect.center().y),
            vec2(110.0, 30.0),
        );
        if widgets::quiet_button(ui, clear_rect, "clear_finished_downloads", i18n::tr("Clear finished"), pal)
            .clicked()
        {
            app.clear_finished_downloads();
        }
    }

    let search_rect = Rect::from_min_size(
        pos2(rect.left() + PAD_X, header_bottom + 2.0),
        vec2(rect.width() - PAD_X * 2.0, SEARCH_H),
    );
    let _ = search_box(
        ui,
        search_rect,
        pal,
        &mut app.panel_query,
        "Search downloads",
        &mut app.panel_query_focus_pending,
    );
    let tokens = tokens_of(&app.panel_query);
    let rows: Vec<crate::store::DownloadRecord> = app
        .downloads
        .iter()
        .rev()
        .filter(|d| tokens.is_empty() || matches_tokens(&format!("{} {}", d.filename, d.url), &tokens))
        .cloned()
        .collect();

    let (mut body, body_rect) = list_body_ui(ui, rect, search_rect.bottom() + 12.0, 18.0);
    if rows.is_empty() {
        if app.downloads.is_empty() {
            draw_empty(&mut body, body_rect, Icon::Download, "No downloads yet", "Files you download from a page land in your Downloads folder and appear here.", pal);
        } else {
            draw_empty(&mut body, body_rect, Icon::Search, "Nothing matches", "Try fewer or different words.", pal);
        }
        return;
    }

    let mut show_path: Option<String> = None;
    let mut open_path: Option<String> = None;
    let mut delete_id: Option<u64> = None;
    let mut pause_id: Option<(u64, bool)> = None;
    body.spacing_mut().item_spacing.y = 0.0;
    ScrollArea::vertical()
        .id_salt("downloads_scroll")
        .max_height(body_rect.height())
        .auto_shrink([false, false])
        .show(&mut body, |ui| {
            for d in &rows {
                let row_w = ui.available_width().max(120.0);
                let (alloc, _) = ui.allocate_exact_size(vec2(row_w, 58.0), Sense::hover());
                let r = alloc.shrink2(vec2(0.0, 1.0));
                let bg_hit = widgets::hit_button(ui, r, ("download_row", d.id), false);
                if bg_hit.hovered() {
                    ui.painter().rect_filled(r, CornerRadius::same(8), pal.hover);
                }
                let icon_rect = Rect::from_center_size(pos2(r.left() + 21.0, r.center().y), vec2(28.0, 28.0));
                ui.painter().rect_filled(icon_rect, CornerRadius::same(7), pal.tile);
                widgets::draw_icon(ui.painter(), icon_rect.center(), 16.0, Icon::Download, pal.muted);

                let del_rect = Rect::from_center_size(pos2(r.right() - 20.0, r.center().y), vec2(32.0, 32.0));
                let folder_w = 78.0;
                let open_w = 54.0;
                let folder_rect = Rect::from_center_size(
                    pos2(del_rect.left() - 8.0 - folder_w * 0.5, r.center().y),
                    vec2(folder_w, 28.0),
                );
                let open_rect = Rect::from_center_size(
                    pos2(folder_rect.left() - 5.0 - open_w * 0.5, r.center().y),
                    vec2(open_w, 28.0),
                );
                let show_button = d.finished && d.success;
                let pause_rect =
                    Rect::from_center_size(pos2(del_rect.left() - 24.0, r.center().y), vec2(28.0, 28.0));
                let pause_shown = !d.finished && d.op.is_some();
                let (status_text, status_color) = if !d.finished {
                    if d.paused {
                        (i18n::tr("Paused"), pal.warning)
                    } else {
                        (i18n::tr("Downloading…"), pal.muted)
                    }
                } else if d.success {
                    (i18n::tr("Done"), pal.safe)
                } else {
                    (i18n::tr("Failed"), pal.danger)
                };
                let status_font = FontId::new(11.5, family_semibold());
                let status_x = if show_button {
                    open_rect.left() - 14.0
                } else if pause_shown {
                    pause_rect.left() - 6.0
                } else {
                    del_rect.left() - 12.0
                };
                ui.painter().text(
                    pos2(status_x, r.center().y - 10.0),
                    Align2::RIGHT_CENTER,
                    status_text,
                    status_font,
                    status_color,
                );
                let source = crate::logic::title_from_url(&d.url);
                let when = time_full(d.started_at);
                let meta = if when.is_empty() { source } else { format!("{source} · {when}") };
                let meta_font = FontId::new(11.5, FontFamily::Proportional);
                let meta_w = ui.painter().layout_no_wrap(meta.clone(), meta_font.clone(), pal.muted).rect.width();
                let meta_x = (status_x - meta_w).max(r.left() + 46.0);
                ui.painter().text(pos2(meta_x, r.center().y + 9.0), Align2::LEFT_CENTER, meta, meta_font, pal.muted);
                let text_left = r.left() + 46.0;
                let text_max = (status_x - text_left).max(30.0);
                let name_font = FontId::new(13.5, FontFamily::Proportional);
                let name = widgets::truncate_to_width(ui.painter(), &d.filename, &name_font, pal.ink, text_max);
                ui.painter().text(pos2(text_left, r.center().y - 10.0), Align2::LEFT_CENTER, name, name_font, pal.ink);

                // How far along it is, when the size is known.
                if !d.finished && d.total > 0 && status_x > text_left + 20.0 {
                    let fraction = (d.received as f32 / d.total as f32).clamp(0.0, 1.0);
                    let track = Rect::from_min_max(
                        pos2(text_left, r.bottom() - 10.0),
                        pos2(status_x - 6.0, r.bottom() - 7.0),
                    );
                    ui.painter().rect_filled(track, CornerRadius::same(2), pal.tile);
                    let filled = Rect::from_min_max(
                        track.min,
                        pos2(track.left() + track.width() * fraction, track.max.y),
                    );
                    ui.painter().rect_filled(filled, CornerRadius::same(2), pal.accent);
                }

                // Pause or resume, while the operation is alive.
                if pause_shown {
                    let hit = widgets::hit_button(ui, pause_rect, ("download_pause", d.id), true);
                    if hit.hovered() {
                        ui.painter().rect_filled(pause_rect, CornerRadius::same(7), pal.hover);
                    }
                    let c = pause_rect.center();
                    if d.paused {
                        ui.painter().add(egui::Shape::convex_polygon(
                            vec![
                                pos2(c.x - 3.0, c.y - 5.5),
                                pos2(c.x - 3.0, c.y + 5.5),
                                pos2(c.x + 5.0, c.y),
                            ],
                            pal.ink,
                            Stroke::NONE,
                        ));
                    } else {
                        for dx in [-2.5f32, 1.5] {
                            ui.painter().rect_filled(
                                Rect::from_center_size(pos2(c.x + dx, c.y), vec2(3.0, 11.0)),
                                CornerRadius::same(1),
                                pal.ink,
                            );
                        }
                    }
                    let tip = if d.paused { i18n::tr("Resume") } else { i18n::tr("Pause") };
                    if hit.on_hover_text(tip).clicked() {
                        if let Some(op) = d.op {
                            pause_id = Some((op, !d.paused));
                        }
                    }
                }

                if show_button {
                    let open = widgets::quiet_button(ui, open_rect, ("download_open", d.id), i18n::tr("Open"), pal);
                    if open.clicked() {
                        open_path = Some(d.path.clone());
                    }
                    let folder = widgets::quiet_button(ui, folder_rect, ("download_folder", d.id), i18n::tr("Folder"), pal);
                    if folder.clicked() {
                        show_path = Some(d.path.clone());
                    }
                }
                let del_hit = widgets::hit_button(ui, del_rect, ("download_del", d.id), true);
                if del_hit.hovered() {
                    ui.painter().rect_filled(del_rect, CornerRadius::same(7), theme::mix(pal.ground, pal.danger, 0.12));
                }
                widgets::draw_icon(ui.painter(), del_rect.center(), 15.0, Icon::Trash, if del_hit.hovered() { pal.danger } else { pal.muted });
                let del_hit = del_hit.on_hover_text(i18n::tr("Remove from list"));
                if del_hit.clicked() {
                    // A running download is cancelled first, not just forgotten.
                    if !d.finished {
                        if let Some(op) = d.op {
                            crate::downloads::cancel(op);
                        }
                    }
                    delete_id = Some(d.id);
                }
            }
            let _ = ui.allocate_exact_size(vec2(ui.available_width().max(120.0), 10.0), Sense::hover());
        });

    if let Some((op, paused)) = pause_id {
        if crate::downloads::set_paused(op, paused) {
            if let Some(rec) = app.downloads.iter_mut().find(|d| d.op == Some(op)) {
                rec.paused = paused;
            }
        }
    }
    if let Some(id) = delete_id {
        app.downloads.retain(|d| d.id != id);
        app.store.save_downloads(&app.downloads);
    } else {
        if let Some(path) = open_path {
            app.open_external_path(&path, false, &ctx);
        }
        if let Some(path) = show_path {
            app.open_external_path(&path, true, &ctx);
        }
    }
}

// ----------------------------------------------------------------------
// Extensions
// ----------------------------------------------------------------------

fn draw_extensions(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    let ctx = ui.ctx().clone();
    let sub = match app.extensions.len() {
        0 => i18n::tr("Chrome Web Store extensions, loaded into every page").to_string(),
        1 => i18n::tr("1 extension").to_string(),
        n => format!("{n} {}", i18n::tr("extensions")),
    };
    let header_bottom = panel_header(
        app,
        ui,
        rect.left() + PAD_X,
        rect.top() + 6.0,
        rect.right() - PAD_X,
        "Extensions",
        &sub,
        pal,
    );
    let (mut body, body_rect) = list_body_ui(ui, rect, header_bottom + 8.0, 62.0);
    if app.extensions.is_empty() {
        draw_empty(
            &mut body,
            body_rect,
            Icon::Puzzle,
            "No extensions yet",
            "Open a Chrome Web Store page and press Add to Chrome, or press Add extension below.",
            pal,
        );
    } else {
        let exts = app.extensions.clone();
        let mut open: Option<crate::extensions::ExtensionInfo> = None;
        let mut toggle: Option<(String, bool)> = None;
        let mut remove: Option<String> = None;
        body.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical()
            .id_salt("extensions_scroll")
            .max_height(body_rect.height())
            .auto_shrink([false, false])
            .show(&mut body, |ui| {
                for (i, ext) in exts.iter().enumerate() {
                    let row_w = ui.available_width().max(120.0);
                    let (alloc, _) = ui.allocate_exact_size(vec2(row_w, 56.0), Sense::hover());
                    let r = alloc.shrink2(vec2(0.0, 1.0));
                    let bg_hit = widgets::hit_button(ui, r, ("extension_row", i), false);
                    if bg_hit.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(8), pal.hover);
                    }
                    let icon_rect =
                        Rect::from_center_size(pos2(r.left() + 21.0, r.center().y), vec2(30.0, 30.0));
                    ui.painter().rect_filled(icon_rect, CornerRadius::same(7), pal.tile);
                    widgets::draw_icon(
                        ui.painter(),
                        icon_rect.center(),
                        17.0,
                        Icon::Puzzle,
                        if app.is_extension_enabled(&ext.id) { pal.ink } else { pal.faint },
                    );

                    let remove_rect = Rect::from_center_size(
                        pos2(r.right() - 34.0, r.center().y),
                        vec2(64.0, 26.0),
                    );
                    let has_page = ext.popup.is_some() || ext.options.is_some();
                    let open_rect = Rect::from_center_size(
                        pos2(remove_rect.left() - 8.0 - 30.0, r.center().y),
                        vec2(56.0, 26.0),
                    );
                    let sw_anchor = if has_page { open_rect.left() } else { remove_rect.left() };
                    let sw = Rect::from_center_size(
                        pos2(sw_anchor - 34.0, r.center().y),
                        vec2(44.0, 34.0),
                    );
                    let on = app.is_extension_enabled(&ext.id);
                    if toggle_switch(ui, sw, ("ext_panel_toggle", i), on, true, pal).clicked() {
                        toggle = Some((ext.id.clone(), !on));
                    }
                    if has_page
                        && widgets::quiet_button(
                            ui,
                            open_rect,
                            ("ext_open", i),
                            i18n::tr("Open"),
                            pal,
                        )
                        .clicked()
                    {
                        open = Some(ext.clone());
                    }
                    if widgets::quiet_button(
                        ui,
                        remove_rect,
                        ("ext_panel_remove", i),
                        i18n::tr("Remove"),
                        pal,
                    )
                    .clicked()
                    {
                        remove = Some(ext.id.clone());
                    }

                    let text_left = r.left() + 42.0;
                    let text_w = (sw.left() - 10.0 - text_left).max(40.0);
                    let name = widgets::truncate_to_width(
                        ui.painter(),
                        &ext.name,
                        &FontId::new(13.0, FontFamily::Proportional),
                        pal.ink,
                        text_w,
                    );
                    ui.painter().text(
                        pos2(text_left, r.center().y - 8.0),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::new(13.0, FontFamily::Proportional),
                        if on { pal.ink } else { pal.faint },
                    );
                    let detail = format!(
                        "version {} · manifest v{} · {}",
                        ext.version,
                        ext.manifest_version,
                        if on { i18n::tr("on") } else { i18n::tr("off") }
                    );
                    let detail = widgets::truncate_to_width(
                        ui.painter(),
                        &detail,
                        &FontId::new(10.5, FontFamily::Proportional),
                        pal.muted,
                        text_w,
                    );
                    ui.painter().text(
                        pos2(text_left, r.center().y + 10.0),
                        Align2::LEFT_CENTER,
                        detail,
                        FontId::new(10.5, FontFamily::Proportional),
                        pal.muted,
                    );
                }
            });
        if let Some(ext) = open {
            app.open_extension(&ext, &ctx);
        }
        if let Some((id, on)) = toggle {
            app.set_extension_enabled(&id, on, &ctx);
        }
        if let Some(id) = remove {
            app.remove_extension(&id, &ctx);
        }
    }

    // What can be done with the list itself: add, open the folder, update.
    let y = rect.bottom() - 46.0;
    let left = rect.left() + PAD_X;
    let add_rect = Rect::from_min_size(pos2(left, y), vec2(128.0, 28.0));
    let folder_rect = Rect::from_min_size(pos2(add_rect.right() + 8.0, y), vec2(106.0, 28.0));
    let update_rect = Rect::from_min_size(pos2(folder_rect.right() + 8.0, y), vec2(150.0, 28.0));
    if widgets::quiet_button(ui, add_rect, "ext_panel_add", i18n::tr("Add extension…"), pal).clicked() {
        app.add_extension(&ctx);
    }
    if widgets::quiet_button(ui, folder_rect, "ext_panel_folder", i18n::tr("Open folder"), pal).clicked() {
        let dir = app.store.extensions_dir.to_string_lossy().to_string();
        app.open_external_path(&dir, false, &ctx);
    }
    if widgets::quiet_button(
        ui,
        update_rect,
        "ext_panel_update",
        i18n::tr("Update extensions"),
        pal,
    )
    .clicked()
    {
        app.update_extensions(&ctx);
    }
}

// ----------------------------------------------------------------------
// What is hidden here
// ----------------------------------------------------------------------

fn draw_hidden(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    let ctx = ui.ctx().clone();
    let (site, selectors) = app.hidden_selectors_here();
    let private = app.is_private_active();
    let sub = match &site {
        Some(s) => format!("{} {s}, {}", i18n::tr("Rules for"), i18n::tr("applied before the page paints")),
        None => i18n::tr("Hide anything, for good").to_string(),
    };
    let header_bottom = panel_header(
        app,
        ui,
        rect.left() + PAD_X,
        rect.top() + 6.0,
        rect.right() - PAD_X,
        "Hidden here",
        &sub,
        pal,
    );
    let (mut body, body_rect) = list_body_ui(ui, rect, header_bottom + 8.0, 18.0);

    if site.is_none() {
        draw_empty(&mut body, body_rect, Icon::Shield, "Open a page first", "What is hidden is kept per site, so it appears here once you are on one.", pal);
        return;
    }
    if selectors.is_empty() {
        draw_empty(&mut body, body_rect, Icon::Hide, "Nothing is hidden here", "Press Ctrl+Shift+H on a page, then click the thing you never want to see again.", pal);
        return;
    }

    let mut remove: Option<String> = None;
    body.spacing_mut().item_spacing.y = 0.0;
    ScrollArea::vertical()
        .id_salt("hidden_scroll")
        .max_height(body_rect.height())
        .auto_shrink([false, false])
        .show(&mut body, |ui| {
            let (head, _) = ui.allocate_exact_size(vec2(ui.available_width().max(120.0), 30.0), Sense::hover());
            ui.painter().text(
                pos2(head.left() + 4.0, head.center().y),
                Align2::LEFT_CENTER,
                i18n::tr("Hidden elements"),
                FontId::new(12.0, family_semibold()),
                pal.muted,
            );
            for (i, selector) in selectors.iter().enumerate() {
                let row_w = ui.available_width().max(120.0);
                let (alloc, _) = ui.allocate_exact_size(vec2(row_w, 48.0), Sense::hover());
                let r = alloc.shrink2(vec2(0.0, 1.0));
                let hit = widgets::hit_button(ui, r, ("hidden_row", i), false);
                if hit.hovered() {
                    ui.painter().rect_filled(r, CornerRadius::same(8), pal.hover);
                }
                let btn_rect = Rect::from_center_size(pos2(r.right() - 52.0, r.center().y), vec2(88.0, 28.0));
                let sel_left = r.left() + 12.0;
                let sel_max = (btn_rect.left() - 12.0 - sel_left).max(40.0);
                let mono = FontId::new(12.5, FontFamily::Monospace);
                let sel = widgets::truncate_to_width(ui.painter(), selector, &mono, pal.ink, sel_max);
                ui.painter().text(pos2(sel_left, r.center().y - 7.0), Align2::LEFT_CENTER, sel, mono, pal.ink);
                ui.painter().text(
                    pos2(sel_left, r.center().y + 10.0),
                    Align2::LEFT_CENTER,
                    i18n::tr("Hidden on every visit to this site"),
                    FontId::new(11.0, FontFamily::Proportional),
                    pal.muted,
                );
                let btn = widgets::quiet_button(ui, btn_rect, ("hidden_show", i), i18n::tr("Show again"), pal);
                if btn.clicked() {
                    remove = Some(selector.clone());
                }
            }
            if private {
                let (note, _) = ui.allocate_exact_size(vec2(ui.available_width().max(120.0), 48.0), Sense::hover());
                let font = FontId::new(11.5, FontFamily::Proportional);
                let mut y = note.top() + 18.0;
                for line in widgets::wrap_text(ui.painter(), i18n::tr("Rules added in a private tab last only while that tab is open."), &font, pal.muted, note.width().max(120.0) - 8.0) {
                    ui.painter().text(pos2(note.left() + 4.0, y), Align2::LEFT_CENTER, line, font.clone(), pal.muted);
                    y += 16.0;
                }
            }
        });
    if let Some(selector) = remove {
        app.remove_hidden_rule(&selector, &ctx);
    }
}

// ----------------------------------------------------------------------
// Settings
// ----------------------------------------------------------------------

fn slot(ui: &mut Ui, h: f32, inner_w: f32, offset: f32) -> Rect {
    let (alloc, _) = ui.allocate_exact_size(vec2(ui.available_width().max(120.0), h), Sense::hover());
    Rect::from_min_size(pos2(alloc.left() + offset, alloc.top()), vec2(inner_w, h))
}

fn section_heading(ui: &mut Ui, inner_w: f32, offset: f32, text: &'static str, pal: &Palette) -> Rect {
    let r = slot(ui, 34.0, inner_w, offset);
    ui.painter().text(
        pos2(r.left() + 4.0, r.bottom() - 12.0),
        Align2::LEFT_CENTER,
        i18n::tr(text).to_uppercase(),
        FontId::new(11.0, family_semibold()),
        pal.muted,
    );
    r
}

fn toggle_switch(ui: &mut Ui, rect: Rect, salt: impl std::hash::Hash + std::fmt::Debug, on: bool, enabled: bool, pal: &Palette) -> egui::Response {
    let hit = widgets::hit_button(ui, rect, salt, enabled);
    let track = Rect::from_center_size(rect.center(), vec2(36.0, 20.0));
    let fill = if enabled && on { pal.ink } else { pal.tile };
    ui.painter().rect_filled(track, CornerRadius::same(10), fill);
    if hit.hovered() && enabled {
        ui.painter().rect_stroke(
            track.expand(2.0),
            CornerRadius::same(12),
            Stroke::new(1.0, pal.faint),
            StrokeKind::Inside,
        );
    }
    let knob_x = if on { track.right() - 10.0 } else { track.left() + 10.0 };
    let knob_color = if !enabled {
        pal.faint
    } else if on {
        pal.on_ink
    } else {
        pal.muted
    };
    ui.painter().circle_filled(pos2(knob_x, track.center().y), 7.0, knob_color);
    hit
}

fn segmented(
    ui: &mut Ui,
    rect: Rect,
    salt: &'static str,
    labels: &[&str],
    selected: usize,
    pal: &Palette,
) -> Option<usize> {
    ui.painter()
        .rect_filled(rect, CornerRadius::same(9), pal.wash);
    let n = labels.len().max(1) as f32;
    let w = rect.width() / n;
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + i as f32 * w, rect.top()), vec2(w, rect.height()));
        let inner = r.shrink2(vec2(2.5, 2.5));
        let hit = widgets::hit_button(ui, inner, (salt, i), true);
        if i == selected {
            ui.painter()
                .rect_filled(inner, CornerRadius::same(7), pal.ink);
        } else if hit.hovered() {
            ui.painter()
                .rect_filled(inner, CornerRadius::same(7), pal.hover);
        }
        let color = if i == selected {
            pal.on_ink
        } else if hit.hovered() {
            pal.ink
        } else {
            pal.muted
        };
        let font = if i == selected {
            FontId::new(12.0, family_semibold())
        } else {
            FontId::new(12.0, FontFamily::Proportional)
        };
        let text = widgets::truncate_to_width(ui.painter(), label, &font, color, (inner.width() - 8.0).max(10.0));
        ui.painter()
            .text(inner.center(), Align2::CENTER_CENTER, text, font, color);
        if hit.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

fn hairline_row(ui: &Ui, r: Rect, pal: &Palette) {
    ui.painter().line_segment(
        [pos2(r.left() + 4.0, r.bottom() - 0.5), pos2(r.right() - 4.0, r.bottom() - 0.5)],
        Stroke::new(1.0, pal.hairline),
    );
}

fn two_line_label(ui: &Ui, left: f32, r: Rect, title: &'static str, subtitle: &'static str, pal: &Palette, max_w: f32) {
    two_line_label_text(ui, left, r, i18n::tr(title), i18n::tr(subtitle), pal, max_w);
}

fn two_line_label_text(ui: &Ui, left: f32, r: Rect, title: &str, subtitle: &str, pal: &Palette, max_w: f32) {
    let title_font = FontId::new(14.0, FontFamily::Proportional);
    let sub_font = FontId::new(12.0, FontFamily::Proportional);
    let title_text = widgets::truncate_to_width(ui.painter(), title, &title_font, pal.ink, max_w);
    ui.painter().text(pos2(left, r.top() + 22.0), Align2::LEFT_CENTER, title_text, title_font, pal.ink);
    let lines = widgets::wrap_text(ui.painter(), subtitle, &sub_font, pal.muted, max_w);
    // Only the lines the row is tall enough for: a caption cut by the next
    // row looks broken.
    let line_h = 16.0;
    let fit = ((((r.height() - 49.0) / line_h).floor()) as usize + 1).clamp(2, 3);
    let mut y = r.top() + 42.0;
    for line in lines.into_iter().take(fit) {
        ui.painter().text(pos2(left, y), Align2::LEFT_CENTER, line, sub_font.clone(), pal.muted);
        y += line_h;
    }
}

enum SettingsAct {
    Theme(ThemePref),
    Language(Lang),
    ReaderWidth(ReaderWidth),
    ReaderSize(ReaderSize),
    Engine(SearchEngine),
    Suggestions(bool),
    EngineSuggestions(bool),
    Passwords(bool),
    Adblock(bool),
    AdblockHere(bool),
    ResumeShield(String),
    ClearData,
    RestoreSession(bool),
    Sidebar(bool),
    AddExtension,
    RemoveExtension(String),
    ExtensionEnabled(String, bool),
    OpenExtensionsFolder,
    AgentControl(bool),
    ApplyNetwork,
    CheckProxy,
    CheckUpdates,
    InstallUpdate,
}

fn draw_settings(app: &mut App, ui: &mut Ui, rect: Rect, pal: &Palette) {
    let ctx = ui.ctx().clone();
    let body_width = (rect.width() - PAD_X * 2.0).max(120.0);
    let inner_w = body_width.min(700.0);
    let offset = (body_width - inner_w) * 0.5;
    let x0 = rect.left() + PAD_X + offset;
    let close_right = rect.right() - PAD_X;
    let header_bottom = panel_header(
        app,
        ui,
        x0,
        rect.top() + 6.0,
        close_right,
        "Settings",
        "Make INZONE yours. Changes save as you make them.",
        pal,
    );

    let body_rect = Rect::from_min_max(
        pos2(rect.left() + PAD_X, header_bottom),
        pos2(rect.right() - PAD_X, rect.bottom() - 10.0),
    );
    let mut body = widgets::child_ui(ui, body_rect, Layout::top_down(Align::Min));
    body.spacing_mut().item_spacing.y = 0.0;
    let stacked = inner_w < 560.0;
    let mut actions: Vec<SettingsAct> = Vec::new();

    ScrollArea::vertical()
        .id_salt("settings_scroll")
        .max_height(body_rect.height())
        .auto_shrink([false, false])
        .show(&mut body, |ui| {
            let _ = slot(ui, 8.0, inner_w, offset);

            // ---------------- Appearance ----------------
            section_heading(ui, inner_w, offset, "Appearance", pal);
            {
                let h = if stacked { 104.0 } else { 70.0 };
                let r = slot(ui, h, inner_w, offset);
                let ctrl_w = if stacked { inner_w } else { 246.0f32.min(inner_w * 0.5) };
                let ctrl = if stacked {
                    Rect::from_min_size(pos2(r.left(), r.top() + 60.0), vec2(ctrl_w, 34.0))
                } else {
                    Rect::from_min_size(pos2(r.right() - ctrl_w, r.top() + 18.0), vec2(ctrl_w, 34.0))
                };
                let label_w = if stacked { inner_w - 8.0 } else { (ctrl.left() - 18.0 - (r.left() + 4.0)).max(60.0) };
                two_line_label(ui, r.left() + 4.0, r, i18n::tr("Theme"), i18n::tr("The frame and the pages follow."), pal, label_w);
                let labels: Vec<&str> = ThemePref::ALL.iter().map(|t| i18n::tr(t.label())).collect();
                let sel = ThemePref::ALL.iter().position(|t| *t == app.prefs.theme).unwrap_or(0);
                if let Some(i) = segmented(ui, ctrl, "theme_seg", &labels, sel, pal) {
                    actions.push(SettingsAct::Theme(ThemePref::ALL[i]));
                }
                hairline_row(ui, r, pal);
            }
            {
                let h = if stacked { 104.0 } else { 70.0 };
                let r = slot(ui, h, inner_w, offset);
                let ctrl_w = if stacked { inner_w } else { 246.0f32.min(inner_w * 0.5) };
                let ctrl = if stacked {
                    Rect::from_min_size(pos2(r.left(), r.top() + 60.0), vec2(ctrl_w, 34.0))
                } else {
                    Rect::from_min_size(pos2(r.right() - ctrl_w, r.top() + 18.0), vec2(ctrl_w, 34.0))
                };
                let label_w = if stacked { inner_w - 8.0 } else { (ctrl.left() - 18.0 - (r.left() + 4.0)).max(60.0) };
                two_line_label(ui, r.left() + 4.0, r, i18n::tr("Language"), i18n::tr("The words in the interface."), pal, label_w);
                let labels: Vec<&str> = Lang::ALL.iter().map(|l| l.label()).collect();
                let sel = Lang::ALL.iter().position(|l| *l == app.prefs.language).unwrap_or(0);
                if let Some(i) = segmented(ui, ctrl, "language_seg", &labels, sel, pal) {
                    actions.push(SettingsAct::Language(Lang::ALL[i]));
                }
                hairline_row(ui, r, pal);
            }
            {
                let h = if stacked { 104.0 } else { 70.0 };
                let r = slot(ui, h, inner_w, offset);
                let ctrl_w = if stacked { inner_w } else { 246.0f32.min(inner_w * 0.5) };
                let ctrl = if stacked {
                    Rect::from_min_size(pos2(r.left(), r.top() + 60.0), vec2(ctrl_w, 34.0))
                } else {
                    Rect::from_min_size(pos2(r.right() - ctrl_w, r.top() + 18.0), vec2(ctrl_w, 34.0))
                };
                let label_w = if stacked { inner_w - 8.0 } else { (ctrl.left() - 18.0 - (r.left() + 4.0)).max(60.0) };
                two_line_label(ui, r.left() + 4.0, r, "Reading width", "How wide the article sits.", pal, label_w);
                let labels: Vec<&str> = ReaderWidth::ALL.iter().map(|w| i18n::tr(w.label())).collect();
                let sel = ReaderWidth::ALL.iter().position(|w| *w == app.prefs.reader_width).unwrap_or(1);
                if let Some(i) = segmented(ui, ctrl, "reader_width_seg", &labels, sel, pal) {
                    actions.push(SettingsAct::ReaderWidth(ReaderWidth::ALL[i]));
                }
                hairline_row(ui, r, pal);
            }
            {
                let h = if stacked { 104.0 } else { 70.0 };
                let r = slot(ui, h, inner_w, offset);
                let ctrl_w = if stacked { inner_w } else { 246.0f32.min(inner_w * 0.5) };
                let ctrl = if stacked {
                    Rect::from_min_size(pos2(r.left(), r.top() + 60.0), vec2(ctrl_w, 34.0))
                } else {
                    Rect::from_min_size(pos2(r.right() - ctrl_w, r.top() + 18.0), vec2(ctrl_w, 34.0))
                };
                let label_w = if stacked { inner_w - 8.0 } else { (ctrl.left() - 18.0 - (r.left() + 4.0)).max(60.0) };
                two_line_label(ui, r.left() + 4.0, r, "Reading text size", "The article's text.", pal, label_w);
                let labels: Vec<&str> = ReaderSize::ALL.iter().map(|s| i18n::tr(s.label())).collect();
                let sel = ReaderSize::ALL.iter().position(|s| *s == app.prefs.reader_size).unwrap_or(1);
                if let Some(i) = segmented(ui, ctrl, "reader_size_seg", &labels, sel, pal) {
                    actions.push(SettingsAct::ReaderSize(ReaderSize::ALL[i]));
                }
                hairline_row(ui, r, pal);
            }
            let _ = slot(ui, 14.0, inner_w, offset);

            // ---------------- Search ----------------
            section_heading(ui, inner_w, offset, "Search", pal);
            {
                let h = if stacked { 108.0 } else { 72.0 };
                let r = slot(ui, h, inner_w, offset);
                let ctrl_w = if stacked { inner_w } else { 326.0f32.min(inner_w * 0.52) };
                let ctrl = if stacked {
                    Rect::from_min_size(pos2(r.left(), r.top() + 62.0), vec2(ctrl_w, 34.0))
                } else {
                    Rect::from_min_size(pos2(r.right() - ctrl_w, r.top() + 19.0), vec2(ctrl_w, 34.0))
                };
                let label_w = if stacked { inner_w - 8.0 } else { (ctrl.left() - 18.0 - (r.left() + 4.0)).max(60.0) };
                two_line_label(ui, r.left() + 4.0, r, "Search engine", "Used when what you type isn't an address.", pal, label_w);
                let labels: Vec<&str> = SearchEngine::ALL.iter().map(|e| e.name()).collect();
                let sel = SearchEngine::ALL.iter().position(|e| *e == app.prefs.engine).unwrap_or(0);
                if let Some(i) = segmented(ui, ctrl, "engine_seg", &labels, sel, pal) {
                    actions.push(SettingsAct::Engine(SearchEngine::ALL[i]));
                }
                hairline_row(ui, r, pal);
            }
            {
                let r = slot(ui, 72.0, inner_w, offset);
                let sw = Rect::from_center_size(pos2(r.right() - 28.0, r.center().y), vec2(48.0, 36.0));
                two_line_label(ui, r.left() + 4.0, r, "Suggestions in the field", "Open tabs, history and bookmarks answer as you type. Nothing leaves the PC.", pal, (sw.left() - 16.0 - (r.left() + 4.0)).max(60.0));
                let on = app.prefs.suggestions;
                if toggle_switch(ui, sw, "set_suggestions", on, true, pal).clicked() {
                    actions.push(SettingsAct::Suggestions(!on));
                }
                hairline_row(ui, r, pal);
            }
            {
                let r = slot(ui, 72.0, inner_w, offset);
                let sw = Rect::from_center_size(pos2(r.right() - 28.0, r.center().y), vec2(48.0, 36.0));
                two_line_label(ui, r.left() + 4.0, r, "Suggestions from your search engine", "Partial searches are sent to the engine as you type - never in private tabs, and never addresses, paths, emails or long keys. Off unless you turn it on.", pal, (sw.left() - 16.0 - (r.left() + 4.0)).max(60.0));
                let on = app.prefs.engine_suggestions;
                if toggle_switch(ui, sw, "set_engine_suggestions", on, app.prefs.suggestions, pal).clicked() {
                    actions.push(SettingsAct::EngineSuggestions(!on));
                }
                hairline_row(ui, r, pal);
            }
            let _ = slot(ui, 14.0, inner_w, offset);

            // ---------------- Privacy ----------------
            section_heading(ui, inner_w, offset, "Privacy", pal);
            {
                let r = slot(ui, 72.0, inner_w, offset);
                let sw = Rect::from_center_size(pos2(r.right() - 28.0, r.center().y), vec2(48.0, 36.0));
                two_line_label(ui, r.left() + 4.0, r, "Save passwords and fill forms", "Kept in this PC's WebView2 profile, encrypted by Windows. Nothing leaves the machine; Clear cookies & data wipes it.", pal, (sw.left() - 16.0 - (r.left() + 4.0)).max(60.0));
                let on = app.prefs.passwords;
                if toggle_switch(ui, sw, "set_passwords", on, true, pal).clicked() {
                    actions.push(SettingsAct::Passwords(!on));
                }
                hairline_row(ui, r, pal);
            }
            {
                let r = slot(ui, 72.0, inner_w, offset);
                let sw = Rect::from_center_size(pos2(r.right() - 28.0, r.center().y), vec2(48.0, 36.0));
                two_line_label(ui, r.left() + 4.0, r, "Let coding agents use INZONE", "A local MCP bridge (inzone.exe --mcp) can read pages and act. Every action that touches a tab or page still shows Allow / Deny in the window.", pal, (sw.left() - 16.0 - (r.left() + 4.0)).max(60.0));
                let on = app.prefs.agent_control;
                if toggle_switch(ui, sw, "set_agent_control", on, true, pal).clicked() {
                    actions.push(SettingsAct::AgentControl(!on));
                }
                hairline_row(ui, r, pal);
            }
            {
                let r = slot(ui, 76.0, inner_w, offset);
                let sw = Rect::from_center_size(pos2(r.right() - 28.0, r.center().y), vec2(48.0, 36.0));
                two_line_label(ui, r.left() + 4.0, r, "Block ads and trackers", "Hides the usual ad slots before the page paints and strips tracking parameters from addresses. Off for one site if something breaks.", pal, (sw.left() - 16.0 - (r.left() + 4.0)).max(60.0));
                let on = app.prefs.adblock;
                if toggle_switch(ui, sw, "set_adblock", on, true, pal).clicked() {
                    actions.push(SettingsAct::Adblock(!on));
                }
                hairline_row(ui, r, pal);
            }
            if let Some(host) = app.tabs[app.active].host() {
                let site = crate::logic::site_key(&host);
                let r = slot(ui, 64.0, inner_w, offset);
                let sw = Rect::from_center_size(pos2(r.right() - 28.0, r.center().y), vec2(48.0, 36.0));
                let paused = app.is_shield_paused(&site);
                let (title, subtitle) = if paused {
                    (format!("{} {site}", i18n::tr("Ad blocking on")), i18n::tr("Off for this site only.").to_string())
                } else {
                    (format!("{} {site}", i18n::tr("Ad blocking on")), i18n::tr("On here, following the setting above.").to_string())
                };
                two_line_label_text(ui, r.left() + 4.0, r, &title, &subtitle, pal, (sw.left() - 16.0 - (r.left() + 4.0)).max(60.0));
                if toggle_switch(ui, sw, "set_adblock_here", !paused, app.prefs.adblock, pal).clicked() {
                    actions.push(SettingsAct::AdblockHere(paused));
                }
                hairline_row(ui, r, pal);
            }
            if !app.prefs.shield_paused.is_empty() {
                let r = slot(ui, 26.0, inner_w, offset);
                ui.painter().text(
                    pos2(r.left() + 4.0, r.center().y + 2.0),
                    Align2::LEFT_CENTER,
                    i18n::tr("PAUSED SITES"),
                    FontId::new(10.5, family_semibold()),
                    pal.muted,
                );
                let paused_sites = app.prefs.shield_paused.clone();
                for (i, site) in paused_sites.iter().enumerate() {
                    let row = slot(ui, 40.0, inner_w, offset);
                    let btn = Rect::from_center_size(pos2(row.right() - 52.0, row.center().y), vec2(84.0, 28.0));
                    ui.painter().text(pos2(row.left() + 8.0, row.center().y), Align2::LEFT_CENTER, site, FontId::new(13.0, FontFamily::Proportional), pal.ink);
                    if widgets::quiet_button(ui, btn, ("resume_shield", i), i18n::tr("Resume"), pal).clicked() {
                        actions.push(SettingsAct::ResumeShield(site.clone()));
                    }
                    hairline_row(ui, row, pal);
                }
            }
            {
                let stacked_row = inner_w < 520.0;
                let h = if stacked_row { 122.0 } else { 76.0 };
                let r = slot(ui, h, inner_w, offset);
                let btn_w: f32 = 190.0;
                let btn_rect = if stacked_row {
                    Rect::from_min_size(pos2(r.left(), r.top() + 68.0), vec2(btn_w.min(inner_w), 32.0))
                } else {
                    Rect::from_center_size(pos2(r.right() - btn_w * 0.5, r.center().y), vec2(btn_w, 32.0))
                };
                let label_w = if stacked_row { inner_w - 8.0 } else { (btn_rect.left() - 16.0 - (r.left() + 4.0)).max(60.0) };
                two_line_label(ui, r.left() + 4.0, r, "Cookies and site data", "Clear cookies, site storage and cached files. Open tabs stay where they are.", pal, label_w);
                let label = if app.confirm_clear_data { i18n::tr("Click again to clear") } else { i18n::tr("Clear cookies & data") };
                let hit = widgets::quiet_button(ui, btn_rect, "clear_browsing_data", label, pal);
                if app.confirm_clear_data {
                    ui.painter().rect_stroke(btn_rect, CornerRadius::same(8), Stroke::new(1.0, pal.danger), StrokeKind::Inside);
                }
                if hit.clicked() {
                    actions.push(SettingsAct::ClearData);
                }
                hairline_row(ui, r, pal);
            }
            let _ = slot(ui, 14.0, inner_w, offset);

            // ---------------- Tabs ----------------
            section_heading(ui, inner_w, offset, "Tabs", pal);
            {
                let r = slot(ui, 70.0, inner_w, offset);
                let sw = Rect::from_center_size(pos2(r.right() - 28.0, r.center().y), vec2(48.0, 36.0));
                two_line_label(ui, r.left() + 4.0, r, "Reopen tabs from your last session", "Private tabs and blank ones are never remembered. Restored tabs wait to load until you click them.", pal, (sw.left() - 16.0 - (r.left() + 4.0)).max(60.0));
                let on = app.prefs.restore_session;
                if toggle_switch(ui, sw, "set_restore_session", on, true, pal).clicked() {
                    actions.push(SettingsAct::RestoreSession(!on));
                }
                hairline_row(ui, r, pal);
            }
            {
                let r = slot(ui, 62.0, inner_w, offset);
                let sw = Rect::from_center_size(pos2(r.right() - 28.0, r.center().y), vec2(48.0, 36.0));
                two_line_label(ui, r.left() + 4.0, r, "Keep the column open", "Tab or Ctrl+S folds it away.", pal, (sw.left() - 16.0 - (r.left() + 4.0)).max(60.0));
                let on = app.prefs.sidebar_visible;
                if toggle_switch(ui, sw, "set_sidebar_visible", on, true, pal).clicked() {
                    actions.push(SettingsAct::Sidebar(!on));
                }
                hairline_row(ui, r, pal);
            }
            let _ = slot(ui, 14.0, inner_w, offset);

            // ---------------- Shortcuts ----------------
            section_heading(ui, inner_w, offset, "Shortcuts", pal);
            {
                let overrides = app.prefs.shortcuts.clone();
                let capturing = app.capturing_shortcut;
                for (i, action) in crate::keys::Action::ALL.iter().enumerate() {
                    let r = slot(ui, 30.0, inner_w, offset);
                    let combo = crate::keys::combo_for(*action, &overrides);
                    let is_capturing = capturing == Some(*action);
                    let pill = Rect::from_min_size(
                        pos2(r.right() - 150.0, r.center().y - 11.0),
                        vec2(140.0, 22.0),
                    );
                    ui.painter().text(
                        pos2(r.left() + 4.0, r.center().y),
                        Align2::LEFT_CENTER,
                        i18n::tr(action.label()),
                        FontId::new(12.5, FontFamily::Proportional),
                        pal.ink,
                    );
                    let hit = widgets::hit_button(ui, pill, ("key_pill", i), true);
                    if hit.hovered() || is_capturing {
                        ui.painter()
                            .rect_filled(pill, CornerRadius::same(3), pal.hover);
                    }
                    ui.painter().rect_stroke(
                        pill,
                        CornerRadius::same(3),
                        Stroke::new(1.0, if is_capturing { pal.accent } else { pal.hairline }),
                        StrokeKind::Inside,
                    );
                    let shown = if is_capturing {
                        i18n::tr("press keys…").to_string()
                    } else {
                        combo.clone()
                    };
                    let color = if is_capturing { pal.accent } else { pal.muted };
                    let text = widgets::truncate_to_width(
                        ui.painter(),
                        &shown,
                        &FontId::new(11.0, FontFamily::Proportional),
                        color,
                        128.0,
                    );
                    ui.painter().text(
                        pill.center(),
                        Align2::CENTER_CENTER,
                        text,
                        FontId::new(11.0, FontFamily::Proportional),
                        color,
                    );
                    let hit = widgets::with_label(hit, format!("{}: {combo}", i18n::tr(action.label())));
                    if hit.clicked() {
                        app.capturing_shortcut = Some(*action);
                    }
                    hairline_row(ui, r, pal);
                }
                let r = slot(ui, 36.0, inner_w, offset);
                let reset_rect =
                    Rect::from_min_size(pos2(r.left(), r.top() + 5.0), vec2(96.0, 26.0));
                if widgets::quiet_button(ui, reset_rect, "reset_shortcuts", i18n::tr("Reset all"), pal)
                    .clicked()
                {
                    app.prefs.shortcuts.clear();
                    app.store.save_prefs(&app.prefs);
                    app.push_combos_to_pages();
                }
                hairline_row(ui, r, pal);
            }
            let _ = slot(ui, 14.0, inner_w, offset);

            // ---------------- Network ----------------
            section_heading(ui, inner_w, offset, "Network", pal);
            let look = |pal: &Palette| FieldLook {
                bg: pal.ground,
                border: pal.hairline,
                border_hover: theme::mix(pal.hairline, pal.ink, 0.30),
                text: pal.ink,
                hint: pal.faint,
                corner: 4,
                inner_pad_left: 10.0,
                inner_pad_right: 10.0,
            };
            {
                let field_w = if stacked { inner_w } else { 300.0f32.min(inner_w * 0.52) };
                let r = slot(ui, 84.0, inner_w, offset);
                let field_rect = if stacked {
                    Rect::from_min_size(pos2(r.left(), r.top() + 34.0), vec2(field_w, 26.0))
                } else {
                    Rect::from_min_size(pos2(r.right() - field_w, r.top() + 18.0), vec2(field_w, 26.0))
                };
                two_line_label(ui, r.left() + 4.0, r, "Proxy", "Empty is a direct connection. http://host:port or socks5://host:port.", pal, (field_rect.left() - 16.0 - (r.left() + 4.0)).max(60.0));
                let id = egui::Id::unique("set_proxy_input");
                let focused = ui.ctx().memory(|m| m.has_focus(id));
                let _ = widgets::text_field_id(ui, id, field_rect, &mut app.proxy_text, "http://127.0.0.1:8080", &look(pal), None, focused);
                hairline_row(ui, r, pal);
            }
            {
                // The usual local endpoints, filled in and applied at once.
                let r = slot(ui, 40.0, inner_w, offset);
                let mut x = r.left() + 4.0;
                for (salt, label, value, w) in [
                    ("proxy_direct", "Direct", "", 70.0),
                    ("proxy_tor", "Tor", "socks5://127.0.0.1:9050", 60.0),
                    ("proxy_http", "Local HTTP", "http://127.0.0.1:8080", 96.0),
                ] {
                    let b = Rect::from_min_size(pos2(x, r.top() + 6.0), vec2(w, 26.0));
                    if widgets::quiet_button(ui, b, salt, i18n::tr(label), pal).clicked() {
                        // Fill the field: Check tests it, Apply commits it.
                        app.proxy_text = value.to_string();
                    }
                    x += w + 8.0;
                }
                hairline_row(ui, r, pal);
            }
            {
                let field_w = if stacked { inner_w } else { 300.0f32.min(inner_w * 0.52) };
                let r = slot(ui, 84.0, inner_w, offset);
                let field_rect = if stacked {
                    Rect::from_min_size(pos2(r.left(), r.top() + 34.0), vec2(field_w, 26.0))
                } else {
                    Rect::from_min_size(pos2(r.right() - field_w, r.top() + 18.0), vec2(field_w, 26.0))
                };
                two_line_label(ui, r.left() + 4.0, r, "User agent", "Empty keeps the normal one. Some sites serve different pages to different browsers.", pal, (field_rect.left() - 16.0 - (r.left() + 4.0)).max(60.0));
                let id = egui::Id::unique("set_ua_input");
                let focused = ui.ctx().memory(|m| m.has_focus(id));
                let _ = widgets::text_field_id(ui, id, field_rect, &mut app.ua_text, "Mozilla/5.0 (Windows NT 10.0; Win64; x64)", &look(pal), None, focused);
                hairline_row(ui, r, pal);
            }
            {
                let r = slot(ui, 40.0, inner_w, offset);
                let apply_rect = Rect::from_min_size(pos2(r.left(), r.top() + 6.0), vec2(96.0, 26.0));
                if widgets::quiet_button(ui, apply_rect, "apply_network", i18n::tr("Apply"), pal).clicked() {
                    actions.push(SettingsAct::ApplyNetwork);
                }
                let check_rect = Rect::from_min_size(pos2(r.left() + 104.0, r.top() + 6.0), vec2(140.0, 26.0));
                if widgets::quiet_button(ui, check_rect, "check_proxy", i18n::tr("Check connection"), pal).clicked() {
                    actions.push(SettingsAct::CheckProxy);
                }
                hairline_row(ui, r, pal);
            }
            let _ = slot(ui, 14.0, inner_w, offset);

            // ---------------- Extensions ----------------
            section_heading(ui, inner_w, offset, "Extensions", pal);
            {
                let exts = app.extensions.clone();
                if exts.is_empty() {
                    let r = slot(ui, 40.0, inner_w, offset);
                    ui.painter().text(
                        pos2(r.left() + 4.0, r.center().y),
                        Align2::LEFT_CENTER,
                        "No extensions yet.",
                        FontId::new(12.5, FontFamily::Proportional),
                        pal.muted,
                    );
                    hairline_row(ui, r, pal);
                } else {
                    for (i, ext) in exts.iter().enumerate() {
                        let r = slot(ui, 44.0, inner_w, offset);
                        let btn = Rect::from_center_size(
                            pos2(r.right() - 40.0, r.center().y),
                            vec2(64.0, 26.0),
                        );
                        let sw = Rect::from_center_size(
                            pos2(btn.left() - 36.0, r.center().y),
                            vec2(44.0, 34.0),
                        );
                        let on = app.is_extension_enabled(&ext.id);
                        if toggle_switch(ui, sw, ("ext_toggle", i), on, true, pal).clicked() {
                            actions.push(SettingsAct::ExtensionEnabled(ext.id.clone(), !on));
                        }
                        ui.painter().text(
                            pos2(r.left() + 4.0, r.center().y - 8.0),
                            Align2::LEFT_CENTER,
                            &ext.name,
                            FontId::new(13.0, FontFamily::Proportional),
                            pal.ink,
                        );
                        ui.painter().text(
                            pos2(r.left() + 4.0, r.center().y + 10.0),
                            Align2::LEFT_CENTER,
                            format!("version {} · manifest v{}", ext.version, ext.manifest_version),
                            FontId::new(10.5, FontFamily::Proportional),
                            pal.muted,
                        );
                        if widgets::quiet_button(ui, btn, ("ext_remove", i), i18n::tr("Remove"), pal).clicked() {
                            actions.push(SettingsAct::RemoveExtension(ext.id.clone()));
                        }
                        hairline_row(ui, r, pal);
                    }
                }
                let r = slot(ui, 40.0, inner_w, offset);
                let add_rect = Rect::from_min_size(pos2(r.left(), r.top() + 6.0), vec2(124.0, 26.0));
                let folder_rect =
                    Rect::from_min_size(pos2(add_rect.right() + 8.0, r.top() + 6.0), vec2(110.0, 26.0));
                if widgets::quiet_button(ui, add_rect, "ext_add", i18n::tr("Add extension…"), pal).clicked() {
                    actions.push(SettingsAct::AddExtension);
                }
                if widgets::quiet_button(ui, folder_rect, "ext_folder", i18n::tr("Open folder"), pal).clicked() {
                    actions.push(SettingsAct::OpenExtensionsFolder);
                }
                hairline_row(ui, r, pal);
            }
            let _ = slot(ui, 14.0, inner_w, offset);

            // ---------------- About ----------------
            section_heading(ui, inner_w, offset, "About", pal);
            {
                let r = slot(ui, 132.0, inner_w, offset);
                widgets::draw_app_logo(ui.painter(), pos2(r.left() + 26.0, r.top() + 34.0), 24.0, app.logo.as_ref(), pal.ink);
                ui.painter().text(
                    pos2(r.left() + 48.0, r.top() + 26.0),
                    Align2::LEFT_CENTER,
                    APP_NAME,
                    FontId::new(19.0, family_semibold()),
                    pal.ink,
                );
                ui.painter().text(
                    pos2(r.left() + 48.0, r.top() + 48.0),
                    Align2::LEFT_CENTER,
                    format!("{} {VERSION} {} · Rust and WebView2", i18n::tr("Version"), i18n::tr("for Windows")),
                    FontId::new(12.5, FontFamily::Proportional),
                    pal.muted,
                );
                let about_font = FontId::new(12.5, FontFamily::Proportional);
                let mut y = r.top() + 76.0;
                for line in widgets::wrap_text(
                    ui.painter(),
                    i18n::tr("A quiet browser with one field, tabs that stay out of the way and nothing that wants your attention. Built in Rust on the WebView2 engine already on this PC, after Office Commun's Search for the Mac. MIT licensed."),
                    &about_font,
                    pal.muted,
                    inner_w - 16.0,
                ) {
                    ui.painter().text(pos2(r.left() + 4.0, y), Align2::LEFT_CENTER, line, about_font.clone(), pal.muted);
                    y += 18.0;
                }
            }
            {
                let update_version = app.update.as_ref().map(|u| u.version.clone());
                let downloading = app.update_download_rx.is_some();
                let r = slot(
                    ui,
                    if update_version.is_some() { 62.0 } else { 40.0 },
                    inner_w,
                    offset,
                );
                let btn =
                    Rect::from_min_size(pos2(r.left() + 4.0, r.top() + 6.0), vec2(170.0, 26.0));
                if widgets::quiet_button(ui, btn, "check_updates", i18n::tr("Check for updates"), pal)
                    .clicked()
                {
                    actions.push(SettingsAct::CheckUpdates);
                }
                if let Some(version) = update_version {
                    let label = if downloading {
                        i18n::tr("Downloading the update…").to_string()
                    } else {
                        format!("{} {version}", i18n::tr("Install update"))
                    };
                    let install = Rect::from_min_size(
                        pos2(btn.right() + 8.0, btn.top()),
                        vec2(176.0, 26.0),
                    );
                    if widgets::quiet_button(ui, install, "install_update", &label, pal).clicked()
                        && !downloading
                    {
                        actions.push(SettingsAct::InstallUpdate);
                    }
                    let status = if downloading {
                        format!("INZONE {version} · {}", i18n::tr("Downloading the update…"))
                    } else {
                        format!("INZONE {version} {}", i18n::tr("is ready to install"))
                    };
                    ui.painter().text(
                        pos2(btn.left(), r.top() + 44.0),
                        Align2::LEFT_CENTER,
                        widgets::truncate_to_width(
                            ui.painter(),
                            &status,
                            &FontId::new(11.5, FontFamily::Proportional),
                            pal.muted,
                            (inner_w - 8.0).max(80.0),
                        ),
                        FontId::new(11.5, FontFamily::Proportional),
                        pal.muted,
                    );
                }
            }
            let _ = slot(ui, 56.0, inner_w, offset);
        });

    for act in actions {
        match act {
            SettingsAct::Theme(t) => app.set_theme_pref(t, &ctx),
            SettingsAct::Language(l) => {
                app.prefs.language = l;
                i18n::set_language(l);
                app.store.save_prefs(&app.prefs);
            }
            SettingsAct::ReaderWidth(w) => {
                app.prefs.reader_width = w;
                app.store.save_prefs(&app.prefs);
                app.tune_reader();
            }
            SettingsAct::ReaderSize(s) => {
                app.prefs.reader_size = s;
                app.store.save_prefs(&app.prefs);
                app.tune_reader();
            }
            SettingsAct::Engine(e) => app.set_engine(e, &ctx),
            SettingsAct::Suggestions(v) => app.set_suggestions(v, &ctx),
            SettingsAct::EngineSuggestions(v) => app.set_engine_suggestions(v, &ctx),
            SettingsAct::Passwords(v) => app.set_passwords(v, &ctx),
            SettingsAct::Adblock(v) => app.set_adblock_global(v, &ctx),
            SettingsAct::AdblockHere(on) => app.set_adblock_here(on, &ctx),
            SettingsAct::ResumeShield(site) => app.resume_shield(&site, &ctx),
            SettingsAct::ClearData => {
                if app.confirm_clear_data {
                    app.clear_browsing_data(&ctx);
                } else {
                    app.confirm_clear_data = true;
                }
            }
            SettingsAct::RestoreSession(v) => app.set_restore_session(v, &ctx),
            SettingsAct::Sidebar(v) => app.set_sidebar_visible(v, &ctx),
            SettingsAct::AddExtension => app.add_extension(&ctx),
            SettingsAct::RemoveExtension(id) => app.remove_extension(&id, &ctx),
            SettingsAct::ExtensionEnabled(id, on) => app.set_extension_enabled(&id, on, &ctx),
            SettingsAct::AgentControl(on) => app.set_agent_control(on, &ctx),
            SettingsAct::ApplyNetwork => app.apply_network(&ctx),
            SettingsAct::CheckProxy => app.check_proxy(&ctx),
            SettingsAct::CheckUpdates => app.check_updates_now(&ctx),
            SettingsAct::InstallUpdate => app.install_update(&ctx),
            SettingsAct::OpenExtensionsFolder => {
                let dir = app.store.extensions_dir.to_string_lossy().to_string();
                app.open_external_path(&dir, false, &ctx);
            }
        }
    }
}
