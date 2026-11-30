//! 단일 창 실행: 이미 뷰어가 떠 있으면 새 창을 만들지 않고 기존 창에서 파일을 연다.
//! (내 PC 안에서만 통하는 127.0.0.1 로컬 연결 사용, 외부 네트워크와 무관)

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

const ADDR: &str = "127.0.0.1:47391";
const HELLO: &str = "MDVIEWER1";

/// 기존 창에 경로를 넘긴다. 성공하면 true (이 프로세스는 종료하면 됨)
pub fn send_to_running(path: Option<&Path>) -> bool {
    let addr: SocketAddr = ADDR.parse().unwrap();
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_millis(800)));
    let p = path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    if s.write_all(format!("{HELLO}\n{p}\n").as_bytes()).is_err() {
        return false;
    }
    let _ = s.shutdown(std::net::Shutdown::Write);
    let mut reply = String::new();
    let _ = s.read_to_string(&mut reply);
    reply.trim() == "OK"
}

/// 다른 실행에서 넘어온 경로를 받는다. (빈 경로 = 창만 앞으로)
pub fn listen(ctx: eframe::egui::Context) -> Option<Receiver<Option<PathBuf>>> {
    let l = TcpListener::bind(ADDR).ok()?;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let _ = s.set_read_timeout(Some(Duration::from_millis(800)));
            let mut r = BufReader::new(&s);
            let mut hello = String::new();
            let mut path = String::new();
            if r.read_line(&mut hello).is_err() || hello.trim() != HELLO {
                continue;
            }
            let _ = r.read_line(&mut path);
            let _ = (&s).write_all(b"OK\n");
            let p = path.trim();
            if tx.send((!p.is_empty()).then(|| PathBuf::from(p))).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    Some(rx)
}
