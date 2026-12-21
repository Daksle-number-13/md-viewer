//! Win+방향키 창 이동(스냅) 보정 (Windows 전용).
//!
//! 자체 제목 표시줄을 쓰려고 기본 창 테두리를 없앤 창은 PC 환경에 따라 Windows 의 Win+방향키 스냅이
//! 동작하지 않을 수 있다. 그래서 Win+방향키가 이 창으로 들어왔는데 잠시 뒤에도 창이 그대로면
//! (= Windows 가 처리하지 않았으면) 직접 같은 동작을 한다.
//!   Win+← / Win+→ : 화면 왼쪽/오른쪽 절반 (이미 그쪽 절반이면 옆 모니터로)
//!   Win+↑ : 최대화          Win+↓ : 최대화·절반이면 원래 크기로, 아니면 최소화

use eframe::egui;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_LWIN, VK_RWIN};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsZoomed, SetWindowPos, ShowWindow, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SWP_NOACTIVATE, SWP_NOZORDER};
use windows_sys::Win32::Foundation::POINT;

#[derive(Clone, Copy, PartialEq)]
enum Dir {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Default)]
pub struct Snap {
    hwnd: isize,
    pending: Option<(Dir, RECT, bool, Instant)>,
    /// 절반으로 붙이기 전의 창 위치 (Win+↓ 로 되돌릴 때 사용)
    before: Option<RECT>,
    /// 지금 붙어 있는 쪽 (직접 붙인 경우만)
    side: Option<(Dir, RECT)>,
}

fn same(a: &RECT, b: &RECT) -> bool {
    a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom
}

impl Snap {
    pub fn new(hwnd: isize) -> Self {
        Snap { hwnd, ..Default::default() }
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    fn h(&self) -> HWND {
        self.hwnd as HWND
    }

    fn rect(&self) -> RECT {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe { GetWindowRect(self.h(), &mut r) };
        r
    }

    fn zoomed(&self) -> bool {
        unsafe { IsZoomed(self.h()) != 0 }
    }

    fn work_area(&self, monitor: *mut core::ffi::c_void) -> Option<RECT> {
        let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        (unsafe { GetMonitorInfoW(monitor as _, &mut mi) } != 0).then_some(mi.rcWork)
    }

    fn place(&self, r: RECT) {
        unsafe {
            if IsZoomed(self.h()) != 0 {
                ShowWindow(self.h(), SW_RESTORE);
            }
            SetWindowPos(self.h(), std::ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    /// 매 프레임 호출
    pub fn tick(&mut self, ctx: &egui::Context) {
        if self.hwnd == 0 {
            return;
        }
        let win = unsafe { (GetKeyState(VK_LWIN as i32) as u16 & 0x8000) != 0 || (GetKeyState(VK_RWIN as i32) as u16 & 0x8000) != 0 };
        if win {
            let dir = ctx.input(|i| {
                [(egui::Key::ArrowLeft, Dir::Left), (egui::Key::ArrowRight, Dir::Right), (egui::Key::ArrowUp, Dir::Up), (egui::Key::ArrowDown, Dir::Down)]
                    .into_iter()
                    .find(|(k, _)| i.key_pressed(*k))
                    .map(|(_, d)| d)
            });
            if let Some(d) = dir {
                self.pending = Some((d, self.rect(), self.zoomed(), Instant::now()));
            }
        }
        let Some((d, r0, z0, at)) = self.pending else { return };
        // Windows 가 직접 처리할 시간을 준다
        if at.elapsed() < Duration::from_millis(220) {
            ctx.request_repaint_after(Duration::from_millis(60));
            return;
        }
        self.pending = None;
        if !same(&self.rect(), &r0) || self.zoomed() != z0 {
            // Windows 가 이미 옮겼음: 직접 붙인 기록은 지움
            self.side = None;
            return;
        }
        self.act(d);
    }

    fn act(&mut self, d: Dir) {
        let mon = unsafe { MonitorFromWindow(self.h(), MONITOR_DEFAULTTONEAREST) };
        let Some(wa) = self.work_area(mon) else { return };
        let cur = self.rect();
        match d {
            Dir::Up => unsafe {
                if self.side.is_none() && !self.zoomed() {
                    self.before = Some(cur);
                }
                self.side = None;
                ShowWindow(self.h(), SW_MAXIMIZE);
            },
            Dir::Down => {
                if self.zoomed() {
                    unsafe { ShowWindow(self.h(), SW_RESTORE) };
                } else if let Some((_, _)) = self.side.take() {
                    if let Some(b) = self.before.take() {
                        self.place(b);
                    }
                } else {
                    unsafe { ShowWindow(self.h(), SW_MINIMIZE) };
                }
            }
            Dir::Left | Dir::Right => {
                // 이미 같은 쪽 절반에 붙어 있으면 그 방향의 옆 모니터 반대쪽 절반으로
                let mut wa = wa;
                let mut d2 = d;
                if let Some((sd, sr)) = self.side {
                    if sd == d && same(&sr, &cur) {
                        let probe = if d == Dir::Left { POINT { x: wa.left - 10, y: (wa.top + wa.bottom) / 2 } } else { POINT { x: wa.right + 10, y: (wa.top + wa.bottom) / 2 } };
                        let next = unsafe { MonitorFromPoint(probe, MONITOR_DEFAULTTONULL) };
                        if next.is_null() {
                            return;
                        }
                        if let Some(w2) = self.work_area(next) {
                            wa = w2;
                            d2 = if d == Dir::Left { Dir::Right } else { Dir::Left };
                        }
                    } else if sd != d && same(&sr, &cur) {
                        // 반대쪽 절반에서 누르면 원래 크기로 (Windows 와 같은 동작)
                        if let Some(b) = self.before.take() {
                            self.place(b);
                        }
                        self.side = None;
                        return;
                    }
                }
                if self.side.is_none() && !self.zoomed() {
                    self.before = Some(cur);
                }
                let mid = (wa.left + wa.right) / 2;
                let r = if d2 == Dir::Left { RECT { left: wa.left, top: wa.top, right: mid, bottom: wa.bottom } } else { RECT { left: mid, top: wa.top, right: wa.right, bottom: wa.bottom } };
                self.place(r);
                self.side = Some((d2, self.rect()));
            }
        }
    }
}

// ───────────── 창 위치 저장·복원 (실제 픽셀, 화면 좌표) ─────────────

/// 보통 상태(최소화·최대화 아님)의 창 위치 [left, top, right, bottom]. 절반 스냅 상태면 그 위치 그대로.
pub fn window_rect(hwnd: isize) -> Option<[i32; 4]> {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;
    let h = hwnd as HWND;
    if hwnd == 0 || unsafe { IsIconic(h) } != 0 || unsafe { IsZoomed(h) } != 0 {
        return None;
    }
    let mut r: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetWindowRect(h, &mut r) } == 0 || r.right - r.left < 100 || r.bottom - r.top < 100 {
        return None;
    }
    Some([r.left, r.top, r.right, r.bottom])
}

pub fn is_maximized(hwnd: isize) -> bool {
    hwnd != 0 && unsafe { IsZoomed(hwnd as HWND) } != 0
}

/// 저장된 위치로 창을 옮김. 그 위치에 모니터가 없으면(모니터 분리 등) 주 모니터 가운데로,
/// 화면보다 크면 작업 영역에 맞게 줄임.
pub fn restore_rect(hwnd: isize, s: [i32; 4]) {
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTOPRIMARY};
    if hwnd == 0 {
        return;
    }
    let h = hwnd as HWND;
    let mut r = RECT { left: s[0], top: s[1], right: s[2], bottom: s[3] };
    // 제목 표시줄 부분(위쪽 40px)이 어느 모니터에든 걸쳐 있어야 잡아서 옮길 수 있음
    let title = RECT { left: r.left + 40, top: r.top, right: (r.right - 40).max(r.left + 41), bottom: r.top + 40 };
    let on_screen = !unsafe { MonitorFromRect(&title, MONITOR_DEFAULTTONULL) }.is_null();
    let mon = unsafe { MonitorFromRect(&r, if on_screen { MONITOR_DEFAULTTONEAREST } else { MONITOR_DEFAULTTOPRIMARY }) };
    let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if unsafe { GetMonitorInfoW(mon, &mut mi) } == 0 {
        return;
    }
    let wa = mi.rcWork;
    let (ww, wh) = (wa.right - wa.left, wa.bottom - wa.top);
    let w = (r.right - r.left).min(ww);
    let hgt = (r.bottom - r.top).min(wh);
    if !on_screen {
        r.left = wa.left + (ww - w) / 2;
        r.top = wa.top + (wh - hgt) / 2;
    }
    r.left = r.left.clamp(wa.left - w + 120, wa.right - 120);
    r.top = r.top.clamp(wa.top, wa.bottom - 40);
    // 배율이 다른 모니터로 옮기면 Windows 가 크기를 한 번 바꾸므로, 옮긴 뒤 한 번 더 정확한 크기를 지정
    for _ in 0..2 {
        unsafe { SetWindowPos(h, std::ptr::null_mut(), r.left, r.top, w, hgt, SWP_NOZORDER | SWP_NOACTIVATE) };
    }
}

// ───────────── 모니터 꺼짐·다시 켜짐 대응 ─────────────
//
// 창이 떠 있는 모니터가 꺼지면(절전·케이블 분리) Windows 가 창을 다른 곳으로 옮기거나, 다시 켜질 때
// 창을 제목 표시줄만 남은 아주 작은 크기로 만들어 버리는 경우가 있다(테두리 없는 창에서 특히).
// 모니터 구성(개수·전체 화면 범위)별로 마지막 정상 위치를 기억해 두었다가, 구성이 바뀌고 잠잠해지면
//   - 같은 구성의 기억이 있으면 그 위치(+최대화)로 되돌리고
//   - 기억이 없더라도 창이 비정상적으로 작아졌으면 마지막 정상 위치로 되돌린다.

/// 이보다 작으면(실제 픽셀) 비정상 크기로 봄. 최소 크기(480×320, 배율 100%)보다 작게 잡음
const TINY_W: i32 = 400;
const TINY_H: i32 = 240;
/// 모니터 구성이 바뀐 뒤 Windows 가 창을 다 옮길 때까지 기다리는 시간
const SETTLE: Duration = Duration::from_millis(1500);

type Sig = [i32; 5];

#[derive(Default)]
pub struct DisplayGuard {
    sig: Option<Sig>,
    /// 모니터 구성별 마지막 정상 위치와 최대화 여부
    known: Vec<(Sig, [i32; 4], bool)>,
    /// 구성이 바뀐 시각 (잠잠해질 때까지 위치 기억을 멈춤)
    changed_at: Option<Instant>,
    /// 구성과 관계없는 마지막 정상 위치
    last_good: Option<[i32; 4]>,
    /// 마지막으로 되돌린 시각 (Windows 가 계속 되돌려도 무한 반복하지 않게)
    last_fix: Option<Instant>,
}

fn display_sig() -> Sig {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CMONITORS, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};
    unsafe { [GetSystemMetrics(SM_CMONITORS), GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)] }
}

impl DisplayGuard {
    pub fn new(start: Option<[i32; 4]>) -> Self {
        DisplayGuard { last_good: start, ..Default::default() }
    }

    /// 모니터 구성이 바뀐 직후라 창 위치를 저장하면 안 되는 상태
    pub fn settling(&self) -> bool {
        self.changed_at.is_some()
    }

    /// 매 프레임 호출 (창 이동·크기 변경·배율 변경 때마다 프레임이 그려지므로 그때 확인됨)
    pub fn tick(&mut self, hwnd: isize, ctx: &egui::Context) {
        use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;
        if hwnd == 0 {
            return;
        }
        let h = hwnd as HWND;
        let sig = display_sig();
        if self.sig != Some(sig) {
            let first = self.sig.is_none();
            self.sig = Some(sig);
            if !first {
                self.changed_at = Some(Instant::now());
            }
        }
        if unsafe { IsIconic(h) } != 0 {
            return;
        }
        if let Some(at) = self.changed_at {
            if at.elapsed() < SETTLE {
                ctx.request_repaint_after(SETTLE - at.elapsed() + Duration::from_millis(50));
                return;
            }
            self.changed_at = None;
            self.fix(h, sig);
            return;
        }
        // 평소: 정상 크기면 기억, 비정상으로 작아졌으면 (구성 변화를 못 보고 놓친 경우) 바로 되돌림
        let zoomed = unsafe { IsZoomed(h) } != 0;
        let mut r: RECT = unsafe { std::mem::zeroed() };
        if unsafe { GetWindowRect(h, &mut r) } == 0 {
            return;
        }
        let (w, hg) = (r.right - r.left, r.bottom - r.top);
        if !zoomed && (w < TINY_W || hg < TINY_H) {
            self.fix(h, sig);
            return;
        }
        let normal = if zoomed { self.known.iter().find(|k| k.0 == sig).map(|k| k.1).or(self.last_good) } else { Some([r.left, r.top, r.right, r.bottom]) };
        let Some(normal) = normal else { return };
        if !zoomed {
            self.last_good = Some(normal);
        }
        match self.known.iter_mut().find(|k| k.0 == sig) {
            Some(k) => {
                k.1 = normal;
                k.2 = zoomed;
            }
            None => {
                if self.known.len() >= 8 {
                    self.known.remove(0);
                }
                self.known.push((sig, normal, zoomed));
            }
        }
    }

    fn fix(&mut self, h: HWND, sig: Sig) {
        if self.last_fix.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        let zoomed = unsafe { IsZoomed(h) } != 0;
        let mut r: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetWindowRect(h, &mut r) };
        let tiny = !zoomed && (r.right - r.left < TINY_W || r.bottom - r.top < TINY_H);
        let (target, max) = match self.known.iter().find(|k| k.0 == sig) {
            Some(k) => (Some(k.1), k.2),
            None if tiny => (self.last_good, false),
            None => return,
        };
        let cur = [r.left, r.top, r.right, r.bottom];
        if !tiny && zoomed == max && (max || Some(cur) == target) {
            return; // 이미 제자리
        }
        self.last_fix = Some(Instant::now());
        unsafe {
            if zoomed {
                ShowWindow(h, SW_RESTORE);
            }
        }
        match target {
            Some(t) => restore_rect(h as isize, t),
            None => {
                // 기억이 전혀 없으면 기본 크기로 현재 모니터 가운데
                let mon = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
                let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if unsafe { GetMonitorInfoW(mon, &mut mi) } != 0 {
                    let wa = mi.rcWork;
                    let (w, hg) = ((wa.right - wa.left) * 2 / 3, (wa.bottom - wa.top) * 3 / 4);
                    let l = wa.left + (wa.right - wa.left - w) / 2;
                    let t = wa.top + (wa.bottom - wa.top - hg) / 2;
                    restore_rect(h as isize, [l, t, l + w, t + hg]);
                }
            }
        }
        if max {
            unsafe { ShowWindow(h, SW_MAXIMIZE) };
        }
    }
}
