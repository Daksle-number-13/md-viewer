//! 블록 하나를 화면에 그린다. (확장 포인트: Kind::Code 의 lang 별 전용 렌더러)

use crate::markdown::{Block, Kind, Marker, Span};
use crate::vault::Vault;
use eframe::egui::{
    self, Color32, CursorIcon, FontFamily, FontId, Stroke, TextFormat, Ui, epaint::text::cursor::CCursor,
    text::LayoutJob,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub type Theme = crate::style::Palette;
use crate::style::mix;

/// 이미지 텍스처 캐시 (현재 문서에서 쓰는 것만 보관)
#[derive(Default)]
pub struct Images {
    map: HashMap<PathBuf, Option<egui::TextureHandle>>,
    /// 컬러 이모지 텍스처 (쓴 것만 하나씩 만들어 보관, 문서를 바꿔도 유지)
    emoji: HashMap<usize, egui::TextureHandle>,
}

impl Images {
    pub fn clear(&mut self) {
        self.map.clear();
    }
    /// 컬러 이모지 그림 (emoji_data::KEYS 의 번호). 해당 띠 이미지만 풀어서 한 칸을 잘라 텍스처로 만든다
    pub fn emoji(&mut self, ctx: &egui::Context, i: usize) -> Option<egui::TextureHandle> {
        use crate::emoji_data::{CELL, PER_STRIP, STRIPS};
        if let Some(t) = self.emoji.get(&i) {
            return Some(t.clone());
        }
        let strip = image::load_from_memory(STRIPS.get(i / PER_STRIP)?).ok()?.into_rgba8();
        let x = (i % PER_STRIP) as u32 * CELL;
        let cell = image::imageops::crop_imm(&strip, x, 0, CELL, CELL).to_image();
        let ci = egui::ColorImage::from_rgba_unmultiplied([CELL as usize, CELL as usize], &cell);
        let t = ctx.load_texture(format!("emoji-{i}"), ci, egui::TextureOptions::LINEAR);
        self.emoji.insert(i, t.clone());
        Some(t)
    }
    fn get(&mut self, ctx: &egui::Context, p: &Path) -> Option<egui::TextureHandle> {
        self.map
            .entry(p.to_path_buf())
            .or_insert_with(|| {
                let img = image::open(p).ok()?;
                // 메모리 절약: 너무 큰 이미지는 줄여서 올린다
                let img = if img.width().max(img.height()) > 2000 { img.thumbnail(2000, 2000) } else { img };
                let rgba = img.into_rgba8();
                let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba);
                Some(ctx.load_texture(p.to_string_lossy(), ci, egui::TextureOptions::LINEAR))
            })
            .clone()
    }
}

pub struct Rc<'a> {
    pub size: f32,
    /// 줄 간격 배수
    pub line: f32,
    pub th: &'a Theme,
    /// 검색어 (ASCII 소문자). 비어 있으면 검색 안 함
    pub query: &'a str,
    /// 이 블록 안에서 "현재" 검색 결과의 순번
    pub cur_match: Option<usize>,
    pub images: &'a mut Images,
    pub base_dir: Option<&'a Path>,
    pub vault: Option<&'a Vault>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    CodeBlock,
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// 체크박스 클릭을 링크 동작과 같은 길로 돌려보내기 위한 표시 (뒤에 블록 번호)
pub const TASK_ACTION: &str = "\u{1}task:";

pub fn block_ui(ui: &mut Ui, b: &Block, rc: &mut Rc, idx: usize) -> Option<String> {
    if b.quote == 0 {
        return inner(ui, b, rc, idx, rc.th.text);
    }
    // 인용문: 은은한 배경 상자 + 왼쪽 강조 막대 (중첩 깊이만큼 막대 추가)
    let step = rc.size * 0.75;
    let left = 14.0 + (b.quote - 1) as f32 * step;
    let r = egui::Frame::new()
        .fill(rc.th.quote_bg)
        .corner_radius(egui::CornerRadius { nw: 0, sw: 0, ne: 4, se: 4 })
        .inner_margin(egui::Margin { left: left as i8, right: 12, top: 6, bottom: 6 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let col = mix(rc.th.text, rc.th.dim, 0.25);
            inner(ui, b, rc, idx, col)
        });
    let rect = r.response.rect;
    for q in 0..b.quote {
        let x = rect.left() + 1.5 + q as f32 * step;
        let c = if q + 1 == b.quote { rc.th.accent } else { mix(rc.th.accent, rc.th.bg, 0.5) };
        ui.painter().vline(x, rect.y_range(), Stroke::new(3.0_f32, c));
    }
    r.inner
}

fn inner(ui: &mut Ui, b: &Block, rc: &mut Rc, idx: usize, color: Color32) -> Option<String> {
    let size = rc.size;
    let mut ord = 0usize;
    let width = ui.available_width();
    match &b.kind {
        Kind::Heading(l) => {
            let l = (*l as usize).clamp(1, 6);
            // Fluent 2 글자 단계 비율 (본문 14 기준: Title 28, Subtitle 20, Body Large 18, Body Strong 14, Caption 12)
            let f = [2.0, 1.43, 1.29, 1.0, 1.0, 0.86][l - 1];
            let col = match l {
                3 => rc.th.accent2,
                6 => rc.th.dim,
                _ => rc.th.strong,
            };
            ui.add_space(size * [1.0, 0.9, 0.5, 0.3, 0.2, 0.2][l - 1]);
            let fs = size * f;
            let a = if (2..=4).contains(&l) {
                // H2~H4 앞 표식: H2 굵은 막대, H3 마름모, H4 점
                let mw = fs * 0.75;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let (r, _) = ui.allocate_exact_size(egui::vec2(mw, fs * 1.3), egui::Sense::hover());
                    let c = egui::pos2(r.left() + fs * 0.18, r.center().y - fs * 0.2);
                    let p = ui.painter();
                    match l {
                        2 => {
                            let bar = egui::Rect::from_center_size(c, egui::vec2(fs * 0.16, fs * 0.82));
                            p.rect_filled(bar, fs * 0.08, rc.th.accent);
                            let tip = egui::Rect::from_min_size(bar.left_top(), egui::vec2(bar.width(), bar.height() * 0.32));
                            p.rect_filled(tip, fs * 0.08, rc.th.brand);
                        }
                        3 => diamond(p, c, fs * 0.26, rc.th.accent2),
                        _ => {
                            p.circle_filled(c, fs * 0.15, mix(rc.th.accent, rc.th.bg, 0.25));
                        }
                    }
                    let w = ui.available_width();
                    rich(ui, &b.spans, fs, true, col, rc, &mut ord, w, Mode::Normal)
                })
                .inner
            } else {
                rich(ui, &b.spans, fs, true, col, rc, &mut ord, width, Mode::Normal)
            };
            match l {
                1 => {
                    // H1: 본문 폭 전체 2px 브랜드 노랑 밑줄
                    let (r, _) = ui.allocate_exact_size(egui::vec2(width, size * 0.6), egui::Sense::hover());
                    let bar = egui::Rect::from_min_size(r.left_top() + egui::vec2(0.0, size * 0.1), egui::vec2(width, 2.0));
                    ui.painter().rect_filled(bar, 0.0, rc.th.brand);
                }
                2 => {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(width, size * 0.3), egui::Sense::hover());
                    ui.painter().hline(r.x_range(), r.top() + 1.0, Stroke::new(1.0_f32, rc.th.border));
                }
                _ => {}
            }
            a
        }
        Kind::Paragraph => rich(ui, &b.spans, size, false, color, rc, &mut ord, width, Mode::Normal),
        Kind::ListItem(m) => {
            let indent = (b.indent.max(1) - 1) as f32 * size * 1.5;
            let mw = if matches!(m, Marker::Number(n) if *n >= 10) { size * 2.0 } else { size * 1.6 };
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(indent);
                // 표식 높이를 첫 줄 높이에 맞춰 글자 가운데에 오게 함
                let is_task = matches!(m, Marker::Task(_));
                let (rect, hit) = ui.allocate_exact_size(egui::vec2(mw, size * rc.line), if is_task { egui::Sense::click() } else { egui::Sense::hover() });
                let rect = rect.translate(egui::vec2(0.0, -size * ((rc.line - 1.0) * 0.5 + 0.06)));
                let task_clicked = is_task && hit.clicked();
                if is_task {
                    hit.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("클릭해서 체크/해제 (파일에 바로 저장)");
                }
                let c = rect.left_center() + egui::vec2(size * 0.4, 0.0);
                let p = ui.painter();
                match m {
                    Marker::Bullet => {
                        // 단계마다 모양과 색을 다르게: ● (후광) → ◆ → ○
                        match b.indent {
                            0 | 1 => {
                                p.circle_filled(c, size * 0.27, rc.th.accent.gamma_multiply(0.22));
                                p.circle_filled(c, size * 0.15, rc.th.accent);
                            }
                            2 => diamond(p, c, size * 0.22, rc.th.brand),
                            _ => {
                                p.circle_stroke(c, size * 0.13, Stroke::new(1.4_f32, rc.th.accent2));
                            }
                        }
                    }
                    Marker::Number(n) => {
                        // 번호 배지: 강조색 동그라미 안에 번호
                        let font = FontId::new(size * 0.7, bold_family());
                        let g = p.layout_no_wrap(n.to_string(), font, rc.th.bg);
                        // 가운데 맞춤 기준 (화면 배율 100/125/150% 모두 물리 픽셀 단위로 계산):
                        //  - 가로: 글자 폭(advance). 숫자는 글꼴 디자이너가 폭 안에서 눈으로 보기에 가운데가 되도록
                        //    배치하므로, 잉크 기준으로 맞추면 '1'·'4'처럼 한쪽이 무거운 숫자가 오히려 치우쳐 보인다.
                        //  - 세로: '0'의 잉크 높이(숫자 높이). 숫자마다 달라지지 않고 글꼴 기준선 차이도 흡수한다.
                        //  - 배지와 글자의 픽셀 크기 차이가 짝수가 되게 배지를 1px 조정해 반 픽셀 어긋남을 없앤다.
                        let ppp = ui.ctx().pixels_per_point();
                        let g0 = p.layout_no_wrap("0".into(), FontId::new(size * 0.7, bold_family()), rc.th.bg);
                        let ink0 = ink_rect(&g0).unwrap_or(egui::Rect::from_min_size(egui::Pos2::ZERO, g0.size()));
                        let adv_w = (g.size().x * ppp).round();
                        let dig_h = (ink0.height() * ppp).round();
                        let mut h_px = (size * 1.05 * ppp).round();
                        let mut w_px = (adv_w + (size * 0.45 * ppp).round()).max(h_px);
                        if (h_px - dig_h) as i32 % 2 != 0 {
                            h_px += 1.0;
                        }
                        if (w_px - adv_w) as i32 % 2 != 0 {
                            w_px += 1.0;
                        }
                        let left_px = ((rect.left() + size * 0.15) * ppp).round();
                        let top_px = (rect.center().y * ppp - h_px / 2.0).round();
                        let badge = egui::Rect::from_min_size(egui::pos2(left_px / ppp, top_px / ppp), egui::vec2(w_px / ppp, h_px / ppp));
                        p.rect_filled(badge, 4.0, rc.th.accent);
                        let ox = left_px + (w_px - adv_w) / 2.0;
                        let oy = top_px + (h_px - dig_h) / 2.0 - (ink0.min.y * ppp).round();
                        p.galley(egui::pos2(ox / ppp, oy / ppp), g, rc.th.bg);
                    }
                    Marker::Task(done) => {
                        let r = egui::Rect::from_center_size(c + egui::vec2(size * 0.15, 0.0), egui::vec2(size * 0.85, size * 0.85));
                        if *done {
                            // 완료: 초록 바탕 + 흰 체크
                            p.rect_filled(r, 4.0, DONE);
                            let pts = [r.left_center() + egui::vec2(r.width() * 0.2, 0.0), r.center_bottom() - egui::vec2(0.0, r.height() * 0.25), r.right_top() + egui::vec2(-r.width() * 0.2, r.height() * 0.25)];
                            p.line(pts.to_vec(), Stroke::new(2.2_f32, Color32::WHITE));
                        } else {
                            // 미완료: 브랜드 노랑 테두리
                            p.rect_filled(r, 4.0, rc.th.brand.gamma_multiply(0.12));
                            p.rect_stroke(r, 4.0, Stroke::new(1.8_f32, rc.th.brand), egui::StrokeKind::Inside);
                        }
                    }
                    Marker::None => {}
                }
                let w = ui.available_width();
                let done = matches!(m, Marker::Task(true));
                let col = if done { rc.th.dim } else { color };
                let r = rich(ui, &b.spans, size, false, col, rc, &mut ord, w, Mode::Normal);
                if task_clicked { Some(format!("{TASK_ACTION}{idx}")) } else { r }
            })
            .inner
        }
        Kind::Code { lang } => {
            // 확장 포인트: if lang == "mermaid" { return mermaid::ui(...) }
            let indent = b.indent as f32 * size * 1.5;
            ui.horizontal_top(|ui| {
                ui.add_space(indent);
                let pad = (size * 0.85) as i8;
                let r = egui::Frame::new()
                    .fill(rc.th.code_bg)
                    .stroke(Stroke::new(1.0_f32, mix(rc.th.border, rc.th.code_bg, 0.3)))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin { left: pad + 4, right: pad, top: pad, bottom: pad })
                    .show(ui, |ui| {
                        let w = ui.available_width();
                        ui.set_width(w);
                        rich(ui, &b.spans, size * 0.88, false, rc.th.text, rc, &mut ord, w, Mode::CodeBlock)
                    });
                let rect = r.response.rect;
                // 왼쪽 강조 줄 + 오른쪽 위 언어 표시
                let stripe = egui::Rect::from_min_max(rect.left_top() + egui::vec2(1.0, 10.0), egui::pos2(rect.left() + 4.0, rect.bottom() - 10.0));
                ui.painter().rect_filled(stripe, 2.0, mix(rc.th.accent, rc.th.code_bg, 0.35));
                if !lang.is_empty() {
                    // 언어 이름 배지 (강조색 바탕)
                    let p = ui.painter();
                    let g = p.layout_no_wrap(lang.to_uppercase(), FontId::new(size * 0.6, bold_family()), rc.th.accent);
                    let pill = egui::Rect::from_min_size(rect.right_top() + egui::vec2(-g.size().x - 22.0, 7.0), g.size() + egui::vec2(14.0, 4.0));
                    p.rect_filled(pill, 4.0, rc.th.accent.gamma_multiply(0.16));
                    p.galley(pill.center() - g.size() / 2.0, g, rc.th.accent);
                }
                r.inner
            })
            .inner
        }
        Kind::Rule => {
            // 가운데 점 3개가 있는 구분선
            let (r, _) = ui.allocate_exact_size(egui::vec2(width, size * 1.6), egui::Sense::hover());
            let c = r.center();
            let p = ui.painter();
            p.hline(r.left()..=c.x - size * 1.4, c.y, Stroke::new(1.0_f32, rc.th.border));
            p.hline(c.x + size * 1.4..=r.right(), c.y, Stroke::new(1.0_f32, rc.th.border));
            for k in [-1.0, 0.0, 1.0] {
                let col = if k == 0.0 { rc.th.brand } else { rc.th.accent };
                p.circle_filled(c + egui::vec2(k * size * 0.6, 0.0), if k == 0.0 { 3.0 } else { 2.2 }, col);
            }
            None
        }
        Kind::Table { header, rows, .. } => {
            let ncols = rows.iter().map(|r| r.len()).chain([header.len()]).max().unwrap_or(1).max(1);
            let cw = ((width - 20.0 - ncols as f32 * size) / ncols as f32).max(size * 4.0);
            let mut act = None;
            let cw = cw - size * 0.2;
            egui::Frame::new().stroke(Stroke::new(1.0_f32, rc.th.border)).corner_radius(4.0).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            egui::ScrollArea::horizontal().id_salt(("tbl", idx)).show(ui, |ui| {
                egui::Grid::new(("grid", idx)).striped(true).spacing([size * 0.9, size * 0.45]).show(ui, |ui| {
                    for cell in header {
                        if let Some(a) = rich(ui, cell, size * 0.95, true, rc.th.accent2, rc, &mut ord, cw, Mode::Normal) {
                            act = Some(a);
                        }
                    }
                    ui.end_row();
                    for row in rows {
                        for c in 0..ncols {
                            match row.get(c) {
                                Some(cell) => {
                                    if let Some(a) = rich(ui, cell, size, false, color, rc, &mut ord, cw, Mode::Normal) {
                                        act = Some(a);
                                    }
                                }
                                None => {
                                    ui.label("");
                                }
                            }
                        }
                        ui.end_row();
                    }
                });
            });
            });
            act
        }
        Kind::Image { src, alt } => image_ui(ui, src, alt, rc, width),
    }
}

fn image_ui(ui: &mut Ui, src: &str, alt: &str, rc: &mut Rc, width: f32) -> Option<String> {
    if src.starts_with("http://") || src.starts_with("https://") {
        let r = ui.link(egui::RichText::new(format!("[웹 이미지: {}]", if alt.is_empty() { src } else { alt })).size(rc.size));
        return r.clicked().then(|| src.to_string());
    }
    let dec = percent_decode(src);
    // ![[보고서.pptx]] 처럼 그림이 아닌 파일을 넣은 경우: 눌러서 기본 앱으로 여는 링크로 표시
    let ext = std::path::Path::new(&dec).extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
    if ext.as_deref().is_some_and(|e| !matches!(e, "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico")) {
        let name = dec.rsplit(['/', '\\']).next().unwrap_or(&dec);
        let r = ui.link(egui::RichText::new(format!("📎 {name}")).size(rc.size)).on_hover_text("눌러서 기본 앱으로 열기");
        return r.clicked().then(|| format!("wiki:{dec}"));
    }
    let mut path = rc.base_dir.map(|d| d.join(&dec)).filter(|p| p.is_file());
    if path.is_none() {
        path = rc.vault.and_then(|v| v.resolve_file(&dec, None).or_else(|| Some(v.root.join(&dec)).filter(|p| p.is_file())));
    }
    let tex = path.as_deref().and_then(|p| rc.images.get(ui.ctx(), p));
    match tex {
        Some(t) => {
            let s = t.size_vec2();
            // ![[img.png|300]] 형식의 폭 지정
            let want = alt.trim().parse::<f32>().ok().unwrap_or(s.x);
            let scale = (want.min(width) / s.x).min(1.0);
            ui.add(egui::Image::new((t.id(), s * scale)));
        }
        None => {
            ui.label(egui::RichText::new(format!("[이미지를 찾을 수 없음: {src}]")).color(rc.th.dim).size(rc.size * 0.9));
        }
    }
    None
}

/// 글자가 실제로 그려지는 영역 (글꼴 여백 제외, galley 기준 좌표)
fn ink_rect(g: &egui::Galley) -> Option<egui::Rect> {
    let mut r: Option<egui::Rect> = None;
    for row in &g.rows {
        for gl in &row.row.glyphs {
            if gl.uv_rect.size.x <= 0.0 {
                continue;
            }
            let min = row.pos + gl.pos.to_vec2() + gl.uv_rect.offset;
            let gr = egui::Rect::from_min_size(min, gl.uv_rect.size);
            r = Some(r.map_or(gr, |x| x.union(gr)));
        }
    }
    r
}

/// 완료 체크박스 색
const DONE: Color32 = Color32::from_rgb(34, 197, 94);

fn diamond(p: &egui::Painter, c: egui::Pos2, r: f32, col: Color32) {
    let pts = vec![c + egui::vec2(0.0, -r), c + egui::vec2(r, 0.0), c + egui::vec2(0.0, r), c + egui::vec2(-r, 0.0)];
    p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
}

/// 이모지·기호에 의미에 맞는 색을 준다 (egui 는 컬러 이모지를 못 그려서 글자색 하나로만 나옴)
fn emoji_color(ch: char, th: &Theme) -> Option<Color32> {
    let u = ch as u32;
    let is_sym = matches!(u, 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0x1F000..=0x1FAFF | 0x2190..=0x21FF | 0x2300..=0x23FF | 0x25A0..=0x25FF | 0x2139 | 0x203C | 0x2049 | 0x3297 | 0x3299);
    if !is_sym {
        return None;
    }
    let green = Color32::from_rgb(34, 197, 94);
    let red = Color32::from_rgb(239, 68, 68);
    let orange = Color32::from_rgb(249, 115, 22);
    let blue = Color32::from_rgb(59, 130, 246);
    let purple = Color32::from_rgb(168, 85, 247);
    let pink = Color32::from_rgb(236, 72, 153);
    let c = match ch {
        '✅' | '✔' | '☑' | '🟢' | '💚' | '🆗' | '🌱' | '🍀' | '♻' | '👍' | '🙆' | '⭕' | '🔋' => green,
        '❌' | '✖' | '✗' | '✘' | '⛔' | '🚫' | '🔴' | '❗' | '‼' | '⁉' | '🆘' | '🚨' | '🛑' | '❤' | '💔' | '🩸' | '👎' | '🙅' | '🐞' | '🐛' | '💥' => red,
        '📌' | '📍' | '🎯' | '💘' | '🌸' | '🎀' => pink,
        '🔥' | '🟠' | '🧡' | '⏰' | '⏳' | '⌛' | '🚧' | '📣' | '📢' => orange,
        '🔵' | '💙' | 'ℹ' | '📘' | '🔗' | '💧' | '🧊' | '❄' | '🌊' | '🔎' | '🔍' | '💬' | '🗨' | '📧' | '✉' | '🛠' | '🔧' | '🔨' | '⚙' => blue,
        '🟣' | '💜' | '🔮' | '❓' | '❔' | '🤔' | '🧠' | '🎓' => purple,
        '📝' | '📄' | '📋' | '📑' | '🗒' | '📁' | '📂' | '🗂' | '📊' | '📈' | '📉' | '📅' | '📆' | '🗓' | '📎' | '🖇' | '📚' | '📖' | '✏' | '🖊' => th.accent2,
        _ => th.brand, // ⚠ ⭐ 💡 ✨ ⚡ 🏆 🔔 🟡 등과 나머지 기호
    };
    Some(if th.dark { c } else { mix(c, Color32::BLACK, 0.12) })
}

/// 이모지가 시작될 수 있는 글자인지 (빠른 사전 검사)
fn emoji_start(ch: char, next: Option<char>) -> bool {
    let u = ch as u32;
    // 피부색 변형(🏻~🏿)은 단독 그림으로 쓰지 않고 숨긴다 (기본 피부색으로 표시)
    !(0x1F3FB..=0x1F3FF).contains(&u)
        && (matches!(u, 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0x1F000..=0x1FAFF | 0x231A..=0x23FF | 0x203C | 0x2049 | 0x2139 | 0x24C2 | 0x25AA..=0x25FE | 0x2934 | 0x2935 | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0xA9 | 0xAE | 0x2122)
        // 키캡(1️⃣ #️⃣): 숫자·#·* 뒤에 FE0F 나 20E3 이 올 때만
        || (matches!(ch, '0'..='9' | '#' | '*') && matches!(next, Some('\u{FE0F}' | '\u{20E3}'))))
}

/// chars 맨 앞에서 시작하는 가장 긴 컬러 이모지를 찾는다. (그림 번호, 차지하는 글자 수)
/// 조합 이모지(👨‍💻), 국기(🇰🇷), 키캡(1️⃣)처럼 여러 글자로 된 것도 한 그림으로 찾는다
pub fn match_emoji(chars: &[char]) -> Option<(usize, usize)> {
    use crate::emoji_data::{KEYS, MAX_CHARS};
    if !emoji_start(chars[0], chars.get(1).copied()) {
        return None;
    }
    // FE0F 는 빼고 키를 만들되, 원문에서 몇 글자를 썼는지 기억
    let mut key = String::new();
    let mut cands: Vec<(usize, usize)> = vec![]; // (key 바이트 길이, 원문 글자 수)
    let mut n = 0;
    for (k, &c) in chars.iter().enumerate() {
        if c == '\u{FE0F}' {
            continue;
        }
        if n == MAX_CHARS {
            break;
        }
        key.push(c);
        n += 1;
        cands.push((key.len(), k + 1));
    }
    for &(blen, used) in cands.iter().rev() {
        if let Ok(i) = KEYS.binary_search(&&key[..blen]) {
            // 바로 뒤의 FE0F 도 함께 차지
            let used = if chars.get(used) == Some(&'\u{FE0F}') { used + 1 } else { used };
            return Some((i, used));
        }
    }
    None
}

/// 글자열을 LayoutJob 에 넣으면서 이모지를 처리한다.
/// 컬러 그림이 있는 이모지는 첫 글자를 투명하게 두어 자리만 잡고 (나머지 글자는 폭 0 공백),
/// 그림이 없는 기호는 의미별 색으로 칠한다. 글자 수는 원문과 같게 유지 (링크 위치 계산용).
/// emojis 에 (글자 위치, 그림 번호, 글자 크기)를 모은다.
pub fn append_with_emoji(job: &mut LayoutJob, seg: &str, ff: &TextFormat, th: &Theme, emojis: &mut Vec<(usize, usize, f32)>) {
    let cs: Vec<char> = seg.chars().collect();
    let base = job.text.chars().count();
    let mut plain = String::new();
    let flush = |job: &mut LayoutJob, plain: &mut String| {
        if !plain.is_empty() {
            job.append(plain, 0.0, ff.clone());
            plain.clear();
        }
    };
    let mut k = 0;
    while k < cs.len() {
        let ch = cs[k];
        if let Some((idx, used)) = match_emoji(&cs[k..]) {
            flush(job, &mut plain);
            emojis.push((base + k, idx, ff.font_id.size));
            let mut ef = ff.clone();
            ef.color = Color32::TRANSPARENT;
            ef.background = Color32::TRANSPARENT;
            let mut t = String::new();
            // 키캡(1️⃣)·©처럼 첫 글자가 좁으면 이모지 글꼴의 네모(⬜)로 자리를 잡는다
            t.push(if ch.is_ascii() || (ch as u32) < 0x2000 { '\u{2B1C}' } else { ch });
            for _ in 1..used {
                t.push('\u{200B}');
            }
            job.append(&t, 0.0, ef);
            k += used;
            continue;
        }
        let ec = if is_invisible_mod(ch) { Some(Color32::TRANSPARENT) } else { emoji_color(ch, th) };
        match ec {
            Some(ec) => {
                flush(job, &mut plain);
                let mut ef = ff.clone();
                ef.color = ec;
                let one = if is_invisible_mod(ch) { '\u{200B}' } else { ch };
                job.append(one.encode_utf8(&mut [0u8; 4]), 0.0, ef);
            }
            None => plain.push(ch),
        }
        k += 1;
    }
    flush(job, &mut plain);
}

/// 글자 배치가 끝난 뒤 이모지 자리에 컬러 그림을 얹는다
pub fn paint_emojis(ui: &Ui, galley: &egui::Galley, origin: egui::Pos2, emojis: &[(usize, usize, f32)], images: &mut Images) {
    if emojis.is_empty() || !ui.is_rect_visible(galley.rect.translate(origin.to_vec2())) {
        return;
    }
    for &(ci, idx, fs) in emojis {
        let Some(t) = images.emoji(ui.ctx(), idx) else { continue };
        let a = galley.pos_from_cursor(CCursor::new(ci));
        let b = galley.pos_from_cursor(CCursor::new(ci + 1));
        // 글자 폭 가운데, 글자 높이 가운데에 글자 크기로
        let w = if (b.min.y - a.min.y).abs() < 1.0 { b.min.x - a.min.x } else { fs };
        let cx = origin.x + a.min.x + w / 2.0;
        let cy = origin.y + a.min.y + fs * 0.56;
        let r = egui::Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(fs, fs));
        ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    }
}

/// 이모지 변형 선택자(U+FE0F 등)와 연결자(ZWJ): 그릴 글리프가 없어 네모로 보이므로 숨긴다
fn is_invisible_mod(ch: char) -> bool {
    matches!(ch as u32, 0xFE0E | 0xFE0F | 0x200D | 0x1F3FB..=0x1F3FF)
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn fmt(sp: &Span, size: f32, all_bold: bool, color: Color32, th: &Theme, mode: Mode, line: f32) -> TextFormat {
    let family = if sp.code || mode == Mode::CodeBlock {
        FontFamily::Monospace
    } else if sp.bold || all_bold {
        bold_family()
    } else {
        FontFamily::Proportional
    };
    // 인라인 코드도 본문과 같은 크기 (줄 높이가 들쭉날쭉하지 않도록)
    let fsize = size;
    let mut f = TextFormat {
        font_id: FontId::new(fsize, family),
        color,
        line_height: Some(size * if mode == Mode::CodeBlock { 1.4 } else { line }),
        italics: sp.italic,
        ..Default::default()
    };
    if sp.strike {
        f.strikethrough = Stroke::new(1.0_f32, color);
    }
    if sp.code && mode == Mode::Normal {
        f.background = th.code_bg;
        f.color = th.code_fg;
    }
    if sp.link.is_some() {
        f.color = th.accent;
        f.underline = Stroke::new(1.0_f32, mix(th.bg, th.accent, 0.45));
    }
    f
}

/// 검색어 위치로 텍스트를 나눈다. (렌더링과 검색 결과 개수 계산이 같은 규칙을 써야 함)
pub fn split_matches<'t>(text: &'t str, q: &str) -> Vec<(&'t str, bool)> {
    if q.is_empty() {
        return vec![(text, false)];
    }
    let low = text.to_ascii_lowercase();
    let mut out = vec![];
    let mut s = 0;
    while let Some(p) = low[s..].find(q) {
        let a = s + p;
        if a > s {
            out.push((&text[s..a], false));
        }
        out.push((&text[a..a + q.len()], true));
        s = a + q.len();
    }
    if s < text.len() {
        out.push((&text[s..], false));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn rich(ui: &mut Ui, spans: &[Span], size: f32, all_bold: bool, color: Color32, rc: &mut Rc, ord: &mut usize, width: f32, mode: Mode) -> Option<String> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width.max(10.0);
    let mut links: Vec<(usize, usize, &str)> = vec![];
    // 컬러 그림을 얹을 이모지: (글자 위치, 코드포인트, 글자 크기)
    let mut emojis: Vec<(usize, usize, f32)> = vec![];
    let mut chars = 0usize;
    for sp in spans {
        let line = if all_bold { 1.3 } else { rc.line };
        let f = fmt(sp, size, all_bold, color, rc.th, mode, line);
        for (seg, hit) in split_matches(&sp.text, rc.query) {
            let mut ff = f.clone();
            if hit {
                if rc.cur_match == Some(*ord) {
                    // 현재 검색 결과: 브랜드 노랑 바탕 + 진한 글자
                    ff.background = rc.th.hl_cur;
                    ff.color = egui::Color32::from_rgb(26, 28, 32);
                } else {
                    ff.background = rc.th.hl;
                }
                *ord += 1;
            }
            if mode == Mode::CodeBlock || sp.code {
                job.append(seg, 0.0, ff);
                continue;
            }
            append_with_emoji(&mut job, seg, &ff, rc.th, &mut emojis);
        }
        let n = sp.text.chars().count();
        if let Some(l) = &sp.link {
            links.push((chars, chars + n, l));
        }
        chars += n;
    }
    if job.text.is_empty() {
        job.append(" ", 0.0, TextFormat { font_id: FontId::proportional(size), ..Default::default() });
    }
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let resp = ui.add(egui::Label::new(galley.clone()));
    paint_emojis(ui, &galley, resp.rect.min, &emojis, rc.images);
    if links.is_empty() {
        return None;
    }
    let pos = resp.hover_pos()?;
    let local = pos - resp.rect.min;
    let c = galley.cursor_from_pos(local).index;
    let left = galley.pos_from_cursor(CCursor::new(c)).min.x;
    let ch = if local.x < left && c > 0 { c - 1 } else { c };
    let r1 = galley.pos_from_cursor(CCursor::new(ch));
    let r2 = galley.pos_from_cursor(CCursor::new(ch + 1));
    let inside = local.x >= r1.min.x - 1.0 && (r2.min.y > r1.min.y + 1.0 || local.x <= r2.min.x + 1.0) && local.y <= r1.max.y + 2.0;
    if !inside {
        return None;
    }
    let (_, _, link) = links.iter().find(|(a, b, _)| ch >= *a && ch < *b)?;
    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    let shown = link.strip_prefix("wiki:").unwrap_or(link);
    let resp = resp.on_hover_text_at_pointer(shown);
    resp.clicked().then(|| link.to_string())
}
