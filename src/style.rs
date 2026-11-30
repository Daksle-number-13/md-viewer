//! 옵시디언 느낌의 차분한 색상/여백 설정

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};

pub const ACCENT_DARK: Color32 = Color32::from_rgb(138, 120, 245);
pub const ACCENT_LIGHT: Color32 = Color32::from_rgb(112, 92, 230);

pub fn accent(dark: bool) -> Color32 {
    if dark { ACCENT_DARK } else { ACCENT_LIGHT }
}

/// 사이드바 배경 (본문보다 살짝 다른 톤)
pub fn side_fill(dark: bool) -> Color32 {
    if dark { Color32::from_rgb(38, 38, 40) } else { Color32::from_rgb(246, 246, 248) }
}

pub fn bar_fill(dark: bool) -> Color32 {
    if dark { Color32::from_rgb(33, 33, 35) } else { Color32::from_rgb(240, 240, 243) }
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    let a = accent(dark);
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    if dark {
        v.panel_fill = Color32::from_rgb(30, 30, 32);
        v.window_fill = Color32::from_rgb(40, 40, 43);
        v.extreme_bg_color = Color32::from_rgb(24, 24, 26);
        v.faint_bg_color = Color32::from_rgb(37, 37, 40);
        v.override_text_color = None;
    } else {
        v.panel_fill = Color32::WHITE;
        v.window_fill = Color32::from_rgb(252, 252, 253);
        v.extreme_bg_color = Color32::from_rgb(244, 244, 247);
        v.faint_bg_color = Color32::from_rgb(246, 246, 249);
    }
    v.selection.bg_fill = a.gamma_multiply(if dark { 0.45 } else { 0.30 });
    v.selection.stroke = Stroke::new(1.0_f32, if dark { Color32::WHITE } else { Color32::from_gray(20) });
    v.hyperlink_color = a;
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(8);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(6);
    }
    // 버튼은 평소엔 배경 없이, 마우스를 올리면 살짝 표시 (깔끔한 도구막대)
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.hovered.weak_bg_fill = if dark { Color32::from_gray(55) } else { Color32::from_gray(225) };
    v.widgets.active.weak_bg_fill = a.gamma_multiply(0.5);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, if dark { Color32::from_gray(50) } else { Color32::from_gray(222) });

    let mut style = (*ctx.style()).clone();
    style.visuals = v;
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.floating = true;
    style.text_styles.insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Button, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Small, FontId::new(12.0, FontFamily::Proportional));
    ctx.set_style(style);
    // Windows 제목 표시줄도 테마에 맞춤
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light }));
}
