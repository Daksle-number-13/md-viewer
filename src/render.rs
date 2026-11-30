//! 블록 하나를 화면에 그린다. (확장 포인트: Kind::Code 의 lang 별 전용 렌더러)

use crate::markdown::{Block, Kind, Marker, Span};
use crate::vault::Vault;
use eframe::egui::{
    self, Color32, CursorIcon, FontFamily, FontId, Stroke, TextFormat, Ui, epaint::text::cursor::CCursor,
    text::LayoutJob,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct Theme {
    pub text: Color32,
    pub strong: Color32,
    pub dim: Color32,
    pub link: Color32,
    pub code_fg: Color32,
    pub code_bg: Color32,
    pub bar: Color32,
    pub hl: Color32,
    pub hl_cur: Color32,
}

impl Theme {
    pub fn new(dark: bool) -> Self {
        if dark {
            Theme {
                text: Color32::from_rgb(214, 214, 218),
                strong: Color32::from_rgb(240, 240, 244),
                dim: Color32::from_rgb(150, 150, 158),
                link: crate::style::ACCENT_DARK,
                code_fg: Color32::from_rgb(235, 160, 130),
                code_bg: Color32::from_rgb(40, 40, 44),
                bar: crate::style::ACCENT_DARK,
                hl: Color32::from_rgba_unmultiplied(200, 170, 40, 90),
                hl_cur: Color32::from_rgb(220, 120, 20),
            }
        } else {
            Theme {
                text: Color32::from_rgb(40, 40, 46),
                strong: Color32::from_rgb(15, 15, 20),
                dim: Color32::from_rgb(110, 110, 120),
                link: crate::style::ACCENT_LIGHT,
                code_fg: Color32::from_rgb(180, 60, 50),
                code_bg: Color32::from_rgb(242, 242, 246),
                bar: crate::style::ACCENT_LIGHT,
                hl: Color32::from_rgb(255, 235, 120),
                hl_cur: Color32::from_rgb(255, 160, 50),
            }
        }
    }
}

/// 이미지 텍스처 캐시 (현재 문서에서 쓰는 것만 보관)
#[derive(Default)]
pub struct Images {
    map: HashMap<PathBuf, Option<egui::TextureHandle>>,
}

impl Images {
    pub fn clear(&mut self) {
        self.map.clear();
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

pub fn block_ui(ui: &mut Ui, b: &Block, rc: &mut Rc, idx: usize) -> Option<String> {
    if b.quote == 0 {
        return inner(ui, b, rc, idx, rc.th.text);
    }
    let step = rc.size * 0.9;
    let w = ui.available_width();
    let r = ui.horizontal_top(|ui| {
        ui.add_space(b.quote as f32 * step);
        ui.vertical(|ui| {
            ui.set_width(w - b.quote as f32 * step - 8.0);
            inner(ui, b, rc, idx, rc.th.dim)
        })
        .inner
    });
    let rect = r.response.rect;
    for q in 0..b.quote {
        let x = rect.left() + q as f32 * step + 2.0;
        ui.painter().vline(x, rect.y_range(), Stroke::new(3.0_f32, rc.th.bar));
    }
    r.inner
}

fn inner(ui: &mut Ui, b: &Block, rc: &mut Rc, idx: usize, color: Color32) -> Option<String> {
    let size = rc.size;
    let mut ord = 0usize;
    let width = ui.available_width();
    match &b.kind {
        Kind::Heading(l) => {
            let f = [2.0, 1.6, 1.35, 1.15, 1.0, 0.9][(*l as usize).clamp(1, 6) - 1];
            if *l <= 2 {
                ui.add_space(size * 0.5);
            }
            let a = rich(ui, &b.spans, size * f, true, rc.th.strong, rc, &mut ord, width, Mode::Normal);
            if *l <= 2 {
                ui.add(egui::Separator::default().spacing(2.0));
            }
            a
        }
        Kind::Paragraph => rich(ui, &b.spans, size, false, color, rc, &mut ord, width, Mode::Normal),
        Kind::ListItem(m) => {
            let indent = (b.indent.max(1) - 1) as f32 * size * 1.5;
            let mw = size * 1.5;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(indent);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(mw, size * 1.5), egui::Sense::hover());
                let c = rect.left_center() + egui::vec2(size * 0.4, 0.0);
                let p = ui.painter();
                match m {
                    Marker::Bullet => {
                        p.circle_filled(c, size * 0.16, rc.th.dim);
                    }
                    Marker::Number(n) => {
                        p.text(rect.right_center() - egui::vec2(size * 0.35, 0.0), egui::Align2::RIGHT_CENTER, format!("{n}."), FontId::proportional(size), rc.th.dim);
                    }
                    Marker::Task(done) => {
                        let r = egui::Rect::from_center_size(c + egui::vec2(size * 0.15, 0.0), egui::vec2(size * 0.8, size * 0.8));
                        p.rect_stroke(r, 3.0, Stroke::new(1.5_f32, rc.th.dim), egui::StrokeKind::Inside);
                        if *done {
                            p.rect_filled(r.shrink(1.0), 3.0, rc.th.bar);
                            let pts = [r.left_center() + egui::vec2(r.width() * 0.2, 0.0), r.center_bottom() - egui::vec2(0.0, r.height() * 0.25), r.right_top() + egui::vec2(-r.width() * 0.2, r.height() * 0.25)];
                            p.line(pts.to_vec(), Stroke::new(2.0_f32, Color32::WHITE));
                        }
                    }
                    Marker::None => {}
                }
                let w = ui.available_width();
                let done = matches!(m, Marker::Task(true));
                let col = if done { rc.th.dim } else { color };
                rich(ui, &b.spans, size, false, col, rc, &mut ord, w, Mode::Normal)
            })
            .inner
        }
        Kind::Code { lang } => {
            // 확장 포인트: if lang == "mermaid" { return mermaid::ui(...) }
            let indent = b.indent as f32 * size * 1.5;
            ui.horizontal_top(|ui| {
                ui.add_space(indent);
                egui::Frame::new()
                    .fill(rc.th.code_bg)
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::same((size * 0.7) as i8))
                    .show(ui, |ui| {
                        let w = ui.available_width();
                        ui.set_width(w);
                        if !lang.is_empty() {
                            ui.label(egui::RichText::new(lang).size(size * 0.75).color(rc.th.dim));
                        }
                        rich(ui, &b.spans, size * 0.9, false, rc.th.text, rc, &mut ord, w, Mode::CodeBlock)
                    })
                    .inner
            })
            .inner
        }
        Kind::Rule => {
            ui.add(egui::Separator::default().spacing(size));
            None
        }
        Kind::Table { header, rows, .. } => {
            let ncols = rows.iter().map(|r| r.len()).chain([header.len()]).max().unwrap_or(1).max(1);
            let cw = ((width - ncols as f32 * size) / ncols as f32).max(size * 4.0);
            let mut act = None;
            egui::ScrollArea::horizontal().id_salt(("tbl", idx)).show(ui, |ui| {
                egui::Grid::new(("grid", idx)).striped(true).spacing([size * 0.9, size * 0.45]).show(ui, |ui| {
                    for cell in header {
                        if let Some(a) = rich(ui, cell, size, true, rc.th.strong, rc, &mut ord, cw, Mode::Normal) {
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
    let fsize = if sp.code && mode == Mode::Normal { size * 0.9 } else { size };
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
        f.color = th.link;
        f.underline = Stroke::new(1.0_f32, th.link.gamma_multiply(0.6));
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
    let mut chars = 0usize;
    for sp in spans {
        let line = if all_bold { 1.3 } else { rc.line };
        let f = fmt(sp, size, all_bold, color, rc.th, mode, line);
        for (seg, hit) in split_matches(&sp.text, rc.query) {
            let mut ff = f.clone();
            if hit {
                ff.background = if rc.cur_match == Some(*ord) { rc.th.hl_cur } else { rc.th.hl };
                *ord += 1;
            }
            job.append(seg, 0.0, ff);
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
