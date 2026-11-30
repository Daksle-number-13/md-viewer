//! Windows 에서 .md 파일을 이 뷰어로 열 수 있도록 등록 (관리자 권한 불필요, 현재 사용자만)

#[cfg(windows)]
pub fn register() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy().replace(r"\\?\", "");
    let cmd = format!("\"{exe}\" \"%1\"");
    let icon = format!("\"{exe}\",0");
    let k = r"HKCU\Software\Classes";
    let mut jobs: Vec<Vec<String>> = vec![
        vec![format!(r"{k}\MdViewer.md"), "/ve".into(), "/d".into(), "Markdown Document".into()],
        vec![format!(r"{k}\MdViewer.md\DefaultIcon"), "/ve".into(), "/d".into(), icon],
        vec![format!(r"{k}\MdViewer.md\shell\open\command"), "/ve".into(), "/d".into(), cmd.clone()],
        vec![format!(r"{k}\Applications\md-viewer.exe\shell\open\command"), "/ve".into(), "/d".into(), cmd],
    ];
    for ext in [".md", ".markdown"] {
        jobs.push(vec![format!(r"{k}\{ext}\OpenWithProgids"), "/v".into(), "MdViewer.md".into(), "/t".into(), "REG_NONE".into()]);
        jobs.push(vec![format!(r"{k}\Applications\md-viewer.exe\SupportedTypes"), "/v".into(), ext.into(), "/d".into(), "".into()]);
    }
    for j in jobs {
        let st = std::process::Command::new("reg")
            .arg("add")
            .args(&j)
            .arg("/f")
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status()
            .map_err(|e| e.to_string())?;
        if !st.success() {
            return Err(format!("reg add 실패: {}", j[0]));
        }
    }
    // Windows 설정 > 기본 앱 화면 열기 (Windows 10/11 은 기본 앱을 사용자가 직접 골라야 함)
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", "ms-settings:defaultapps"])
        .creation_flags(0x0800_0000)
        .status();
    Ok(())
}

#[cfg(not(windows))]
pub fn register() -> Result<(), String> {
    Err("Windows 에서만 지원됩니다".into())
}
