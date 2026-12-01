//! Windows 시작 시 자동 실행 (HKCU\...\Run, 현재 사용자만·관리자 권한 불필요)
//! 설치 프로그램도 같은 값("DAKSLE MD Reader")을 쓰므로 설치 옵션과 설정이 항상 일치한다.

#[cfg(windows)]
const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const NAME: &str = "DAKSLE MD Reader";

#[cfg(windows)]
fn reg(args: &[&str]) -> std::io::Result<std::process::Output> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("reg").args(args).creation_flags(0x0800_0000).output()
}

/// 현재 등록되어 있는지
#[cfg(windows)]
pub fn is_enabled() -> bool {
    reg(&["query", KEY, "/v", NAME]).map(|o| o.status.success()).unwrap_or(false)
}

#[cfg(windows)]
pub fn set(on: bool) -> Result<(), String> {
    let out = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = exe.to_string_lossy().replace(r"\\?\", "");
        reg(&["add", KEY, "/v", NAME, "/t", "REG_SZ", "/d", &format!("\"{exe}\""), "/f"])
    } else {
        if !is_enabled() {
            return Ok(());
        }
        reg(&["delete", KEY, "/v", NAME, "/f"])
    }
    .map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

#[cfg(not(windows))]
pub fn is_enabled() -> bool {
    false
}

#[cfg(not(windows))]
pub fn set(_on: bool) -> Result<(), String> {
    Err("Windows 에서만 지원됩니다".into())
}
