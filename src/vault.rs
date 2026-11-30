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

pub fn is_md(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("md" | "markdown" | "mdown" | "mkd")
    )
}

const MAX_ENTRIES: usize = 30_000;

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
            for base in [from.and_then(|f| f.parent()), Some(self.root.as_path())].into_iter().flatten() {
                let p = base.join(format!("{name}.md"));
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        let stem = name.rsplit(['/', '\\']).next().unwrap_or(name).to_lowercase();
        let cands = self.index.notes.get(&stem)?;
        pick_nearest(cands, from)
    }

    pub fn resolve_file(&self, name: &str, from: Option<&Path>) -> Option<PathBuf> {
        let file = name.rsplit(['/', '\\']).next().unwrap_or(name).to_lowercase();
        pick_nearest(self.index.files.get(&file)?, from)
    }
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
            if let Some(n) = scan_dir(&path, idx, depth + 1, count) {
                if !n.children.is_empty() {
                    dirs.push(n);
                }
            }
        } else {
            idx.files.entry(name.to_lowercase()).or_default().push(path.clone());
            if is_md(&path) {
                let stem = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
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
