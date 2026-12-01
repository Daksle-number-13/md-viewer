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
    reveal: bool,
    ipc: Option<Receiver<Option<PathBuf>>>,
    tree_filter: String,
    content_h: f32,
    doc_end: f32,
    logo: Option<egui::TextureHandle>,
    fullscreen: bool,
    #[cfg(windows)]
    snap: crate::winsnap::Snap,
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
        let ctx = &cc.egui_ctx;
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let theme = style::palette(saved.theme).clone();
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
            reveal: true,
            ipc: crate::ipc::listen(ctx.clone()),
            tree_filter: String::new(),
            content_h: 0.0,
            doc_end: 0.0,
            logo: image::load_from_memory(include_bytes!("../assets/icon64.png")).ok().map(|i| {
                let i = i.into_rgba8();
                let ci = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i);
                ctx.load_texture("logo", ci, egui::TextureOptions::LINEAR)
            }),
            fullscreen: false,
            #[cfg(windows)]
            snap: {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                let h = cc.window_handle().ok().and_then(|w| match w.as_raw() {
                    RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
                    _ => None,
                });
                crate::winsnap::Snap::new(h.unwrap_or(0))
            },
        };
        match arg {
            Some(p) if p.is_dir() => app.open_vault(ctx, &p),
            Some(p) => app.open_file(ctx, &p, None),
            None => {
                if let Some(v) = app.saved.vault.clone().map(PathBuf::from).filter(|p| p.is_dir()) {
                    app.open_vault(ctx, &v);
                }
                if let Some(f) = app.saved.last_file.clone().map(PathBuf::from).filter(|p| p.is_file()) {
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
        let dir = clean(dir);
        self.vault = Some(Vault::scan(&dir));
        self.saved.vault = Some(dir.to_string_lossy().into_owned());
        self.saved.show_tree = true;
        self.mark_dirty();
        self.rebuild_watch(ctx);
    }

    pub fn open_file(&mut self, ctx: &egui::Context, path: &Path, heading: Option<String>) {
        let path = clean(path);
        let text = match read_text(&path) {
            Ok(t) => t,
            Err(e) => {
                self.set_status(format!("파일을 열 수 없습니다: {e}"));
                return;
            }
        };
        self.remember_current();
        // 열린 폴더 밖의 파일이면, 그 파일이 있는 폴더를 트리로 사용
        let inside = self.vault.as_ref().is_some_and(|v| path.starts_with(&v.root));
        if !inside {
            if let Some(parent) = path.parent() {
                let saved_v = self.saved.vault.clone().map(PathBuf::from);
                match saved_v.filter(|v| path.starts_with(v) && v.is_dir()) {
                    Some(v) => self.vault = Some(Vault::scan(&v)),
                    None => {
                        self.vault = Some(Vault::scan(parent));
                        self.saved.vault = Some(parent.to_string_lossy().into_owned());
                    }
                }
            }
        }
        let key = key_of(&path);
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
        self.file = Some(Loaded { path, key, doc, hash: markdown::fnv1a(text.as_bytes()), chars: text.chars().filter(|c| !c.is_whitespace()).count() });
        self.reload_due = None;
        self.reveal = true;
        self.refresh_search(false);
        self.mark_dirty();
        self.rebuild_watch(ctx);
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
        if self.pending_restore.is_none() {
            self.pending_restore = self.cur_anchor.clone();
        }
        let f = self.file.as_mut().unwrap();
        f.doc = markdown::parse(&text);
        f.hash = h;
        f.chars = text.chars().filter(|c| !c.is_whitespace()).count();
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
        if let Some(t) = self.layout.tops.get(b) {
            self.pending_offset = Some((t - 8.0).max(0.0));
        }
    }

    fn follow_link(&mut self, ctx: &egui::Context, link: &str) {
        let from = self.file.as_ref().map(|f| f.path.clone());
        if let Some(w) = link.strip_prefix("wiki:") {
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
            match self.vault.as_ref().and_then(|v| v.resolve_note(name, from.as_deref())) {
                Some(p) => self.open_file(ctx, &p, head),
                None => self.set_status(format!("문서를 찾을 수 없습니다: {name}")),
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
            ctx.open_url(egui::OpenUrl::new_tab(format!("file:///{}", p.to_string_lossy().replace('\\', "/"))));
        } else {
            self.set_status(format!("링크 대상을 찾을 수 없습니다: {rel}"));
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

    fn set_theme(&mut self, ctx: &egui::Context, idx: u8) {
        let p = style::palette(idx).clone();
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
                self.open_file(ctx, &p, None);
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
                self.open_file(ctx, &p, None);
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
                Some(p) => self.open_file(ctx, &p, None),
                None => {}
            }
        }

        // 창 크기/위치/최대화 상태 기억 (최대화·전체화면 중에는 크기를 덮어쓰지 않음)
        let (inner, outer, maxed, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.outer_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false))
        });
        if !minimized && !self.fullscreen {
            if maxed != self.saved.maximized {
                self.saved.maximized = maxed;
                self.mark_dirty();
            }
            if !maxed {
                if let Some(r) = inner {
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
        let typing = ctx.memory(|m| m.focused().is_some());
        let (tb, tl, f11) = ctx.input_mut(|i| (i.consume_key(Modifiers::COMMAND, Key::B), i.consume_key(Modifiers::COMMAND, Key::L), i.consume_key(Modifiers::NONE, Key::F11)));
        if tb {
            self.saved.show_tree ^= true;
            self.mark_dirty();
        }
        if tl {
            self.saved.show_outline ^= true;
            self.mark_dirty();
        }
        if f11 {
            self.toggle_fullscreen(ctx);
        }
        let (open, folder, find, zin, zout, z0, f3, sf3, esc, zd) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::O),
                i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::O),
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
        } else if esc && self.fullscreen {
            self.toggle_fullscreen(ctx);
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
            let bg = if kind == 2 { egui::Color32::from_rgb(232, 17, 35) } else { style::mix(th.bar, th.strong, 0.12) };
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
                    self.saved.show_tree ^= true;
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
                        self.saved.show_outline ^= true;
                        self.mark_dirty();
                    }
                    self.settings_menu(ui, ctx);
                    let next = if dark { self.saved.light_theme } else { self.saved.dark_theme };
                    let tip = format!("{} 테마로 전환", style::palette(next).name);
                    if Self::icon_btn(ui, if dark { "☀" } else { "🌙" }, false, &tip).clicked() {
                        self.set_theme(ctx, next);
                    }
                    if Self::icon_btn(ui, "⛶", self.fullscreen, "전체 화면 (F11)").clicked() {
                        self.toggle_fullscreen(ctx);
                    }
                    if Self::icon_btn(ui, "🔍", self.search.open, "찾기 (Ctrl+F)").clicked() {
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
        })
        .response
        .on_hover_text("설정");
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen ^= true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::new().fill(self.theme.bar).inner_margin(egui::Margin::symmetric(10, 3));
        egui::TopBottomPanel::bottom("status").frame(frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.style_mut().override_text_style = Some(egui::TextStyle::Small);
                let dim = self.theme.dim;
                if let Some((s, _)) = &self.status {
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
                        ui.label(egui::RichText::new(format!("{} 자", fmt_num(f.chars))).color(dim));
                        ui.separator();
                        ui.label(egui::RichText::new(format!("{:.0}%", self.saved.zoom * 100.0)).color(dim)).on_hover_text("글자 크기 (Ctrl + 휠)");
                    }
                });
            });
        });
    }

    fn tree_panel(&mut self, ctx: &egui::Context) {
        if !self.saved.show_tree {
            return;
        }
        let mut clicked = None;
        let frame = egui::Frame::new().fill(self.theme.side).inner_margin(egui::Margin::symmetric(10, 10));
        let r = egui::SidePanel::left("tree").resizable(true).default_width(self.saved.tree_w).width_range(160.0..=600.0).frame(frame).show(ctx, |ui| {
            ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
            match &self.vault {
                Some(v) => {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("🗀  {}", v.tree.name)).strong()).on_hover_text(v.root.to_string_lossy());
                    });
                    ui.add_space(4.0);
                    ui.add(egui::TextEdit::singleline(&mut self.tree_filter).hint_text("🔍 파일 이름 검색").desired_width(f32::INFINITY));
                    ui.add_space(4.0);
                    let cur = self.file.as_ref().map(|f| f.path.as_path());
                    let filter = self.tree_filter.trim().to_lowercase();
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        if filter.is_empty() {
                            tree_ui(ui, &v.tree, cur, self.reveal, &mut clicked);
                        } else {
                            let mut n = 0;
                            flat_ui(ui, &v.tree, &v.root, cur, &filter, &mut n, &mut clicked);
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
        let w = r.response.rect.width().round();
        if (w - self.saved.tree_w).abs() > 1.0 {
            self.saved.tree_w = w;
            self.mark_dirty();
        }
        self.reveal = false;
        match clicked {
            Some(p) if p.as_os_str().is_empty() => self.pick_folder(ctx),
            Some(p) => self.open_file(ctx, &p, None),
            None => {}
        }
    }

    fn outline_panel(&mut self, ctx: &egui::Context) {
        if !self.saved.show_outline {
            return;
        }
        let Some(f) = &self.file else { return };
        let accent = self.theme.accent;
        let cur_block = self.cur_anchor.as_ref().map(|a| a.block).unwrap_or(0);
        let cur_h = f.doc.headings.iter().rposition(|h| h.block <= cur_block);
        let min_level = f.doc.headings.iter().map(|h| h.level).min().unwrap_or(1);
        let mut jump = None;
        let frame = egui::Frame::new().fill(self.theme.side).inner_margin(egui::Margin::symmetric(10, 10));
        let r = egui::SidePanel::right("outline").resizable(true).default_width(self.saved.outline_w).width_range(160.0..=500.0).frame(frame).show(ctx, |ui| {
            ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
            ui.label(egui::RichText::new("목차").strong());
            ui.add_space(6.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if f.doc.headings.is_empty() {
                    ui.label(egui::RichText::new("헤딩이 없습니다").weak());
                }
                for (k, h) in f.doc.headings.iter().enumerate() {
                    let sel = cur_h == Some(k);
                    ui.horizontal(|ui| {
                        ui.add_space((h.level - min_level) as f32 * 14.0);
                        // 이모지를 컬러 그림으로 보여주기 위해 글자 배치를 직접 만든다
                        let color = if sel {
                            accent
                        } else if h.level == min_level {
                            self.theme.strong
                        } else {
                            ui.visuals().widgets.inactive.text_color()
                        };
                        let font = egui::TextStyle::Button.resolve(ui.style());
                        let tf = egui::TextFormat { font_id: font, color, ..Default::default() };
                        let mut job = egui::text::LayoutJob::default();
                        let pad = ui.spacing().button_padding;
                        job.wrap.max_width = (ui.available_width() - pad.x * 2.0).max(20.0);
                        job.wrap.max_rows = 1;
                        job.wrap.break_anywhere = true;
                        job.wrap.overflow_character = Some('…');
                        let mut emojis = vec![];
                        crate::render::append_with_emoji(&mut job, &h.text, &tf, &self.theme, &mut emojis);
                        let galley = ui.fonts_mut(|f| f.layout_job(job));
                        // 버튼을 직접 그린다: 글자 위치를 정확히 알아야 이모지 그림을 제자리에 얹을 수 있음
                        let size = galley.size() + pad * 2.0;
                        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
                        if ui.is_rect_visible(rect) {
                            let vis = ui.style().interact_selectable(&resp, sel);
                            if resp.hovered() {
                                ui.painter().rect_filled(rect, vis.corner_radius, vis.weak_bg_fill);
                            }
                            let origin = rect.min + pad;
                            ui.painter().galley(origin, galley.clone(), color);
                            crate::render::paint_emojis(ui, &galley, origin, &emojis, &mut self.images);
                        }
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if sel {
                            let rr = resp.rect;
                            ui.painter().vline(rr.left() - 5.0, rr.y_range(), egui::Stroke::new(3.0_f32, self.theme.brand));
                        }
                        if resp.clicked() {
                            jump = Some(h.block);
                        }
                    });
                }
            });
        });
        let w = r.response.rect.width().round();
        if (w - self.saved.outline_w).abs() > 1.0 {
            self.saved.outline_w = w;
            self.mark_dirty();
        }
        if let Some(b) = jump {
            self.jump_to_block(b);
        }
    }

    fn search_bar(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut step = None;
        egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(8.0).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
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
            if self.file.is_some() && self.doc_end > self.viewport_h + 1.0 {
                let r = ui.max_rect();
                let pct = (self.last_offset / (self.doc_end - self.viewport_h).max(1.0)).clamp(0.0, 1.0);
                let bar = egui::Rect::from_min_size(egui::pos2(r.left(), r.top() - 6.0), egui::vec2(r.width() * pct, 2.5));
                ui.painter().rect_filled(bar, 0.0, self.theme.brand);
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
        if let Some(h) = self.pending_heading.take() {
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
        self.last_offset = offset;

        if let Some(link) = out.inner {
            self.follow_link(&ctx, &link);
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

/// 검색어가 있을 때: 트리 대신 이름이 맞는 파일만 평평하게 보여줌
fn flat_ui(ui: &mut egui::Ui, node: &Node, root: &Path, cur: Option<&Path>, filter: &str, n: &mut usize, out: &mut Option<PathBuf>) {
    for ch in &node.children {
        if ch.is_dir {
            flat_ui(ui, ch, root, cur, filter, n, out);
        } else if ch.name.to_lowercase().contains(filter) {
            *n += 1;
            let folder = ch.path.parent().and_then(|p| p.strip_prefix(root).ok()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let r = ui.selectable_label(cur == Some(ch.path.as_path()), format!("🗋 {}", ch.name));
            let r = if folder.is_empty() { r } else { r.on_hover_text(folder) };
            if r.clicked() {
                *out = Some(ch.path.clone());
            }
        }
    }
}

fn tree_ui(ui: &mut egui::Ui, node: &Node, cur: Option<&Path>, reveal: bool, out: &mut Option<PathBuf>) {
    for ch in &node.children {
        if ch.is_dir {
            let contains = cur.is_some_and(|c| c.starts_with(&ch.path));
            // 파일을 새로 열면 그 파일이 들어 있는 폴더를 펼쳐서 보여줌
            let force = (reveal && contains).then_some(true);
            egui::CollapsingHeader::new(format!("🗀 {}", ch.name)).id_salt(&ch.path).default_open(contains).open(force).show(ui, |ui| tree_ui(ui, ch, cur, reveal, out));
        } else {
            let sel = cur == Some(ch.path.as_path());
            let r = ui.selectable_label(sel, format!("🗋 {}", ch.name));
            if sel {
                let rr = r.rect;
                ui.painter().vline(rr.left() - 4.0, rr.y_range().shrink(3.0), egui::Stroke::new(3.0_f32, ui.visuals().warn_fg_color));
                if reveal {
                    r.scroll_to_me(Some(egui::Align::Center));
                }
            }
            if r.clicked() {
                *out = Some(ch.path.clone());
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.font_calib {
            // 보정 없는 글꼴로 기준선 측정 → 보정값을 넣어 다시 설치. 이번 화면은 버리고 바로 다시 그림
            self.font_calib = false;
            let t = crate::fonts::measure(ctx);
            self.fonts_ok = crate::fonts::install(ctx, self.saved.font, t);
            self.layout.key.0 = u64::MAX;
            ctx.request_discard("font calibration");
        }
        self.handle_events(ctx);
        #[cfg(windows)]
        self.snap.tick(ctx);
        self.shortcuts(ctx);
        self.top_bar(ctx);
        self.status_bar(ctx);
        self.tree_panel(ctx);
        self.outline_panel(ctx);
        self.central(ctx);
        self.window_frame(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.remember_current();
        self.saved.save();
    }
}
