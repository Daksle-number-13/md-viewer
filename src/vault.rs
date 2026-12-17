//! 폴더(Vault) 트리와 [[위키링크]] 검색용 색인

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct Node {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub children: Vec<Node>,
}

#[derive(Default)]
pub struct Index {
    /// 소문자 파일 이름(확장자 제외) → md 파일 경로들
    pub notes: HashMap<String, Vec<PathBuf>>,
    /// 소문자 파일 이름(확장자 포함) → 모든 파일 경로 (이미지 ![[x.png]] 용)
    pub files: HashMap<String, Vec<PathBuf>>,
}

pub struct Vault {
    pub root: PathBuf,
    pub tree: Node,
    pub index: Index,
}

/// 이름 비교용 키: 소문자 + 한글 자모 정규화(NFC). 맥·OneDrive 등에서 옮긴 파일은 '보고서'가 풀어쓴 자모(NFD)로 저장돼 있을 수 있음
pub fn key(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    s.nfc().collect::<String>().to_lowercase()
}

pub fn is_md(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("md" | "markdown" | "mdown" | "mkd")
    )
}

const MAX_ENTRIES: usize = 200_000;

impl Vault {
    pub fn scan(root: &Path) -> Vault {
        let mut index = Index::default();
        let mut count = 0usize;
        let tree = scan_dir(root, &mut index, 0, &mut count).unwrap_or(Node {
            name: dir_name(root),
            path: root.to_path_buf(),
            is_dir: true,
            children: vec![],
        });
        Vault { root: root.to_path_buf(), tree, index }
    }

    /// [[이름]] 또는 [[폴더/이름]] 을 실제 md 파일로 찾는다.
    pub fn resolve_note(&self, name: &str, from: Option<&Path>) -> Option<PathBuf> {
        let name = name.trim().trim_end_matches(".md");
        if name.is_empty() {
            return None;
        }
        if name.contains('/') || name.contains('\\') {
            // 옵시디언은 볼트 최상위 기준 경로를 쓰므로 현재 문서·열린 폴더의 상위 폴더들도 기준으로 봄
            let bases = from.into_iter().flat_map(|f| f.ancestors().skip(1)).chain(self.root.ancestors());
            for base in bases {
                let p = base.join(format!("{name}.md"));
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        let stem = key(name.rsplit(['/', '\\']).next().unwrap_or(name));
        let cands = self.index.notes.get(&stem)?;
        pick_nearest(cands, from)
    }

    pub fn resolve_file(&self, name: &str, from: Option<&Path>) -> Option<PathBuf> {
        let file = key(name.rsplit(['/', '\\']).next().unwrap_or(name).trim());
        pick_nearest(self.index.files.get(&file)?, from)
    }
}

/// [[파일.확장자]] 또는 [[폴더/파일.확장자]] → 실제 파일 (빠른 방법만, 폴더 전체를 뒤지지 않음):
/// 1) 현재 문서 폴더와 그 상위 폴더들 기준 경로 (옵시디언은 볼트 최상위 기준 경로를 씀)  2) 열린 폴더 색인에서 같은 이름
pub fn resolve_quick(vault: Option<&Vault>, name: &str, from: Option<&Path>) -> Option<PathBuf> {
    let name = name.trim().trim_start_matches(['/', '\\']);
    if name.is_empty() {
        return None;
    }
    let mut bases: Vec<PathBuf> = from.map(|f| f.ancestors().skip(1).map(Path::to_path_buf).collect()).unwrap_or_default();
    if let Some(v) = vault {
        bases.extend(v.root.ancestors().map(Path::to_path_buf));
    }
    for b in &bases {
        let p = b.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    vault.and_then(|v| v.resolve_file(name, from))
}

/// 빠른 방법으로 못 찾았을 때 뒤질 폴더: 옵시디언 볼트(.obsidian 이 있는 폴더), 없으면 열린 폴더
pub fn search_root(vault: Option<&Vault>, from: Option<&Path>) -> Option<PathBuf> {
    from.and_then(obsidian_root).or_else(|| vault.map(|v| v.root.clone()))
}

/// 옵시디언 볼트 최상위 폴더 (.obsidian 폴더가 있는 가장 가까운 상위 폴더)
pub fn obsidian_root(from: &Path) -> Option<PathBuf> {
    from.ancestors().skip(1).find(|d| d.join(".obsidian").is_dir()).map(Path::to_path_buf)
}

/// 이름 → 경로 색인 (열린 폴더 밖 첨부 파일 찾기용, 백그라운드에서 만들고 재사용)
pub type NameIndex = HashMap<String, Vec<PathBuf>>;

/// 폴더 아래 모든 파일의 이름 색인 (최대 20만 항목)
pub fn index_names(root: &Path) -> NameIndex {
    let mut idx = NameIndex::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut count = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            count += 1;
            if count > 200_000 {
                return idx;
            }
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with('.') || n == "node_modules" {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if depth < 20 {
                    stack.push((e.path(), depth + 1));
                }
            } else {
                idx.entry(key(&n)).or_default().push(e.path());
            }
        }
    }
    idx
}

/// 색인에서 같은 이름 찾기 (지금도 있는 파일만, 현재 문서와 가까운 것 우선)
pub fn lookup(idx: &NameIndex, name: &str, from: Option<&Path>) -> Option<PathBuf> {
    let want = key(name.rsplit(['/', '\\']).next().unwrap_or(name).trim());
    let c: Vec<PathBuf> = idx.get(&want)?.iter().filter(|p| p.is_file()).cloned().collect();
    pick_nearest(&c, from)
}

/// 빠른 방법 → 볼트 전체 순으로 찾기 (테스트용 동기 버전)
#[cfg(test)]
pub fn resolve_any(vault: Option<&Vault>, name: &str, from: Option<&Path>) -> Option<PathBuf> {
    resolve_quick(vault, name, from).or_else(|| lookup(&index_names(&search_root(vault, from)?), name, from))
}

fn pick_nearest(cands: &[PathBuf], from: Option<&Path>) -> Option<PathBuf> {
    let dir = from.and_then(|f| f.parent());
    cands
        .iter()
        .find(|c| c.parent() == dir)
        .or_else(|| cands.iter().min_by_key(|c| c.components().count()))
        .cloned()
}

fn dir_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

fn scan_dir(dir: &Path, idx: &mut Index, depth: usize, count: &mut usize) -> Option<Node> {
    if depth > 20 {
        return None;
    }
    let rd = std::fs::read_dir(dir).ok()?;
    let mut dirs = vec![];
    let mut files = vec![];
    for e in rd.flatten() {
        *count += 1;
        if *count > MAX_ENTRIES {
            break;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }
        let path = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            // 옵시디언처럼 md 파일이 없는 폴더(첨부 폴더·빈 폴더)도 트리에 보여 줌
            if let Some(n) = scan_dir(&path, idx, depth + 1, count) {
                dirs.push(n);
            }
        } else {
            idx.files.entry(key(&name)).or_default().push(path.clone());
            if is_md(&path) {
                let stem = path.file_stem().map(|s| key(&s.to_string_lossy())).unwrap_or_default();
                idx.notes.entry(stem).or_default().push(path.clone());
                let shown = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(name);
                files.push(Node { name: shown, path, is_dir: false, children: vec![] });
            }
        }
    }
    let key = |n: &Node| n.name.to_lowercase();
    dirs.sort_by_key(key);
    files.sort_by_key(key);
    dirs.extend(files);
    Some(Node { name: dir_name(dir), path: dir.to_path_buf(), is_dir: true, children: dirs })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 옵시디언 볼트의 하위 폴더(업무 일지)만 열었을 때, 볼트 최상위 기준 링크 찾기
    #[test]
    fn vault_root_relative_links() {
        let root = std::env::temp_dir().join("mdv-vault-test");
        let _ = std::fs::remove_dir_all(&root);
        let journal_dir = root.join("01_업무일지/2026");
        let ppt_dir = root.join("09_발행문서/경영전략회의");
        let note_dir = root.join("08_이월항목_상세/고객대응");
        for d in [&journal_dir, &ppt_dir, &note_dir, &root.join(".obsidian")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let journal = journal_dir.join("20261214_업무일지.md");
        std::fs::write(&journal, "x").unwrap();
        let ppt = ppt_dir.join("27년_운영안_품질_V4.2.pptx");
        std::fs::write(&ppt, "x").unwrap();
        let note = note_dir.join("NABTESCO_건.md");
        std::fs::write(&note, "x").unwrap();
        // 맥에서 온 풀어쓴 자모(NFD) 파일 이름
        use unicode_normalization::UnicodeNormalization;
        let nfd: String = "보고서.xlsx".nfd().collect();
        std::fs::write(ppt_dir.join(&nfd), "x").unwrap();

        let v = Vault::scan(&root.join("01_업무일지"));
        let from = Some(journal.as_path());
        assert_eq!(resolve_any(Some(&v), "09_발행문서/경영전략회의/27년_운영안_품질_V4.2.pptx", from).as_deref(), Some(ppt.as_path()));
        assert_eq!(resolve_any(Some(&v), "27년_운영안_품질_V4.2.pptx", from).as_deref(), Some(ppt.as_path()));
        assert_eq!(v.resolve_note("08_이월항목_상세/고객대응/NABTESCO_건", from).as_deref(), Some(note.as_path()));
        assert!(resolve_any(Some(&v), "보고서.xlsx", from).is_some());
        assert!(resolve_any(Some(&v), "없는파일.pptx", from).is_none());
    }

    /// 메인 폴더 아래 하위 폴더는 md 파일이 없어도 트리에 보여야 함 (옵시디언처럼)
    #[test]
    fn shows_all_subfolders() {
        let root = std::env::temp_dir().join("mdv-tree-test");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a/b/c")).unwrap();
        std::fs::create_dir_all(root.join("첨부")).unwrap();
        std::fs::create_dir_all(root.join(".obsidian")).unwrap();
        std::fs::write(root.join("첨부/x.png"), b"").unwrap();
        std::fs::write(root.join("a/b/c/note.md"), "# n").unwrap();
        let v = Vault::scan(&root);
        let names: Vec<_> = v.tree.children.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["a", "첨부"]);
        assert_eq!(obsidian_root(&root.join("a/b/c/note.md")), Some(root.clone()));
        let _ = std::fs::remove_dir_all(&root);
    }
}
