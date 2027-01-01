//! Small hand-drawn vector icons and the reusable hit-target helpers. Search
//! has no icon font: every glyph is a few strokes so it stays crisp at any DPI
//! and never depends on a font shipped with the app.

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, pos2, vec2,
};
use egui::epaint::PathShape;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Back,
    Forward,
    Close,
    Plus,
    Minus,
    Maximize,
    Restore,
    Menu,
    Bookmark,
    BookmarkFilled,
    History,
    Download,
    Settings,
    Search,
    /// A shell prompt: the chevron before what you type.
    Prompt,
    /// The INZONE monogram: two uprights crossed by a diagonal, with a point
    /// at the top right and the bottom left.
    Inzone,
    Globe,
    Clock,
    Star,
    Tab,
    ChevronUp,
    ChevronDown,
    Reader,
    Shield,
    Hide,
    Copy,
    Trash,
    Folder,
    External,
    Pencil,
    Private,
    Check,
    Warning,
    Speaker,
    SpeakerMuted,
    Puzzle,
}

impl Icon {
    /// Every icon, for tests that draw them all.
    #[cfg(test)]
    pub const ALL: &'static [Icon] = &[
        Icon::Back,
        Icon::Forward,
        Icon::Close,
        Icon::Plus,
        Icon::Minus,
        Icon::Maximize,
        Icon::Restore,
        Icon::Menu,
        Icon::Bookmark,
        Icon::BookmarkFilled,
        Icon::History,
        Icon::Download,
        Icon::Settings,
        Icon::Search,
        Icon::Prompt,
        Icon::Inzone,
        Icon::Globe,
        Icon::Clock,
        Icon::Star,
        Icon::Tab,
        Icon::ChevronUp,
        Icon::ChevronDown,
        Icon::Reader,
        Icon::Shield,
        Icon::Hide,
        Icon::Copy,
        Icon::Trash,
        Icon::Folder,
        Icon::External,
        Icon::Pencil,
        Icon::Private,
        Icon::Check,
        Icon::Warning,
        Icon::Speaker,
        Icon::SpeakerMuted,
        Icon::Puzzle,
    ];
}

struct Pen<'a> {
    painter: &'a egui::Painter,
    center: Pos2,
    size: f32,
    color: Color32,
    w: f32,
}

impl Pen<'_> {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        pos2(
            self.center.x + (x - 0.5) * self.size,
            self.center.y + (y - 0.5) * self.size,
        )
    }

    fn line(&self, a: (f32, f32), b: (f32, f32)) {
        self.painter
            .line_segment([self.p(a.0, a.1), self.p(b.0, b.1)], Stroke::new(self.w, self.color));
    }

    fn poly(&self, pts: &[(f32, f32)], closed: bool) {
        let points: Vec<Pos2> = pts.iter().map(|(x, y)| self.p(*x, *y)).collect();
        let mut shape = if closed {
            PathShape::closed_line(points, Stroke::new(self.w, self.color))
        } else {
            PathShape::line(points, Stroke::new(self.w, self.color))
        };
        shape.fill = Color32::TRANSPARENT;
        self.painter.add(Shape::Path(shape));
    }

    fn fill_poly(&self, pts: &[(f32, f32)]) {
        let points: Vec<Pos2> = pts.iter().map(|(x, y)| self.p(*x, *y)).collect();
        self.painter
            .add(Shape::convex_polygon(points, self.color, Stroke::NONE));
    }

    fn circle(&self, cx: f32, cy: f32, r: f32, fill: bool) {
        let c = self.p(cx, cy);
        let radius = r * self.size;
        if fill {
            self.painter.circle_filled(c, radius, self.color);
        } else {
            self.painter
                .circle_stroke(c, radius, Stroke::new(self.w, self.color));
        }
    }

    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, radius: f32, fill: bool) {
        let r = Rect::from_two_pos(self.p(x0, y0), self.p(x1, y1));
        let cr = CornerRadius::same((radius * self.size).round().clamp(0.0, 255.0) as u8);
        if fill {
            self.painter.rect_filled(r, cr, self.color);
        } else {
            self.painter
                .rect_stroke(r, cr, Stroke::new(self.w, self.color), StrokeKind::Inside);
        }
    }
}

pub fn draw_icon(painter: &egui::Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    draw_icon_stroked(painter, center, size, icon, color, (size * 0.085).max(1.25));
}

pub fn draw_icon_stroked(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    icon: Icon,
    color: Color32,
    w: f32,
) {
    let pen = Pen {
        painter,
        center,
        size,
        color,
        w,
    };
    match icon {
        Icon::Back => {
            pen.line((0.8, 0.5), (0.24, 0.5));
            pen.poly(&[(0.42, 0.3), (0.22, 0.5), (0.42, 0.7)], false);
        }
        Icon::Forward => {
            pen.line((0.2, 0.5), (0.76, 0.5));
            pen.poly(&[(0.58, 0.3), (0.78, 0.5), (0.58, 0.7)], false);
        }
        Icon::Close => {
            pen.line((0.24, 0.24), (0.76, 0.76));
            pen.line((0.76, 0.24), (0.24, 0.76));
        }
        Icon::Plus => {
            pen.line((0.5, 0.22), (0.5, 0.78));
            pen.line((0.22, 0.5), (0.78, 0.5));
        }
        Icon::Minus => pen.line((0.22, 0.5), (0.78, 0.5)),
        Icon::Maximize => pen.rect(0.24, 0.24, 0.76, 0.76, 0.04, false),
        Icon::Restore => {
            pen.rect(0.18, 0.32, 0.64, 0.78, 0.04, false);
            pen.poly(&[(0.36, 0.3), (0.36, 0.22), (0.8, 0.22), (0.8, 0.66), (0.66, 0.66)], false);
        }
        Icon::Menu => {
            pen.line((0.2, 0.3), (0.8, 0.3));
            pen.line((0.2, 0.5), (0.8, 0.5));
            pen.line((0.2, 0.7), (0.8, 0.7));
        }
        Icon::Bookmark => {
            pen.poly(
                &[(0.3, 0.16), (0.7, 0.16), (0.7, 0.86), (0.5, 0.68), (0.3, 0.86)],
                true,
            );
        }
        Icon::BookmarkFilled => {
            // Two convex halves make a clean filled ribbon with a V notch.
            pen.fill_poly(&[(0.3, 0.16), (0.5, 0.16), (0.5, 0.68), (0.3, 0.86)]);
            pen.fill_poly(&[(0.5, 0.16), (0.7, 0.16), (0.7, 0.86), (0.5, 0.68)]);
        }
        Icon::History | Icon::Clock => {
            pen.circle(0.5, 0.5, 0.34, false);
            pen.poly(&[(0.5, 0.28), (0.5, 0.5), (0.66, 0.6)], false);
        }
        Icon::Download => {
            pen.line((0.5, 0.16), (0.5, 0.63));
            pen.poly(&[(0.32, 0.46), (0.5, 0.64), (0.68, 0.46)], false);
            pen.poly(&[(0.2, 0.7), (0.2, 0.84), (0.8, 0.84), (0.8, 0.7)], false);
        }
        Icon::Settings => {
            pen.circle(0.5, 0.5, 0.12, false);
            pen.circle(0.5, 0.5, 0.25, false);
            for k in 0..8 {
                let a = (k as f32 * 45.0).to_radians();
                let (s, c) = (a.sin(), a.cos());
                pen.line((0.5 + 0.27 * s, 0.5 + 0.27 * c), (0.5 + 0.37 * s, 0.5 + 0.37 * c));
            }
        }
        Icon::Search => {
            pen.circle(0.43, 0.43, 0.24, false);
            pen.line((0.61, 0.61), (0.83, 0.83));
        }
        Icon::Prompt => {
            pen.poly(&[(0.34, 0.26), (0.58, 0.5), (0.34, 0.74)], false);
            pen.line((0.62, 0.74), (0.78, 0.74));
        }
        Icon::Inzone => {
            pen.fill_poly(&[(0.31, 0.14), (0.39, 0.14), (0.39, 0.86), (0.31, 0.86)]);
            pen.fill_poly(&[(0.61, 0.14), (0.69, 0.14), (0.69, 0.86), (0.61, 0.86)]);
            pen.fill_poly(&[(0.35, 0.14), (0.69, 0.40), (0.35, 0.40)]);
            pen.fill_poly(&[(0.65, 0.86), (0.31, 0.60), (0.65, 0.60)]);
        }
        Icon::Globe => {
            pen.circle(0.5, 0.5, 0.34, false);
            pen.line((0.16, 0.5), (0.84, 0.5));
            pen.poly(
                &[(0.5, 0.16), (0.36, 0.5), (0.5, 0.84), (0.64, 0.5)],
                true,
            );
        }
        Icon::Star => {
            star_points(&pen, false);
        }
        Icon::Tab => {
            pen.poly(
                &[(0.18, 0.22), (0.44, 0.22), (0.52, 0.32), (0.82, 0.32), (0.82, 0.8), (0.18, 0.8)],
                true,
            );
        }
        Icon::ChevronUp => pen.poly(&[(0.3, 0.62), (0.5, 0.4), (0.7, 0.62)], false),
        Icon::ChevronDown => pen.poly(&[(0.3, 0.38), (0.5, 0.6), (0.7, 0.38)], false),
        Icon::Reader => {
            pen.poly(
                &[
                    (0.5, 0.28),
                    (0.38, 0.2),
                    (0.22, 0.18),
                    (0.14, 0.22),
                    (0.14, 0.8),
                    (0.22, 0.76),
                    (0.38, 0.78),
                    (0.5, 0.86),
                    (0.62, 0.78),
                    (0.78, 0.76),
                    (0.86, 0.8),
                    (0.86, 0.22),
                    (0.78, 0.18),
                    (0.62, 0.2),
                ],
                true,
            );
            pen.line((0.5, 0.28), (0.5, 0.86));
            pen.line((0.24, 0.4), (0.4, 0.42));
            pen.line((0.24, 0.55), (0.4, 0.57));
            pen.line((0.6, 0.42), (0.76, 0.4));
            pen.line((0.6, 0.57), (0.76, 0.55));
        }
        Icon::Shield => {
            pen.poly(
                &[
                    (0.5, 0.13),
                    (0.8, 0.24),
                    (0.8, 0.52),
                    (0.7, 0.72),
                    (0.5, 0.88),
                    (0.3, 0.72),
                    (0.2, 0.52),
                    (0.2, 0.24),
                ],
                true,
            );
            pen.poly(&[(0.35, 0.5), (0.46, 0.62), (0.66, 0.4)], false);
        }
        Icon::Hide => {
            eye_outline(&pen);
            pen.line((0.2, 0.8), (0.8, 0.2));
        }
        Icon::Private => {
            // A small mask: wing-shaped lenses with a bridge.
            pen.ellipse_outline(0.34, 0.52, 0.2, 0.14);
            pen.ellipse_outline(0.68, 0.52, 0.2, 0.14);
            pen.line((0.53, 0.5), (0.49, 0.5));
            pen.line((0.16, 0.42), (0.36, 0.34));
            pen.line((0.86, 0.42), (0.66, 0.34));
        }
        Icon::Copy => {
            pen.rect(0.32, 0.3, 0.8, 0.82, 0.06, false);
            pen.poly(&[(0.2, 0.66), (0.2, 0.18), (0.66, 0.18)], false);
        }
        Icon::Trash => {
            pen.line((0.2, 0.3), (0.8, 0.3));
            pen.poly(&[(0.38, 0.3), (0.4, 0.18), (0.6, 0.18), (0.62, 0.3)], false);
            pen.poly(&[(0.28, 0.3), (0.32, 0.84), (0.68, 0.84), (0.72, 0.3)], false);
            pen.line((0.43, 0.42), (0.44, 0.72));
            pen.line((0.57, 0.42), (0.56, 0.72));
        }
        Icon::Folder => {
            pen.poly(
                &[(0.14, 0.28), (0.4, 0.28), (0.48, 0.38), (0.86, 0.38), (0.86, 0.8), (0.14, 0.8)],
                true,
            );
        }
        Icon::Puzzle => {
            // A puzzle piece: a square with a tab on the top and one on the
            // right, and a round bite on the left.
            pen.poly(
                &[
                    (0.36, 0.2),
                    (0.36, 0.3),
                    (0.2, 0.3),
                    (0.2, 0.78),
                    (0.68, 0.78),
                    (0.68, 0.62),
                    (0.8, 0.62),
                    (0.8, 0.4),
                    (0.68, 0.4),
                    (0.68, 0.3),
                    (0.58, 0.3),
                    (0.58, 0.18),
                    (0.46, 0.18),
                    (0.46, 0.3),
                ],
                true,
            );
        }
        Icon::External => {
            pen.poly(&[(0.56, 0.2), (0.82, 0.2), (0.82, 0.46)], false);
            pen.line((0.82, 0.2), (0.44, 0.58));
            pen.poly(&[(0.42, 0.3), (0.2, 0.3), (0.2, 0.8), (0.7, 0.8), (0.7, 0.56)], false);
        }
        Icon::Pencil => {
            pen.poly(&[(0.2, 0.8), (0.26, 0.58), (0.62, 0.22), (0.78, 0.38), (0.42, 0.74)], true);
            pen.line((0.26, 0.58), (0.42, 0.74));
            pen.line((0.2, 0.8), (0.24, 0.68));
        }
        Icon::Check => pen.poly(&[(0.22, 0.52), (0.42, 0.72), (0.78, 0.3)], false),
        Icon::Speaker | Icon::SpeakerMuted => {
            pen.fill_poly(&[(0.16, 0.4), (0.3, 0.4), (0.3, 0.6), (0.16, 0.6)]);
            pen.fill_poly(&[(0.3, 0.4), (0.46, 0.24), (0.46, 0.76), (0.3, 0.6)]);
            if icon == Icon::Speaker {
                pen.poly(&[(0.56, 0.38), (0.64, 0.5), (0.56, 0.62)], false);
                pen.poly(&[(0.66, 0.3), (0.78, 0.5), (0.66, 0.7)], false);
            } else {
                pen.line((0.56, 0.36), (0.82, 0.64));
                pen.line((0.82, 0.36), (0.56, 0.64));
            }
        }
        Icon::Warning => {
            pen.poly(&[(0.5, 0.16), (0.86, 0.8), (0.14, 0.8)], true);
            pen.line((0.5, 0.4), (0.5, 0.6));
            pen.circle(0.5, 0.7, 0.035, true);
        }
    }
}

fn star_points(pen: &Pen, _filled: bool) {
    let mut pts = Vec::new();
    for i in 0..10 {
        let a = (-90.0 + i as f32 * 36.0).to_radians();
        let r = if i % 2 == 0 { 0.38 } else { 0.17 };
        pts.push((0.5 + r * a.cos(), 0.5 + r * a.sin()));
    }
    pen.poly(&pts, true);
}

fn eye_outline(pen: &Pen) {
    pen.poly(
        &[
            (0.14, 0.5),
            (0.28, 0.34),
            (0.5, 0.27),
            (0.72, 0.34),
            (0.86, 0.5),
            (0.72, 0.66),
            (0.5, 0.73),
            (0.28, 0.66),
        ],
        true,
    );
    pen.circle(0.5, 0.5, 0.1, false);
}

impl Pen<'_> {
    fn ellipse_outline(&self, cx: f32, cy: f32, rx: f32, ry: f32) {
        let pts: Vec<(f32, f32)> = (0..=20)
            .map(|i| {
                let a = (i as f32 / 20.0) * std::f32::consts::TAU;
                (cx + rx * a.cos(), cy + ry * a.sin())
            })
            .collect();
        self.poly(&pts, true);
    }
}

/// Give a hand-drawn control the accessible name a screen reader reads.
pub fn with_label(response: Response, text: impl ToString) -> Response {
    let text = text.to_string();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
    response
}

/// A small hit target with a hover wash and optional active wash.
pub fn hit_button(
    ui: &mut Ui,
    rect: Rect,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    enabled: bool,
) -> Response {
    let id = ui.scope_id().with(id_salt);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, id, sense);
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

/// The app's own mark: the real ZONE artwork when it loaded, the vector
/// approximation otherwise. The texture is white, so the tint gives its
/// colour for the theme.
pub fn draw_app_logo(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    logo: Option<&egui::TextureHandle>,
    color: Color32,
) {
    if let Some(tex) = logo {
        painter.image(
            tex.id(),
            Rect::from_center_size(center, vec2(size, size)),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            color,
        );
    } else {
        draw_icon(painter, center, size, Icon::Inzone, color);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    salt: impl std::hash::Hash + std::fmt::Debug,
    icon: Icon,
    pal: &crate::theme::Palette,
    color: Color32,
    icon_size: f32,
    tooltip: Option<&str>,
) -> Response {
    let mut response = hit_button(ui, rect, salt, true);
    if let Some(text) = tooltip {
        response = with_label(response, text);
    }
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), pal.hover);
    }
    draw_icon(ui.painter(), rect.center(), icon_size, icon, color);
    if let Some(text) = tooltip {
        response.clone().on_hover_text(text)
    } else {
        response
    }
}

/// A quiet outlined button (for secondary actions).
pub fn quiet_button(ui: &mut Ui, rect: Rect, salt: impl std::hash::Hash + std::fmt::Debug, label: &str, pal: &crate::theme::Palette) -> Response {
    let response = with_label(hit_button(ui, rect, salt, true), label);
    let bg = if response.hovered() { pal.hover } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, pal.hairline),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::new(12.5, egui::FontFamily::Proportional),
        pal.ink,
    );
    response
}

/// Single-line text field with an optional leading icon, painted to match
/// Search's quiet rounded field. Returns the inner `TextEdit` response.
pub struct FieldLook {
    pub bg: Color32,
    pub border: Color32,
    pub border_hover: Color32,
    pub text: Color32,
    pub hint: Color32,
    pub corner: u8,
    pub inner_pad_left: f32,
    pub inner_pad_right: f32,
}

/// Select the whole contents of a text edit on its next paint.
pub fn select_all_text(ctx: &egui::Context, id: egui::Id, text: &str) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let end = CCursor::new(text.chars().count());
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(0), end)));
    state.store(ctx, id);
}

/// Same as `text_field`, but with a caller-chosen id so focus can be requested
/// from anywhere (the omnibox, find bar and panel search each have a fixed id).
#[allow(clippy::too_many_arguments)]
pub fn text_field_id(
    ui: &mut Ui,
    id: egui::Id,
    rect: Rect,
    text: &mut String,
    hint: &str,
    look: &FieldLook,
    leading: Option<Icon>,
    focused: bool,
) -> (Response, egui::text_edit::TextEditOutput) {
    let hover = ui.rect_contains_pointer(rect);
    let bg = if focused { look.bg } else { look.bg };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(look.corner), bg);
    let border = if focused || hover {
        look.border_hover
    } else {
        look.border
    };
    let stroke_width = if focused { 1.5 } else { 1.0 };
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(look.corner),
        Stroke::new(stroke_width, border),
        StrokeKind::Inside,
    );
    let mut left = look.inner_pad_left;
    if let Some(icon) = leading {
        let icon_rect = Rect::from_center_size(
            pos2(rect.left() + left + 8.0, rect.center().y),
            egui::vec2(16.0, 16.0),
        );
        draw_icon(ui.painter(), icon_rect.center(), 16.0, icon, look.hint);
        left += 24.0;
    }
    let edit_rect = Rect::from_min_max(
        pos2(rect.left() + left, rect.top() + 3.0),
        pos2(rect.right() - look.inner_pad_right, rect.bottom() - 3.0),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(edit_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let output = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .desired_width(edit_rect.width())
        .hint_text(egui::RichText::new(hint).color(look.hint))
        .text_color(look.text)
        .font(egui::FontId::new(15.0, egui::FontFamily::Proportional))
        .margin(egui::Margin::symmetric(0, 0))
        .show(&mut child);
    (output.response.response.clone(), output)
}

/// A subtle horizontal hairline.
pub fn hairline_h(ui: &Ui, x0: f32, x1: f32, y: f32, color: Color32) {
    ui.painter()
        .line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(1.0, color));
}

pub fn hairline_v(ui: &Ui, x: f32, y0: f32, y1: f32, color: Color32) {
    ui.painter()
        .line_segment([pos2(x, y0), pos2(x, y1)], Stroke::new(1.0, color));
}

/// Wrap a long line to a width using the font's own measurements.
pub fn wrap_text(painter: &egui::Painter, text: &str, font: &egui::FontId, color: Color32, max_width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        if paragraph.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            let width = painter
                .layout_no_wrap(candidate.clone(), font.clone(), color)
                .rect
                .width();
            if width > max_width && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                line = word.to_string();
            } else {
                line = candidate;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

/// Truncate text to a pixel width with an ellipsis, using the painter's fonts.
pub fn truncate_to_width(painter: &egui::Painter, text: &str, font: &egui::FontId, color: Color32, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    let full = painter.layout_no_wrap(text.to_string(), font.clone(), color);
    if full.rect.width() <= max_width {
        return text.to_string();
    }
    let ellipsis_width = painter
        .layout_no_wrap("…".to_string(), font.clone(), color)
        .rect
        .width();
    let budget = (max_width - ellipsis_width).max(0.0);
    let mut out = String::new();
    for ch in text.chars() {
        let candidate = format!("{out}{ch}");
        let w = painter
            .layout_no_wrap(candidate.clone(), font.clone(), color)
            .rect
            .width();
        if w > budget {
            break;
        }
        out = candidate;
    }
    format!("{}…", out.trim_end())
}

/// Position helper for a child region.
pub fn child_ui<'a>(ui: &'a mut Ui, rect: Rect, layout: egui::Layout) -> Ui {
    ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::RawInput;

    /// Run one real egui frame in memory (real fonts, real layout, no window)
    /// and hand its painter over, so drawing code is exercised for panics.
    fn in_frame(f: impl FnOnce(&egui::Painter)) {
        let ctx = egui::Context::default();
        let mut f = Some(f);
        let mut output = ctx.run_pass(RawInput::default(), |ctx| {
            egui::Area::new(egui::Id::unique("test-area"))
                .fixed_pos(egui::pos2(0.0, 0.0))
                .show(ctx, |ui| {
                    if let Some(f) = f.take() {
                        let painter = ui.painter().clone();
                        f(&painter);
                    }
                });
        });
        // Nothing here uploads textures, and the deltas must not be dropped unread.
        output.textures_delta.clear();
    }

    #[test]
    fn every_icon_draws_at_every_size() {
        in_frame(|painter| {
            for icon in Icon::ALL {
                for size in [10.0, 16.0, 24.0] {
                    draw_icon(painter, egui::pos2(50.0, 50.0), size, *icon, Color32::WHITE);
                }
            }
        });
    }

    #[test]
    fn text_is_measured_and_fitted() {
        in_frame(|painter| {
            let font = egui::FontId::new(12.0, egui::FontFamily::Proportional);
            let long = "a very long title that will not fit in a narrow column";
            let cut = truncate_to_width(painter, long, &font, Color32::WHITE, 80.0);
            assert!(cut.ends_with('…'));
            assert!(cut.chars().count() < long.chars().count());
            assert_eq!(
                truncate_to_width(painter, "short", &font, Color32::WHITE, 500.0),
                "short"
            );
            assert_eq!(truncate_to_width(painter, long, &font, Color32::WHITE, 0.0), "");
            let lines = wrap_text(painter, "one two three four five six", &font, Color32::WHITE, 60.0);
            assert!(lines.len() > 1);
            let joined = lines.join(" ");
            assert_eq!(joined, "one two three four five six", "wrapping keeps every word");
        });
    }


}
