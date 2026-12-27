; Zenkai Desktop (Rust) — Per-user NSIS Installer (no admin required)
; Produces Zenkai-Setup-x64.exe
;
; Required defines passed from CI / build script:
;   -DAPP_VERSION=1.3.1
;   -DVI_VERSION=1.3.1.0
;   -DSRC_DIR=<path to staged dir containing zenkai-desktop.exe, libmpv-2.dll, renderer\>
;   -DICON_FILE=<path to resources\icon.ico>
;   -DOUT_FILE=<path to Zenkai-Setup-x64.exe>

Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

!ifndef APP_VERSION
  !error "APP_VERSION must be defined"
!endif
!ifndef VI_VERSION
  !define VI_VERSION "1.3.1.0"
!endif
!ifndef SRC_DIR
  !error "SRC_DIR must be defined"
!endif
!ifndef ICON_FILE
  !error "ICON_FILE must be defined"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "Zenkai-Setup-x64.exe"
!endif

!define APP_NAME "Zenkai Desktop"
!define APP_EXE "zenkai-desktop.exe"
!define APP_PUBLISHER "Zenkai Desktop Maintainers"
!define APP_URL "https://github.com/johan-droid/Zenkai-Desktop-"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ZenkaiDesktopRust"
!define INSTALL_DIR_KEY "Software\ZenkaiDesktopRust"

Name "${APP_NAME} ${APP_VERSION}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\Zenkai Desktop"
InstallDirRegKey HKCU "${INSTALL_DIR_KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ManifestDPIAware true

; Version info embedded in Zenkai-Setup-x64.exe
VIProductVersion "${VI_VERSION}"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "FileDescription" "${APP_NAME} Installer"
VIAddVersionKey "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey "LegalCopyright" "Copyright (c) ${APP_PUBLISHER}"
VIAddVersionKey "FileVersion" "${APP_VERSION}"
VIAddVersionKey "ProductVersion" "${APP_VERSION}"

; Modern UI branding
!define MUI_ICON "${ICON_FILE}"
!define MUI_UNICON "${ICON_FILE}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Launch ${APP_NAME}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Section "${APP_NAME} (required)" SecMain
  SectionIn RO

  SetOutPath "$INSTDIR"

  ; Preserve user data directories (%APPDATA% / %LOCALAPPDATA%\zenkai-desktop).
  ; Only replace application binaries and bundled renderer assets.
  RMDir /r "$INSTDIR\renderer"
  File "${SRC_DIR}\${APP_EXE}"
  File "${SRC_DIR}\libmpv-2.dll"
  File "/oname=icon.ico" "${ICON_FILE}"
  SetOutPath "$INSTDIR\renderer"
  File /r "${SRC_DIR}\renderer\*.*"
  SetOutPath "$INSTDIR"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Stable install metadata for clean in-place upgrades and Installed Apps listing
  WriteRegStr HKCU "${INSTALL_DIR_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "${APP_URL}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1

  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" "$0"

  ; Start Menu shortcuts
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\icon.ico" 0
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" "$INSTDIR\Uninstall.exe" "" "$INSTDIR\icon.ico" 0

  ; Safe zenkai:// URL protocol registration: preserve any other existing handler
  ; (such as an existing Electron installation) and only claim if unset or already ours.
  ReadRegStr $0 HKCU "Software\Classes\zenkai\shell\open\command" ""
  ${If} $0 == ""
  ${OrIf} $0 == '"$INSTDIR\${APP_EXE}" "%1"'
    WriteRegStr HKCU "Software\Classes\zenkai" "" "URL:Zenkai Protocol"
    WriteRegStr HKCU "Software\Classes\zenkai" "URL Protocol" ""
    WriteRegStr HKCU "Software\Classes\zenkai\DefaultIcon" "" "$INSTDIR\icon.ico,0"
    WriteRegStr HKCU "Software\Classes\zenkai\shell\open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'
  ${EndIf}
SectionEnd

Section "Desktop Shortcut" SecDesktop
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\icon.ico" 0
SectionEnd

LangString DESC_SecMain ${LANG_ENGLISH} "Installs ${APP_NAME}, the native libmpv runtime, and bundled UI assets (per-user, preserves existing data)."
LangString DESC_SecDesktop ${LANG_ENGLISH} "Places a ${APP_NAME} shortcut on your Desktop."

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} $(DESC_SecMain)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} $(DESC_SecDesktop)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  ; Remove shortcuts
  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  ; Remove zenkai:// registration ONLY if it points to this installation
  ReadRegStr $0 HKCU "Software\Classes\zenkai\shell\open\command" ""
  ${If} $0 == '"$INSTDIR\${APP_EXE}" "%1"'
    DeleteRegKey HKCU "Software\Classes\zenkai"
  ${EndIf}

  ; Remove registry metadata
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "${INSTALL_DIR_KEY}"

  ; Remove application binaries and resources ONLY (never delete user data/SQLite DBs)
  RMDir /r "$INSTDIR\renderer"
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\libmpv-2.dll"
  Delete "$INSTDIR\icon.ico"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
