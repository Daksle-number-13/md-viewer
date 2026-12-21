use crate::markdown::{self, Doc};
use crate::position::{self, Anchor};
use crate::render::{self, Images, Rc, Theme};
use crate::state::{FileState, Saved, now_secs};
use crate::vault::{self, Node, Vault};
use crate::watcher::Watch;
use crate::style;
use std::sync::mpsc::Receiver;
use eframe::egui::{self, Key, Modifiers, TextWrapMode};
use notify::EventKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Loaded {
    path: PathBuf,
    key: String,
    doc: Doc,
    hash: u64,
    chars: usize,
    /// 원본 파일의 줄 수
    lines: usize,
}

#[derive(Default)]
struct Layout {
    key: (u64, u32, u32),
    tops: Vec<f32>,
    heights: Vec<f32>,
    valid: bool,
}

#[derive(Default)]
struct Search {
    open: bool,
    focus: bool,
    query: String,
    q_low: String,
    matches: Vec<(usize, usize)>,
    cur: usize,
}

pub struct App {
    saved: Saved,
    dirty_at: Option<Instant>,
    file: Option<Loaded>,
    ver: u64,
    vault: Option<Vault>,
    watch: Option<Watch>,
    layout: Layout,
    pending_restore: Option<Anchor>,
    pending_offset: Option<f32>,
    /// 목차에서 클릭한 헤딩 (블록 번호, 이동 후 스크롤 위치). 사용자가 스크롤하기 전까지 목차 강조를 이 항목에 고정
    outline_pin: Option<(usize, Option<f32>)>,
    pending_heading: Option<String>,
    cur_anchor: Option<Anchor>,
    last_offset: f32,
    viewport_h: f32,
    theme: Theme,
    images: Images,
    search: Search,
    status: Option<(String, Instant)>,
    reload_due: Option<Instant>,
    reload_tries: u8,
    rescan_due: Option<Instant>,
    fonts_ok: bool,
    /// 다음 프레임에 글꼴 기준선을 측정해 보정해야 함
    font_calib: bool,
    /// Windows 시작 시 실행 여부 (설정 메뉴를 처음 열 때 레지스트리에서 읽음)
    autostart: Option<bool>,
    reveal: bool,
    ipc: Option<Receiver<Option<PathBuf>>>,
    tree_filter: String,
    content_h: f32,
    doc_end: f32,
    logo: Option<egui::TextureHandle>,
    #[cfg(windows)]
    snap: crate::winsnap::Snap,
    #[cfg(windows)]
    display: crate::winsnap::DisplayGuard,
    /// 열린 탭 (파일 경로)과 현재 탭
    tabs: Vec<PathBuf>,
    tab: usize,
    /// 다음 open_file 을 새 탭으로 열지 (Ctrl+클릭, 가운데 클릭 등)
    want_new_tab: bool,
    /// 폴더 전체 검색
    gs: crate::gsearch::GSearch,
    /// 파일을 연 뒤 이동할 '문서 안 찾기' 결과 번호
    pending_match: Option<usize>,
    /// 편집 모드 (켜져 있으면 본문 자리에 원문 편집기)
    edit_mode: bool,
    editor: Option<crate::editor::Editor>,
    /// 저장 안 한 변경이 있을 때 확인 창을 띄우고 기다리는 동작
    confirm: Option<Pending>,
    /// 종료 확인을 마쳤으니 이번에는 닫기를 막지 않음
    allow_close: bool,
    /// 보기 화면으로 돌아온 뒤 이동할 블록
    pending_block: Option<usize>,
    /// 색 직접 지정 창
    color_win: bool,
    /// 자동 숨김 사이드바가 지금 나와 있는지 (왼쪽 트리, 오른쪽 목차)
    peek_tree: Peek,
    peek_outline: Peek,
    /// 새 버전 확인·업데이트
    upd: Upd,
    /// 열린 폴더 밖 파일 찾기용 볼트 이름 색인 (볼트 최상위, 색인)
    name_index: Option<(PathBuf, vault::NameIndex)>,
    /// 만드는 중인 이름 색인과, 다 되면 열 링크 (이름, 헤딩, 현재 문서)
    name_find: Option<NameFind>,
}

type NameFind = (Receiver<(PathBuf, vault::NameIndex)>, String, Option<String>, Option<PathBuf>);


/// 새 버전 확인·업데이트 상태
struct Upd {
    rx: Option<Receiver<crate::update::Msg>>,
    /// 찾은 새 버전
    info: Option<crate::update::Info>,
    /// 알림 창을 띄울지
    show: bool,
    /// 사용자가 직접 '업데이트 확인'을 눌렀는지 (최신이면 그렇다고 알려 줌)
    manual: bool,
    /// 내려받는 중 진행률 (0~1000)
    progress: Option<std::sync::Arc<std::sync::atomic::AtomicU32>>,
    err: Option<String>,
    next_check: Instant,
    /// 설치형인지 (zip 으로 쓰는 중이면 false). 처음 필요할 때 레지스트리에서 읽음
    installed: Option<bool>,
}

impl Upd {
    fn installed(&mut self) -> bool {
        *self.installed.get_or_insert_with(crate::update::is_installed)
    }
}

impl Default for Upd {
    fn default() -> Self {
        // 시작하고 잠시 뒤 확인 (첫 화면을 늦추지 않도록)
        Upd { rx: None, info: None, show: false, manual: false, progress: None, err: None, next_check: Instant::now() + Duration::from_secs(4), installed: None }
    }
}

/// 자동 숨김 사이드바 상태
#[derive(Default)]
struct Peek {
    open: bool,
    /// 마우스가 사이드바를 벗어난 시각 (잠시 뒤 숨김)
    leave: Option<Instant>,
    /// 키보드(Ctrl+B 등)로 연 경우: 마우스가 한 번 들어왔다 나가기 전까지는 닫지 않음
    sticky: bool,
}

impl Peek {
    /// 창 가장자리에 닿으면 열고, 사이드바 밖으로 나가 0.3초 지나면 닫는다
    fn update(&mut self, ctx: &egui::Context, area: egui::Rect, panel: egui::Rect, left: bool) {
        let (pos, busy) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        let popup = egui::Popup::is_any_open(ctx);
        let edge = pos.is_some_and(|p| area.y_range().contains(p.y) && if left { p.x <= area.left() + 4.0 } else { p.x >= area.right() - 4.0 });
        if !self.open {
            if edge {
                self.open = true;
                self.leave = None;
            }
            return;
        }
        let inside = pos.is_some_and(|p| panel.expand(10.0).contains(p)) || edge;
        if self.sticky {
            if inside {
                self.sticky = false;
            }
            return;
        }
        if inside || busy || popup {
            self.leave = None;
            return;
        }
        let now = Instant::now();
        let t = *self.leave.get_or_insert(now);
        let hide_at = t + Duration::from_millis(300);
        if now >= hide_at {
            self.open = false;
            self.leave = None;
        } else {
            ctx.request_repaint_after(hide_at - now);
        }
    }
}

/// 사이드바 틀: 보통은 고정 패널, 자동 숨김이면 본문 위에 겹치는 창(나와 있을 때만)
fn side_shell<R>(ctx: &egui::Context, id: &'static str, left: bool, overlay: Option<egui::Rect>, w: f32, range: std::ops::RangeInclusive<f32>, frame: egui::Frame, add: impl FnOnce(&mut egui::Ui) -> R) -> (R, egui::Rect) {
    match overlay {
        None => {
            let p = if left { egui::SidePanel::left(id) } else { egui::SidePanel::right(id) };
            let r = p.resizable(true).default_width(w).width_range(range).frame(frame).show(ctx, add);
            (r.inner, r.response.rect)
        }
        Some(area) => {
            let x = if left { area.left() } else { area.right() - w };
            let r = egui::Area::new(egui::Id::new(id).with("peek")).order(egui::Order::Foreground).fixed_pos(egui::pos2(x, area.top())).show(ctx, |ui| {
                frame
                    .shadow(egui::Shadow { offset: [if left { 4 } else { -4 }, 0], blur: 16, spread: 0, color: egui::Color32::from_black_alpha(90) })
                    .show(ui, |ui| {
                        let m = frame.inner_margin;
                        ui.set_width(w - (m.left + m.right) as f32);
                        ui.set_height(area.height() - (m.top + m.bottom) as f32);
                        add(ui)
                    })
                    .inner
            });
            (r.inner, r.response.rect)
        }
    }
}

/// 저장 확인 뒤에 이어서 할 동작
enum Pending {
    LeaveEdit,
    Open(PathBuf, Option<String>, bool),
    CloseTab(usize),
    Exit,
}

/// 경로를 비교 가능한 형태로 통일 (Windows 의 \\?\ 접두어 제거, 대소문자 무시)
pub fn clean(p: &Path) -> PathBuf {
    let c = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = c.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => c,
    }
}

fn key_of(p: &Path) -> String {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    if cfg!(windows) { s.replace('/', "\\").to_lowercase() } else { s.to_string() }
}

fn read_text(p: &Path) -> std::io::Result<String> {
    let bytes = std::fs::read(p)?;
    let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes);
    Ok(String::from_utf8_lossy(b).into_owned())
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, saved: Saved, fonts_ok: bool, arg: Option<PathBuf>) -> Self {
        #[cfg(windows)]
        let saved_rect = saved.win_rect;
        let ctx = &cc.egui_ctx;
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let theme = Self::make_theme(&saved, saved.theme);
        style::apply(ctx, &theme);
        let mut app = App {
            saved,
            dirty_at: None,
            file: None,
            ver: 0,
            vault: None,
            watch: None,
            layout: Layout::default(),
            pending_restore: None,
            pending_offset: None,
            outline_pin: None,
            pending_heading: None,
            cur_anchor: None,
            last_offset: 0.0,
            viewport_h: 600.0,
            theme,
            images: Images::default(),
            search: Search::default(),
            status: None,
            reload_due: None,
            reload_tries: 0,
            rescan_due: None,
            fonts_ok,
            font_calib: true,
            autostart: None,
            reveal: true,
            ipc: crate::ipc::listen(ctx.clone()),
            tree_filter: String::new(),
            content_h: 0.0,
            doc_end: 0.0,
            logo: image::load_from_memory(include_bytes!("../assets/logo128.png")).ok().map(|i| {
                let i = i.into_rgba8();
                let ci = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i);
                ctx.load_texture("logo", ci, egui::TextureOptions::LINEAR)
            }),
            #[cfg(windows)]
            snap: {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                let h = cc.window_handle().ok().and_then(|w| match w.as_raw() {
                    RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
                    _ => None,
                });
                crate::winsnap::Snap::new(h.unwrap_or(0))
            },
            #[cfg(windows)]
            display: crate::winsnap::DisplayGuard::new(saved_rect),
            tabs: vec![],
            tab: 0,
            want_new_tab: false,
            gs: Default::default(),
            pending_match: None,
            edit_mode: false,
            editor: None,
            confirm: None,
            allow_close: false,
            pending_block: None,
            color_win: false,
            peek_tree: Peek::default(),
            peek_outline: Peek::default(),
            upd: Upd::default(),
            name_index: None,
            name_find: None,
        };
        #[cfg(windows)]
        if let Some(r) = app.saved.win_rect {
            crate::winsnap::restore_rect(app.snap.hwnd(), r);
            if app.saved.maximized {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
        }
        match arg {
            Some(p) if p.is_dir() => app.open_vault(ctx, &p),
            Some(p) => app.open_file(ctx, &p, None),
            None => {
                if let Some(v) = app.saved.vault.clone().map(PathBuf::from).filter(|p| p.is_dir()) {
                    app.open_dir(ctx, &v);
                }
                // 지난번에 열려 있던 탭 복원 (없는 파일은 뺌)
                let tabs: Vec<PathBuf> = app.saved.tabs.iter().map(PathBuf::from).filter(|p| p.is_file()).collect();
                if !tabs.is_empty() {
                    let active = tabs.get(app.saved.tab).cloned().unwrap_or_else(|| tabs[0].clone());
                    app.tabs = tabs.iter().map(|p| clean(p)).collect();
                    app.open_file(ctx, &active, None);
                } else if let Some(f) = app.saved.last_file.clone().map(PathBuf::from).filter(|p| p.is_file()) {
                    app.open_file(ctx, &f, None);
                }
            }
        }
        app
    }

    fn size(&self) -> f32 {
        16.0 * self.saved.zoom
    }

    fn mark_dirty(&mut self) {
        if self.dirty_at.is_none() {
            self.dirty_at = Some(Instant::now());
        }
    }

    fn set_status(&mut self, s: impl Into<String>) {
        self.status = Some((s.into(), Instant::now()));
    }

    fn remember_current(&mut self) {
        if let (Some(f), Some(a)) = (&self.file, &self.cur_anchor) {
            self.saved.files.insert(f.key.clone(), FileState { anchor: a.clone(), seen: now_secs() });
            self.mark_dirty();
        }
    }

    fn rebuild_watch(&mut self, ctx: &egui::Context) {
        let mut roots = vec![];
        if let Some(v) = &self.vault {
            roots.push((v.root.clone(), true));
        }
        if let Some(f) = &self.file {
            let inside = self.vault.as_ref().is_some_and(|v| f.path.starts_with(&v.root));
            if !inside {
                if let Some(d) = f.path.parent() {
                    roots.push((d.to_path_buf(), false));
                }
            }
        }
        let same = self.watch.as_ref().is_some_and(|w| w.roots == roots.iter().map(|r| r.0.clone()).collect::<Vec<_>>());
        if !same {
            self.watch = None; // 이전 감시 해제
            self.watch = Watch::new(ctx.clone(), roots);
        }
    }

    pub fn open_vault(&mut self, ctx: &egui::Context, dir: &Path) {
        self.saved.vault_manual = true;
        self.open_dir(ctx, dir);
    }

    /// 트리 폴더 열기 (직접 골랐는지 표시는 건드리지 않음)
    fn open_dir(&mut self, ctx: &egui::Context, dir: &Path) {
        let dir = clean(dir);
        self.vault = Some(Vault::scan(&dir));
        self.saved.vault = Some(dir.to_string_lossy().into_owned());
        self.saved.show_tree = true;
        self.mark_dirty();
        self.rebuild_watch(ctx);
    }

    pub fn open_file(&mut self, ctx: &egui::Context, path: &Path, heading: Option<String>) {
        let path = clean(path);
        let same = self.file.as_ref().is_some_and(|f| f.key == key_of(&path));
        if !same && self.editor.as_ref().is_some_and(|e| e.dirty()) {
            // 고친 내용이 있으면 먼저 저장할지 물어봄
            self.confirm = Some(Pending::Open(path, heading, self.want_new_tab));
            return;
        }
        if same && self.editor.is_some() {
            // 편집 중인 같은 파일: 편집 내용을 그대로 두고 위치만 이동
            if let (Some(h), Some(f)) = (heading, &self.file) {
                if let Some(b) = f.doc.find_heading(&h) {
                    self.jump_to_block(b);
                }
            }
            return;
        }
        self.outline_pin = None;
        let text = match read_text(&path) {
            Ok(t) => t,
            Err(e) => {
                self.set_status(format!("파일을 열 수 없습니다: {e}"));
                return;
            }
        };
        self.remember_current();
        // 열린 폴더 밖의 파일이면 트리 폴더를 새로 잡음: 직접 고른 폴더 → 옵시디언 볼트 최상위 → 파일이 있는 폴더 순.
        // 자동으로 잡은 폴더가 볼트의 하위 폴더였다면 볼트 최상위로 넓혀서 전체 하위 폴더가 보이게 함
        let inside = self.vault.as_ref().is_some_and(|v| path.starts_with(&v.root));
        let top = vault::obsidian_root(&path);
        let widen = inside
            && !self.saved.vault_manual
            && top.as_ref().is_some_and(|t| self.vault.as_ref().is_some_and(|v| v.root != *t && v.root.starts_with(t)));
        if !inside || widen {
            if let Some(parent) = path.parent() {
                let saved_v = self.saved.vault.clone().map(PathBuf::from).filter(|_| self.saved.vault_manual);
                match saved_v.filter(|v| path.starts_with(v) && v.is_dir()) {
                    Some(v) => self.vault = Some(Vault::scan(&v)),
                    None => {
                        let dir = top.unwrap_or_else(|| parent.to_path_buf());
                        self.vault = Some(Vault::scan(&dir));
                        self.saved.vault = Some(dir.to_string_lossy().into_owned());
                        self.saved.vault_manual = false;
                    }
                }
            }
        }
        let key = key_of(&path);
        // 탭: 이미 열려 있으면 그 탭으로, 아니면 새 탭(요청 시) 또는 현재 탭 자리에 연다
        match self.tabs.iter().position(|t| key_of(t) == key) {
            Some(i) => self.tab = i,
            None if self.want_new_tab || self.tabs.is_empty() => {
                let at = if self.tabs.is_empty() { 0 } else { self.tab + 1 };
                self.tabs.insert(at, path.clone());
                self.tab = at;
            }
            None => self.tabs[self.tab] = path.clone(),
        }
        self.want_new_tab = false;
        self.save_tabs();
        let doc = markdown::parse(&text);
        self.pending_restore = if heading.is_none() { self.saved.files.get(&key).map(|f| f.anchor.clone()) } else { None };
        self.pending_heading = heading;
        self.pending_offset = Some(0.0);
        self.cur_anchor = None;
        self.images.clear();
        self.ver += 1;
        let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{name} - DAKSLE MD Reader")));
        let p = path.to_string_lossy().into_owned();
        self.saved.push_recent(&p);
        self.saved.last_file = Some(p);
        self.file = Some(Loaded { path, key, doc, hash: markdown::fnv1a(text.as_bytes()), chars: text.chars().filter(|c| !c.is_whitespace()).count(), lines: text.lines().count() });
        self.reload_due = None;
        self.reveal = true;
        self.refresh_search(false);
        self.mark_dirty();
        self.rebuild_watch(ctx);
        self.editor = None;
        if self.edit_mode {
            self.start_editor(None);
        }
    }

    /// 편집기 열기. line 이 없으면 지금 보던 위치의 줄로
    fn start_editor(&mut self, line: Option<usize>) {
        let Some(f) = &self.file else { return };
        match crate::editor::Editor::load(&f.path) {
            Ok(mut e) => {
                // 화면 맨 위 조금 아래(읽는 줄)에 걸친 블록의 원문 줄
                let probe = self.last_offset + 24.0;
                let by_layout = (self.layout.tops.len() == f.doc.blocks.len() && !f.doc.blocks.is_empty())
                    .then(|| self.layout.tops.iter().rposition(|&t| t <= probe).unwrap_or(0))
                    .map(|b| f.doc.blocks[b].line);
                let cur = by_layout.or_else(|| self.cur_anchor.as_ref().and_then(|a| f.doc.blocks.get(a.block)).map(|b| b.line));
                e.goto_line = line.or(cur).or(Some(0));
                self.editor = Some(e);
            }
            Err(err) => {
                self.edit_mode = false;
                self.set_status(format!("편집할 수 없습니다: {err}"));
            }
        }
    }

    fn toggle_edit(&mut self) {
        if !self.edit_mode {
            if self.file.is_none() {
                self.set_status("편집할 파일을 먼저 여세요");
                return;
            }
            self.edit_mode = true;
            self.start_editor(None);
        } else if self.editor.as_ref().is_some_and(|e| e.dirty()) {
            self.confirm = Some(Pending::LeaveEdit);
        } else {
            self.leave_edit();
        }
    }

    /// 편집 모드 끄기: 파일 내용으로 보기 화면을 다시 만들고, 커서가 있던 곳을 보여줌
    fn leave_edit(&mut self) {
        let line = self.editor.take().map(|e| e.cursor_line).unwrap_or(0);
        self.edit_mode = false;
        let Some(f) = &mut self.file else { return };
        if let Ok(text) = read_text(&f.path) {
            f.doc = markdown::parse(&text);
            f.hash = markdown::fnv1a(text.as_bytes());
            f.chars = text.chars().filter(|c| !c.is_whitespace()).count();
            f.lines = text.lines().count();
            self.ver += 1;
            self.refresh_search(true);
        }
        let f = self.file.as_ref().unwrap();
        self.pending_block = Some(f.doc.blocks.iter().rposition(|b| b.line <= line).unwrap_or(0));
        self.pending_restore = None;
    }

    /// 읽기 화면에서 체크박스 클릭: 원문 그 줄을 바꾸고 (설정 시 정렬) 바로 저장
    fn toggle_task(&mut self, b: usize) {
        if self.editor.is_some() {
            return;
        }
        let Some(f) = &mut self.file else { return };
        let Some(line) = f.doc.blocks.get(b).map(|bl| bl.line) else { return };
        let mut e = match crate::editor::Editor::load(&f.path) {
            Ok(e) => e,
            Err(err) => {
                self.set_status(format!("파일을 읽지 못했습니다: {err}"));
                return;
            }
        };
        let Some(t) = crate::tasks::toggle(&e.text, line, self.saved.task_sort) else {
            self.set_status("체크박스를 찾지 못했습니다. 파일이 바뀌었을 수 있으니 잠시 뒤 다시 눌러 주세요");
            return;
        };
        e.text = t;
        match e.save(&f.path) {
            Ok(body) => {
                f.hash = markdown::fnv1a(body.as_bytes());
                f.doc = markdown::parse(&e.text);
                f.chars = e.text.chars().filter(|c| !c.is_whitespace()).count();
                f.lines = e.text.lines().count();
                self.ver += 1;
                // 보던 화면 그대로 (픽셀 위치 유지)
                self.pending_restore = None;
                self.pending_offset = Some(self.last_offset);
                self.refresh_search(true);
            }
            Err(err) => self.set_status(format!("저장하지 못했습니다: {err}")),
        }
    }

    /// Ctrl+S
    fn save_edit(&mut self) -> bool {
        let (Some(ed), Some(f)) = (&mut self.editor, &mut self.file) else { return false };
        match ed.save(&f.path) {
            Ok(body) => {
                // 자기 저장으로 생긴 파일 변경은 새로고침하지 않도록 해시를 맞춰 둠
                f.hash = markdown::fnv1a(body.as_bytes());
                f.doc = markdown::parse(&ed.text);
                f.chars = ed.text.chars().filter(|c| !c.is_whitespace()).count();
                f.lines = ed.text.lines().count();
                ed.edited_at = None;
                self.ver += 1;
                self.set_status("저장했습니다");
                true
            }
            Err(e) => {
                self.set_status(format!("저장하지 못했습니다: {e}"));
                false
            }
        }
    }

    /// 저장 확인 창 (저장 / 저장 안 함 / 취소)
    fn confirm_ui(&mut self, ctx: &egui::Context) {
        if self.confirm.is_none() {
            return;
        }
        let name = self.file.as_ref().and_then(|f| f.path.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut choice = None;
        egui::Modal::new(egui::Id::new("save_confirm")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(egui::RichText::new("변경 내용을 저장할까요?").strong().size(16.0));
            ui.add_space(6.0);
            ui.label(format!("'{name}'에 저장하지 않은 변경이 있습니다."));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let fg = if self.theme.brand.r() as u32 + self.theme.brand.g() as u32 + self.theme.brand.b() as u32 > 380 { egui::Color32::from_rgb(20, 20, 24) } else { egui::Color32::WHITE };
                if ui.add(egui::Button::new(egui::RichText::new("저장").strong().color(fg)).fill(self.theme.brand).min_size(egui::vec2(80.0, 30.0))).clicked() {
                    choice = Some(1);
                }
                if ui.add(egui::Button::new("저장 안 함").min_size(egui::vec2(80.0, 30.0))).clicked() {
                    choice = Some(2);
                }
                if ui.add(egui::Button::new("취소").min_size(egui::vec2(80.0, 30.0))).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    choice = Some(0);
                }
            });
        });
        let Some(c) = choice else { return };
        let action = self.confirm.take().unwrap();
        match c {
            1 => {
                if !self.save_edit() {
                    return;
                }
            }
            2 => {}
            _ => return,
        }
        // 저장했거나 버리기로 함 → 이어서 원래 하려던 동작
        match action {
            Pending::LeaveEdit => {
                if c == 2 {
                    // 버린 내용 대신 파일 내용으로
                    if let Some(e) = &mut self.editor {
                        e.text.clear();
                    }
                }
                self.leave_edit();
            }
            Pending::Open(p, h, new_tab) => {
                self.editor = None;
                self.want_new_tab = new_tab;
                self.open_file(ctx, &p, h);
                self.want_new_tab = false;
            }
            Pending::CloseTab(i) => {
                self.editor = None;
                self.close_tab(ctx, i);
                if self.edit_mode && self.editor.is_none() && self.file.is_some() {
                    self.start_editor(None);
                }
            }
            Pending::Exit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn save_tabs(&mut self) {
        self.saved.tabs = self.tabs.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        self.saved.tab = self.tab;
        self.mark_dirty();
    }

    /// 새 탭으로 열기
    fn open_new_tab(&mut self, ctx: &egui::Context, path: &Path) {
        self.want_new_tab = true;
        self.open_file(ctx, path, None);
        self.want_new_tab = false;
    }

    /// i 번째 탭 닫기 (현재 탭이면 옆 탭으로 이동)
    fn close_tab(&mut self, ctx: &egui::Context, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        if i == self.tab {
            if self.editor.as_ref().is_some_and(|e| e.dirty()) {
                self.confirm = Some(Pending::CloseTab(i));
                return;
            }
            self.editor = None;
            self.remember_current();
        }
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            self.tab = 0;
            self.file = None;
            self.cur_anchor = None;
            self.search.matches.clear();
            self.saved.last_file = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Title("DAKSLE MD Reader".into()));
            self.save_tabs();
            self.rebuild_watch(ctx);
            return;
        }
        if i < self.tab || (i == self.tab && self.tab >= self.tabs.len()) {
            self.tab = self.tab.saturating_sub(1);
        }
        if i == self.tab || self.file.as_ref().is_none_or(|f| key_of(&self.tabs[self.tab]) != f.key) {
            let p = self.tabs[self.tab].clone();
            self.open_file(ctx, &p, None);
        }
        self.save_tabs();
    }

    fn switch_tab(&mut self, ctx: &egui::Context, i: usize) {
        if i < self.tabs.len() && i != self.tab {
            let p = self.tabs[i].clone();
            self.open_file(ctx, &p, None);
        }
    }

    /// 외부에서 파일이 바뀌었을 때: 다시 읽고, 보던 위치(앵커)를 그대로 복원
    fn reload(&mut self) {
        let Some(f) = &self.file else { return };
        let text = match read_text(&f.path) {
            Ok(t) => t,
            Err(_) => {
                // 편집기가 저장 중이라 잠시 파일이 없을 수 있음 → 조금 뒤 재시도
                if self.reload_tries < 5 {
                    self.reload_tries += 1;
                    self.reload_due = Some(Instant::now() + Duration::from_millis(250));
                } else {
                    self.set_status("파일이 삭제되었거나 열 수 없습니다");
                }
                return;
            }
        };
        self.reload_tries = 0;
        let h = markdown::fnv1a(text.as_bytes());
        if h == f.hash {
            return;
        }
        if text.is_empty() && self.reload_tries == 0 {
            // 저장 도중의 빈 파일일 수 있음 → 한 번 더 확인
            self.reload_tries = 4;
            self.reload_due = Some(Instant::now() + Duration::from_millis(300));
            return;
        }
        if let Some(ed) = &mut self.editor {
            if ed.dirty() {
                // 여기서 고친 내용이 있으면 덮어쓰지 않고 알리기만 함
                self.set_status("다른 프로그램에서 이 파일이 바뀌었습니다. 여기서 저장하면 그 변경을 덮어씁니다");
                self.file.as_mut().unwrap().hash = h;
                return;
            }
            ed.replace_from_disk(&self.file.as_ref().unwrap().path);
        }
        if self.pending_restore.is_none() {
            self.pending_restore = self.cur_anchor.clone();
        }
        let f = self.file.as_mut().unwrap();
        f.doc = markdown::parse(&text);
        f.hash = h;
        f.chars = text.chars().filter(|c| !c.is_whitespace()).count();
        f.lines = text.lines().count();
        self.ver += 1;
        self.refresh_search(true);
        self.set_status("외부 변경 감지 → 자동 새로고침 (보던 위치 유지)");
    }

    fn refresh_search(&mut self, keep_cur: bool) {
        let s = &mut self.search;
        let prev = s.matches.get(s.cur).copied();
        s.matches.clear();
        s.q_low = s.query.to_ascii_lowercase();
        if !s.open || s.q_low.is_empty() {
            s.q_low.clear();
            return;
        }
        let Some(f) = &self.file else { return };
        for (bi, b) in f.doc.blocks.iter().enumerate() {
            let mut ord = 0;
            for sp in b.all_spans() {
                for (_, hit) in render::split_matches(&sp.text, &s.q_low) {
                    if hit {
                        s.matches.push((bi, ord));
                        ord += 1;
                    }
                }
            }
        }
        let from = if keep_cur { prev.map(|p| p.0) } else { self.cur_anchor.as_ref().map(|a| a.block) }.unwrap_or(0);
        s.cur = s.matches.iter().position(|m| m.0 >= from).unwrap_or(0);
    }

    fn jump_to_match(&mut self) {
        if let Some(&(b, _)) = self.search.matches.get(self.search.cur) {
            if let Some(t) = self.layout.tops.get(b) {
                self.pending_offset = Some((t - self.viewport_h * 0.3).max(0.0));
            }
        }
    }

    fn jump_to_block(&mut self, b: usize) {
        if let (Some(ed), Some(f)) = (&mut self.editor, &self.file) {
            if let Some(bl) = f.doc.blocks.get(b) {
                ed.goto_line = Some(bl.line);
            }
            return;
        }
        if let Some(t) = self.layout.tops.get(b) {
            self.pending_offset = Some((t - 8.0).max(0.0));
        }
    }

    fn follow_link(&mut self, ctx: &egui::Context, link: &str) {
        let from = self.file.as_ref().map(|f| f.path.clone());
        if let Some(w) = link.strip_prefix("wiki:") {
            // 표 안의 [[경로\|별칭]]: 표 칸 구분용 \ 가 경로 끝에 붙어 옴
            let w = w.trim_end_matches('\\').trim();
            let (name, head) = match w.split_once('#') {
                Some((n, h)) => (n, Some(h.to_string())),
                None => (w, None),
            };
            if name.is_empty() {
                if let Some(h) = head {
                    self.goto_heading(&h);
                }
                return;
            }
            // 1) md 문서  2) 그 밖의 파일([[보고서 V4.2.pptx]] 등) → 기본 앱으로 열기
            if let Some(p) = self.vault.as_ref().and_then(|v| v.resolve_note(name, from.as_deref())) {
                self.open_file(ctx, &p, head);
                return;
            }
            let found = vault::resolve_quick(self.vault.as_ref(), name, from.as_deref()).or_else(|| vault::resolve_quick(self.vault.as_ref(), &format!("{name}.md"), from.as_deref()));
            match found {
                Some(p) => self.open_found(ctx, &p, head),
                // 열린 폴더 밖(옵시디언 볼트의 다른 폴더): 볼트 이름 색인으로 찾음. 색인이 없으면 백그라운드에서 만든 뒤 이어서 엶
                None => self.find_in_vault(ctx, name.to_string(), head, from),
            }
            return;
        }
        if let Some(p) = crate::shell::file_url_to_path(link) {
            if p.is_file() && vault::is_md(&p) {
                self.open_file(ctx, &p, None);
            } else if p.exists() {
                self.open_external(&p);
            } else {
                self.set_status(format!("링크 대상을 찾을 수 없습니다: {}", p.display()));
            }
            return;
        }
        if link.contains("://") || link.starts_with("mailto:") {
            ctx.open_url(egui::OpenUrl::new_tab(link));
            return;
        }
        if let Some(h) = link.strip_prefix('#') {
            self.goto_heading(&render::percent_decode(h));
            return;
        }
        let (file, head) = match link.split_once('#') {
            Some((f, h)) => (f, Some(render::percent_decode(h))),
            None => (link, None),
        };
        let rel = render::percent_decode(file);
        let base = from.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_default();
        let mut p = base.join(&rel);
        if !p.exists() && p.extension().is_none() {
            p.set_extension("md");
        }
        if p.is_file() && vault::is_md(&p) {
            self.open_file(ctx, &p, head);
        } else if p.exists() {
            self.open_external(&p);
        } else if let Some(p) = self.vault.as_ref().and_then(|v| v.resolve_file(&rel, from.as_deref())) {
            // 경로가 어긋나도 폴더 안에 같은 이름의 파일이 하나 있으면 그것을 연다 (옵시디언과 같은 방식)
            if vault::is_md(&p) { self.open_file(ctx, &p, head) } else { self.open_external(&p) }
        } else {
            self.set_status(format!("링크 대상을 찾을 수 없습니다: {rel}"));
        }
    }

    fn open_found(&mut self, ctx: &egui::Context, p: &Path, head: Option<String>) {
        if vault::is_md(p) { self.open_file(ctx, p, head) } else { self.open_external(p) }
    }

    fn find_in_vault(&mut self, ctx: &egui::Context, name: String, head: Option<String>, from: Option<PathBuf>) {
        let Some(root) = vault::search_root(self.vault.as_ref(), from.as_deref()) else {
            self.not_found(&name);
            return;
        };
        if let Some((r, idx)) = &self.name_index {
            if *r == root {
                if let Some(p) = vault::lookup(idx, &name, from.as_deref()).or_else(|| vault::lookup(idx, &format!("{name}.md"), from.as_deref())) {
                    self.open_found(ctx, &p, head);
                    return;
                }
            }
        }
        // 색인이 없거나 오래돼서 못 찾음 → 새로 만듦 (큰 볼트에서도 화면이 멈추지 않도록 백그라운드)
        let (tx, rx) = std::sync::mpsc::channel();
        let c = ctx.clone();
        let r2 = root.clone();
        std::thread::spawn(move || {
            let idx = vault::index_names(&r2);
            let _ = tx.send((r2, idx));
            c.request_repaint();
        });
        self.set_status(format!("볼트에서 찾는 중… {name}"));
        self.name_find = Some((rx, name, head, from));
    }

    /// 백그라운드 이름 색인 결과 받기
    fn poll_name_find(&mut self, ctx: &egui::Context) {
        let Some((rx, ..)) = &self.name_find else { return };
        let Ok((root, idx)) = rx.try_recv() else { return };
        let (_, name, head, from) = self.name_find.take().unwrap();
        let p = vault::lookup(&idx, &name, from.as_deref()).or_else(|| vault::lookup(&idx, &format!("{name}.md"), from.as_deref()));
        self.name_index = Some((root, idx));
        match p {
            Some(p) => self.open_found(ctx, &p, head),
            None => self.not_found(&name),
        }
    }

    fn not_found(&mut self, name: &str) {
        let p = Path::new(name);
        let is_file = p.extension().is_some_and(|e| !vault::is_md(p) && e.len() <= 5 && !e.to_string_lossy().chars().all(|c| c.is_ascii_digit()));
        if is_file {
            self.set_status(format!("파일을 찾을 수 없습니다: {name} (열린 폴더·옵시디언 볼트 안에서 찾지 못함)"));
        } else {
            self.set_status(format!("문서를 찾을 수 없습니다: {name}"));
        }
    }

    /// md 가 아닌 파일(pptx·xlsx·pdf 등)이나 폴더는 Windows 기본 앱으로 연다
    fn open_external(&mut self, p: &Path) {
        let name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        match crate::shell::open_default(p) {
            Ok(()) => self.set_status(format!("기본 앱으로 여는 중: {name}")),
            Err(e) => self.set_status(format!("{name}: {e}")),
        }
    }

    fn goto_heading(&mut self, h: &str) {
        let b = self.file.as_ref().and_then(|f| f.doc.find_heading(h));
        match b {
            Some(b) => self.jump_to_block(b),
            None => self.set_status(format!("헤딩을 찾을 수 없습니다: {h}")),
        }
    }

    fn set_zoom(&mut self, z: f32) {
        self.saved.zoom = z.clamp(0.6, 3.0);
        self.mark_dirty();
    }

    /// 색 직접 지정 창 (메뉴 안에서는 색상 선택기가 메뉴와 함께 닫히므로 따로 띄움)
    fn color_window(&mut self, ctx: &egui::Context) {
        if !self.color_win {
            return;
        }
        let mut open = true;
        egui::Window::new("색 직접 지정").open(&mut open).collapsible(false).resizable(false).default_pos(ctx.content_rect().center() - egui::vec2(160.0, 120.0)).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.label(egui::RichText::new("색 견본을 누르면 색을 고를 수 있습니다. 고른 색은 바로 적용되고 다음 실행에도 유지됩니다.").small().weak());
            ui.add_space(6.0);
            let base = style::palette(self.saved.theme);
            let slot = usize::from(!base.dark);
            let mut changed = false;
            let rows: [(&str, &str, egui::Color32); 3] = [
                ("배경색", if base.dark { "다크 테마일 때의 본문 배경" } else { "라이트 테마일 때의 본문 배경" }, self.theme.bg),
                ("포인트 색", "제목 밑줄, 진행 막대, 선택 표시, 찾기 강조 등 (기본: DAKSLE 노랑)", self.theme.brand),
                ("강조색", "링크, 목록 표식, 인용 막대 등", self.theme.accent),
            ];
            for (k, (label, tip, cur)) in rows.into_iter().enumerate() {
                ui.horizontal(|ui| {
                    let slot_val = match k {
                        0 => &mut self.saved.custom_bg[slot],
                        1 => &mut self.saved.custom_point,
                        _ => &mut self.saved.custom_accent,
                    };
                    let mut rgb = slot_val.unwrap_or([cur.r(), cur.g(), cur.b()]);
                    if ui.color_edit_button_srgb(&mut rgb).on_hover_text(tip).changed() {
                        *slot_val = Some(rgb);
                        changed = true;
                    }
                    ui.label(label);
                    if slot_val.is_some() && ui.small_button("기본값").on_hover_text("테마 기본 색으로 되돌리기").clicked() {
                        *slot_val = None;
                        changed = true;
                    }
                });
            }
            if changed {
                self.set_theme(ctx, self.saved.theme);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("모두 기본값으로").clicked() {
                    self.saved.custom_bg = [None, None];
                    self.saved.custom_point = None;
                    self.saved.custom_accent = None;
                    self.set_theme(ctx, self.saved.theme);
                }
            });
            ui.label(egui::RichText::new("배경색은 다크 테마용과 라이트 테마용을 따로 기억합니다 (☀/🌙 버튼으로 전환).").small().weak());
        });
        if !open {
            self.color_win = false;
        }
    }

    /// 기본 테마 + 사용자가 고른 색
    fn make_theme(saved: &Saved, idx: u8) -> Theme {
        let base = style::palette(idx);
        let c = |v: Option<[u8; 3]>| v.map(|[r, g, b]| egui::Color32::from_rgb(r, g, b));
        style::customize(base, c(saved.custom_bg[usize::from(!base.dark)]), c(saved.custom_point), c(saved.custom_accent))
    }

    fn set_theme(&mut self, ctx: &egui::Context, idx: u8) {
        let p = Self::make_theme(&self.saved, idx);
        self.saved.theme = idx;
        self.saved.dark = p.dark;
        if p.dark {
            self.saved.dark_theme = idx;
        } else {
            self.saved.light_theme = idx;
        }
        style::apply(ctx, &p);
        self.theme = p;
        self.mark_dirty();
    }

    fn pick_file(&mut self, ctx: &egui::Context) {
        #[cfg(windows)]
        {
            let mut d = rfd::FileDialog::new().add_filter("Markdown", &["md", "markdown"]);
            if let Some(v) = &self.vault {
                d = d.set_directory(&v.root);
            }
            if let Some(p) = d.pick_file() {
                self.open_new_tab(ctx, &p);
            }
        }
        #[cfg(not(windows))]
        {
            let _ = ctx;
            self.set_status("이 OS 에서는 파일을 창으로 끌어다 놓으세요");
        }
    }

    fn pick_folder(&mut self, ctx: &egui::Context) {
        #[cfg(windows)]
        {
            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                self.open_vault(ctx, &p);
            }
        }
        #[cfg(not(windows))]
        {
            let _ = ctx;
            self.set_status("이 OS 에서는 폴더를 창으로 끌어다 놓으세요");
        }
    }

    /// 감시 이벤트, 예약된 작업(지연 새로고침/저장) 처리
    fn handle_events(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        // 편집 중: 입력이 멈추고 0.4초 뒤 목차·글자 수 갱신
        if let (Some(ed), Some(f)) = (&mut self.editor, &mut self.file) {
            if let Some(t) = ed.edited_at {
                let due = t + Duration::from_millis(400);
                if now >= due {
                    ed.edited_at = None;
                    f.doc = markdown::parse(&ed.text);
                    f.chars = ed.text.chars().filter(|c| !c.is_whitespace()).count();
                    f.lines = ed.text.lines().count();
                    self.ver += 1;
                } else {
                    ctx.request_repaint_after(due - now);
                }
            }
        }
        if let Some(w) = &self.watch {
            let cur = self.file.as_ref().map(|f| f.key.clone());
            while let Ok(ev) = w.rx.try_recv() {
                let structural = matches!(ev.kind, EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(notify::event::ModifyKind::Name(_)));
                for p in &ev.paths {
                    if cur.as_deref() == Some(key_of(p).as_str()) {
                        // 짧게 모아서 한 번만 새로고침 (편집기가 여러 번 쓰는 경우 대비)
                        self.reload_due = Some(now + Duration::from_millis(150));
                        self.reload_tries = 0;
                    }
                    if structural && (vault::is_md(p) || p.extension().is_none()) {
                        self.rescan_due = Some(now + Duration::from_millis(800));
                    }
                }
            }
        }
        if let Some(t) = self.reload_due {
            if t <= now {
                self.reload_due = None;
                self.reload();
            }
        }
        if let Some(t) = self.rescan_due {
            if t <= now {
                self.rescan_due = None;
                if let Some(v) = &self.vault {
                    let root = v.root.clone();
                    self.vault = Some(Vault::scan(&root));
                }
            }
        }
        if let Some((_, t)) = &self.status {
            if now.duration_since(*t) > Duration::from_secs(4) {
                self.status = None;
            }
        }
        if let Some(t) = self.dirty_at {
            if now.duration_since(t) > Duration::from_secs(2) {
                self.dirty_at = None;
                self.saved.save();
            }
        }
        // 다음에 깨어날 시각만 예약 (평소에는 화면을 다시 그리지 않음)
        let mut next: Option<Instant> = None;
        for t in [self.reload_due, self.rescan_due, self.status.as_ref().map(|s| s.1 + Duration::from_secs(4)), self.dirty_at.map(|d| d + Duration::from_secs(2))].into_iter().flatten() {
            next = Some(next.map_or(t, |n: Instant| n.min(t)));
        }
        if let Some(t) = next {
            ctx.request_repaint_after(t.saturating_duration_since(now) + Duration::from_millis(5));
        }

        // 파일/폴더 끌어다 놓기
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        for p in dropped {
            if p.is_dir() {
                self.open_vault(ctx, &p);
            } else {
                self.open_new_tab(ctx, &p);
            }
        }

        // 이미 떠 있는 창으로 다른 실행이 파일을 넘겨준 경우
        let mut incoming = vec![];
        if let Some(rx) = &self.ipc {
            while let Ok(p) = rx.try_recv() {
                incoming.push(p);
            }
        }
        for p in incoming {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            match p {
                Some(p) if p.is_dir() => self.open_vault(ctx, &p),
                Some(p) => self.open_new_tab(ctx, &p),
                None => {}
            }
        }
        self.gs.poll();
        if let Some(t) = self.gs.due {
            if Instant::now() >= t {
                if let Some(v) = &self.vault {
                    self.gs.start(&v.root, &v.tree, ctx);
                }
            } else {
                ctx.request_repaint_after(t - Instant::now());
            }
        }

        // 창 크기/위치/최대화 상태 기억 (최대화·전체화면 중에는 크기를 덮어쓰지 않음)
        let (inner, outer, maxed, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.outer_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false))
        });
        if !minimized {
            if maxed != self.saved.maximized {
                self.saved.maximized = maxed;
                self.mark_dirty();
            }
            #[cfg(windows)]
            if let Some(r) = crate::winsnap::window_rect(self.snap.hwnd()).filter(|_| !self.display.settling()) {
                if self.saved.win_rect != Some(r) {
                    self.saved.win_rect = Some(r);
                    self.mark_dirty();
                }
            }
            if !maxed {
                if let Some(r) = inner.filter(|r| r.width() >= 480.0 && r.height() >= 320.0) {
                    let s = [r.width().round(), r.height().round()];
                    if self.saved.window != Some(s) {
                        self.saved.window = Some(s);
                        self.mark_dirty();
                    }
                }
                if let Some(r) = outer {
                    let p = [r.min.x.round(), r.min.y.round()];
                    if self.saved.pos != Some(p) {
                        self.saved.pos = Some(p);
                        self.mark_dirty();
                    }
                }
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.confirm.is_some() {
            return;
        }
        let (ce, cs) = ctx.input_mut(|i| (i.consume_key(Modifiers::COMMAND, Key::E), i.consume_key(Modifiers::COMMAND, Key::S)));
        if ce {
            self.toggle_edit();
        }
        if cs {
            if self.editor.is_some() {
                self.save_edit();
            } else {
                self.set_status("편집 모드(Ctrl+E)에서 고친 뒤 저장할 수 있습니다");
            }
        }
        let typing = ctx.memory(|m| m.focused().is_some());
        let (tb, tl) = ctx.input_mut(|i| (i.consume_key(Modifiers::COMMAND, Key::B), i.consume_key(Modifiers::COMMAND, Key::L)));
        if tb {
            if self.saved.tree_auto { self.peek_tree.open ^= true; self.peek_tree.leave = None; self.peek_tree.sticky = self.peek_tree.open; } else { self.saved.show_tree ^= true; }
            self.mark_dirty();
        }
        if tl {
            if self.saved.outline_auto { self.peek_outline.open ^= true; self.peek_outline.leave = None; self.peek_outline.sticky = self.peek_outline.open; } else { self.saved.show_outline ^= true; }
            self.mark_dirty();
        }
        // 탭: Ctrl+W 닫기, Ctrl+Tab / Ctrl+Shift+Tab 다음·이전, Ctrl+1~9 바로 가기
        // 폴더 전체 검색: Ctrl+Shift+F
        let (cw, _, pt, gsf, num) = ctx.input_mut(|i| {
            let num = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9]
                .iter()
                .position(|k| i.consume_key(Modifiers::COMMAND, *k));
            (
                i.consume_key(Modifiers::COMMAND, Key::W),
                // Shift 조합을 먼저 확인해야 Ctrl+Tab/Ctrl+F 가 가로채지 않음
                false,
                i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab),
                i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::F),
                num,
            )
        });
        if cw && !self.tabs.is_empty() {
            self.close_tab(ctx, self.tab);
        }
        let nt = !pt && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Tab));
        let n = self.tabs.len();
        if n > 1 && nt {
            self.switch_tab(ctx, (self.tab + 1) % n);
        }
        if n > 1 && pt {
            self.switch_tab(ctx, (self.tab + n - 1) % n);
        }
        if let Some(k) = num {
            // Ctrl+9 는 마지막 탭
            let i = if k == 8 { n.saturating_sub(1) } else { k };
            self.switch_tab(ctx, i);
        }
        if gsf {
            self.saved.show_tree = true;
            self.gs.active = true;
            if self.saved.tree_auto {
                self.peek_tree.open = true;
                self.peek_tree.sticky = true;
            }
            self.gs.focus = true;
        }
        // Shift 조합을 먼저 확인 (Ctrl+O 가 Ctrl+Shift+O 를 가로채지 않도록)
        let folder = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::O));
        let (open, find, zin, zout, z0, f3, sf3, esc, zd) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::O),
                i.consume_key(Modifiers::COMMAND, Key::F),
                i.consume_key(Modifiers::COMMAND, Key::Plus) || i.consume_key(Modifiers::COMMAND, Key::Equals),
                i.consume_key(Modifiers::COMMAND, Key::Minus),
                i.consume_key(Modifiers::COMMAND, Key::Num0),
                i.consume_key(Modifiers::NONE, Key::F3),
                i.consume_key(Modifiers::SHIFT, Key::F3),
                i.key_pressed(Key::Escape),
                i.zoom_delta(),
            )
        });
        if folder {
            self.pick_folder(ctx);
        } else if open {
            self.pick_file(ctx);
        }
        if find {
            self.search.open = true;
            self.search.focus = true;
            self.refresh_search(false);
        }
        if esc && self.search.open {
            self.search.open = false;
            self.refresh_search(false);
        }
        if zin {
            self.set_zoom(self.saved.zoom + 0.1);
        }
        if zout {
            self.set_zoom(self.saved.zoom - 0.1);
        }
        if z0 {
            self.set_zoom(1.0);
        }
        if (zd - 1.0).abs() > 1e-3 {
            self.set_zoom(self.saved.zoom * zd);
        }
        if (f3 || sf3) && !self.search.matches.is_empty() {
            self.step_match(!sf3);
        }
        if !typing {
            let page = self.viewport_h * 0.9;
            let (pd, pu, home, end, sp, ssp) = ctx.input_mut(|i| {
                (
                    i.consume_key(Modifiers::NONE, Key::PageDown),
                    i.consume_key(Modifiers::NONE, Key::PageUp),
                    i.consume_key(Modifiers::COMMAND, Key::Home) || i.consume_key(Modifiers::NONE, Key::Home),
                    i.consume_key(Modifiers::COMMAND, Key::End) || i.consume_key(Modifiers::NONE, Key::End),
                    i.consume_key(Modifiers::NONE, Key::Space),
                    i.consume_key(Modifiers::SHIFT, Key::Space),
                )
            });
            let cur = self.last_offset;
            if pd || sp {
                self.pending_offset = Some(cur + page);
            } else if pu || ssp {
                self.pending_offset = Some((cur - page).max(0.0));
            } else if home {
                self.pending_offset = Some(0.0);
            } else if end {
                self.pending_offset = Some(f32::MAX / 4.0);
            }
        }
    }

    fn step_match(&mut self, fwd: bool) {
        let n = self.search.matches.len();
        if n == 0 {
            return;
        }
        self.search.cur = if fwd { (self.search.cur + 1) % n } else { (self.search.cur + n - 1) % n };
        self.jump_to_match();
    }

    fn icon_btn(ui: &mut egui::Ui, icon: &str, on: bool, tip: &str) -> egui::Response {
        let txt = egui::RichText::new(icon).size(16.0);
        ui.add(egui::Button::new(txt).selected(on).min_size(egui::vec2(30.0, 26.0))).on_hover_text(tip)
    }

    /// 창 조절 버튼(최소화 0, 최대화 1, 닫기 2)을 직접 그린다
    fn win_btn(ui: &mut egui::Ui, kind: u8, th: &style::Palette, maxed: bool) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(46.0, TITLE_H), egui::Sense::click());
        let hov = resp.hovered();
        let p = ui.painter();
        if hov {
            // Fluent 2 / Windows 11 캡션 버튼: 46px 폭, 닫기는 #C42B1C
            let bg = if kind == 2 { egui::Color32::from_rgb(196, 43, 28) } else { style::mix(th.bar, th.strong, 0.08) };
            p.rect_filled(rect, 0.0, bg);
        }
        let col = if kind == 2 && hov { egui::Color32::WHITE } else { th.text };
        let st = egui::Stroke::new(1.1_f32, col);
        let c = rect.center();
        let s = 5.0;
        match kind {
            0 => {
                p.hline(c.x - s..=c.x + s, c.y, st);
            }
            1 if maxed => {
                p.rect_stroke(egui::Rect::from_min_size(c + egui::vec2(-s, -s + 2.0), egui::vec2(8.0, 8.0)), 1.0, st, egui::StrokeKind::Inside);
                p.line(vec![c + egui::vec2(-s + 2.0, -s), c + egui::vec2(s, -s), c + egui::vec2(s, s - 2.0)], st);
            }
            1 => {
                p.rect_stroke(egui::Rect::from_center_size(c, egui::vec2(10.0, 10.0)), 1.0, st, egui::StrokeKind::Inside);
            }
            _ => {
                p.line_segment([c + egui::vec2(-s, -s), c + egui::vec2(s, s)], st);
                p.line_segment([c + egui::vec2(-s, s), c + egui::vec2(s, -s)], st);
            }
        }
        resp.on_hover_text(["최소화", if maxed { "이전 크기로" } else { "최대화" }, "닫기"][kind as usize])
    }

    /// 테마에 맞춘 제목 표시줄 (Windows 기본 제목 표시줄 대신 사용)
    fn top_bar(&mut self, ctx: &egui::Context) {
        let dark = self.saved.dark;
        let maxed = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let frame = egui::Frame::new().fill(self.theme.bar).inner_margin(egui::Margin { left: 10, right: 0, top: 0, bottom: 0 });
        egui::TopBottomPanel::top("bar").exact_height(TITLE_H).frame(frame).show(ctx, |ui| {
            // 빈 곳을 끌면 창 이동, 두 번 클릭하면 최대화/복원 (버튼은 이 위에 놓여서 우선 동작)
            let bar = ui.max_rect();
            let drag = ui.interact(bar, egui::Id::new("title_drag"), egui::Sense::click_and_drag());
            if drag.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if drag.double_clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maxed));
            }
            ui.horizontal_centered(|ui| {
                // 로고 + 브랜드
                if let Some(t) = &self.logo {
                    ui.add(egui::Image::new((t.id(), egui::vec2(20.0, 20.0))));
                }
                if self.theme.dark {
                    ui.label(egui::RichText::new("DAKSLE").strong().size(13.0).color(style::BRAND));
                } else {
                    // 밝은 바탕에서는 노란 배지 + 진한 글자로 (노란 글자는 잘 안 보임)
                    ui.label(egui::RichText::new(" DAKSLE ").strong().size(13.0).color(egui::Color32::from_rgb(26, 28, 32)).background_color(style::BRAND));
                }
                ui.label(egui::RichText::new("MD Reader").size(13.0).color(self.theme.dim));
                ui.add_space(6.0);
                ui.separator();
                if Self::icon_btn(ui, "☰", self.saved.show_tree, "폴더 트리 보이기/숨기기 (Ctrl+B)").clicked() {
                    if self.saved.tree_auto { self.peek_tree.open ^= true; self.peek_tree.leave = None; self.peek_tree.sticky = self.peek_tree.open; } else { self.saved.show_tree ^= true; }
                    self.mark_dirty();
                }
                if Self::icon_btn(ui, "🗁", false, "폴더 열기 (Ctrl+Shift+O)").clicked() {
                    self.pick_folder(ctx);
                }
                if Self::icon_btn(ui, "🗋", false, "파일 열기 (Ctrl+O)").clicked() {
                    self.pick_file(ctx);
                }
                let mut open_recent = None;
                let recent = egui::RichText::new("🕘").size(16.0);
                ui.menu_button(recent, |ui| {
                    ui.label(egui::RichText::new("최근 파일").small().weak());
                    if self.saved.recent.is_empty() {
                        ui.label("(없음)");
                    }
                    for r in &self.saved.recent {
                        let name = Path::new(r).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                        if ui.button(name).on_hover_text(r).clicked() {
                            open_recent = Some(PathBuf::from(r));
                            ui.close();
                        }
                    }
                })
                .response
                .on_hover_text("최근 파일");
                if let Some(p) = open_recent {
                    self.open_file(ctx, &p, None);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // 창 조절 버튼
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if Self::win_btn(ui, 2, &self.theme, maxed).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if Self::win_btn(ui, 1, &self.theme, maxed).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maxed));
                    }
                    if Self::win_btn(ui, 0, &self.theme, maxed).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add_space(6.0);
                    ui.separator();
                    if Self::icon_btn(ui, "📖", self.saved.show_outline, "목차 보이기/숨기기 (Ctrl+L)").clicked() {
                        if self.saved.outline_auto { self.peek_outline.open ^= true; self.peek_outline.leave = None; self.peek_outline.sticky = self.peek_outline.open; } else { self.saved.show_outline ^= true; }
                        self.mark_dirty();
                    }
                    self.settings_menu(ui, ctx);
                    let next = if dark { self.saved.light_theme } else { self.saved.dark_theme };
                    let tip = format!("{} 테마로 전환", style::palette(next).name);
                    if Self::icon_btn(ui, if dark { "☀" } else { "🌙" }, false, &tip).clicked() {
                        self.set_theme(ctx, next);
                    }
                    if self.file.is_some() && Self::icon_btn(ui, "✏", self.edit_mode, if self.edit_mode { "편집 모드 끄기 (Ctrl+E)" } else { "편집 모드 켜기 (Ctrl+E) — 이 자리에서 원문을 고칩니다" }).clicked() {
                        self.toggle_edit();
                    }
                    if !self.edit_mode && Self::icon_btn(ui, "🔍", self.search.open, "찾기 (Ctrl+F)").clicked() {
                        self.search.open ^= true;
                        self.search.focus = self.search.open;
                        self.refresh_search(false);
                    }
                    ui.separator();
                    // 가운데: 현재 위치 (폴더 › 파일). 글자는 클릭을 받지 않아 끌어서 창 이동 가능
                    let crumbs = self.breadcrumb();
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.separator();
                        ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
                        ui.add(egui::Label::new(egui::RichText::new(crumbs).color(self.theme.dim)).selectable(false).sense(egui::Sense::empty()));
                    });
                });
            });
        });
    }

    /// 기본 테두리가 없으므로 창 가장자리에서 크기 조절을 직접 처리하고, 얇은 테두리를 그린다
    fn window_frame(&mut self, ctx: &egui::Context) {
        let (maxed, full) = ctx.input(|i| (i.viewport().maximized.unwrap_or(false), i.viewport().fullscreen.unwrap_or(false)));
        if maxed || full {
            return;
        }
        let r = ctx.viewport_rect();
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("win_border")))
            .rect_stroke(r, 0.0, egui::Stroke::new(1.0_f32, style::mix(self.theme.border, self.theme.accent, 0.15)), egui::StrokeKind::Inside);
        let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
        let m = 5.0;
        let (w, e, n, s) = (p.x - r.left() < m, r.right() - p.x < m, p.y - r.top() < m, r.bottom() - p.y < m);
        use egui::{CursorIcon as C, ResizeDirection as D};
        let dir = match (n, s, w, e) {
            (true, _, true, _) => Some((D::NorthWest, C::ResizeNorthWest)),
            (true, _, _, true) => Some((D::NorthEast, C::ResizeNorthEast)),
            (_, true, true, _) => Some((D::SouthWest, C::ResizeSouthWest)),
            (_, true, _, true) => Some((D::SouthEast, C::ResizeSouthEast)),
            (true, ..) => Some((D::North, C::ResizeVertical)),
            (_, true, ..) => Some((D::South, C::ResizeVertical)),
            (_, _, true, _) => Some((D::West, C::ResizeHorizontal)),
            (_, _, _, true) => Some((D::East, C::ResizeHorizontal)),
            _ => None,
        };
        if let Some((d, c)) = dir {
            ctx.set_cursor_icon(c);
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
            }
        }
    }

    fn breadcrumb(&self) -> String {
        let Some(f) = &self.file else { return String::new() };
        let rel = match &self.vault {
            Some(v) => f.path.strip_prefix(&v.root).map(Path::to_path_buf).unwrap_or_else(|_| f.path.clone()),
            None => f.path.clone(),
        };
        let mut parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        if let Some(last) = parts.last_mut() {
            if let Some(stem) = Path::new(last.as_str()).file_stem() {
                *last = stem.to_string_lossy().into_owned();
            }
        }
        parts.join("  ›  ")
    }

    fn settings_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.menu_button(egui::RichText::new("⚙").size(16.0), |ui| {
            ui.set_min_width(250.0);
            ui.label(egui::RichText::new("테마").small().weak());
            for (i, t) in style::THEMES.iter().enumerate() {
                let sel = self.saved.theme == i as u8;
                let r = ui.horizontal(|ui| {
                    // 색 견본: 배경 + 강조색
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 20.0), egui::Sense::hover());
                    ui.painter().rect(rect, 5.0, t.bg, egui::Stroke::new(1.0_f32, t.border), egui::StrokeKind::Inside);
                    ui.painter().circle_filled(rect.center() + egui::vec2(-6.0, 0.0), 4.0, t.accent);
                    ui.painter().circle_filled(rect.center() + egui::vec2(5.0, 0.0), 4.0, t.text);
                    let label = format!("{}  ·  {}", t.name, if t.dark { "다크" } else { "라이트" });
                    let r = ui.selectable_label(sel, egui::RichText::new(label).strong());
                    ui.label(egui::RichText::new(t.desc).small().weak());
                    r
                });
                if r.inner.clicked() {
                    self.set_theme(ctx, i as u8);
                }
            }
            ui.add_space(2.0);
            if ui.checkbox(&mut self.saved.tree_auto, "왼쪽 폴더 트리 자동 숨김").on_hover_text("평소엔 숨겨 두고, 마우스를 창 왼쪽 끝에 대면 나타납니다").changed() {
                self.peek_tree = Peek::default();
                self.mark_dirty();
            }
            if ui.checkbox(&mut self.saved.outline_auto, "오른쪽 목차 자동 숨김").on_hover_text("평소엔 숨겨 두고, 마우스를 창 오른쪽 끝에 대면 나타납니다").changed() {
                self.peek_outline = Peek::default();
                self.mark_dirty();
            }
            if ui.checkbox(&mut self.saved.task_sort, "체크한 항목을 목록 아래로 정렬").on_hover_text("체크박스를 클릭해 체크하면 같은 목록 안에서 완료 항목이 아래로 내려갑니다 (파일 순서도 바뀜)").changed() {
                self.mark_dirty();
            }
            if ui.button("🎨  색 직접 지정 (배경·포인트·강조)…").clicked() {
                self.color_win = true;
                ui.close();
            }
            ui.separator();
            ui.label(egui::RichText::new("글자 크기").small().weak());
            ui.horizontal(|ui| {
                if ui.button("  가-  ").clicked() {
                    self.set_zoom(self.saved.zoom - 0.1);
                }
                if ui.button(format!("{:.0}%", self.saved.zoom * 100.0)).on_hover_text("기본 크기로 (Ctrl+0)").clicked() {
                    self.set_zoom(1.0);
                }
                if ui.button("  가+  ").clicked() {
                    self.set_zoom(self.saved.zoom + 0.1);
                }
            });
            ui.separator();
            ui.label(egui::RichText::new("본문 폭").small().weak());
            ui.horizontal(|ui| {
                for (i, n) in ["좁게", "보통", "넓게", "전체"].iter().enumerate() {
                    if ui.selectable_label(self.saved.width_mode == i as u8, *n).clicked() {
                        self.saved.width_mode = i as u8;
                        self.mark_dirty();
                    }
                }
            });
            ui.label(egui::RichText::new("줄 간격").small().weak());
            ui.horizontal(|ui| {
                for (v, n) in [(1.4, "좁게"), (1.6, "보통"), (1.85, "넓게")] {
                    if ui.selectable_label((self.saved.line_gap - v).abs() < 0.01, n).clicked() {
                        self.saved.line_gap = v;
                        self.layout.key.0 = u64::MAX; // 높이 다시 측정 (위치는 유지)
                        self.mark_dirty();
                    }
                }
            });
            ui.label(egui::RichText::new("글꼴").small().weak());
            ui.horizontal(|ui| {
                for (i, n) in crate::fonts::CHOICES.iter().enumerate() {
                    if ui.selectable_label(self.saved.font == i as u8, *n).clicked() && self.saved.font != i as u8 {
                        self.saved.font = i as u8;
                        // 보정 없이 설치 → 다음 프레임에 측정·보정
                        self.fonts_ok = crate::fonts::install(ctx, self.saved.font, crate::fonts::Tweaks::default());
                        self.font_calib = true;
                        self.layout.key.0 = u64::MAX;
                        ctx.request_repaint();
                        self.mark_dirty();
                    }
                }
            });
            if self.saved.font == 0 {
                ui.label(egui::RichText::new("마비노기가 제공한 마비옛체 서체 (ⓒ 넥슨코리아)").small().weak());
            }
            ui.separator();
            let mut on = *self.autostart.get_or_insert_with(crate::autostart::is_enabled);
            if ui.checkbox(&mut on, "Windows 시작 시 자동 실행").on_hover_text("PC를 켜고 로그인하면 DAKSLE MD Reader가 자동으로 열립니다").changed() {
                match crate::autostart::set(on) {
                    Ok(()) => {
                        self.autostart = Some(on);
                        self.set_status(if on { "Windows 시작 시 자동 실행을 켰습니다" } else { "Windows 시작 시 자동 실행을 껐습니다" });
                    }
                    Err(e) => {
                        self.autostart = None;
                        self.set_status(format!("자동 실행 설정 실패: {e}"));
                    }
                }
            }
            if ui.button("🗋  .md 파일을 이 뷰어로 열기 (연결 등록)").clicked() {
                match crate::assoc::register() {
                    Ok(()) => self.set_status("등록 완료. 열린 '기본 앱' 설정에서 .md 를 md-viewer 로 지정하세요"),
                    Err(e) => self.set_status(format!("등록 실패: {e}")),
                }
                ui.close();
            }
            if ui.button("⟳  폴더 트리 새로고침").clicked() {
                self.rescan_due = Some(Instant::now());
                ctx.request_repaint();
                ui.close();
            }
            ui.separator();
            ui.label(egui::RichText::new(format!("업데이트 · 지금 버전 v{}", crate::update::CURRENT)).small().weak());
            if ui.checkbox(&mut self.saved.update_auto, "새 버전 자동 확인").on_hover_text("실행할 때와 하루에 한 번 새 버전이 있는지 확인하고, 있으면 오른쪽 아래에 알려 줍니다").changed() {
                self.mark_dirty();
            }
            if let Some(i) = self.upd.info.clone() {
                if ui.button(format!("⬆  새 버전 v{} 설치…", i.version)).clicked() {
                    self.upd.show = true;
                    ui.close();
                }
            } else if ui.add_enabled(self.upd.rx.is_none(), egui::Button::new("⟳  지금 업데이트 확인")).clicked() {
                self.start_update_check(ctx, true);
                ui.close();
            }
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("주소").small().weak());
                let r = ui.add(egui::TextEdit::singleline(&mut self.saved.update_source).hint_text("비우면 기본 (GitHub)").desired_width(190.0))
                    .on_hover_text(format!("latest.json 이 있는 https 주소 또는 공유 폴더 경로\n기본: {}", crate::update::DEFAULT_SOURCE));
                if r.changed() {
                    self.mark_dirty();
                }
            });
            if let Some(e) = &self.upd.err {
                if self.upd.info.is_none() {
                    ui.label(egui::RichText::new(format!("마지막 확인 실패: {e}")).small().color(self.theme.dim));
                }
            }
        })
        .response
        .on_hover_text("설정");
    }

    /// 탭 막대 (Fluent 스타일: 선택 탭은 본문 색으로 이어지고 아래에 노란 막대)
    fn tab_bar(&mut self, ctx: &egui::Context) {
        if self.tabs.is_empty() {
            return;
        }
        let mut switch = None;
        let mut close = None;
        let th = self.theme.clone();
        let frame = egui::Frame::new().fill(th.bar).inner_margin(egui::Margin { left: 6, right: 6, top: 4, bottom: 0 });
        egui::TopBottomPanel::top("tabs").exact_height(36.0).frame(frame).show_separator_line(false).show(ctx, |ui| {
            egui::ScrollArea::horizontal().auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (i, p) in self.tabs.iter().enumerate() {
                        let sel = i == self.tab;
                        let mut name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                        if sel && self.editor.as_ref().is_some_and(|e| e.dirty()) {
                            name = format!("● {name}");
                        }
                        let font = egui::FontId::new(13.0, if sel { crate::render::bold_family() } else { egui::FontFamily::Proportional });
                        let col = if sel { th.strong } else { th.dim };
                        let galley = ui.painter().layout(name, font, col, 180.0);
                        let galley = if galley.rows.len() > 1 {
                            let mut job = egui::text::LayoutJob::simple_singleline(p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), egui::FontId::new(13.0, egui::FontFamily::Proportional), col);
                            job.wrap.max_width = 180.0;
                            job.wrap.max_rows = 1;
                            job.wrap.break_anywhere = true;
                            job.wrap.overflow_character = Some('…');
                            ui.fonts_mut(|f| f.layout_job(job))
                        } else {
                            galley
                        };
                        let w = galley.size().x + 12.0 + 26.0;
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w.max(90.0), 32.0), egui::Sense::click());
                        let close_r = egui::Rect::from_center_size(egui::pos2(rect.right() - 15.0, rect.center().y), egui::vec2(20.0, 20.0));
                        let over_close = ui.input(|i| i.pointer.hover_pos()).is_some_and(|pp| close_r.contains(pp));
                        let painter = ui.painter();
                        let tone = if th.dark { egui::Color32::WHITE } else { egui::Color32::BLACK };
                        let top_round = egui::CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 };
                        if sel {
                            painter.rect_filled(rect, top_round, th.bg);
                            let bar = egui::Rect::from_min_size(egui::pos2(rect.left() + 8.0, rect.bottom() - 3.0), egui::vec2(rect.width() - 16.0, 3.0));
                            painter.rect_filled(bar, 1.5, th.brand);
                        } else if resp.hovered() {
                            painter.rect_filled(rect, top_round, style::mix(th.bar, tone, if th.dark { 0.06 } else { 0.04 }));
                        }
                        painter.galley(egui::pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0), galley, col);
                        // 닫기 ×: 선택 탭이나 마우스가 올라간 탭에서만 보임
                        if sel || resp.hovered() {
                            if over_close {
                                painter.rect_filled(close_r, 4.0, style::mix(if sel { th.bg } else { th.bar }, tone, 0.1));
                            }
                            let c = close_r.center();
                            let st = egui::Stroke::new(1.2_f32, if over_close { th.strong } else { th.dim });
                            painter.line_segment([c + egui::vec2(-4.0, -4.0), c + egui::vec2(4.0, 4.0)], st);
                            painter.line_segment([c + egui::vec2(4.0, -4.0), c + egui::vec2(-4.0, 4.0)], st);
                        }
                        let resp = resp.on_hover_text(p.to_string_lossy());
                        if resp.middle_clicked() || (resp.clicked() && over_close) {
                            close = Some(i);
                        } else if resp.clicked() {
                            switch = Some(i);
                        }
                    }
                });
            });
        });
        if let Some(i) = close {
            self.close_tab(ctx, i);
        } else if let Some(i) = switch {
            self.switch_tab(ctx, i);
        }
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::new().fill(self.theme.bar).inner_margin(egui::Margin::symmetric(10, 3));
        egui::TopBottomPanel::bottom("status").frame(frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.style_mut().override_text_style = Some(egui::TextStyle::Small);
                let dim = self.theme.dim;
                if let (Some(ed), None) = (&self.editor, &self.status) {
                    let dirty = ed.dirty();
                    ui.label(egui::RichText::new("✏").color(self.theme.brand));
                    ui.label(egui::RichText::new(if dirty { "편집 모드 · 수정됨 (Ctrl+S 저장)" } else { "편집 모드 · 저장됨" }).color(if dirty { self.theme.text } else { dim }));
                } else if let Some((s, _)) = &self.status {
                    ui.label(egui::RichText::new("●").color(self.theme.brand));
                    ui.label(egui::RichText::new(s.as_str()).color(self.theme.text));
                } else if let Some(f) = &self.file {
                    ui.label(egui::RichText::new("●").color(style::mix(self.theme.brand, self.theme.bar, 0.35)));
                    ui.label(egui::RichText::new("변경 감시 중").color(dim)).on_hover_text(f.path.to_string_lossy());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(f) = &self.file {
                        let max = (self.doc_end - self.viewport_h).max(1.0);
                        let pct = if self.doc_end <= self.viewport_h + 1.0 { 100.0 } else { (self.last_offset / max * 100.0).clamp(0.0, 100.0) };
                        ui.label(egui::RichText::new(format!("{pct:.0}%")).color(dim)).on_hover_text("읽은 위치");
                        ui.separator();
                        ui.label(egui::RichText::new(format!("{} 자", fmt_num(f.chars))).color(dim)).on_hover_text("글자 수 (공백 제외)");
                        ui.separator();
                        ui.label(egui::RichText::new(format!("{} 줄", fmt_num(f.lines))).color(dim)).on_hover_text("원본 파일의 줄 수");
                        ui.separator();
                        ui.label(egui::RichText::new(format!("{:.0}%", self.saved.zoom * 100.0)).color(dim)).on_hover_text("글자 크기 (Ctrl + 휠)");
                    }
                });
            });
        });
    }

    fn tree_panel(&mut self, ctx: &egui::Context) {
        let auto = self.saved.tree_auto;
        if !self.saved.show_tree && !auto {
            return;
        }
        // 자동 숨김: 가장자리 감지 → 나와 있을 때만 본문 위에 겹쳐 그림
        let area = ctx.available_rect();
        let overlay = if auto {
            let panel = egui::Rect::from_min_size(area.min, egui::vec2(self.saved.tree_w, area.height()));
            self.peek_tree.update(ctx, area, panel, true);
            if !self.peek_tree.open {
                edge_hint(ctx, area, true, &self.theme);
                return;
            }
            Some(area)
        } else {
            None
        };
        let mut clicked = None;
        let mut new_tab = false;
        let mut gs_hit: Option<(PathBuf, usize)> = None;
        let frame = egui::Frame::new().fill(self.theme.side).inner_margin(egui::Margin::symmetric(10, 10));
        let tree_w = self.saved.tree_w;
        let (_, rect) = side_shell(ctx, "tree", true, overlay, tree_w, 160.0..=600.0, frame, |ui| {
            ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
            match &self.vault {
                Some(v) => {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("🗀  {}", v.tree.name)).strong()).on_hover_text(v.root.to_string_lossy());
                    });
                    ui.add_space(4.0);
                    // 파일 / 검색 전환 (Fluent 피벗: 선택된 쪽 아래에 노란 막대)
                    ui.horizontal(|ui| {
                        for (on, label, tip) in [(false, "파일", "폴더 트리"), (true, "검색", "폴더 전체에서 찾기 (Ctrl+Shift+F)")] {
                            let sel = self.gs.active == on;
                            let col = if sel { self.theme.strong } else { self.theme.dim };
                            let r = ui.add(egui::Label::new(egui::RichText::new(label).color(col).strong()).sense(egui::Sense::click())).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
                            if sel {
                                let b = egui::Rect::from_center_size(egui::pos2(r.rect.center().x, r.rect.bottom() + 3.0), egui::vec2(16.0, 3.0));
                                ui.painter().rect_filled(b, 1.5, self.theme.brand);
                            }
                            if r.clicked() {
                                self.gs.active = on;
                                self.gs.focus = on;
                            }
                            ui.add_space(6.0);
                        }
                    });
                    ui.add_space(8.0);
                    if self.gs.active {
                        gs_hit = gsearch_ui(ui, &mut self.gs, v, &self.theme);
                        return;
                    }
                    ui.add(egui::TextEdit::singleline(&mut self.tree_filter).hint_text("🔍 파일 이름 검색").desired_width(f32::INFINITY));
                    ui.add_space(4.0);
                    let cur = self.file.as_ref().map(|f| f.path.as_path());
                    let filter = self.tree_filter.trim().to_lowercase();
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        if filter.is_empty() {
                            tree_ui(ui, &v.tree, cur, self.reveal, &mut clicked, &mut new_tab, &self.theme);
                        } else {
                            let mut n = 0;
                            flat_ui(ui, &v.tree, &v.root, cur, &filter, &mut n, &mut clicked, &mut new_tab, &self.theme);
                            if n == 0 {
                                ui.label(egui::RichText::new("일치하는 파일 없음").weak());
                            }
                        }
                    });
                }
                None => {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new("열린 폴더가 없습니다").weak());
                        ui.add_space(8.0);
                        if ui.button("🗁  폴더 열기").clicked() {
                            clicked = Some(PathBuf::new());
                        }
                    });
                }
            }
        });
        let w = rect.width().round();
        if overlay.is_none() && (w - self.saved.tree_w).abs() > 1.0 {
            self.saved.tree_w = w;
            self.mark_dirty();
        }
        self.reveal = false;
        if auto && (clicked.is_some() || gs_hit.is_some()) {
            // 파일을 고르면 바로 숨김
            self.peek_tree.open = false;
        }
        match clicked {
            Some(p) if p.as_os_str().is_empty() => self.pick_folder(ctx),
            Some(p) => {
                self.want_new_tab = new_tab;
                self.open_file(ctx, &p, None);
            }
            None => {}
        }
        if let Some((p, nth)) = gs_hit {
            // 검색 결과 클릭: 파일을 열고, 문서 안 찾기로 그 위치의 키워드를 강조하며 이동
            self.want_new_tab = ctx.input(|i| i.modifiers.command);
            self.search.open = true;
            self.search.query = self.gs.done_query.clone();
            self.open_file(ctx, &p, None);
            self.refresh_search(false);
            if !self.search.matches.is_empty() {
                self.pending_restore = None;
                self.pending_match = Some(nth.min(self.search.matches.len() - 1));
            }
        }
    }

    fn outline_panel(&mut self, ctx: &egui::Context) {
        let auto = self.saved.outline_auto;
        if !self.saved.show_outline && !auto {
            return;
        }
        if self.file.is_none() {
            return;
        }
        let area = ctx.available_rect();
        let overlay = if auto {
            let panel = egui::Rect::from_min_max(egui::pos2(area.right() - self.saved.outline_w, area.top()), area.max);
            self.peek_outline.update(ctx, area, panel, false);
            if !self.peek_outline.open {
                edge_hint(ctx, area, false, &self.theme);
                return;
            }
            Some(area)
        } else {
            None
        };
        let Some(f) = &self.file else { return };
        // 현재 위치 헤딩: 화면 맨 위 조금 아래(읽는 줄)에 걸친 마지막 헤딩.
        // 목차로 이동한 직후에는 (문서 끝이라 더 못 내려가는 경우 포함) 클릭한 헤딩을 그대로 강조
        let probe = self.last_offset + 24.0;
        let cur_h = match self.outline_pin {
            _ if self.editor.is_some() => {
                let l = self.editor.as_ref().unwrap().cursor_line;
                f.doc.headings.iter().rposition(|h| f.doc.blocks.get(h.block).is_some_and(|b| b.line <= l))
            }
            Some((b, _)) => f.doc.headings.iter().position(|h| h.block == b),
            None if self.layout.tops.len() > f.doc.headings.iter().map(|h| h.block).max().unwrap_or(0) => {
                f.doc.headings.iter().rposition(|h| self.layout.tops[h.block] <= probe)
            }
            None => {
                let cur_block = self.cur_anchor.as_ref().map(|a| a.block).unwrap_or(0);
                f.doc.headings.iter().rposition(|h| h.block <= cur_block)
            }
        };
        let min_level = f.doc.headings.iter().map(|h| h.level).min().unwrap_or(1);
        let mut jump = None;
        let frame = egui::Frame::new().fill(self.theme.side).inner_margin(egui::Margin::symmetric(10, 10));
        let outline_w = self.saved.outline_w;
        let (_, rect) = side_shell(ctx, "outline", false, overlay, outline_w, 160.0..=500.0, frame, |ui| {
            ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
            ui.label(egui::RichText::new("목차").strong());
            ui.add_space(6.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if f.doc.headings.is_empty() {
                    ui.label(egui::RichText::new("헤딩이 없습니다").weak());
                }
                for (k, h) in f.doc.headings.iter().enumerate() {
                    let sel = cur_h == Some(k);
                    // 이모지를 컬러 그림으로 보여주기 위해 글자 배치를 직접 만든다
                    let color = if sel || h.level == min_level { self.theme.strong } else { ui.visuals().widgets.inactive.text_color() };
                    let fam = if h.level == min_level { crate::render::bold_family() } else { egui::FontFamily::Proportional };
                    let tf = egui::TextFormat { font_id: egui::FontId::new(14.0, fam), color, ..Default::default() };
                    let indent = (h.level - min_level) as f32 * 14.0;
                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = (ui.available_width() - 24.0 - indent).max(20.0);
                    job.wrap.max_rows = 1;
                    job.wrap.break_anywhere = true;
                    job.wrap.overflow_character = Some('…');
                    let mut emojis = vec![];
                    crate::render::append_with_emoji(&mut job, &h.text, &tf, &self.theme, &mut emojis);
                    let galley = ui.fonts_mut(|f| f.layout_job(job));
                    let (resp, origin) = style::nav_item(ui, &galley, sel, indent, &self.theme);
                    if ui.is_rect_visible(resp.rect) {
                        ui.painter().galley(origin, galley.clone(), color);
                        crate::render::paint_emojis(ui, &galley, origin, &emojis, &mut self.images);
                    }
                    if resp.clicked() {
                        jump = Some(h.block);
                    }
                }
            });
        });
        let w = rect.width().round();
        if overlay.is_none() && (w - self.saved.outline_w).abs() > 1.0 {
            self.saved.outline_w = w;
            self.mark_dirty();
        }
        if let Some(b) = jump {
            self.jump_to_block(b);
            self.outline_pin = Some((b, None));
        }
    }

    fn search_bar(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut step = None;
        egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(4.0).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("🔍");
                let r = ui.add(egui::TextEdit::singleline(&mut self.search.query).hint_text("문서에서 찾기  (Enter 다음 · Shift+Enter 이전 · Esc 닫기)").desired_width(340.0));
                if self.search.focus {
                    r.request_focus();
                    self.search.focus = false;
                }
                changed = r.changed();
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    step = Some(!ui.input(|i| i.modifiers.shift));
                    r.request_focus();
                }
                let n = self.search.matches.len();
                let info = if n == 0 {
                    if self.search.query.is_empty() { String::new() } else { "결과 없음".into() }
                } else {
                    format!("{} / {}", self.search.cur + 1, n)
                };
                ui.label(egui::RichText::new(info).color(self.theme.dim));
                if ui.button("▲").on_hover_text("이전").clicked() {
                    step = Some(false);
                }
                if ui.button("▼").on_hover_text("다음").clicked() {
                    step = Some(true);
                }
                if ui.button("×").on_hover_text("닫기 (Esc)").clicked() {
                    self.search.open = false;
                    changed = true;
                }
            });
        });
        ui.add_space(4.0);
        if changed {
            self.refresh_search(false);
            self.jump_to_match();
        }
        if let Some(fwd) = step {
            self.step_match(fwd);
        }
    }

    fn welcome(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut open = None;
        let mut action = 0;
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.18).max(20.0));
            if let Some(t) = &self.logo {
                ui.add(egui::Image::new((t.id(), egui::vec2(72.0, 72.0))));
                ui.add_space(10.0);
            }
            ui.label(egui::RichText::new("DAKSLE MD Reader").size(32.0).strong());
            let (r, _) = ui.allocate_exact_size(egui::vec2(48.0, 6.0), egui::Sense::hover());
            ui.painter().rect_filled(egui::Rect::from_center_size(r.center(), egui::vec2(48.0, 3.5)), 2.0, self.theme.brand);
            ui.add_space(4.0);
            ui.label(egui::RichText::new("읽던 위치를 기억하는 가벼운 Markdown 뷰어").color(self.theme.dim));
            ui.add_space(24.0);
            ui.horizontal(|ui| {
                let w = 300.0;
                ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                if ui.add(egui::Button::new(egui::RichText::new("🗁  폴더 열기").size(16.0)).min_size(egui::vec2(145.0, 36.0))).clicked() {
                    action = 1;
                }
                if ui.add(egui::Button::new(egui::RichText::new("🗋  파일 열기").size(16.0)).min_size(egui::vec2(145.0, 36.0))).clicked() {
                    action = 2;
                }
            });
            ui.add_space(8.0);
            ui.label(egui::RichText::new("또는 .md 파일이나 폴더를 이 창으로 끌어다 놓으세요").small().color(self.theme.dim));
            if !self.saved.recent.is_empty() {
                ui.add_space(28.0);
                ui.label(egui::RichText::new("최근 파일").strong());
                ui.add_space(4.0);
                for r in self.saved.recent.iter().take(8) {
                    let p = Path::new(r);
                    let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    if ui.link(name).on_hover_text(r).clicked() {
                        open = Some(p.to_path_buf());
                    }
                }
            }
        });
        match action {
            1 => self.pick_folder(ctx),
            2 => self.pick_file(ctx),
            _ => {}
        }
        if let Some(p) = open {
            self.open_file(ctx, &p, None);
        }
    }

    fn central(&mut self, ctx: &egui::Context) {
        let fill = ctx.style().visuals.panel_fill;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(fill).inner_margin(egui::Margin::symmetric(0, 6))).show(ctx, |ui| {
            // 읽기 진행 막대 (브랜드 노랑)
            if self.file.is_some() && self.editor.is_some() {
                let size = self.size();
                let em = [36.0, 46.0, 62.0, 10_000.0][self.saved.width_mode.min(3) as usize];
                let col_w = (ui.available_width() - 64.0).min(size * em).max(200.0);
                let th = self.theme.clone();
                self.editor.as_mut().unwrap().ui(ui, &th, size, col_w, &mut self.images);
                return;
            }
            if self.file.is_some() && self.doc_end > self.viewport_h + 1.0 {
                let r = ui.max_rect();
                let pct = (self.last_offset / (self.doc_end - self.viewport_h).max(1.0)).clamp(0.0, 1.0);
                // 탭 표시와 헷갈리지 않도록 옅은 트랙 위에 얇게 표시
                let track = egui::Rect::from_min_size(egui::pos2(r.left(), r.top() - 6.0), egui::vec2(r.width(), 2.0));
                ui.painter().rect_filled(track, 0.0, self.theme.brand.gamma_multiply(0.15));
                let bar = egui::Rect::from_min_size(track.min, egui::vec2(r.width() * pct, 2.0));
                ui.painter().rect_filled(bar, egui::CornerRadius { nw: 0, sw: 0, ne: 1, se: 1 }, self.theme.brand.gamma_multiply(0.8));
            }
            if self.search.open {
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.vertical(|ui| self.search_bar(ui));
                });
            }
            if !self.fonts_ok {
                ui.colored_label(egui::Color32::YELLOW, "맑은 고딕을 찾지 못해 한글이 깨질 수 있습니다. ⚙ 설정에서 '마비노기 클래식' 글꼴을 고르세요.");
            }
            if self.file.is_none() {
                self.welcome(ui, ctx);
                return;
            }
            self.doc_view(ui);
        });
    }

    fn doc_view(&mut self, ui: &mut egui::Ui) {
        let size = self.size();
        let avail_w = ui.available_width();
        let em = [36.0, 46.0, 62.0, 10_000.0][self.saved.width_mode.min(3) as usize];
        let col_w = (avail_w - 64.0).min(size * em).max(200.0);
        let n = self.file.as_ref().map(|f| f.doc.blocks.len()).unwrap_or(0);
        let key = (self.ver, col_w.round() as u32, (self.saved.zoom * 100.0).round() as u32 * 1000 + (self.saved.line_gap * 100.0).round() as u32);
        if key != self.layout.key {
            // 창 크기/글자 크기만 바뀐 경우에도 보던 위치 유지
            if self.layout.valid && (key.0 == self.layout.key.0 || self.layout.key.0 == u64::MAX) && self.pending_restore.is_none() {
                self.pending_restore = self.cur_anchor.clone();
            }
            self.layout = Layout { key, tops: vec![0.0; n], heights: vec![0.0; n], valid: false };
        }
        let full = !self.layout.valid;

        let mut sa = egui::ScrollArea::vertical().id_salt("doc").auto_shrink([false, false]);
        if let Some(y) = self.pending_offset.take() {
            sa = sa.vertical_scroll_offset(y.max(0.0));
        }
        let file = self.file.as_ref().unwrap();
        let base_dir = file.path.parent();
        let layout = &mut self.layout;
        let cur = self.search.matches.get(self.search.cur).copied();
        let mut rc = Rc {
            size,
            line: self.saved.line_gap,
            th: &self.theme,
            query: &self.search.q_low,
            cur_match: None,
            images: &mut self.images,
            base_dir,
            vault: self.vault.as_ref(),
        };
        let out = sa.show_viewport(ui, |ui, vp| {
            let content_top = ui.min_rect().top();
            let pad = ((ui.available_width() - col_w) / 2.0).max(8.0);
            let mut action = None;
            ui.horizontal_top(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    ui.spacing_mut().item_spacing.y = size * 0.55;
                    ui.add_space(size);
                    let margin = vp.height().max(300.0);
                    for (i, b) in file.doc.blocks.iter().enumerate() {
                        let top = ui.cursor().top() - content_top;
                        layout.tops[i] = top;
                        let h = layout.heights[i];
                        // 화면 밖 블록은 높이만 차지하고 그리지 않음 (긴 문서도 가볍게)
                        if !full && (top + h < vp.min.y - margin || top > vp.max.y + margin) {
                            ui.allocate_space(egui::vec2(col_w, h));
                            continue;
                        }
                        rc.cur_match = cur.filter(|c| c.0 == i).map(|c| c.1);
                        let r = ui.vertical(|ui| render::block_ui(ui, b, &mut rc, i));
                        layout.heights[i] = r.response.rect.height();
                        if r.inner.is_some() {
                            action = r.inner;
                        }
                    }
                    // 마지막 줄도 화면 위쪽까지 올릴 수 있도록 여백
                    ui.add_space(vp.height() * 0.6);
                });
            });
            action
        });
        self.layout.valid = true;
        let offset = out.state.offset.y;
        self.viewport_h = out.inner_rect.height();
        self.content_h = out.content_size.y;
        self.doc_end = match (self.layout.tops.last(), self.layout.heights.last()) {
            (Some(t), Some(h)) => t + h + size,
            _ => 0.0,
        };
        let ctx = ui.ctx().clone();

        let file = self.file.as_ref().unwrap();
        if let Some(n) = self.pending_match.take() {
            // 폴더 검색 결과로 연 경우: 해당 일치 위치로 이동
            self.search.cur = n;
            if let Some(&(b, _)) = self.search.matches.get(n) {
                if let Some(t) = self.layout.tops.get(b) {
                    self.pending_offset = Some((t - self.viewport_h * 0.3).max(0.0));
                }
            }
            ctx.request_discard("search jump");
        } else if let Some(b) = self.pending_block.take() {
            if let Some(t) = self.layout.tops.get(b) {
                self.pending_offset = Some((t - 8.0).max(0.0));
            }
            ctx.request_discard("edit return");
        } else if let Some(h) = self.pending_heading.take() {
            match file.doc.find_heading(&h) {
                Some(b) => self.pending_offset = Some((self.layout.tops[b] - 8.0).max(0.0)),
                None => self.set_status(format!("헤딩을 찾을 수 없습니다: {h}")),
            }
            ctx.request_discard("jump");
        } else if let Some(a) = self.pending_restore.take() {
            let (i, f) = position::resolve(&file.doc, &a);
            if i < self.layout.tops.len() {
                let y = self.layout.tops[i] + f * self.layout.heights[i];
                self.pending_offset = Some(y);
                // 이번 프레임은 버리고 즉시 복원된 위치로 다시 그림 → 화면 깜빡임 없음
                ctx.request_discard("restore position");
            }
        } else if (offset - self.last_offset).abs() > 0.5 || self.cur_anchor.is_none() || full {
            let a = position::capture(&file.doc, &self.layout.tops, &self.layout.heights, offset);
            if self.cur_anchor.as_ref() != Some(&a) {
                self.cur_anchor = Some(a);
                self.remember_current();
            }
        }
        // 목차 고정 해제: 이동이 끝난 위치를 기억해 두었다가, 사용자가 스크롤하면 풀기
        match self.outline_pin {
            Some((b, None)) if self.pending_offset.is_none() => self.outline_pin = Some((b, Some(offset))),
            Some((_, Some(p))) if (offset - p).abs() > 1.0 => self.outline_pin = None,
            _ => {}
        }
        self.last_offset = offset;

        if let Some(b) = out.inner.as_deref().and_then(|l| l.strip_prefix(render::TASK_ACTION)).and_then(|n| n.parse::<usize>().ok()) {
            self.toggle_task(b);
            return;
        }
        if let Some(link) = out.inner {
            // Ctrl+클릭은 새 탭으로
            self.want_new_tab = ctx.input(|i| i.modifiers.command);
            self.follow_link(&ctx, &link);
            self.want_new_tab = false;
        }
    }
}

const TITLE_H: f32 = 40.0;

fn fmt_num(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 폴더 전체 검색 패널. 결과를 클릭하면 (파일, 몇 번째 일치)를 돌려준다
fn gsearch_ui(ui: &mut egui::Ui, gs: &mut crate::gsearch::GSearch, v: &Vault, th: &style::Palette) -> Option<(PathBuf, usize)> {
    let r = ui.add(egui::TextEdit::singleline(&mut gs.query).hint_text("🔍 폴더 전체에서 찾기").desired_width(f32::INFINITY));
    if gs.focus {
        r.request_focus();
        gs.focus = false;
    }
    if r.changed() {
        // 입력이 0.3초 멈추면 검색
        gs.due = Some(Instant::now() + Duration::from_millis(300));
    }
    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        gs.start(&v.root, &v.tree, ui.ctx());
    }
    ui.add_space(6.0);
    if gs.running.is_some() || gs.due.is_some() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(egui::RichText::new("찾는 중…").small().color(th.dim));
        });
    } else if !gs.done_query.is_empty() {
        let t = if gs.total == 0 { "결과 없음".to_string() } else { format!("{}개 파일에서 {}건", fmt_num(gs.files), fmt_num(gs.total)) };
        ui.label(egui::RichText::new(t).small().color(th.dim));
    } else {
        ui.label(egui::RichText::new("열린 폴더의 모든 .md 파일에서 찾습니다.\n결과를 클릭하면 그 위치로 이동합니다.\nCtrl+클릭은 새 탭으로 엽니다.").small().color(th.dim));
    }
    ui.add_space(4.0);
    let mut hit = None;
    let hl = if th.dark { th.brand.gamma_multiply(0.35) } else { th.hl };
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for f in &gs.results {
            let name = f.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let n = f.hits.len() + f.more;
            egui::CollapsingHeader::new(egui::RichText::new(format!("🗋 {name}  ({n})")).strong())
                .id_salt(("gs", &f.path))
                .default_open(true)
                .show(ui, |ui| {
                    ui.label(egui::RichText::new(&f.rel).small().color(th.dim));
                    for h in &f.hits {
                        let w = (ui.available_width() - 24.0).max(40.0);
                        let mut job = egui::text::LayoutJob::default();
                        job.wrap.max_width = w;
                        job.wrap.max_rows = 2;
                        job.wrap.overflow_character = Some('…');
                        let base = egui::TextFormat { font_id: egui::FontId::new(12.0, egui::FontFamily::Proportional), color: th.text, ..Default::default() };
                        let num = egui::TextFormat { color: th.dim, ..base.clone() };
                        let mark = egui::TextFormat { background: hl, color: th.strong, ..base.clone() };
                        job.append(&format!("{:>4}  ", h.line), 0.0, num);
                        job.append(&h.snippet[..h.at.0], 0.0, base.clone());
                        job.append(&h.snippet[h.at.0..h.at.1], 0.0, mark);
                        job.append(&h.snippet[h.at.1..], 0.0, base);
                        let galley = ui.fonts_mut(|fo| fo.layout_job(job));
                        let (resp, origin) = style::nav_item(ui, &galley, false, 0.0, th);
                        if ui.is_rect_visible(resp.rect) {
                            ui.painter().galley(origin, galley, th.text);
                        }
                        if resp.clicked() {
                            hit = Some((f.path.clone(), h.nth));
                        }
                    }
                    if f.more > 0 {
                        ui.label(egui::RichText::new(format!("… 외 {}건 (파일을 열어 Ctrl+F)", f.more)).small().color(th.dim));
                    }
                });
        }
    });
    hit
}

/// 트리의 파일 한 줄 (Fluent 2 내비게이션 항목 모양)
fn file_item(ui: &mut egui::Ui, name: &str, sel: bool, th: &style::Palette) -> egui::Response {
    let color = if sel { th.strong } else { ui.visuals().widgets.inactive.text_color() };
    let w = (ui.available_width() - 24.0).max(20.0);
    let galley = egui::WidgetText::from(format!("🗋 {name}")).into_galley(ui, Some(TextWrapMode::Truncate), w, egui::TextStyle::Button);
    let (resp, origin) = style::nav_item(ui, &galley, sel, 0.0, th);
    if ui.is_rect_visible(resp.rect) {
        ui.painter().galley(origin, galley, color);
    }
    resp
}

/// 검색어가 있을 때: 트리 대신 이름이 맞는 파일만 평평하게 보여줌
#[allow(clippy::too_many_arguments)]
fn flat_ui(ui: &mut egui::Ui, node: &Node, root: &Path, cur: Option<&Path>, filter: &str, n: &mut usize, out: &mut Option<PathBuf>, new_tab: &mut bool, th: &style::Palette) {
    for ch in &node.children {
        if ch.is_dir {
            flat_ui(ui, ch, root, cur, filter, n, out, new_tab, th);
        } else if ch.name.to_lowercase().contains(filter) {
            *n += 1;
            let folder = ch.path.parent().and_then(|p| p.strip_prefix(root).ok()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let r = file_item(ui, &ch.name, cur == Some(ch.path.as_path()), th);
            let r = if folder.is_empty() { r } else { r.on_hover_text(folder) };
            if r.clicked() || r.middle_clicked() {
                *out = Some(ch.path.clone());
                *new_tab = r.middle_clicked() || ui.input(|i| i.modifiers.command);
            }
        }
    }
}

fn tree_ui(ui: &mut egui::Ui, node: &Node, cur: Option<&Path>, reveal: bool, out: &mut Option<PathBuf>, new_tab: &mut bool, th: &style::Palette) {
    for ch in &node.children {
        if ch.is_dir {
            let contains = cur.is_some_and(|c| c.starts_with(&ch.path));
            // 파일을 새로 열면 그 파일이 들어 있는 폴더를 펼쳐서 보여줌
            let force = (reveal && contains).then_some(true);
            egui::CollapsingHeader::new(format!("🗀 {}", ch.name)).id_salt(&ch.path).default_open(contains).open(force).show(ui, |ui| tree_ui(ui, ch, cur, reveal, out, new_tab, th));
        } else {
            let sel = cur == Some(ch.path.as_path());
            let r = file_item(ui, &ch.name, sel, th);
            if sel {
                if reveal {
                    r.scroll_to_me(Some(egui::Align::Center));
                }
            }
            if r.clicked() || r.middle_clicked() {
                *out = Some(ch.path.clone());
                *new_tab = r.middle_clicked() || ui.input(|i| i.modifiers.command);
            }
        }
    }
}

impl eframe::App for App {
    /// 종료할 때 창 위치·읽던 위치 등 아직 저장 안 된 것을 바로 저장.
    /// Windows 는 egui 가 알려 주는 논리 좌표 대신 실제 창 위치(GetWindowRect)를 직접 읽음
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        #[cfg(windows)]
        {
            let h = self.snap.hwnd();
            if crate::winsnap::is_maximized(h) {
                self.saved.maximized = true;
            } else if let Some(r) = crate::winsnap::window_rect(h) {
                self.saved.maximized = false;
                self.saved.win_rect = Some(r);
            }
        }
        self.remember_current();
        self.saved.save();
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // 성능 측정용: MDV_PERF 환경 변수가 있으면 화면 한 장 만드는 시간을 출력
        if std::env::var_os("MDV_PERF").is_some() {
            let t = Instant::now();
            self.frame(ctx, frame);
            eprintln!("PERF {} {:.3}", if self.editor.is_some() { "edit" } else { "view" }, t.elapsed().as_secs_f64() * 1000.0);
        } else {
            self.frame(ctx, frame);
        }
    }
}

impl App {
    fn frame(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.font_calib {
            // 보정 없는 글꼴로 기준선 측정 → 보정값을 넣어 다시 설치. 이번 화면은 버리고 바로 다시 그림
            self.font_calib = false;
            let t = crate::fonts::measure(ctx);
            self.fonts_ok = crate::fonts::install(ctx, self.saved.font, t);
            self.layout.key.0 = u64::MAX;
            ctx.request_discard("font calibration");
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.editor.as_ref().is_some_and(|e| e.dirty()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Some(Pending::Exit);
        }
        self.handle_events(ctx);
        #[cfg(windows)]
        self.snap.tick(ctx);
        #[cfg(windows)]
        self.display.tick(self.snap.hwnd(), ctx);
        self.shortcuts(ctx);
        self.top_bar(ctx);
        self.tab_bar(ctx);
        self.status_bar(ctx);
        self.tree_panel(ctx);
        self.outline_panel(ctx);
        self.central(ctx);
        self.window_frame(ctx);
        self.color_window(ctx);
        self.poll_name_find(ctx);
        self.update_tick(ctx);
        self.update_window(ctx);
        self.confirm_ui(ctx);
    }

    fn update_source(&self) -> String {
        let s = self.saved.update_source.trim();
        if s.is_empty() { crate::update::DEFAULT_SOURCE.to_string() } else { s.to_string() }
    }

    fn start_update_check(&mut self, ctx: &egui::Context, manual: bool) {
        if self.upd.rx.is_some() {
            return;
        }
        self.upd.manual = manual;
        self.upd.err = None;
        self.upd.next_check = Instant::now() + Duration::from_secs(24 * 3600);
        self.upd.rx = Some(crate::update::check(self.update_source(), ctx.clone()));
        if manual {
            self.set_status("새 버전 확인 중…");
        }
    }

    /// 자동 확인 시각 처리 + 백그라운드 결과 받기
    fn update_tick(&mut self, ctx: &egui::Context) {
        use crate::update::Msg;
        let now = Instant::now();
        if self.saved.update_auto && self.upd.rx.is_none() && self.upd.progress.is_none() {
            if now >= self.upd.next_check {
                self.start_update_check(ctx, false);
            } else {
                ctx.request_repaint_after(self.upd.next_check - now);
            }
        }
        let Some(rx) = &self.upd.rx else { return };
        let Ok(msg) = rx.try_recv() else {
            if self.upd.progress.is_some() {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            return;
        };
        self.upd.rx = None;
        match msg {
            Msg::Checked(Ok(Some(info))) => {
                if self.upd.manual || info.version != self.saved.update_skip {
                    self.upd.show = true;
                }
                if self.upd.manual {
                    self.status = None;
                }
                self.upd.info = Some(info);
            }
            Msg::Checked(Ok(None)) => {
                self.upd.info = None;
                if self.upd.manual {
                    self.set_status(format!("최신 버전을 쓰고 있습니다 (v{})", crate::update::CURRENT));
                }
            }
            Msg::Checked(Err(e)) => {
                // 자동 확인 실패(인터넷 끊김 등)는 조용히 넘어가고 설정 메뉴에만 표시
                if self.upd.manual {
                    self.set_status(format!("업데이트 확인 실패: {e}"));
                }
                self.upd.err = Some(e);
            }
            Msg::Downloaded(Ok(path)) => {
                self.upd.progress = None;
                // 설치 프로그램이 이 창을 닫기 전에 읽던 위치·창 위치를 먼저 저장
                eframe::App::on_exit(self, None);
                match crate::update::run_installer(&path, self.upd.installed()) {
                    Ok(()) => {
                        self.allow_close = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(e) => self.upd.err = Some(e),
                }
            }
            Msg::Downloaded(Err(e)) => {
                self.upd.progress = None;
                self.upd.err = Some(e);
            }
        }
    }

    /// 새 버전 알림 창 (오른쪽 아래)
    fn update_window(&mut self, ctx: &egui::Context) {
        if !self.upd.show {
            return;
        }
        let Some(info) = self.upd.info.clone() else {
            self.upd.show = false;
            return;
        };
        let mut open = true;
        let mut act = 0;
        let installed = self.upd.installed();
        egui::Window::new("새 버전이 있습니다")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-18.0, -40.0))
            .show(ctx, |ui| {
                ui.set_width(320.0);
                ui.label(egui::RichText::new(format!("DAKSLE MD Reader v{}", info.version)).strong().size(16.0));
                ui.label(egui::RichText::new(format!("지금 쓰는 버전: v{}", crate::update::CURRENT)).small().weak());
                if !info.notes.trim().is_empty() {
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                        ui.label(info.notes.trim());
                    });
                }
                ui.add_space(8.0);
                if let Some(p) = &self.upd.progress {
                    let v = p.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0;
                    ui.add(egui::ProgressBar::new(v).show_percentage().text(if v <= 0.0 { "내려받는 중…".into() } else { format!("내려받는 중… {:.0}%", v * 100.0) }));
                    ui.label(egui::RichText::new(if installed { "다 받으면 창이 닫히고, 설치 후 자동으로 다시 열립니다" } else { "다 받으면 창이 닫히고 설치 화면이 열립니다" }).small().weak());
                    return;
                }
                if !installed {
                    ui.label(egui::RichText::new("지금은 설치 없이(zip) 쓰고 있습니다. '지금 업데이트'를 누르면 설치 화면이 열리고, 설치 후에는 시작 메뉴의 DAKSLE MD Reader를 쓰시면 됩니다. 지금 쓰는 zip 폴더의 파일은 지워도 됩니다.").small().color(self.theme.dim));
                    ui.add_space(4.0);
                }
                if let Some(e) = &self.upd.err {
                    ui.label(egui::RichText::new(e).color(egui::Color32::from_rgb(230, 90, 80)));
                    ui.add_space(4.0);
                }
                ui.horizontal(|ui| {
                    let b = self.theme.brand;
                    let fg = if b.r() as u32 + b.g() as u32 + b.b() as u32 > 380 { egui::Color32::from_rgb(20, 20, 24) } else { egui::Color32::WHITE };
                    if ui.add(egui::Button::new(egui::RichText::new("지금 업데이트").strong().color(fg)).fill(b).min_size(egui::vec2(96.0, 30.0))).on_hover_text("내려받아 설치하고 다시 실행합니다 (설정·읽던 위치는 그대로)").clicked() {
                        act = 1;
                    }
                    if ui.add(egui::Button::new("나중에").min_size(egui::vec2(64.0, 30.0))).clicked() {
                        act = 2;
                    }
                    if ui.add(egui::Button::new("이 버전 건너뛰기").min_size(egui::vec2(64.0, 30.0))).on_hover_text("다음 새 버전이 나올 때까지 알리지 않습니다").clicked() {
                        act = 3;
                    }
                });
            });
        if !open {
            act = 2;
        }
        match act {
            1 => {
                if self.editor.as_ref().is_some_and(|e| e.dirty()) {
                    self.upd.err = Some("편집 중인 내용을 먼저 저장해 주세요 (Ctrl+S)".into());
                } else {
                    self.upd.err = None;
                    let (rx, prog) = crate::update::download(info, ctx.clone());
                    self.upd.rx = Some(rx);
                    self.upd.progress = Some(prog);
                }
            }
            2 => self.upd.show = false,
            3 => {
                self.saved.update_skip = info.version;
                self.upd.show = false;
                self.mark_dirty();
            }
            _ => {}
        }
    }
}

/// 자동 숨김으로 숨어 있는 사이드바 자리에 얇은 표시 (마우스를 대면 나온다는 힌트)
fn edge_hint(ctx: &egui::Context, area: egui::Rect, left: bool, th: &style::Palette) {
    let x = if left { area.left() + 1.0 } else { area.right() - 1.0 };
    let c = area.center().y;
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new(("edge_hint", left))));
    p.line_segment([egui::pos2(x, c - 24.0), egui::pos2(x, c + 24.0)], egui::Stroke::new(2.0_f32, th.brand.gamma_multiply(0.45)));
}
