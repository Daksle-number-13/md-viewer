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
    // 글자 선택 영역은 강조색, 목록 선택은 Fluent 식으로 무채색 바탕 + 노란 막대(nav_item)
    v.selection.bg_fill = mix(p.bg, p.accent, if p.dark { 0.35 } else { 0.22 });
    v.selection.stroke = Stroke::new(1.0_f32, p.strong);
    // Fluent 2 모서리: 창·메뉴(겹쳐 뜨는 것) 8px, 버튼 등 컨트롤 4px
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow.color = Color32::from_black_alpha(if p.dark { 120 } else { 40 });
    v.popup_shadow.color = v.window_shadow.color;

    // Fluent 2 '은은한 채움(subtle fill)': 마우스를 올리면 무채색으로 살짝 밝게/어둡게
    let hover = mix(p.side, if p.dark { Color32::WHITE } else { Color32::BLACK }, if p.dark { 0.06 } else { 0.04 });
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
    w.active.weak_bg_fill = mix(p.side, if p.dark { Color32::WHITE } else { Color32::BLACK }, if p.dark { 0.04 } else { 0.03 });
    w.active.bg_fill = w.active.weak_bg_fill;
    w.active.bg_stroke = Stroke::NONE;
    w.active.fg_stroke = Stroke::new(1.5_f32, p.strong);
    w.open.weak_bg_fill = hover;
    w.open.bg_stroke = Stroke::NONE;
    for x in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        x.corner_radius = CornerRadius::same(4);
    }

    let mut style = (*ctx.style()).clone();
    style.visuals = v;
    // Fluent 2 간격: 4px 단위
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.item_spacing = egui::vec2(8.0, 4.0);
    style.spacing.menu_margin = egui::Margin::same(4);
    style.spacing.interact_size.y = 24.0;
    style.spacing.scroll.bar_width = 7.0;
    style.spacing.scroll.floating = true;
    style.text_styles.insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Button, FontId::new(14.0, FontFamily::Proportional));
    // Fluent 2 글자 단계: Caption 12, Body 14, Subtitle 20
    style.text_styles.insert(TextStyle::Small, FontId::new(12.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Heading, FontId::new(20.0, FontFamily::Name("bold".into())));
    ctx.set_style(style);
    // Windows 제목 표시줄도 테마에 맞춤
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if p.dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light }));
}

/// Fluent 2 내비게이션 항목: 행 전체 폭, 높이 32, 모서리 4,
/// 선택되면 무채색 바탕 + 왼쪽에 3px 노란 막대(높이 16, 세로 가운데).
/// 글자는 호출한 쪽에서 반환된 위치(origin)에 그린다. 반환: (응답, 글자 시작 위치)
pub fn nav_item(ui: &mut egui::Ui, galley: &std::sync::Arc<egui::Galley>, sel: bool, indent: f32, th: &Palette) -> (egui::Response, egui::Pos2) {
    let h = (galley.size().y + 12.0).max(32.0);
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
    let origin = egui::pos2(rect.left() + 12.0 + indent, rect.center().y - galley.size().y / 2.0);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let tone = if th.dark { Color32::WHITE } else { Color32::BLACK };
        let fill = if sel {
            Some(mix(th.side, tone, if th.dark { 0.08 } else { 0.05 }))
        } else if resp.hovered() {
            Some(mix(th.side, tone, if th.dark { 0.05 } else { 0.03 }))
        } else {
            None
        };
        if let Some(f) = fill {
            p.rect_filled(rect, 4.0, f);
        }
        if sel {
            let bar = egui::Rect::from_center_size(egui::pos2(rect.left() + 1.5, rect.center().y), egui::vec2(3.0, 16.0));
            p.rect_filled(bar, 1.5, th.brand);
        }
    }
    (resp.on_hover_cursor(egui::CursorIcon::PointingHand), origin)
}

/// 사용자가 고른 색(배경·포인트·강조)을 테마에 입힌다. 나머지 색(사이드바, 막대, 테두리, 코드 배경 등)은
/// 고른 배경색에서 자동으로 만든다. 밝은 배경을 고르면 글자색도 밝은 테마 것으로 바꾼다.
pub fn customize(base: &Palette, bg: Option<Color32>, point: Option<Color32>, accent: Option<Color32>) -> Palette {
    let mut p = base.clone();
    if let Some(c) = accent {
        p.accent = c;
        p.accent2 = mix(c, if p.dark { Color32::WHITE } else { Color32::BLACK }, 0.25);
    }
    if let Some(bg) = bg {
        let lum = (0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32) / 255.0;
        let dark = lum < 0.5;
        if dark != p.dark {
            // 글자색 계열은 같은 밝기의 기본 테마에서 가져옴
            let r = &THEMES[if dark { 0 } else { 3 }];
            p.text = r.text;
            p.strong = r.strong;
            p.dim = r.dim;
            p.code_fg = r.code_fg;
            p.hl = r.hl;
            p.brand = r.brand;
            if accent.is_none() {
                p.accent = r.accent;
                p.accent2 = r.accent2;
            }
            p.dark = dark;
        }
        let (k, w) = (Color32::BLACK, Color32::WHITE);
        p.bg = bg;
        if dark {
            p.side = mix(bg, w, 0.025);
            p.bar = mix(bg, k, 0.25);
            p.border = mix(bg, w, 0.12);
            p.code_bg = mix(bg, w, 0.045);
        } else {
            p.side = mix(bg, k, 0.035);
            p.bar = mix(bg, k, 0.06);
            p.border = mix(bg, k, 0.11);
            p.code_bg = mix(bg, k, 0.045);
        }
        p.quote_bg = mix(bg, p.accent, 0.06);
    }
    if let Some(c) = point {
        p.brand = c;
        p.hl_cur = c;
    }
    p
}
