//! 파일 변경 감시. 이벤트가 올 때만 화면을 깨우므로 평소 CPU 사용량은 0 에 가깝다.

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

pub struct Watch {
    _w: RecommendedWatcher,
    pub rx: Receiver<Event>,
    pub roots: Vec<PathBuf>,
}

impl Watch {
    pub fn new(ctx: eframe::egui::Context, roots: Vec<(PathBuf, bool)>) -> Option<Watch> {
        let (tx, rx) = channel();
        let mut w = notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(ev) = res {
                if matches!(ev.kind, EventKind::Access(_)) {
                    return;
                }
                if tx.send(ev).is_ok() {
                    ctx.request_repaint();
                }
            }
        })
        .ok()?;
        let mut ok = vec![];
        for (p, recursive) in roots {
            let mode = if recursive { RecursiveMode::Recursive } else { RecursiveMode::NonRecursive };
            if w.watch(&p, mode).is_ok() {
                ok.push(p);
            }
        }
        Some(Watch { _w: w, rx, roots: ok })
    }
}
