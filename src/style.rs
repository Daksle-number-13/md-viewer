//! 테마(색상 체계)와 화면 스타일.
//! 테마 하나가 도구막대·사이드바·본문(헤딩, 코드, 인용, 표, 링크)의 색을 모두 정한다.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};

#[derive(Clone)]
pub struct Palette {
    pub name: &'static str,
    pub desc: &'static str,
    pub dark: bool,
    /// 본문 배경
    pub bg: Color32,
    /// 사이드바 배경
    pub side: Color32,
    /// 도구막대/상태표시줄 배경
    pub bar: Color32,
    /// 구분선
    pub border: Color32,
    pub text: Color32,
    pub strong: Color32,
    pub dim: Color32,
    /// 강조색 (링크, 목록 표식, 선택, 인용 막대 등)
    pub accent: Color32,
    /// 보조 강조색 (H3 헤딩)
    pub accent2: Color32,
    pub code_bg: Color32,
    pub code_fg: Color32,
    pub quote_bg: Color32,
    pub hl: Color32,
    pub hl_cur: Color32,
    /// DAKSLE 브랜드 노란색 (막대·점·하이라이트 등 포인트용, 글자색으로는 다크 테마에서만)
    pub brand: Color32,
}

/// 아이콘과 같은 브랜드 노란색
pub const BRAND: Color32 = Color32::from_rgb(255, 214, 10);
/// 밝은 바탕 위에서도 보이도록 조금 진하게 한 노란색
pub const BRAND_LIGHT: Color32 = Color32::from_rgb(242, 178, 0);

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub const THEMES: [Palette; 4] = [
    Palette {
        name: "미드나잇",
        desc: "깊은 남색 + 청록 강조",
        dark: true,
        bg: rgb(14, 17, 23),
        side: rgb(18, 22, 30),
        bar: rgb(11, 14, 19),
        border: rgb(36, 42, 54),
        text: rgb(201, 209, 220),
        strong: rgb(242, 246, 251),
        dim: rgb(125, 135, 150),
        accent: rgb(45, 212, 191),
        accent2: rgb(125, 211, 252),
        code_bg: rgb(22, 27, 36),
        code_fg: rgb(244, 163, 190),
        quote_bg: rgb(17, 27, 32),
        hl: Color32::from_rgba_premultiplied(77, 64, 3, 77),
        hl_cur: BRAND,
        brand: BRAND,
    },
    Palette {
        name: "그래파이트",
        desc: "차분한 흑연색 + 앰버 강조",
        dark: true,
        bg: rgb(24, 24, 27),
        side: rgb(31, 31, 35),
        bar: rgb(19, 19, 22),
        border: rgb(46, 46, 52),
        text: rgb(212, 212, 216),
        strong: rgb(250, 250, 250),
        dim: rgb(138, 138, 147),
        accent: rgb(245, 165, 36),
        accent2: rgb(252, 196, 128),
        code_bg: rgb(34, 34, 39),
        code_fg: rgb(252, 169, 122),
        quote_bg: rgb(34, 30, 23),
        hl: Color32::from_rgba_premultiplied(77, 64, 3, 77),
        hl_cur: BRAND,
        brand: BRAND,
    },
    Palette {
        name: "페이퍼",
        desc: "따뜻한 종이색 + 테라코타 강조",
        dark: false,
        bg: rgb(251, 248, 243),
        side: rgb(243, 238, 230),
        bar: rgb(238, 232, 222),
        border: rgb(224, 216, 202),
        text: rgb(51, 48, 43),
        strong: rgb(26, 24, 20),
        dim: rgb(138, 130, 118),
        accent: rgb(194, 65, 12),
        accent2: rgb(154, 52, 18),
        code_bg: rgb(242, 236, 226),
        code_fg: rgb(180, 54, 30),
        quote_bg: rgb(245, 237, 226),
        hl: rgb(255, 240, 160),
        hl_cur: BRAND,
        brand: BRAND_LIGHT,
    },
    Palette {
        name: "스노우",
        desc: "깨끗한 흰색 + 인디고 강조",
        dark: false,
        bg: rgb(255, 255, 255),
        side: rgb(246, 247, 251),
        bar: rgb(240, 242, 248),
        border: rgb(226, 229, 238),
        text: rgb(42, 47, 58),
        strong: rgb(15, 19, 32),
        dim: rgb(122, 129, 148),
        accent: rgb(79, 70, 229),
        accent2: rgb(109, 40, 217),
        code_bg: rgb(243, 244, 250),
        code_fg: rgb(192, 38, 211),
        quote_bg: rgb(242, 243, 254),
        hl: rgb(255, 240, 160),
        hl_cur: BRAND,
        brand: BRAND_LIGHT,
    },
];

pub fn palette(i: u8) -> &'static Palette {
    &THEMES[(i as usize).min(THEMES.len() - 1)]
}

/// 두 색을 섞는다 (t=0 → a, t=1 → b)
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

pub fn apply(ctx: &egui::Context, p: &Palette) {
    ctx.set_theme(if p.dark { egui::Theme::Dark } else { egui::Theme::Light });
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.side;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.extreme_bg_color = mix(p.side, p.bg, 0.5);
    v.faint_bg_color = mix(p.bg, p.side, 0.7);
    v.code_bg_color = p.code_bg;
    v.hyperlink_color = p.accent;
    // 트리의 선택 표시 막대 등에서 쓰는 브랜드 색
    v.warn_fg_color = p.brand;
    v.selection.bg_fill = mix(p.bg, p.accent, if p.dark { 0.35 } else { 0.22 });
    v.selection.stroke = Stroke::new(1.0_f32, p.strong);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_shadow.color = Color32::from_black_alpha(if p.dark { 120 } else { 40 });
    v.popup_shadow.color = v.window_shadow.color;

    let hover = mix(p.side, p.accent, if p.dark { 0.14 } else { 0.10 });
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.noninteractive.weak_bg_fill = p.side;
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    // 스크롤바 손잡이 등에 브랜드 노랑을 은은하게
    w.inactive.bg_fill = mix(p.side, p.brand, if p.dark { 0.55 } else { 0.7 });
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0_f32, mix(p.text, p.dim, 0.3));
    w.hovered.weak_bg_fill = hover;
    w.hovered.bg_fill = hover;
    w.hovered.bg_stroke = Stroke::NONE;
    w.hovered.fg_stroke = Stroke::new(1.5_f32, p.strong);
    w.active.weak_bg_fill = mix(p.side, p.accent, 0.3);
    w.active.bg_fill = w.active.weak_bg_fill;
    w.active.bg_stroke = Stroke::NONE;
    w.active.fg_stroke = Stroke::new(1.5_f32, p.strong);
    w.open.weak_bg_fill = hover;
    w.open.bg_stroke = Stroke::NONE;
    for x in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        x.corner_radius = CornerRadius::same(7);
    }

    let mut style = (*ctx.style()).clone();
    style.visuals = v;
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.menu_margin = egui::Margin::same(8);
    style.spacing.scroll.bar_width = 7.0;
    style.spacing.scroll.floating = true;
    style.text_styles.insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Button, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Small, FontId::new(12.0, FontFamily::Proportional));
    ctx.set_style(style);
    // Windows 제목 표시줄도 테마에 맞춤
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if p.dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light }));
}
