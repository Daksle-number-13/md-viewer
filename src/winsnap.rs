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
