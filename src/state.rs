//! 설정/읽던 위치 저장 (Windows: %APPDATA%\MdViewer\state.json)

use crate::position::Anchor;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct FileState {
    pub anchor: Anchor,
    /// 마지막으로 본 시각(초). 오래된 기록 정리용
    pub seen: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub files: HashMap<String, FileState>,
    pub recent: Vec<String>,
    pub vault: Option<String>,
    /// 사용자가 직접 고른 폴더인지 (아니면 파일을 열 때 자동으로 잡은 폴더 → 옵시디언 볼트 최상위로 넓힘)
    pub vault_manual: bool,
    pub last_file: Option<String>,
    pub dark: bool,
    pub zoom: f32,
    pub show_tree: bool,
    pub show_outline: bool,
    pub window: Option<[f32; 2]>,
    pub pos: Option<[f32; 2]>,
    pub maximized: bool,
    /// 사용자가 직접 고른 배경색 [다크 테마용, 라이트 테마용], 포인트 색, 강조색
    #[serde(default)]
    pub custom_bg: [Option<[u8; 3]>; 2],
    #[serde(default)]
    pub custom_point: Option<[u8; 3]>,
    #[serde(default)]
    pub custom_accent: Option<[u8; 3]>,
    /// 체크박스를 체크하면 완료 항목을 목록 아래로 정렬
    #[serde(default = "yes")]
    pub task_sort: bool,
    /// 사이드바 자동 숨김 (창 가장자리에 마우스를 대면 나타남)
    #[serde(default)]
    pub tree_auto: bool,
    #[serde(default)]
    pub outline_auto: bool,
    /// Windows: 창 위치 [왼, 위, 오른, 아래] (실제 픽셀, 화면 좌표)
    #[serde(default)]
    pub win_rect: Option<[i32; 4]>,
    /// 본문 폭: 0 좁게, 1 보통, 2 넓게, 3 창 너비 전체
    pub width_mode: u8,
    /// 줄 간격 배수
    pub line_gap: f32,
    pub tree_w: f32,
    /// 현재 테마 번호와, ☀/🌙 버튼으로 오갈 다크·라이트 테마 번호
    pub theme: u8,
    pub dark_theme: u8,
    pub light_theme: u8,
    pub outline_w: f32,
    /// 본문 글꼴: 0 마비노기 클래식(내장), 1 맑은 고딕(시스템)
    pub font: u8,
    /// 열린 탭(파일 경로)과 현재 탭 번호
    pub tabs: Vec<String>,
    pub tab: usize,
    /// 새 버전 자동 확인 (켜 두면 실행할 때와 하루에 한 번)
    #[serde(default = "yes")]
    pub update_auto: bool,
    /// 업데이트 주소 (비우면 기본 GitHub 주소). https 주소 또는 latest.json 이 있는 폴더 경로
    #[serde(default)]
    pub update_source: String,
    /// "이 버전 건너뛰기"를 누른 버전
    #[serde(default)]
    pub update_skip: String,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            files: HashMap::new(),
            recent: vec![],
            vault: None,
            vault_manual: false,
            last_file: None,
            dark: true,
            zoom: 1.0,
            show_tree: true,
            show_outline: true,
            window: None,
            pos: None,
            maximized: false,
            custom_bg: [None, None],
            custom_point: None,
            custom_accent: None,
            task_sort: true,
            tree_auto: false,
            outline_auto: false,
            win_rect: None,
            width_mode: 1,
            line_gap: 1.6,
            tree_w: 250.0,
            theme: 0,
            dark_theme: 0,
            light_theme: 3,
            outline_w: 230.0,
            font: 0,
            tabs: vec![],
            tab: 0,
            update_auto: true,
            update_source: String::new(),
            update_skip: String::new(),
        }
    }
}

const MAX_FILES: usize = 1000;

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.map(|b| b.join("MdViewer"))
}

impl Saved {
    pub fn load() -> Self {
        dir()
            .and_then(|d| std::fs::read_to_string(d.join("state.json")).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&mut self) {
        if self.files.len() > MAX_FILES {
            let mut v: Vec<(String, u64)> = self.files.iter().map(|(k, f)| (k.clone(), f.seen)).collect();
            v.sort_by_key(|x| std::cmp::Reverse(x.1));
            for (k, _) in v.into_iter().skip(MAX_FILES) {
                self.files.remove(&k);
            }
        }
        self.recent.truncate(15);
        let Some(d) = dir() else { return };
        let _ = std::fs::create_dir_all(&d);
        if let Ok(json) = serde_json::to_string(self) {
            let tmp = d.join("state.json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, d.join("state.json"));
            }
        }
    }

    pub fn push_recent(&mut self, p: &str) {
        self.recent.retain(|x| x != p);
        self.recent.insert(0, p.to_string());
    }
}

fn yes() -> bool {
    true
}
