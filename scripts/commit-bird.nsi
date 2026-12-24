Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
Var AppFile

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

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MeetingCopilot"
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
    StrCpy $AppFile "commit-bird.exe"
    ; Only upgrade a registered legacy install in place. Preserve its startup path.
    ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "UninstallString"
    ${If} $0 == '"$LOCALAPPDATA\Programs\Meeting Copilot\Uninstall.exe"'
    ${AndIf} ${FileExists} "$LOCALAPPDATA\Programs\Meeting Copilot\meeting-copilot.exe"
        StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Meeting Copilot"
        StrCpy $AppFile "meeting-copilot.exe"
    ${ElseIf} $0 == '"$LOCALAPPDATA\Programs\Commitbird\Uninstall.exe"'
    ${AndIf} ${FileExists} "$LOCALAPPDATA\Programs\Commitbird\commitbird.exe"
        StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Commitbird"
        StrCpy $AppFile "commitbird.exe"
    ${EndIf}
    SetOutPath "$INSTDIR"
    File "/oname=$AppFile" "${APP}"
    File "/oname=commit-bird.ico" "${ICON}"
    SetOutPath "$INSTDIR\cursor-helper"
    File /r "${CURSOR_HELPER}\*.*"
    SetOutPath "$INSTDIR"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\Commit Bird.lnk" "$INSTDIR\$AppFile" "" "$INSTDIR\commit-bird.ico"
    ${If} $AppFile == "meeting-copilot.exe"
        Delete "$SMPROGRAMS\Meeting Copilot.lnk"
    ${ElseIf} $AppFile == "commitbird.exe"
        Delete "$SMPROGRAMS\Commitbird.lnk"
    ${EndIf}
    ${If} $AppFile != "commit-bird.exe"
        Delete "$INSTDIR\kite.ico"
    ${EndIf}
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Commit Bird"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\commit-bird.ico"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    StrCpy $AppFile "commit-bird.exe"
    ${If} $INSTDIR == "$LOCALAPPDATA\Programs\Meeting Copilot"
        StrCpy $AppFile "meeting-copilot.exe"
    ${ElseIf} $INSTDIR == "$LOCALAPPDATA\Programs\Commitbird"
        StrCpy $AppFile "commitbird.exe"
    ${EndIf}
    ClearErrors
    Delete "$INSTDIR\$AppFile"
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
