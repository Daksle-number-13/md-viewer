//! Markdown 텍스트를 화면에 그리기 쉬운 "블록 목록"으로 변환한다.
//!
//! 파싱은 파일을 열거나 다시 불러올 때 한 번만 하고, 매 프레임마다 하지 않는다(경량화).
//! 나중에 Mermaid/수식을 추가할 때는 `Kind::Code { lang }` 의 lang 값("mermaid", "math")을
//! 보고 render.rs 에서 별도 렌더러로 분기하면 된다.

use pulldown_cmark::{Alignment, CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};

#[derive(Clone, Default, Debug)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    /// 링크 대상. 위키링크는 "wiki:" 접두어를 붙인다.
    pub link: Option<String>,
}

impl Span {
    fn same_style(&self, o: &Span) -> bool {
        self.bold == o.bold
            && self.italic == o.italic
            && self.strike == o.strike
            && self.code == o.code
            && self.link == o.link
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Marker {
    None,
    Bullet,
    Number(u64),
    Task(bool),
}

#[derive(Debug)]
pub enum Kind {
    Heading(u8),
    Paragraph,
    ListItem(Marker),
    /// 코드 블록. 내용은 spans[0].text. (확장 포인트: lang == "mermaid" 등)
    Code { lang: String },
    Rule,
    #[allow(dead_code)]
    Table {
        aligns: Vec<Alignment>,
        header: Vec<Vec<Span>>,
        rows: Vec<Vec<Vec<Span>>>,
    },
    Image { src: String, alt: String },
}

#[derive(Debug)]
pub struct Block {
    pub kind: Kind,
    pub spans: Vec<Span>,
    /// 목록 깊이
    pub indent: u8,
    /// 인용(>) 깊이
    pub quote: u8,
    /// 위치 복원용: 블록 내용의 해시
    pub hash: u64,
    /// 원본에서 이 블록이 시작하는 줄 (0부터). 편집 모드와 보기 모드 사이 위치 맞추기용
    pub line: usize,
}

impl Block {
    pub fn plain(&self) -> String {
        let mut s = String::new();
        for sp in &self.spans {
            s.push_str(&sp.text);
        }
        if let Kind::Table { header, rows, .. } = &self.kind {
            for cell in header.iter().chain(rows.iter().flatten()) {
                for sp in cell {
                    s.push_str(&sp.text);
                }
                s.push('|');
            }
        }
        if let Kind::Image { src, .. } = &self.kind {
            s.push_str(src);
        }
        s
    }

    /// 블록 안의 모든 span 을 렌더링 순서대로 돌려준다(검색 하이라이트 순서와 일치해야 함).
    pub fn all_spans(&self) -> Vec<&Span> {
        let mut v: Vec<&Span> = self.spans.iter().collect();
        if let Kind::Table { header, rows, .. } = &self.kind {
            for cell in header.iter().chain(rows.iter().flatten()) {
                v.extend(cell.iter());
            }
        }
        v
    }
}

pub struct HeadingInfo {
    pub block: usize,
    pub level: u8,
    pub text: String,
}

pub struct Doc {
    pub blocks: Vec<Block>,
    pub headings: Vec<HeadingInfo>,
}

pub fn fnv1a(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// 헤딩 앵커용 slug: 소문자, 공백→'-', 문자/숫자/-/_ 외 제거 (한글 유지)
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().chars() {
        if c.is_whitespace() {
            out.push('-');
        } else if c.is_alphanumeric() || c == '-' || c == '_' {
            out.extend(c.to_lowercase());
        }
    }
    out
}

impl Doc {
    pub fn find_heading(&self, name: &str) -> Option<usize> {
        let want = name.trim();
        let want_slug = slug(want);
        self.headings
            .iter()
            .find(|h| h.text.trim().eq_ignore_ascii_case(want))
            .or_else(|| self.headings.iter().find(|h| slug(&h.text) == want_slug))
            .map(|h| h.block)
    }
}

struct TableBuild {
    aligns: Vec<Alignment>,
    header: Vec<Vec<Span>>,
    rows: Vec<Vec<Vec<Span>>>,
    row: Vec<Vec<Span>>,
}

#[derive(Default)]
struct P {
    blocks: Vec<Block>,
    spans: Vec<Span>,
    bold: u32,
    italic: u32,
    strike: u32,
    links: Vec<String>,
    lists: Vec<Option<u64>>,
    quote: u8,
    marker: Option<Marker>,
    code: Option<(String, String)>,
    image: Option<(String, String)>,
    table: Option<TableBuild>,
    /// 지금 만들고 있는 블록이 시작한 줄
    line: usize,
}

impl P {
    fn push_text(&mut self, text: &str, code: bool) {
        if text.is_empty() {
            return;
        }
        let sp = Span {
            text: String::new(),
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            code,
            link: self.links.last().cloned(),
        };
        if let Some(last) = self.spans.last_mut() {
            if last.same_style(&sp) {
                last.text.push_str(text);
                return;
            }
        }
        self.spans.push(Span { text: text.to_string(), ..sp });
    }

    fn push_block(&mut self, kind: Kind, spans: Vec<Span>) {
        let indent = self.lists.len() as u8;
        let mut b = Block { kind, spans, indent, quote: self.quote, hash: 0, line: self.line };
        let mut key = format!("{:?}", std::mem::discriminant(&b.kind)).into_bytes();
        key.extend_from_slice(b.plain().as_bytes());
        b.hash = fnv1a(&key);
        self.blocks.push(b);
    }

    /// 쌓인 인라인 텍스트를 문단/목록 항목 블록으로 내보낸다.
    fn flush(&mut self) {
        if self.table.is_some() {
            return;
        }
        if self.spans.iter().all(|s| s.text.trim().is_empty()) {
            self.spans.clear();
            return;
        }
        let spans = std::mem::take(&mut self.spans);
        let kind = if let Some(m) = self.marker.take() {
            Kind::ListItem(m)
        } else if !self.lists.is_empty() {
            Kind::ListItem(Marker::None)
        } else {
            Kind::Paragraph
        };
        self.push_block(kind, spans);
    }
}

pub fn parse(src: &str) -> Doc {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_FOOTNOTES);
    opts.insert(Options::ENABLE_WIKILINKS);
    opts.insert(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);

    let mut p = P::default();
    // 줄 시작 위치 (바이트) → 블록 시작 줄 계산
    let line_starts: Vec<usize> = std::iter::once(0).chain(src.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let line_of = |pos: usize| line_starts.partition_point(|&s| s <= pos).saturating_sub(1);
    for (ev, range) in Parser::new_ext(src, opts).into_offset_iter() {
        let block_start = matches!(
            &ev,
            Event::Start(Tag::Paragraph | Tag::Heading { .. } | Tag::CodeBlock(_) | Tag::MetadataBlock(_) | Tag::HtmlBlock | Tag::Item | Tag::Table(_) | Tag::FootnoteDefinition(_)) | Event::Rule
        );
        if matches!(ev, Event::Rule) {
            p.flush();
            p.line = line_of(range.start);
        }
        match ev {
            Event::Start(tag) => match tag {
                Tag::Paragraph => p.flush(),
                Tag::Heading { .. } => p.flush(),
                Tag::BlockQuote(_) => {
                    p.flush();
                    p.quote += 1;
                }
                Tag::CodeBlock(kind) => {
                    p.flush();
                    let lang = match kind {
                        CodeBlockKind::Fenced(l) => l.split_whitespace().next().unwrap_or("").to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    p.code = Some((lang, String::new()));
                }
                Tag::MetadataBlock(_) => {
                    p.flush();
                    p.code = Some(("yaml".into(), String::new()));
                }
                Tag::HtmlBlock => {
                    p.flush();
                    p.code = Some(("html".into(), String::new()));
                }
                Tag::List(start) => {
                    p.flush();
                    p.marker = None;
                    p.lists.push(start);
                }
                Tag::Item => {
                    p.flush();
                    let m = match p.lists.last_mut() {
                        Some(Some(n)) => {
                            let m = Marker::Number(*n);
                            *n += 1;
                            m
                        }
                        _ => Marker::Bullet,
                    };
                    p.marker = Some(m);
                }
                Tag::FootnoteDefinition(label) => {
                    p.flush();
                    p.push_text(&format!("[{label}] "), false);
                }
                Tag::Table(aligns) => {
                    p.flush();
                    p.table = Some(TableBuild { aligns, header: vec![], rows: vec![], row: vec![] });
                }
                Tag::TableHead | Tag::TableRow => {
                    if let Some(t) = p.table.as_mut() {
                        t.row.clear();
                    }
                }
                Tag::TableCell => p.spans.clear(),
                Tag::Emphasis => p.italic += 1,
                Tag::Strong => p.bold += 1,
                Tag::Strikethrough => p.strike += 1,
                Tag::Link { link_type, dest_url, .. } => {
                    let d = if matches!(link_type, LinkType::WikiLink { .. }) { format!("wiki:{dest_url}") } else { dest_url.to_string() };
                    p.links.push(d);
                }
                Tag::Image { dest_url, .. } => {
                    p.image = Some((dest_url.to_string(), String::new()));
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => p.flush(),
                TagEnd::Heading(level) => {
                    let spans = std::mem::take(&mut p.spans);
                    p.marker = None;
                    p.push_block(Kind::Heading(level as u8), spans);
                }
                TagEnd::BlockQuote(_) => {
                    p.flush();
                    p.quote = p.quote.saturating_sub(1);
                }
                TagEnd::CodeBlock | TagEnd::MetadataBlock(_) | TagEnd::HtmlBlock => {
                    if let Some((lang, mut text)) = p.code.take() {
                        while text.ends_with('\n') {
                            text.pop();
                        }
                        let marker = p.marker.take();
                        if let Some(m) = marker {
                            // 목록 항목이 코드로 시작하는 경우 표식만 남김
                            p.push_block(Kind::ListItem(m), vec![Span { text: " ".into(), ..Default::default() }]);
                        }
                        p.push_block(Kind::Code { lang }, vec![Span { text, code: true, ..Default::default() }]);
                    }
                }
                TagEnd::List(_) => {
                    p.flush();
                    p.lists.pop();
                }
                TagEnd::Item | TagEnd::FootnoteDefinition => {
                    p.flush();
                    p.marker = None;
                }
                TagEnd::TableCell => {
                    let cell = std::mem::take(&mut p.spans);
                    if let Some(t) = p.table.as_mut() {
                        t.row.push(cell);
                    }
                }
                TagEnd::TableHead => {
                    if let Some(t) = p.table.as_mut() {
                        t.header = std::mem::take(&mut t.row);
                    }
                }
                TagEnd::TableRow => {
                    if let Some(t) = p.table.as_mut() {
                        let r = std::mem::take(&mut t.row);
                        t.rows.push(r);
                    }
                }
                TagEnd::Table => {
                    if let Some(t) = p.table.take() {
                        p.push_block(Kind::Table { aligns: t.aligns, header: t.header, rows: t.rows }, vec![]);
                    }
                }
                TagEnd::Emphasis => p.italic = p.italic.saturating_sub(1),
                TagEnd::Strong => p.bold = p.bold.saturating_sub(1),
                TagEnd::Strikethrough => p.strike = p.strike.saturating_sub(1),
                TagEnd::Link => {
                    p.links.pop();
                }
                TagEnd::Image => {
                    if let Some((src, alt)) = p.image.take() {
                        if p.table.is_some() {
                            p.push_text(&format!("[이미지: {alt}]"), false);
                        } else {
                            p.flush();
                            p.push_block(Kind::Image { src, alt }, vec![]);
                        }
                    }
                }
                _ => {}
            },
            Event::Text(t) => {
                if let Some((_, buf)) = p.code.as_mut() {
                    buf.push_str(&t);
                } else if let Some((_, alt)) = p.image.as_mut() {
                    alt.push_str(&t);
                } else {
                    p.push_text(&t, false);
                }
            }
            Event::Code(t) => p.push_text(&t, true),
            Event::Html(t) => {
                if let Some((_, buf)) = p.code.as_mut() {
                    buf.push_str(&t);
                }
            }
            Event::InlineHtml(t) => {
                let l = t.to_ascii_lowercase();
                if l.starts_with("<br") {
                    p.push_text("\n", false);
                }
            }
            Event::SoftBreak => p.push_text(" ", false),
            Event::HardBreak => p.push_text("\n", false),
            Event::Rule => {
                p.flush();
                p.push_block(Kind::Rule, vec![]);
            }
            Event::TaskListMarker(done) => p.marker = Some(Marker::Task(done)),
            Event::FootnoteReference(l) => p.push_text(&format!("[{l}]"), false),
            Event::InlineMath(t) | Event::DisplayMath(t) => p.push_text(&t, true),
        }
        if block_start {
            p.line = line_of(range.start);
        }
    }
    p.flush();

    let headings = p
        .blocks
        .iter()
        .enumerate()
        .filter_map(|(i, b)| match b.kind {
            Kind::Heading(l) => Some(HeadingInfo { block: i, level: l, text: b.plain() }),
            _ => None,
        })
        .collect();
    Doc { blocks: p.blocks, headings }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basic() {
        let d = parse("# 제목\n\n본문 **굵게** [[노트#섹션|별칭]]\n\n- a\n- [x] b\n  - c\n\n|a|b|\n|-|-|\n|1|2|\n\n```rust\nfn x(){}\n```\n\n![alt](img.png)\n");
        assert_eq!(d.headings.len(), 1);
        assert!(matches!(d.blocks[0].kind, Kind::Heading(1)));
        assert!(d.blocks[1].spans.iter().any(|s| s.link.as_deref() == Some("wiki:노트#섹션")));
        assert!(d.blocks.iter().any(|b| matches!(b.kind, Kind::ListItem(Marker::Task(true)))));
        assert!(d.blocks.iter().any(|b| matches!(b.kind, Kind::Table { .. })));
        assert!(d.blocks.iter().any(|b| matches!(b.kind, Kind::Image { .. })));
        assert!(d.blocks.iter().any(|b| matches!(&b.kind, Kind::Code { lang } if lang == "rust")));
    }

    #[test]
    fn block_lines() {
        let d = parse("# A\n\n문단\n둘째 줄\n\n- x\n- y\n\n---\n\n```\nc\n```\n");
        let lines: Vec<usize> = d.blocks.iter().map(|b| b.line).collect();
        assert_eq!(lines, vec![0, 2, 5, 6, 8, 10]);
    }
}

#[cfg(test)]
mod table_wiki {
    #[test]
    fn table_wikilink_has_trailing_backslash() {
        // pulldown-cmark 는 표 안 [[경로\|별칭]] 의 경로 끝에 \ 를 남김 → app::follow_link 에서 잘라냄
        let d = super::parse("|a|b|\n|-|-|\n|x|[[폴더/노트\\|상세]]|\n");
        let mut links = vec![];
        for b in &d.blocks {
            if let super::Kind::Table { rows, .. } = &b.kind {
                for c in rows.iter().flatten().flatten() {
                    if let Some(l) = &c.link { links.push(l.clone()); }
                }
            }
        }
        assert!(links.iter().any(|l| l.trim_end_matches('\\') == "wiki:폴더/노트"), "{links:?}");
    }
}
