Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"

Name "Commit Bird"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Commit Bird"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!ifdef SIGN_SCRIPT
    !uninstfinalize '"${NODE}" "${SIGN_SCRIPT}" "%1"' = 0
!endif
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Commit Bird"
VIAddVersionKey "FileDescription" "Commit Bird Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Commit Bird"

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\CommitBird"
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEPAGE_TITLE "Install Commit Bird ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Setup will install Commit Bird for your Windows account and add a Start menu shortcut.$\r$\n$\r$\nClose Commit Bird before continuing."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TEXT "Open Commit Bird from the Start menu to try a sample meeting and set up your audio."
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section
    SetShellVarContext current
    SetOutPath "$INSTDIR"
    File "/oname=commit-bird.exe" "${APP}"
    File "/oname=commit-bird.ico" "${ICON}"
    SetOutPath "$INSTDIR\cursor-helper"
    File /r "${CURSOR_HELPER}\*.*"
    SetOutPath "$INSTDIR"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\Commit Bird.lnk" "$INSTDIR\commit-bird.exe" "" "$INSTDIR\commit-bird.ico"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Commit Bird"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\commit-bird.ico"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    ClearErrors
    Delete "$INSTDIR\commit-bird.exe"
    IfErrors 0 +3
        MessageBox MB_OK "Close Commit Bird and run the uninstaller again."
        Abort
    Delete "$SMPROGRAMS\Commit Bird.lnk"
    Delete "$INSTDIR\commit-bird.ico"
    RMDir /r "$INSTDIR\cursor-helper"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
