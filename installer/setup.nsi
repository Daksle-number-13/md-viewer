; DAKSLE MD Reader 설치 프로그램 (NSIS 3)
; 빌드: makensis -DVERSION=0.9.0 installer/setup.nsi  (저장소 루트에서)
Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!define APPNAME   "DAKSLE MD Reader"
!define EXENAME   "md-viewer.exe"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\DAKSLE MD Reader"
!define ROOT      ".."

Name "${APPNAME}"
OutFile "${ROOT}\target\DAKSLE-MD-Reader-Setup-${VERSION}.exe"
; 관리자 권한 없이 현재 사용자용으로 설치 (경로는 설치 중 바꿀 수 있음)
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\DAKSLE MD Reader"
InstallDirRegKey HKCU "${UNINSTKEY}" "InstallLocation"
BrandingText "DAKSLE MD Reader ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1042 "ProductName" "${APPNAME}"
VIAddVersionKey /LANG=1042 "FileDescription" "${APPNAME} 설치 프로그램"
VIAddVersionKey /LANG=1042 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1042 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1042 "LegalCopyright" "DAKSLE"

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "Sections.nsh"

!define MUI_ICON   "${ROOT}\assets\icon.ico"
!define MUI_UNICON "${ROOT}\assets\icon.ico"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXENAME}"
!define MUI_FINISHPAGE_RUN_TEXT "지금 ${APPNAME} 실행"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE DirLeave
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Korean"

!macro CloseApp
  ; 실행 중이면 닫기. 앱 안에서 업데이트할 때는 앱이 스스로 저장하고 닫히도록 잠시 기다림
  ${If} ${Silent}
    Sleep 1500
  ${EndIf}
  nsExec::Exec 'taskkill /IM ${EXENAME} /F'
  Pop $0
  Sleep 300
!macroend

Section "프로그램 (필수)" SecMain
  SectionIn RO
  !insertmacro CloseApp
  SetOutPath "$INSTDIR"
  File "${ROOT}\target\x86_64-pc-windows-gnu\release\${EXENAME}"
  File "${ROOT}\README.md"
  File "${ROOT}\docs\사용자매뉴얼.md"
  File "${ROOT}\assets\FONT-LICENSE-Mabinogi.txt"
  File "${ROOT}\assets\emoji\LICENSE-Twemoji.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortcut "$SMPROGRAMS\${APPNAME}.lnk" "$INSTDIR\${EXENAME}"
  CreateShortcut "$SMPROGRAMS\${APPNAME} 사용 설명서.lnk" "$INSTDIR\${EXENAME}" '"$INSTDIR\사용자매뉴얼.md"' "$INSTDIR\${EXENAME}" 0

  ; 제어판 '프로그램 제거' / 설정 '설치된 앱'에 등록
  WriteRegStr   HKCU "${UNINSTKEY}" "DisplayName" "${APPNAME}"
  WriteRegStr   HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr   HKCU "${UNINSTKEY}" "Publisher" "DAKSLE"
  WriteRegStr   HKCU "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\${EXENAME},0"
  WriteRegStr   HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr   HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr   HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" "$0"
SectionEnd

Section "바탕화면 바로가기" SecDesktop
  CreateShortcut "$DESKTOP\${APPNAME}.lnk" "$INSTDIR\${EXENAME}"
SectionEnd

Section /o "Windows 시작 시 자동 실행" SecAutostart
  ; 앱 ⚙ 설정의 'Windows 시작 시 자동 실행'과 같은 값
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APPNAME}" '"$INSTDIR\${EXENAME}"'
SectionEnd

Section ".md 파일 연결 (연결 프로그램 목록에 추가)" SecAssoc
  ; 앱 안의 '.md 연결' 버튼과 같은 키 (현재 사용자만)
  WriteRegStr HKCU "Software\Classes\MdViewer.md" "" "Markdown Document"
  WriteRegStr HKCU "Software\Classes\MdViewer.md\DefaultIcon" "" '"$INSTDIR\${EXENAME}",0'
  WriteRegStr HKCU "Software\Classes\MdViewer.md\shell\open\command" "" '"$INSTDIR\${EXENAME}" "%1"'
  WriteRegStr HKCU "Software\Classes\Applications\${EXENAME}\shell\open\command" "" '"$INSTDIR\${EXENAME}" "%1"'
  WriteRegStr HKCU "Software\Classes\Applications\${EXENAME}\SupportedTypes" ".md" ""
  WriteRegStr HKCU "Software\Classes\Applications\${EXENAME}\SupportedTypes" ".markdown" ""
  WriteRegNone HKCU "Software\Classes\.md\OpenWithProgids" "MdViewer.md"
  WriteRegNone HKCU "Software\Classes\.markdown\OpenWithProgids" "MdViewer.md"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

; 고른 폴더에 쓸 수 있는지 미리 확인 (관리자 권한 없이 설치하므로 Program Files 등은 불가)
Function DirLeave
  ClearErrors
  CreateDirectory "$INSTDIR"
  FileOpen $0 "$INSTDIR\.write-test" w
  ${If} ${Errors}
    MessageBox MB_ICONEXCLAMATION|MB_OK "이 폴더에는 관리자 권한 없이 설치할 수 없습니다.$\r$\n$\r$\n$INSTDIR$\r$\n$\r$\n다른 폴더(예: C:\Tools\DAKSLE MD Reader)를 골라 주세요."
    Abort
  ${EndIf}
  FileClose $0
  Delete "$INSTDIR\.write-test"
FunctionEnd

; 이미 설치된 상태에서 다시 설치(업그레이드)할 때: 지난번 선택을 그대로 체크해 둠
;  - 자동 실행을 켜 두었으면 체크 유지 (안 하면 업그레이드하면서 꺼지는 문제)
;  - 바탕화면 바로가기를 지웠으면 다시 만들지 않음
Function .onInit
  ReadRegStr $0 HKCU "${UNINSTKEY}" "InstallLocation"
  ${If} $0 != ""
    ReadRegStr $1 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APPNAME}"
    ${If} $1 != ""
      !insertmacro SelectSection ${SecAutostart}
    ${EndIf}
    ${IfNot} ${FileExists} "$DESKTOP\${APPNAME}.lnk"
      !insertmacro UnselectSection ${SecDesktop}
    ${EndIf}
  ${EndIf}
FunctionEnd

Function .onInstSuccess
  ${IfNot} ${SectionIsSelected} ${SecAutostart}
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APPNAME}"
  ${EndIf}
  ; 앱 안의 '지금 업데이트'는 /S(조용히 설치)로 실행함 → 설치가 끝나면 앱을 다시 띄움
  ${If} ${Silent}
    Exec '"$INSTDIR\${EXENAME}"'
  ${EndIf}
FunctionEnd

Section "Uninstall"
  !insertmacro CloseApp
  Delete "$INSTDIR\${EXENAME}"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\사용자매뉴얼.md"
  Delete "$INSTDIR\FONT-LICENSE-Mabinogi.txt"
  Delete "$INSTDIR\LICENSE-Twemoji.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APPNAME}.lnk"
  Delete "$SMPROGRAMS\${APPNAME} 사용 설명서.lnk"
  Delete "$DESKTOP\${APPNAME}.lnk"
  DeleteRegKey HKCU "Software\Classes\MdViewer.md"
  DeleteRegKey HKCU "Software\Classes\Applications\${EXENAME}"
  DeleteRegValue HKCU "Software\Classes\.md\OpenWithProgids" "MdViewer.md"
  DeleteRegValue HKCU "Software\Classes\.markdown\OpenWithProgids" "MdViewer.md"
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APPNAME}"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ; 설정·읽던 위치(%APPDATA%\MdViewer)는 다시 설치할 때를 위해 남겨 둠
SectionEnd
