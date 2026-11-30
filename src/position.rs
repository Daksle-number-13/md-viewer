//! "보던 위치"를 픽셀이 아니라 문서 구조(헤딩 + 블록 + 블록 내부 비율)로 기억한다.
//! 그래서 외부에서 위쪽에 내용이 추가/삭제되거나 창 크기가 바뀌어도 같은 내용을 다시 찾아간다.

use crate::markdown::Doc;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Anchor {
    /// 화면 맨 위에 걸친 블록 번호
    pub block: usize,
    /// 당시 문서의 전체 블록 수 (비율 추정용)
    pub total: usize,
    /// 블록 내부에서 어디쯤인지 (0.0 ~ 1.0)
    pub frac: f32,
    /// 블록 내용 해시 (같은 내용 블록을 다시 찾기 위함)
    pub hash: u64,
    /// 바로 위 헤딩 텍스트와, 같은 이름 헤딩 중 몇 번째인지
    pub heading: Option<String>,
    pub heading_nth: usize,
    /// 헤딩으로부터 몇 블록 아래인지
    pub delta: usize,
}

/// 현재 스크롤 위치(offset)를 앵커로 변환
pub fn capture(doc: &Doc, tops: &[f32], heights: &[f32], offset: f32) -> Anchor {
    let n = doc.blocks.len().min(tops.len());
    if n == 0 {
        return Anchor::default();
    }
    // offset 이하에서 시작하는 마지막 블록
    let i = match tops[..n].partition_point(|t| *t <= offset) {
        0 => 0,
        k => k - 1,
    };
    let h = heights.get(i).copied().unwrap_or(1.0).max(1.0);
    let frac = ((offset - tops[i]) / h).clamp(0.0, 1.0);
    let mut a = Anchor { block: i, total: doc.blocks.len(), frac, hash: doc.blocks[i].hash, ..Default::default() };
    if let Some(hp) = doc.headings.iter().rposition(|hd| hd.block <= i) {
        let hd = &doc.headings[hp];
        a.heading_nth = doc.headings[..hp].iter().filter(|x| x.text == hd.text).count();
        a.heading = Some(hd.text.clone());
        a.delta = i - hd.block;
    } else {
        a.delta = i;
    }
    a
}

/// 앵커를 새 문서의 (블록 번호, 블록 내부 비율)로 변환
pub fn resolve(doc: &Doc, a: &Anchor) -> (usize, f32) {
    let n = doc.blocks.len();
    if n == 0 {
        return (0, 0.0);
    }
    // 1) 헤딩 기준 추정
    let guess = match &a.heading {
        Some(text) => {
            let same: Vec<usize> = (0..doc.headings.len()).filter(|&k| &doc.headings[k].text == text).collect();
            let pick = same.get(a.heading_nth).or(same.last()).copied();
            match pick {
                Some(k) => {
                    let start = doc.headings[k].block;
                    let end = doc.headings.get(k + 1).map(|h| h.block).unwrap_or(n);
                    (start + a.delta).min(end.saturating_sub(1)).max(start)
                }
                None => ratio_guess(a, n),
            }
        }
        None => {
            let end = doc.headings.first().map(|h| h.block).unwrap_or(n);
            a.delta.min(end.saturating_sub(1).max(0)).min(n - 1)
        }
    };
    // 2) 같은 내용의 블록이 있으면 추정 위치에서 가장 가까운 것을 사용
    let exact = doc
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| b.hash == a.hash)
        .min_by_key(|(i, _)| i.abs_diff(guess))
        .map(|(i, _)| i);
    match exact {
        Some(i) => (i, a.frac),
        None => (guess.min(n - 1), a.frac),
    }
}

fn ratio_guess(a: &Anchor, n: usize) -> usize {
    if a.total == 0 {
        return 0;
    }
    ((a.block as f64 / a.total as f64) * n as f64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parse;

    fn layout(doc: &Doc) -> (Vec<f32>, Vec<f32>) {
        let tops = (0..doc.blocks.len()).map(|i| i as f32 * 100.0).collect();
        let hs = vec![100.0; doc.blocks.len()];
        (tops, hs)
    }

    #[test]
    fn keeps_place_when_text_inserted_above() {
        let a_src = "# A\n\np1\n\n# B\n\np2\n\np3 내가 보던 곳\n\np4\n";
        let d1 = parse(a_src);
        let (t, h) = layout(&d1);
        // p3 (block 4) 의 중간
        let anc = capture(&d1, &t, &h, 450.0);
        assert_eq!(anc.block, 4);
        let b_src = "# 새 머리말\n\n추가1\n\n추가2\n\n# A\n\np1\n\n# B\n\np2\n\n수정된 문단\n\np3 내가 보던 곳\n\np4\n";
        let d2 = parse(b_src);
        let (i, f) = resolve(&d2, &anc);
        assert_eq!(d2.blocks[i].plain(), "p3 내가 보던 곳");
        assert!((f - 0.5).abs() < 1e-3);
    }

    #[test]
    fn edited_block_falls_back_to_heading() {
        let d1 = parse("# A\n\nx\n\n# B\n\ny\n\nz\n");
        let (t, h) = layout(&d1);
        let anc = capture(&d1, &t, &h, 420.0); // z
        let d2 = parse("# A\n\nx\n\nnew\n\n# B\n\ny\n\nz 수정됨\n");
        let (i, _) = resolve(&d2, &anc);
        assert_eq!(d2.blocks[i].plain(), "z 수정됨");
    }
}
