; The Windows installer for the native app: one click, for this Windows user only, in the folder the Electron
; app's installer used (%LOCALAPPDATA%\Programs\edunex-plus), so its shortcuts, its uninstall entry and its
; updater's "--updated /S --force-run" all keep working (src/desktop/updater.ts runs it that way).
; Built by crates/desktop/packaging/package.mjs: makensis /DVERSION=… /DSTAGE=… /DOUT=… /DGUID=… installer.nsi
Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user
!include "FileFunc.nsh"
!include "LogicLib.nsh"

Name "Edunex Plus"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\edunex-plus"
Icon "${STAGE}\icon.ico"
UninstallIcon "${STAGE}\icon.ico"
SilentInstall normal
AutoCloseWindow true
ShowInstDetails nevershow
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${GUID}"

Page instfiles

Function .onInit
  ; Electron's arguments, taken and ignored where they don't apply.
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "--force-run" $R1
  ${IfNot} ${Errors}
    StrCpy $R9 "run"
  ${EndIf}
FunctionEnd

Section "Install"
  ; The running app (or the Electron one being updated) has quit before this runs; wait a little for it.
  Sleep 500
  SetOutPath "$INSTDIR"
  ; The Electron app's files go: Chromium, its resources, its locales. The Student's data is elsewhere (%APPDATA%).
  RMDir /r "$INSTDIR\resources"
  RMDir /r "$INSTDIR\locales"
  Delete "$INSTDIR\*.dll"
  Delete "$INSTDIR\*.pak"
  Delete "$INSTDIR\*.bin"
  Delete "$INSTDIR\*.dat"
  Delete "$INSTDIR\*.json"
  Delete "$INSTDIR\LICENSE*"
  Delete "$INSTDIR\vk_swiftshader_icd.json"
  File "${STAGE}\Edunex Plus.exe"
  File "${STAGE}\Edunex Plus-webview.exe"
  File "${STAGE}\icon.ico"
  File /r "${STAGE}\viewer"
  WriteUninstaller "$INSTDIR\Uninstall Edunex Plus.exe"
  CreateShortCut "$SMPROGRAMS\Edunex Plus.lnk" "$INSTDIR\Edunex Plus.exe"
  CreateShortCut "$DESKTOP\Edunex Plus.lnk" "$INSTDIR\Edunex Plus.exe"
  ; edunex-plus:// opens the app on a screen.
  WriteRegStr HKCU "Software\Classes\edunex-plus" "" "URL:Edunex Plus"
  WriteRegStr HKCU "Software\Classes\edunex-plus" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\edunex-plus\shell\open\command" "" '"$INSTDIR\Edunex Plus.exe" "%1"'
  ; The same entry in Apps as the Electron app's (electron-builder names it by the appId's GUID).
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Edunex Plus"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Edunex Plus contributors"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\Edunex Plus.exe,0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall Edunex Plus.exe" /currentuser'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall Edunex Plus.exe" /currentuser /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ; The next update starts from this installer (src/os/update.rs's have_already, as Electron kept it).
  CreateDirectory "$LOCALAPPDATA\edunex-plus-updater"
  CopyFiles /SILENT "$EXEPATH" "$LOCALAPPDATA\edunex-plus-updater\installer.exe"
  ${If} $R9 == "run"
  ${OrIfNot} ${Silent}
    Exec '"$INSTDIR\Edunex Plus.exe"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  ; The Student's data stays: "Keluar & hapus data" in Settings removes it.
  RMDir /r "$INSTDIR\viewer"
  Delete "$INSTDIR\Edunex Plus.exe"
  Delete "$INSTDIR\Edunex Plus-webview.exe"
  Delete "$INSTDIR\icon.ico"
  Delete "$INSTDIR\Uninstall Edunex Plus.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Edunex Plus.lnk"
  Delete "$DESKTOP\Edunex Plus.lnk"
  DeleteRegKey HKCU "Software\Classes\edunex-plus"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
