//! 편집 모드: 보기 화면 자리에서 원문(Markdown)을 바로 고친다.
//! 편집 모드를 끄면 이 구조체 자체가 없어지므로, 읽기 속도에는 영향이 없다.

use crate::style::{self, Palette};
use eframe::egui::{self, text::LayoutJob, Color32, FontId, TextFormat};
use std::path::Path;
use std::sync::Arc;

pub struct Editor {
    pub text: String,
    /// 마지막으로 저장(또는 연) 내용의 해시. 지금 내용과 다르면 "수정됨"
    saved_hash: u64,
    /// 원본이 CRLF 줄바꿈이었는지, BOM 이 있었는지 (저장할 때 그대로 유지)
    crlf: bool,
    bom: bool,
    /// 다음 화면에서 이 줄로 스크롤하고 커서를 둠
    pub goto_line: Option<usize>,
    /// 지금 커서가 있는 줄 (편집 모드를 끌 때 보기 화면 위치 맞추기용)
    pub cursor_line: usize,
    /// 마지막으로 글자를 고친 시각 (목차 갱신 지연용)
    pub edited_at: Option<std::time::Instant>,
    cache: Option<(u64, u32, u64, Arc<egui::Galley>)>,
    /// 화면에 컬러 그림으로 덮어 그릴 이모지 (글자 위치, 그림 번호, 차지하는 글자 수)
    emojis: Vec<(usize, usize, usize)>,
}

pub fn hash(s: &str) -> u64 {
    crate::markdown::fnv1a(s.as_bytes())
}

impl Editor {
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let bytes = std::fs::read(path)?;
        let bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
        let raw = String::from_utf8_lossy(if bom { &bytes[3..] } else { &bytes }).into_owned();
        let crlf = raw.contains("\r\n");
        let text = if crlf { raw.replace("\r\n", "\n") } else { raw };
        Ok(Editor { saved_hash: hash(&text), text, crlf, bom, goto_line: None, cursor_line: 0, edited_at: None, cache: None, emojis: vec![] })
    }

    pub fn dirty(&self) -> bool {
        hash(&self.text) != self.saved_hash
    }

    /// 파일로 저장. 돌려주는 값은 파일을 다시 읽었을 때의 글자(BOM 제외) — 변경 감시가 자기 저장을 무시하는 데 씀
    pub fn save(&mut self, path: &Path) -> std::io::Result<String> {
        let body = if self.crlf { self.text.replace('\n', "\r\n") } else { self.text.clone() };
        let mut bytes = Vec::with_capacity(body.len() + 3);
        if self.bom {
            bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        bytes.extend_from_slice(body.as_bytes());
        std::fs::write(path, &bytes)?;
        self.saved_hash = hash(&self.text);
        Ok(body)
    }

    /// 다른 프로그램이 파일을 바꿨고 여기서 고친 게 없을 때: 새 내용으로 바꿈
    pub fn replace_from_disk(&mut self, path: &Path) {
        if let Ok(e) = Editor::load(path) {
            let line = self.cursor_line;
            *self = e;
            self.cursor_line = line;
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, th: &Palette, size: f32, col_w: f32, images: &mut crate::render::Images) {
        let goto = self.goto_line.take();
        let mono = FontId::monospace(size * 0.92);
        let line_h = ui.fonts_mut(|f| f.row_height(&FontId::proportional(size)));
        let mut sa = egui::ScrollArea::vertical().id_salt("editor").auto_shrink([false, false]);
        if let Some(l) = goto {
            // 줄 높이로 대략 위치를 잡고, 아래에서 커서 줄이 화면에 오도록 한 번 더 맞춤
            sa = sa.vertical_scroll_offset((l as f32 * line_h * 1.25 - 40.0).max(0.0));
        }
        let id = egui::Id::new("md_editor");
        sa.show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let pad = ((ui.available_width() - col_w) / 2.0).max(8.0);
                ui.add_space(pad);
                let th2 = th.clone();
                let cache = &mut self.cache;
                let emojis = &mut self.emojis;
                let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| -> Arc<egui::Galley> {
                    let s = buf.as_str();
                    let h = hash(s);
                    let tk = u32::from_le_bytes(th2.text.to_array()) as u64 ^ ((u32::from_le_bytes(th2.brand.to_array()) as u64) << 32);
                    let key = (h, wrap.round() as u32, ((size * 100.0) as u64) ^ tk.rotate_left(7));
                    if let Some((ch, cw, cs, g)) = cache.as_ref() {
                        if (*ch, *cw, *cs) == key {
                            return g.clone();
                        }
                    }
                    let (mut job, em) = highlight(s, &th2, size, &mono);
                    *emojis = em;
                    job.wrap.max_width = wrap;
                    let g = ui.fonts_mut(|f| f.layout_job(job));
                    *cache = Some((key.0, key.1, key.2, g.clone()));
                    g
                };
                let out = egui::TextEdit::multiline(&mut self.text)
                    .id(id)
                    .desired_width(col_w)
                    .desired_rows(30)
                    .frame(false)
                    .margin(egui::Margin::symmetric(0, size as i8))
                    .lock_focus(true)
                    .layouter(&mut layouter)
                    .show(ui);
                // 이모지: 글자는 투명하게 두고 그 자리에 컬러 그림을 그림 (보이는 부분만)
                let clip = ui.clip_rect();
                for &(ci, idx, used) in &self.emojis {
                    let a = out.galley.pos_from_cursor(egui::text::CCursor::new(ci)).translate(out.galley_pos.to_vec2());
                    if a.max.y < clip.min.y || a.min.y > clip.max.y {
                        continue;
                    }
                    let b = out.galley.pos_from_cursor(egui::text::CCursor::new(ci + used)).translate(out.galley_pos.to_vec2());
                    let fs = (a.height() * 0.78).max(8.0);
                    let w = if (b.min.y - a.min.y).abs() < 1.0 { b.min.x - a.min.x } else { fs };
                    let r = egui::Rect::from_center_size(egui::pos2(a.min.x + w / 2.0, a.center().y), egui::vec2(fs, fs));
                    if let Some(t) = images.emoji(ui.ctx(), idx) {
                        ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                    }
                }
                if out.response.changed() {
                    self.edited_at = Some(std::time::Instant::now());
                }
                if let Some(l) = goto {
                    // 커서를 그 줄 처음에 두고 그 줄이 보이게
                    let idx = char_index_of_line(&self.text, l);
                    let mut st = out.state.clone();
                    let c = egui::text::CCursor::new(idx);
                    st.cursor.set_char_range(Some(egui::text::CCursorRange::one(c)));
                    st.store(ui.ctx(), id);
                    ui.memory_mut(|m| m.request_focus(id));
                    let r = out.galley.pos_from_cursor(c);
                    let r = r.translate(out.galley_pos.to_vec2());
                    ui.scroll_to_rect(egui::Rect::from_min_size(r.min, egui::vec2(1.0, line_h * 6.0)), Some(egui::Align::TOP));
                }
                if let Some(cr) = out.cursor_range {
                    let ci = cr.primary.index;
                    self.cursor_line = self.text.chars().take(ci).filter(|&c| c == '\n').count();
                }
            });
            ui.add_space(ui.available_height().max(0.0) * 0.5);
        });
    }
}

fn char_index_of_line(s: &str, line: usize) -> usize {
    if line == 0 {
        return 0;
    }
    let mut n = 0;
    for (ci, c) in s.chars().enumerate() {
        if c == '\n' {
            n += 1;
            if n == line {
                return ci + 1;
            }
        }
    }
    s.chars().count()
}

/// 줄 단위로 Markdown 문법에 색을 입힌다 (제목, 목록 표식, 인용, 코드, 링크, 굵게).
/// 전체를 한 번 훑는 단순한 방식이라 큰 파일도 빠르다.
pub fn highlight(s: &str, th: &Palette, size: f32, mono: &FontId) -> (LayoutJob, Vec<(usize, usize, usize)>) {
    let mut job = LayoutJob::default();
    let body = FontId::proportional(size);
    let bold = FontId::new(size, crate::render::bold_family());
    let fmt = |font: &FontId, color: Color32| TextFormat { font_id: font.clone(), color, ..Default::default() };
    let marker = if th.dark { th.brand } else { style::mix(th.brand, Color32::BLACK, 0.25) };
    let mut in_code = false;
    for line in s.split_inclusive('\n') {
        let t = line.trim_start();
        let lead = line.len() - t.len();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_code = !in_code;
            job.append(line, 0.0, fmt(mono, th.dim));
            continue;
        }
        if in_code {
            job.append(line, 0.0, TextFormat { background: th.code_bg, ..fmt(mono, th.code_fg) });
            continue;
        }
        if t.starts_with('#') {
            let n = t.chars().take_while(|&c| c == '#').count();
            if n <= 6 && t[n..].starts_with([' ', '\n', '\r']) || t.len() == n {
                let hs = [1.5, 1.3, 1.15, 1.05, 1.0, 1.0][n.min(6) - 1];
                let hf = FontId::new(size * hs, crate::render::bold_family());
                job.append(&line[..lead + n], 0.0, fmt(&hf, marker));
                job.append(&line[lead + n..], 0.0, fmt(&hf, th.strong));
                continue;
            }
        }
        if t.starts_with('>') {
            job.append(line, 0.0, TextFormat { italics: false, ..fmt(&body, th.dim) });
            continue;
        }
        let mut rest = line;
        // 목록 표식 (-, *, +, 1., - [ ])
        let mark_len = list_marker_len(t);
        if mark_len > 0 {
            job.append(&line[..lead + mark_len], 0.0, fmt(&body, marker));
            rest = &line[lead + mark_len..];
        } else if t.starts_with("---") || t.starts_with("***") || t.starts_with("___") {
            job.append(line, 0.0, fmt(&body, th.dim));
            continue;
        }
        inline(&mut job, rest, th, &body, &bold, mono);
    }
    let emojis = mask_emojis(&mut job);
    (job, emojis)
}

/// 이모지와 보이지 않는 조합 문자(FE0F, ZWJ 등)를 찾아 글자를 투명하게 만든다 (네모 대신 그림이 보이도록).
/// 돌려주는 값: (글자 위치, 그림 번호, 차지하는 글자 수)
fn mask_emojis(job: &mut LayoutJob) -> Vec<(usize, usize, usize)> {
    let text = &job.text;
    if text.is_ascii() {
        return vec![];
    }
    // (ASCII 만 있으면 이모지가 없음)
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let only: Vec<char> = chars.iter().map(|c| c.1).collect();
    let mut hide: Vec<std::ops::Range<usize>> = vec![];
    let mut out = vec![];
    let mut i = 0;
    while i < only.len() {
        let c = only[i];
        if ((c as u32) >= 0xA9 && c != '\n') || (matches!(c, '0'..='9' | '#' | '*') && matches!(only.get(i + 1), Some('\u{FE0F}' | '\u{20E3}'))) {
            if let Some((idx, used)) = crate::render::match_emoji(&only[i..]) {
                let end = chars.get(i + used).map(|x| x.0).unwrap_or(text.len());
                hide.push(chars[i].0..end);
                out.push((i, idx, used));
                i += used;
                continue;
            }
            if matches!(c as u32, 0xFE0E | 0xFE0F | 0x200D | 0x20E3 | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F) {
                hide.push(chars[i].0..chars[i].0 + c.len_utf8());
            }
        }
        i += 1;
    }
    if hide.is_empty() {
        return out;
    }
    // 섹션을 가려야 할 구간 경계에서 나누고, 그 부분 글자색만 투명하게
    let mut secs = Vec::with_capacity(job.sections.len() + hide.len() * 2);
    let mut h = 0;
    for sec in std::mem::take(&mut job.sections) {
        let mut start = sec.byte_range.start;
        let end = sec.byte_range.end;
        while start < end {
            while h < hide.len() && hide[h].end <= start {
                h += 1;
            }
            let (to, masked) = match hide.get(h) {
                Some(r) if r.start <= start => (r.end.min(end), true),
                Some(r) if r.start < end => (r.start, false),
                _ => (end, false),
            };
            let mut f = sec.format.clone();
            if masked {
                f.color = Color32::TRANSPARENT;
                f.background = Color32::TRANSPARENT;
            }
            secs.push(egui::text::LayoutSection { leading_space: 0.0, byte_range: start..to, format: f });
            start = to;
        }
    }
    job.sections = secs;
    out
}

fn list_marker_len(t: &str) -> usize {
    let b = t.as_bytes();
    let mut n = if b.len() >= 2 && matches!(b[0], b'-' | b'*' | b'+') && b[1] == b' ' {
        2
    } else {
        let d = b.iter().take_while(|c| c.is_ascii_digit()).count();
        if d > 0 && d < 10 && b.len() > d + 1 && matches!(b[d], b'.' | b')') && b[d + 1] == b' ' { d + 2 } else { 0 }
    };
    if n > 0 && (t[n..].starts_with("[ ] ") || t[n..].starts_with("[x] ") || t[n..].starts_with("[X] ")) {
        n += 4;
    }
    n
}

/// 한 줄 안의 `코드`, **굵게**, [링크](...), [[위키링크]]
fn inline(job: &mut LayoutJob, s: &str, th: &Palette, body: &FontId, bold: &FontId, mono: &FontId) {
    let fmt = |font: &FontId, color: Color32| TextFormat { font_id: font.clone(), color, ..Default::default() };
    let mut i = 0;
    let mut plain_from = 0;
    let bytes = s.as_bytes();
    let flush = |job: &mut LayoutJob, a: usize, b: usize| {
        if a < b {
            job.append(&s[a..b], 0.0, fmt(body, th.text));
        }
    };
    while i < bytes.len() {
        let rest = &s[i..];
        let found = if rest.starts_with('`') {
            rest[1..].find('`').map(|e| (e + 2, TextFormat { background: th.code_bg, ..fmt(mono, th.code_fg) }))
        } else if rest.starts_with("**") {
            rest[2..].find("**").map(|e| (e + 4, fmt(bold, th.strong)))
        } else if rest.starts_with("[[") {
            rest.find("]]").map(|e| (e + 2, fmt(body, th.accent)))
        } else if rest.starts_with('[') {
            match rest.find("](") {
                Some(m) if !rest[..m].contains('\n') => rest[m..].find(')').map(|e| (m + e + 1, fmt(body, th.accent))),
                _ => None,
            }
        } else {
            None
        };
        match found {
            Some((len, f)) if !rest[..len].contains('\n') => {
                flush(job, plain_from, i);
                job.append(&rest[..len], 0.0, f);
                i += len;
                plain_from = i;
            }
            _ => i += rest.chars().next().map(|c| c.len_utf8()).unwrap_or(1),
        }
    }
    flush(job, plain_from, s.len());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn highlight_keeps_text() {
        let src = "# 제목\n\n- [x] 완료 `code` **굵게** [링크](a.md) [[위키]]\n> 인용\n```rust\nfn x() {}\n```\n1. 번호\n";
        let th = crate::style::palette(0).clone();
        let (job, em) = highlight(src, &th, 15.0, &FontId::monospace(14.0));
        assert_eq!(job.text, src);
        assert!(em.is_empty());
        let (job, em) = highlight("가 ✅ 완료 ⚠️ 주의\n", &th, 15.0, &FontId::monospace(14.0));
        assert_eq!(em.len(), 2);
        assert_eq!(em[0].0, 2);
        let covered: usize = job.sections.iter().map(|s| s.byte_range.len()).sum();
        assert_eq!(covered, job.text.len());
    }
    #[test]
    fn line_index() {
        assert_eq!(char_index_of_line("가\n나다\n라", 2), 5);
    }
}
