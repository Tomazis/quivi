Unicode True
!include "MUI2.nsh"
Name "Quivi"
RequestExecutionLevel user
SetCompressor /SOLID lzma
Icon "resources\quivi.ico"
UninstallIcon "resources\quivi.ico"
!define VERSION "0.2.0"
!define APP "QuiviRust.exe"
!define PROGID "QuiviRust.Image"
!ifdef TEST_INSTALL
  OutFile "target\Quivi-Setup-Test.exe"
  !define ROOT "Software\QuiviRustInstallerTest"
  !define DEST "$EXEDIR\install-test"
  !define SHORTCUT "$INSTDIR\Quivi.lnk"
!else
  OutFile "target\Quivi-Setup.exe"
  !define ROOT "Software"
  !define DEST "$LOCALAPPDATA\Programs\QuiviRust"
  !define SHORTCUT "$SMPROGRAMS\Quivi (Rust).lnk"
!endif
!define CLASSES "${ROOT}\Classes"
!define CAP "${ROOT}\QuiviRust\Capabilities"
!define ARP "${ROOT}\Microsoft\Windows\CurrentVersion\Uninstall\QuiviRust"
VIProductVersion "0.2.0.0"
VIAddVersionKey "ProductName" "Quivi"
VIAddVersionKey "FileDescription" "Quivi Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Quivi contributors"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "LICENSE.txt"
!insertmacro MUI_PAGE_INSTFILES
!ifndef TEST_INSTALL
  !define MUI_FINISHPAGE_RUN
  !define MUI_FINISHPAGE_RUN_TEXT "Choose default file types in Windows Settings"
  !define MUI_FINISHPAGE_RUN_FUNCTION ChooseDefaults
  !define MUI_FINISHPAGE_RUN_NOTCHECKED
!endif
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

!ifndef TEST_INSTALL
Function ChooseDefaults
  ExecShell "open" "ms-settings:defaultapps?registeredAppUser=QuiviRust"
FunctionEnd
!endif

!macro Register extension
  WriteRegStr HKCU "${CAP}\FileAssociations" ".${extension}" "${PROGID}"
  WriteRegStr HKCU "${CLASSES}\Applications\${APP}\SupportedTypes" ".${extension}" ""
  WriteRegNone HKCU "${CLASSES}\.${extension}\OpenWithProgids" "${PROGID}"
!macroend

!macro Unregister extension
  DeleteRegValue HKCU "${CLASSES}\.${extension}\OpenWithProgids" "${PROGID}"
  DeleteRegKey /ifempty HKCU "${CLASSES}\.${extension}\OpenWithProgids"
  DeleteRegKey /ifempty HKCU "${CLASSES}\.${extension}"
!macroend

!macro Extensions action
  !insertmacro ${action} png
  !insertmacro ${action} jpg
  !insertmacro ${action} jpeg
  !insertmacro ${action} jif
  !insertmacro ${action} jfif
  !insertmacro ${action} jfi
  !insertmacro ${action} jpe
  !insertmacro ${action} gif
  !insertmacro ${action} webp
  !insertmacro ${action} apng
  !insertmacro ${action} bmp
  !insertmacro ${action} dib
  !insertmacro ${action} tga
  !insertmacro ${action} tif
  !insertmacro ${action} tiff
  !insertmacro ${action} ico
  !insertmacro ${action} pnm
  !insertmacro ${action} ppm
  !insertmacro ${action} pgm
  !insertmacro ${action} pbm
  !insertmacro ${action} pam
  !insertmacro ${action} hdr
  !insertmacro ${action} dds
  !insertmacro ${action} ff
  !insertmacro ${action} farbfeld
  !insertmacro ${action} cbz
  !insertmacro ${action} cbr
!macroend

!macro RefreshShell
  !ifndef TEST_INSTALL
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  !endif
!macroend

AllowSkipFiles off
Section "Quivi"
  SetOverwrite on
  ClearErrors
  SetShellVarContext current
  StrCpy $INSTDIR "${DEST}"
  SetOutPath "$INSTDIR"
  File "/oname=${APP}" "target\release\quivi.exe"
  File "LICENSE.txt"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors failed
  CreateShortcut "${SHORTCUT}" "$INSTDIR\${APP}"
  WriteRegStr HKCU "${ARP}" "DisplayName" "Quivi (Rust)"
  WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\${APP},0"
  WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${ARP}" "NoModify" 1
  WriteRegDWORD HKCU "${ARP}" "NoRepair" 1
  WriteRegStr HKCU "${CLASSES}\${PROGID}" "" "Quivi Image"
  WriteRegStr HKCU "${CLASSES}\${PROGID}\DefaultIcon" "" '"$INSTDIR\${APP}",0'
  WriteRegStr HKCU "${CLASSES}\${PROGID}\shell\open\command" "" '"$INSTDIR\${APP}" "%1"'
  WriteRegStr HKCU "${CLASSES}\Applications\${APP}" "FriendlyAppName" "Quivi"
  WriteRegStr HKCU "${CLASSES}\Applications\${APP}\shell\open\command" "" '"$INSTDIR\${APP}" "%1"'
  WriteRegStr HKCU "${CAP}" "ApplicationName" "Quivi"
  WriteRegStr HKCU "${CAP}" "ApplicationIcon" "$INSTDIR\${APP},0"
  WriteRegStr HKCU "${CAP}" "ApplicationDescription" "View images, animated GIFs and comics in Quivi."
  !insertmacro Extensions Register
  WriteRegStr HKCU "${ROOT}\RegisteredApplications" "QuiviRust" "${CAP}"
  IfErrors failed
  !insertmacro RefreshShell
  Goto done
failed:
  MessageBox MB_ICONSTOP|MB_OK "Could not install Quivi. Close Quivi, check folder permissions and try again." /SD IDOK
  SetErrorLevel 1
  Abort
done:
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$INSTDIR\${APP}"
  IfFileExists "$INSTDIR\${APP}" 0 +3
    MessageBox MB_OK "Close Quivi and run the uninstaller again." /SD IDOK
    Abort
  !insertmacro Extensions Unregister
  DeleteRegKey HKCU "${CLASSES}\${PROGID}"
  DeleteRegKey HKCU "${CLASSES}\Applications\${APP}"
  DeleteRegValue HKCU "${ROOT}\RegisteredApplications" "QuiviRust"
  DeleteRegKey HKCU "${CAP}"
  DeleteRegKey /ifempty HKCU "${ROOT}\QuiviRust"
  DeleteRegKey HKCU "${ARP}"
  !ifdef TEST_INSTALL
    DeleteRegKey /ifempty HKCU "${CLASSES}\Applications"
    DeleteRegKey /ifempty HKCU "${CLASSES}"
    DeleteRegKey /ifempty HKCU "${ROOT}\RegisteredApplications"
    DeleteRegKey /ifempty HKCU "${ROOT}\Microsoft\Windows\CurrentVersion\Uninstall"
    DeleteRegKey /ifempty HKCU "${ROOT}\Microsoft\Windows\CurrentVersion"
    DeleteRegKey /ifempty HKCU "${ROOT}\Microsoft\Windows"
    DeleteRegKey /ifempty HKCU "${ROOT}\Microsoft"
    DeleteRegKey /ifempty HKCU "${ROOT}"
  !endif
  Delete "${SHORTCUT}"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  !insertmacro RefreshShell
SectionEnd
