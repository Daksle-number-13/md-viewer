//! 읽기 화면에서 체크박스를 클릭했을 때: 원문의 그 줄 `[ ]` ↔ `[x]` 를 바꾸고,
//! (설정 시) 같은 목록 안에서 안 한 항목은 위로, 완료 항목은 아래로 정렬한다.
//! 하위 항목(더 들여쓴 줄)은 부모 항목과 함께 움직이고, 번호 목록의 번호는 자리 그대로 둔다.

/// 줄 앞 공백 폭 (탭은 4칸)
fn indent_of(l: &str) -> usize {
    let mut n = 0;
    for c in l.chars() {
        match c {
            ' ' => n += 1,
            '\t' => n += 4,
            _ => break,
        }
    }
    n
}

/// 목록 표식 길이 ("- ", "* ", "+ ", "12. ", "3) "), 표식이 아니면 None. 앞 공백 제외한 문자열 기준
fn marker_len(t: &str) -> Option<usize> {
    let b = t.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'-' | b'*' | b'+') && b[1] == b' ' {
        return Some(2);
    }
    let d = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if d > 0 && d < 10 && b.len() > d + 1 && matches!(b[d], b'.' | b')') && b[d + 1] == b' ' {
        return Some(d + 2);
    }
    None
}

/// 목록 항목 줄이면 (앞 공백 바이트 수, 표식 길이, 체크 상태) — 체크박스가 없으면 체크 상태 None
fn item(l: &str) -> Option<(usize, usize, Option<bool>)> {
    let t = l.trim_start_matches([' ', '\t']);
    let lead = l.len() - t.len();
    let m = marker_len(t)?;
    let rest = &t[m..];
    let task = if rest.starts_with("[ ]") {
        Some(false)
    } else if rest.starts_with("[x]") || rest.starts_with("[X]") {
        Some(true)
    } else {
        None
    };
    Some((lead, m, task))
}

/// `line` 번째 줄(0부터)의 체크를 바꾼 새 원문. 그 줄이 체크박스 항목이 아니면 None.
/// text 는 줄바꿈이 \n 인 원문.
pub fn toggle(text: &str, line: usize, sort: bool) -> Option<String> {
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    let l = lines.get(line)?;
    let (lead, m, Some(done)) = item(l)? else { return None };
    // 체크 토글
    let at = lead + m + 1;
    let mut s = l.clone();
    s.replace_range(at..at + 1, if done { " " } else { "x" });
    lines[line] = s;
    if sort {
        sort_siblings(&mut lines, line);
    }
    Some(lines.join("\n"))
}

/// line 이 속한 목록(같은 들여쓰기의 이웃 항목들)을 안 한 것 → 완료 순으로 안정 정렬
fn sort_siblings(lines: &mut [String], line: usize) {
    let ind = indent_of(&lines[line]);
    // 같은 단계 항목인지, 그 항목에 딸린 줄(더 깊은 들여쓰기)인지
    let is_sib = |l: &str| item(l).is_some() && indent_of(l) == ind;
    let is_child = |l: &str| !l.trim().is_empty() && indent_of(l) > ind;
    // 위로: 형제 항목이나 딸린 줄이 이어지는 동안
    let mut start = line;
    while start > 0 {
        let p = &lines[start - 1];
        if is_sib(p) || is_child(p) {
            start -= 1;
        } else {
            break;
        }
    }
    // 맨 위가 딸린 줄이면(부모가 위에 없음) 첫 형제부터
    while start < line && !is_sib(&lines[start]) {
        start += 1;
    }
    let mut end = line + 1;
    while end < lines.len() && (is_sib(&lines[end]) || is_child(&lines[end])) {
        end += 1;
    }
    // 항목 단위로 묶기 (첫 줄 + 딸린 줄)
    let mut groups: Vec<Vec<String>> = vec![];
    for l in &lines[start..end] {
        if is_sib(l) || groups.is_empty() {
            groups.push(vec![l.clone()]);
        } else {
            groups.last_mut().unwrap().push(l.clone());
        }
    }
    if groups.len() < 2 {
        return;
    }
    // 자리별 원래 표식 (번호 목록 번호 유지용)
    let markers: Vec<String> = groups
        .iter()
        .map(|g| {
            let (lead, m, _) = item(&g[0]).unwrap();
            g[0][..lead + m].to_string()
        })
        .collect();
    let key = |g: &Vec<String>| matches!(item(&g[0]), Some((_, _, Some(true))));
    let mut sorted: Vec<Vec<String>> = groups.iter().filter(|g| !key(g)).cloned().collect();
    sorted.extend(groups.iter().filter(|g| key(g)).cloned());
    let mut out = Vec::with_capacity(end - start);
    for (k, mut g) in sorted.into_iter().enumerate() {
        let (lead, m, _) = item(&g[0]).unwrap();
        g[0] = format!("{}{}", markers[k], &g[0][lead + m..]);
        out.extend(g);
    }
    for (i, l) in out.into_iter().enumerate() {
        lines[start + i] = l;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn toggle_only() {
        let t = "# 할 일\n- [ ] a\n- [x] b\n";
        assert_eq!(toggle(t, 1, false).unwrap(), "# 할 일\n- [x] a\n- [x] b\n");
        assert_eq!(toggle(t, 2, false).unwrap(), "# 할 일\n- [ ] a\n- [ ] b\n");
        assert!(toggle(t, 0, false).is_none());
    }
    #[test]
    fn sort_with_children() {
        let t = "목록\n- [ ] a\n  - 하위 a\n- [ ] b\n- [x] c\n- [ ] d\n\n다음 문단\n- [ ] 다른 목록";
        let r = toggle(t, 1, true).unwrap();
        assert_eq!(r, "목록\n- [ ] b\n- [ ] d\n- [x] a\n  - 하위 a\n- [x] c\n\n다음 문단\n- [ ] 다른 목록");
        // 해제하면 안 한 항목 쪽으로 (안 한 항목들의 끝)
        let r2 = toggle(&r, 3, true).unwrap();
        assert_eq!(r2, "목록\n- [ ] b\n- [ ] d\n- [ ] a\n  - 하위 a\n- [x] c\n\n다음 문단\n- [ ] 다른 목록");
    }
    #[test]
    fn numbered_keeps_numbers() {
        let t = "1. [ ] a\n2. [ ] b\n3. [ ] c";
        assert_eq!(toggle(t, 0, true).unwrap(), "1. [ ] b\n2. [ ] c\n3. [x] a");
    }
    #[test]
    fn nested_sorts_only_its_level() {
        let t = "- [ ] p\n  - [ ] x\n  - [ ] y\n- [ ] q";
        assert_eq!(toggle(t, 1, true).unwrap(), "- [ ] p\n  - [ ] y\n  - [x] x\n- [ ] q");
    }
}
