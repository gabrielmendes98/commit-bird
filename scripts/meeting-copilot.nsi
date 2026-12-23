Unicode true
!include "MUI2.nsh"

Name "Meeting Copilot"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Meeting Copilot"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!ifdef SIGN_SCRIPT
    !uninstfinalize '"${NODE}" "${SIGN_SCRIPT}" "%1"' = 0
!endif
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Meeting Copilot"
VIAddVersionKey "FileDescription" "Meeting Copilot Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Meeting Copilot"

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MeetingCopilot"
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEPAGE_TITLE "Install Meeting Copilot ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Setup will install Meeting Copilot for your Windows account and add a Start menu shortcut.$\r$\n$\r$\nClose Meeting Copilot before continuing."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TEXT "Open Meeting Copilot from the Start menu to try a sample meeting and set up your audio."
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section
    SetShellVarContext current
    SetOutPath "$INSTDIR"
    File "/oname=meeting-copilot.exe" "${APP}"
    File "/oname=kite.ico" "${ICON}"
    SetOutPath "$INSTDIR\cursor-helper"
    File /r "${CURSOR_HELPER}\*.*"
    SetOutPath "$INSTDIR"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\Meeting Copilot.lnk" "$INSTDIR\meeting-copilot.exe" "" "$INSTDIR\kite.ico"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Meeting Copilot"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\kite.ico"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    ClearErrors
    Delete "$INSTDIR\meeting-copilot.exe"
    IfErrors 0 +3
        MessageBox MB_OK "Close Meeting Copilot and run the uninstaller again."
        Abort
    Delete "$SMPROGRAMS\Meeting Copilot.lnk"
    Delete "$INSTDIR\kite.ico"
    RMDir /r "$INSTDIR\cursor-helper"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
