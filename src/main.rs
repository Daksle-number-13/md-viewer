// 릴리스 빌드에서는 검은 콘솔 창을 띄우지 않음
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod assoc;
mod autostart;
mod editor;
mod emoji_data;
mod fonts;
mod gsearch;
mod ipc;
mod markdown;
mod position;
mod render;
mod shell;
mod state;
mod style;
mod tasks;
mod update;
mod vault;
mod watcher;
#[cfg(windows)]
mod winsnap;

use eframe::egui;
use std::path::PathBuf;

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
        .with_title("DAKSLE MD Reader")
        .with_inner_size(size)
        .with_min_inner_size([480.0, 320.0])
        .with_drag_and_drop(true)
        .with_decorations(false) // 테마에 맞춘 자체 제목 표시줄 사용
        // Windows 는 창이 만들어진 뒤 실제 픽셀 위치로 복원하고 최대화함 (App::new)
        .with_maximized(saved.maximized && !(cfg!(windows) && saved.win_rect.is_some()));
    if let Some(icon) = icon {
        vb = vb.with_icon(icon);
    }
    // 저장된 위치가 화면 밖으로 크게 벗어나지 않았을 때만 복원
    if cfg!(windows) && saved.win_rect.is_some() {
        // Windows 는 App::new 에서 실제 픽셀 위치로 옮김 (eframe 은 첫 화면을 그린 뒤 창을 보여 주므로 깜빡임 없음).
        // egui 의 위치 값은 배율(125%·150%)로 나눈 논리 좌표라, 모니터마다 배율이 다르면 엉뚱한 곳에 복원되던 문제가 있었음
    } else if let Some([x, y]) = saved.pos {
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
        "DAKSLE MD Reader",
        opts,
        Box::new(move |cc| {
            // 보정 없이 먼저 설치하고, 첫 화면에서 기준선을 측정해 다시 설치함 (app.rs)
            let fonts_ok = fonts::install(&cc.egui_ctx, saved.font, fonts::Tweaks::default());
            Ok(Box::new(app::App::new(cc, saved, fonts_ok, arg)))
        }),
    )
}
