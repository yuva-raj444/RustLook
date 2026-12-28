Unicode true
RequestExecutionLevel user
Name "RustLook"
OutFile "RustLook-1.0.0-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\RustLook"
!define MUI_ICON "assets\RustLook.ico"
!define MUI_UNICON "assets\RustLook.ico"
VIProductVersion "1.0.0.0"
VIAddVersionKey "ProductName" "RustLook"
VIAddVersionKey "FileDescription" "RustLook Setup"
VIAddVersionKey "ProductVersion" "1.0.0"
VIAddVersionKey "FileVersion" "1.0.0"
VIAddVersionKey "LegalCopyright" "RustLook contributors"
!include MUI2.nsh
!include x64.nsh
!include Sections.nsh
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\RustLook"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define MUI_WELCOMEPAGE_TEXT "Install RustLook for your Windows account. Select a file in Explorer and press Space to preview it.$\r$\n$\r$\nIf RustLook is running, choose Exit from its system tray menu before continuing."
!insertmacro MUI_PAGE_WELCOME
!define MUI_COMPONENTSPAGE_NODESC
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\rustlook.exe"
!define MUI_FINISHPAGE_TEXT "RustLook is available in the Start menu. Once running, it appears in the system tray. Right-click its icon to change startup settings or exit."
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!macro Closed
retry:
 System::Call 'kernel32::OpenMutexW(i 0x100000, i 0, w "RustLook.SingleInstance") p.r0'
 StrCmp $0 0 ready
 System::Call 'kernel32::CloseHandle(p r0)'
 MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Right-click RustLook in the system tray and choose Exit, then click Retry." /SD IDCANCEL IDRETRY retry
 Abort
ready:
!macroend
Section "RustLook" Main
 SectionIn RO
 ${IfNot} ${RunningX64}
 MessageBox MB_OK "RustLook requires 64-bit Windows."
 Abort
 ${EndIf}
 !insertmacro Closed
 SetOutPath "$INSTDIR"
 File "rustlook.exe"
 WriteUninstaller "$INSTDIR\Uninstall.exe"
 CreateShortcut "$SMPROGRAMS\RustLook.lnk" "$INSTDIR\rustlook.exe"
 WriteRegStr HKCU ${KEY} "DisplayName" "RustLook"
 WriteRegStr HKCU ${KEY} "DisplayVersion" "1.0.0"
 WriteRegStr HKCU ${KEY} "DisplayIcon" "$INSTDIR\rustlook.exe"
 WriteRegStr HKCU ${KEY} "InstallLocation" "$INSTDIR"
 WriteRegStr HKCU ${KEY} "UninstallString" '"$INSTDIR\Uninstall.exe"'
 WriteRegDWORD HKCU ${KEY} "NoModify" 1
 WriteRegDWORD HKCU ${KEY} "NoRepair" 1
SectionEnd
Section "Start with Windows" Startup
 ClearErrors
 WriteRegStr HKCU ${RUNKEY} "RustLook" '"$INSTDIR\rustlook.exe"'
 IfErrors 0 +2
 MessageBox MB_OK|MB_ICONEXCLAMATION "Windows could not save the startup setting. You can try again from the RustLook tray menu." /SD IDOK
SectionEnd
Section "-Apply startup preference"
 ${IfNot} ${SectionIsSelected} ${Startup}
 ReadRegStr $1 HKCU ${RUNKEY} "RustLook"
 StrCmp $1 '"$INSTDIR\rustlook.exe"' 0 +2
 DeleteRegValue HKCU ${RUNKEY} "RustLook"
${EndIf}
SectionEnd
Section "Uninstall"
 !insertmacro Closed
 ClearErrors
 Delete "$INSTDIR\rustlook.exe"
 IfErrors 0 +2
 Abort "Close RustLook and try again."
 ReadRegStr $1 HKCU ${RUNKEY} "RustLook"
 StrCmp $1 '"$INSTDIR\rustlook.exe"' 0 +2
 DeleteRegValue HKCU ${RUNKEY} "RustLook"
 DeleteRegKey HKCU ${KEY}
 DeleteRegValue HKCU "Software\RustLook" "Theme"
 DeleteRegKey /ifempty HKCU "Software\RustLook"
 Delete "$SMPROGRAMS\RustLook.lnk"
 Delete "$INSTDIR\Uninstall.exe"
 RMDir "$INSTDIR"
SectionEnd
