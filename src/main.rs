// 릴리스 빌드에서는 검은 콘솔 창을 띄우지 않음
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod assoc;
mod ipc;
mod markdown;
mod position;
mod render;
mod state;
mod style;
mod vault;
mod watcher;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use std::path::PathBuf;
use std::sync::Arc;

fn font_dirs() -> Vec<PathBuf> {
    let mut v = vec![];
    if let Some(w) = std::env::var_os("WINDIR") {
        v.push(PathBuf::from(w).join("Fonts"));
    }
    v.push(PathBuf::from(r"C:\Windows\Fonts"));
    v.push(PathBuf::from("/usr/share/fonts/truetype/nanum"));
    v.push(PathBuf::from("/usr/share/fonts/opentype/noto"));
    v
}

fn load_font(names: &[&str]) -> Option<Vec<u8>> {
    for d in font_dirs() {
        for n in names {
            if let Ok(b) = std::fs::read(d.join(n)) {
                return Some(b);
            }
        }
    }
    None
}

/// 시스템에 설치된 한글 글꼴(맑은 고딕)을 사용 → 실행 파일에 글꼴을 넣지 않아 용량이 작음
fn setup_fonts(ctx: &egui::Context) -> bool {
    let mut fonts = FontDefinitions::default();
    let base_prop = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut ok = false;
    let mut bold = base_prop.clone();
    if let Some(b) = load_font(&["malgun.ttf", "NanumGothic.ttf"]) {
        fonts.font_data.insert("kr".into(), Arc::new(FontData::from_owned(b)));
        fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "kr".into());
        fonts.families.get_mut(&FontFamily::Monospace).unwrap().push("kr".into());
        bold.insert(0, "kr".into());
        ok = true;
    }
    if let Some(b) = load_font(&["malgunbd.ttf", "NanumGothicBold.ttf"]) {
        fonts.font_data.insert("kr_bold".into(), Arc::new(FontData::from_owned(b)));
        bold.insert(0, "kr_bold".into());
    }
    if let Some(b) = load_font(&["consola.ttf"]) {
        fonts.font_data.insert("mono".into(), Arc::new(FontData::from_owned(b)));
        fonts.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, "mono".into());
    }
    fonts.families.insert(render::bold_family(), bold);
    ctx.set_fonts(fonts);
    ok
}

fn main() -> eframe::Result<()> {
    let arg = std::env::args_os().nth(1).filter(|a| !a.is_empty()).map(PathBuf::from);
    // 이미 실행 중인 뷰어가 있으면 그 창에서 열고 종료 (창이 여러 개 뜨지 않음)
    let abs = arg.as_ref().map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()));
    if ipc::send_to_running(abs.as_deref()) {
        return Ok(());
    }
    let saved = state::Saved::load();
    let size = saved.window.unwrap_or([1200.0, 850.0]);
    let icon = image::load_from_memory(include_bytes!("../assets/icon64.png")).ok().map(|i| {
        let i = i.into_rgba8();
        egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
    });
    let mut vb = egui::ViewportBuilder::default()
        .with_title("MD Viewer")
        .with_inner_size(size)
        .with_min_inner_size([480.0, 320.0])
        .with_drag_and_drop(true)
        .with_decorations(false) // 테마에 맞춘 자체 제목 표시줄 사용
        .with_maximized(saved.maximized);
    if let Some(icon) = icon {
        vb = vb.with_icon(icon);
    }
    // 저장된 위치가 화면 밖으로 크게 벗어나지 않았을 때만 복원
    if let Some([x, y]) = saved.pos {
        if (-200.0..8000.0).contains(&x) && (-50.0..5000.0).contains(&y) {
            vb = vb.with_position([x, y]);
        }
    }
    let opts = eframe::NativeOptions {
        viewport: vb,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "MD Viewer",
        opts,
        Box::new(move |cc| {
            let fonts_ok = setup_fonts(&cc.egui_ctx);
            Ok(Box::new(app::App::new(cc, saved, fonts_ok, arg)))
        }),
    )
}
