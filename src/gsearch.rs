//! 폴더 전체 검색: 열린 폴더의 모든 .md 파일에서 키워드를 찾는다.
//! 파일 읽기는 별도 스레드에서 하므로 큰 폴더에서도 화면이 멈추지 않는다.

use crate::vault::Node;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

/// 한 줄의 검색 결과
pub struct Hit {
    /// 1부터 시작하는 줄 번호
    pub line: usize,
    /// 줄 내용 일부 (키워드 앞뒤)
    pub snippet: String,
    /// snippet 안에서 키워드 위치 (바이트)
    pub at: (usize, usize),
    /// 파일 전체에서 몇 번째 일치인지 (0부터) → 문서 안 찾기의 몇 번째 결과로 이동
    pub nth: usize,
}

pub struct FileHits {
    pub path: PathBuf,
    pub rel: String,
    pub hits: Vec<Hit>,
    /// 줄 수 제한으로 잘린 일치 개수
    pub more: usize,
}

#[derive(Default)]
pub struct GSearch {
    /// 왼쪽 패널이 검색 모드인지
    pub active: bool,
    pub focus: bool,
    pub query: String,
    /// 결과가 나온 검색어 (소문자)
    pub done_query: String,
    pub results: Vec<FileHits>,
    pub total: usize,
    pub files: usize,
    pub running: Option<(u64, Receiver<(u64, Vec<FileHits>, usize, usize)>)>,
    seq: u64,
    /// 입력이 멈춘 뒤 검색을 시작할 시각
    pub due: Option<std::time::Instant>,
}

const MAX_LINES_PER_FILE: usize = 50;
const MAX_TOTAL: usize = 3000;

fn collect(node: &Node, out: &mut Vec<PathBuf>) {
    for ch in &node.children {
        if ch.is_dir {
            collect(ch, out);
        } else {
            out.push(ch.path.clone());
        }
    }
}

/// 키워드 앞뒤를 잘라 한 줄 미리보기를 만든다 (글자 경계 안전)
fn snippet(line: &str, a: usize, b: usize) -> (String, (usize, usize)) {
    let before: Vec<(usize, char)> = line[..a].char_indices().collect();
    let start = if before.len() > 24 { before[before.len() - 24].0 } else { 0 };
    let after_end = line[b..].char_indices().nth(60).map(|(i, _)| b + i).unwrap_or(line.len());
    let mut s = String::new();
    let mut off = 0;
    if start > 0 {
        s.push('…');
        off = '…'.len_utf8();
    }
    let lead = line[start..a].trim_start();
    let trimmed = line[start..a].len() - lead.len();
    s.push_str(lead);
    let at0 = off + (a - start - trimmed);
    s.push_str(&line[a..after_end]);
    if after_end < line.len() {
        s.push('…');
    }
    (s, (at0, at0 + (b - a)))
}

/// 한 파일에서 찾기. 문서 안 찾기와 같은 규칙(영문 대소문자 무시)을 쓴다
pub fn search_text(text: &str, q_low: &str) -> (Vec<Hit>, usize) {
    let mut hits = vec![];
    let mut nth = 0;
    let mut more = 0;
    for (ln, line) in text.lines().enumerate() {
        let low = line.to_ascii_lowercase();
        let mut s = 0;
        while let Some(p) = low[s..].find(q_low) {
            let a = s + p;
            let b = a + q_low.len();
            if hits.len() < MAX_LINES_PER_FILE && hits.last().is_none_or(|h: &Hit| h.line != ln + 1) {
                let (snip, at) = snippet(line, a, b);
                hits.push(Hit { line: ln + 1, snippet: snip, at, nth });
            } else if hits.last().is_none_or(|h: &Hit| h.line != ln + 1) {
                more += 1;
            }
            nth += 1;
            s = b;
        }
    }
    (hits, more)
}

impl GSearch {
    /// 검색 시작 (이전 검색은 결과를 버림)
    pub fn start(&mut self, root: &Path, tree: &Node, ctx: &eframe::egui::Context) {
        let q = self.query.trim().to_ascii_lowercase();
        self.due = None;
        if q.is_empty() {
            self.results.clear();
            self.done_query.clear();
            self.total = 0;
            self.files = 0;
            self.running = None;
            return;
        }
        let mut paths = vec![];
        collect(tree, &mut paths);
        self.seq += 1;
        let seq = self.seq;
        let root = root.to_path_buf();
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut out = vec![];
            let mut total = 0;
            let mut files = 0;
            for p in paths {
                if total >= MAX_TOTAL {
                    break;
                }
                let Ok(bytes) = std::fs::read(&p) else { continue };
                let text = String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).into_owned();
                let (hits, more) = search_text(&text, &q);
                if hits.is_empty() {
                    continue;
                }
                files += 1;
                total += hits.len() + more;
                let rel = p.strip_prefix(&root).map(|r| r.to_string_lossy().into_owned()).unwrap_or_else(|_| p.to_string_lossy().into_owned());
                out.push(FileHits { path: p, rel, hits, more });
            }
            let _ = tx.send((seq, out, total, files));
            ctx.request_repaint();
        });
        self.running = Some((seq, rx));
        self.done_query = self.query.trim().to_string();
    }

    /// 백그라운드 결과 받기
    pub fn poll(&mut self) {
        let Some((g, rx)) = &self.running else { return };
        if let Ok((seq, res, total, files)) = rx.try_recv() {
            if seq == *g {
                self.results = res;
                self.total = total;
                self.files = files;
                self.running = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_lines_and_nth() {
        let t = "가나 abc\nxx ABC yy abc\n없음\n";
        let (h, more) = search_text(t, "abc");
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].line, 1);
        assert_eq!(h[1].line, 2);
        assert_eq!(h[1].nth, 1);
        assert_eq!(more, 0);
        assert_eq!(&h[1].snippet[h[1].at.0..h[1].at.1], "ABC");
    }

    #[test]
    fn korean_snippet() {
        let long = format!("{}불량{}", "가".repeat(40), "나".repeat(80));
        let (h, _) = search_text(&long, "불량");
        assert_eq!(&h[0].snippet[h[0].at.0..h[0].at.1], "불량");
        assert!(h[0].snippet.starts_with('…') && h[0].snippet.ends_with('…'));
    }
}
