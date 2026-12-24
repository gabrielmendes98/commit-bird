Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
Var AppFile

Name "Commitbird"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Commitbird"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!ifdef SIGN_SCRIPT
    !uninstfinalize '"${NODE}" "${SIGN_SCRIPT}" "%1"' = 0
!endif
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Commitbird"
VIAddVersionKey "FileDescription" "Commitbird Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Commitbird"

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MeetingCopilot"
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEPAGE_TITLE "Install Commitbird ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Setup will install Commitbird for your Windows account and add a Start menu shortcut.$\r$\n$\r$\nClose Commitbird before continuing."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TEXT "Open Commitbird from the Start menu to try a sample meeting and set up your audio."
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section
    SetShellVarContext current
    StrCpy $AppFile "commitbird.exe"
    ; Only upgrade a registered legacy install in place. Preserve its startup path.
    ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "UninstallString"
    ${If} $0 == '"$LOCALAPPDATA\Programs\Meeting Copilot\Uninstall.exe"'
    ${AndIf} ${FileExists} "$LOCALAPPDATA\Programs\Meeting Copilot\meeting-copilot.exe"
        StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Meeting Copilot"
        StrCpy $AppFile "meeting-copilot.exe"
    ${EndIf}
    SetOutPath "$INSTDIR"
    File "/oname=$AppFile" "${APP}"
    File "/oname=kite.ico" "${ICON}"
    SetOutPath "$INSTDIR\cursor-helper"
    File /r "${CURSOR_HELPER}\*.*"
    SetOutPath "$INSTDIR"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\Commitbird.lnk" "$INSTDIR\$AppFile" "" "$INSTDIR\kite.ico"
    ${If} $AppFile == "meeting-copilot.exe"
        Delete "$SMPROGRAMS\Meeting Copilot.lnk"
    ${EndIf}
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Commitbird"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\kite.ico"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    StrCpy $AppFile "commitbird.exe"
    ${If} $INSTDIR == "$LOCALAPPDATA\Programs\Meeting Copilot"
        StrCpy $AppFile "meeting-copilot.exe"
    ${EndIf}
    ClearErrors
    Delete "$INSTDIR\$AppFile"
    IfErrors 0 +3
        MessageBox MB_OK "Close Commitbird and run the uninstaller again."
        Abort
    Delete "$SMPROGRAMS\Commitbird.lnk"
    Delete "$INSTDIR\kite.ico"
    RMDir /r "$INSTDIR\cursor-helper"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
