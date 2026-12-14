//! 문서가 아닌 파일(pptx·xlsx·docx·pdf 등)과 폴더를 Windows 기본 앱으로 열기

use std::path::Path;

/// 파일이나 폴더를 OS 기본 앱으로 연다 (더블클릭과 같음)
#[cfg(windows)]
pub fn open_default(p: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let path = p.to_string_lossy().replace(r"\\?\", "");
    let wide: Vec<u16> = std::ffi::OsStr::new(&path).encode_wide().chain(Some(0)).collect();
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let dir: Vec<u16> = p.parent().map(|d| d.as_os_str().encode_wide().chain(Some(0)).collect()).unwrap_or_else(|| vec![0]);
    // 반환값이 32 이하이면 실패 (SE_ERR_NOASSOC = 31: 연결된 프로그램 없음)
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), wide.as_ptr(), std::ptr::null(), dir.as_ptr(), SW_SHOWNORMAL) } as isize;
    match r {
        r if r > 32 => Ok(()),
        31 => Err("이 형식을 열 프로그램이 설치되어 있지 않습니다".into()),
        2 | 3 => Err("파일을 찾을 수 없습니다".into()),
        5 => Err("접근 권한이 없습니다".into()),
        r => Err(format!("열기 실패 (코드 {r})")),
    }
}

#[cfg(not(windows))]
pub fn open_default(p: &Path) -> Result<(), String> {
    let cmd = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(cmd).arg(p).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// file:///C:/a%20b.pptx 같은 주소를 경로로 바꾼다
pub fn file_url_to_path(url: &str) -> Option<std::path::PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let s = match rest.strip_prefix('/') {
        // file:///C:/... → C:/...
        Some(r) if r.as_bytes().get(1) == Some(&b':') => r.to_string(),
        Some(_) => rest.to_string(),
        // file://서버/공유/... → //서버/공유/... (네트워크 경로)
        None => format!("//{rest}"),
    };
    let s = crate::render::percent_decode(&s);
    Some(std::path::PathBuf::from(if cfg!(windows) { s.replace('/', "\\") } else { s }))
}
