//! The look: a dark theme with one blue accent and category colours for the keys, and a few
//! drawing helpers the tabs share (cards, pills, primary buttons, section titles).

use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, RichText, Stroke, TextStyle};

pub const BG: Color32 = Color32::from_rgb(0x12, 0x15, 0x1c);
pub const PANEL: Color32 = Color32::from_rgb(0x1a, 0x1e, 0x28);
pub const RAISED: Color32 = Color32::from_rgb(0x22, 0x27, 0x33);
pub const LINE: Color32 = Color32::from_rgb(0x2c, 0x32, 0x40);
pub const CAP: Color32 = Color32::from_rgb(0x26, 0x2c, 0x39);
pub const CAP_EDGE: Color32 = Color32::from_rgb(0x3a, 0x42, 0x53);
pub const CAP_OFF: Color32 = Color32::from_rgb(0x1d, 0x22, 0x2d);
pub const CAP_OFF_TEXT: Color32 = Color32::from_rgb(0x4f, 0x58, 0x6b);
pub const TEXT: Color32 = Color32::from_rgb(0xe8, 0xeb, 0xf2);
pub const MUTED: Color32 = Color32::from_rgb(0x9a, 0xa2, 0xb4);
pub const FAINT: Color32 = Color32::from_rgb(0x6b, 0x74, 0x88);
pub const ACCENT: Color32 = Color32::from_rgb(0x7d, 0x9c, 0xff);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(0x0e, 0x16, 0x30);
pub const GOOD: Color32 = Color32::from_rgb(0x4c, 0xc2, 0x87);
pub const WARN: Color32 = Color32::from_rgb(0xf0, 0xa8, 0x40);
pub const BAD: Color32 = Color32::from_rgb(0xf0, 0x6a, 0x62);

pub const RADIUS: u8 = 8;

/// Sets the theme on the context.
pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(20.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.combo_width = 160.0;
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.floating = true;

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1.0_f32, LINE);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(RADIUS);
    v.extreme_bg_color = CAP_OFF;
    v.faint_bg_color = PANEL;
    v.code_bg_color = CAP_OFF;
    v.override_text_color = None;
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.warn_fg_color = WARN;
    v.error_fg_color = BAD;
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(110) };
    v.window_shadow = v.popup_shadow;
    let r = CornerRadius::same(RADIUS);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = PANEL;
    w.noninteractive.weak_bg_fill = PANEL;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.noninteractive.corner_radius = r;
    w.inactive.bg_fill = CAP;
    w.inactive.weak_bg_fill = CAP;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, CAP_EDGE);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.inactive.corner_radius = r;
    w.hovered.bg_fill = Color32::from_rgb(0x2f, 0x36, 0x46);
    w.hovered.weak_bg_fill = Color32::from_rgb(0x2f, 0x36, 0x46);
    w.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x4a, 0x54, 0x69));
    w.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = Color32::from_rgb(0x36, 0x3e, 0x50);
    w.active.weak_bg_fill = Color32::from_rgb(0x36, 0x3e, 0x50);
    w.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    w.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;
    w.open = w.active;
    style.visuals = v;
    // One look whatever the system's light / dark setting says (egui would otherwise swap in its
    // own light style on a light system, under the colours set here).
    ctx.options_mut(|o| o.theme_preference = egui::ThemePreference::Dark);
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

/// A rounded panel with a border.
pub fn card() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(16))
}

/// The main action of a view: filled with the accent.
pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.to_string()).color(ACCENT_DARK).strong()).fill(ACCENT).stroke(Stroke::NONE).min_size(egui::vec2(88.0, 32.0))
}

/// A quiet button: no fill until hovered.
pub fn ghost(text: impl Into<egui::WidgetText>) -> egui::Button<'static> {
    egui::Button::new(text).fill(Color32::TRANSPARENT).stroke(Stroke::NONE)
}

/// A button for a destructive action.
pub fn danger(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.to_string()).color(BAD))
}

/// A small coloured label with a dot, e.g. "Game running". Drawn at its own size (it never
/// stretches to fill a row).
pub fn pill(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let size = egui::vec2(galley.size().x + 34.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(255), color.gamma_multiply(0.14));
    p.circle_filled(egui::pos2(rect.left() + 14.0, rect.center().y), 4.0, color);
    p.galley(egui::pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0), galley, color);
    resp
}

/// A section title inside a card: bold text, with an optional muted note under it.
pub fn title(ui: &mut egui::Ui, text: &str, note: Option<&str>) {
    ui.label(RichText::new(text).size(16.0).strong().color(TEXT));
    if let Some(n) = note {
        ui.label(RichText::new(n).color(MUTED).size(13.0));
    }
    ui.add_space(4.0);
}

/// Muted helper text.
pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(MUTED)
}

/// A one-line setting row: label (and note) on the left, the control on the right.
pub fn row(ui: &mut egui::Ui, label: &str, note: Option<&str>, control: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(label).color(TEXT));
            if let Some(n) = note {
                ui.label(RichText::new(n).color(FAINT).size(12.0));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
}

/// A thin divider line.
pub fn divider(ui: &mut egui::Ui) {
    let r = ui.available_rect_before_wrap();
    let y = ui.cursor().top() + 4.0;
    ui.painter().hline(r.left()..=r.right(), y, Stroke::new(1.0_f32, LINE));
    ui.add_space(9.0);
}

/// An on / off switch.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = egui::vec2(38.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let bg = lerp(CAP_EDGE, ACCENT, t);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(255), bg);
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    p.circle_filled(egui::pos2(x, rect.center().y), 8.0, if *on { ACCENT_DARK } else { TEXT });
    resp
}

pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Linux: a nicer system font than egui's built-in one when there is one (nothing is shipped).
#[cfg(not(windows))]
pub fn linux_fonts(ctx: &egui::Context) {
    let candidates = [
        "/usr/share/fonts/inter/Inter-Regular.ttf",
        "/usr/share/fonts/TTF/Inter-Regular.ttf",
        "/usr/share/fonts/truetype/inter/Inter-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/cantarell/Cantarell-VF.otf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    let mut defs = egui::FontDefinitions::default();
    if let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok()) {
        defs.font_data.insert("system".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        defs.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "system".into());
    }
    // Use the user's font, when installed. Do not package a system font.
    let cjk = [
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
    ];
    if let Some((bytes, index)) = cjk.iter().find_map(|(p, i)| std::fs::read(p).ok().map(|b| (b, *i))) {
        let mut font = egui::FontData::from_owned(bytes);
        font.index = index;
        defs.font_data.insert("zh-CN".into(), std::sync::Arc::new(font));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            defs.families.entry(family).or_default().push("zh-CN".into());
        }
    }
    ctx.set_fonts(defs);
}
