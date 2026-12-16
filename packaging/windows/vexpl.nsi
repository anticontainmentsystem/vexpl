; VEXPL — Windows NSIS Installer Script (Per-User, zero UAC required)
; Build with: makensis /DVERSION=0.4.0-beta /DBINARY_PATH=..\..\target\release\vexpl.exe packaging\windows\vexpl.nsi

!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "0.4.0-beta"
!endif
!ifndef BINARY_PATH
  !define BINARY_PATH "..\..\target\release\vexpl.exe"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "VEXPL-${VERSION}-Windows-x64-Setup.exe"
!endif

Name "VEXPL ${VERSION}"
OutFile "${OUT_FILE}"
Unicode True
InstallDir "$LOCALAPPDATA\Programs\VEXPL"
InstallDirRegKey HKCU "Software\VEXPL" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ICON "..\..\assets\icons\vexpl.ico"
!define MUI_UNICON "..\..\assets\icons\vexpl.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\vexpl.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch VEXPL now"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\..\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Section "VEXPL Application (Required)" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"

  File "${BINARY_PATH}"
  File "..\..\LICENSE"
  File "..\..\README.md"
  File "..\..\assets\icons\vexpl.ico"

  ; Start Menu shortcuts (includes Safe Mode Recovery shortcut!)
  CreateDirectory "$SMPROGRAMS\VEXPL"
  CreateShortcut "$SMPROGRAMS\VEXPL\VEXPL.lnk" "$INSTDIR\vexpl.exe" "" "$INSTDIR\vexpl.ico"
  CreateShortcut "$SMPROGRAMS\VEXPL\VEXPL (Safe Mode Recovery).lnk" "$INSTDIR\vexpl.exe" "--safe-mode" "$INSTDIR\vexpl.ico"
  CreateShortcut "$SMPROGRAMS\VEXPL\Uninstall VEXPL.lnk" "$INSTDIR\Uninstall.exe" "" "$INSTDIR\vexpl.ico"

  ; Uninstaller & Add/Remove Programs registration
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "Software\VEXPL" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VEXPL" "DisplayName" "VEXPL — 3D Voxel File Explorer"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VEXPL" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VEXPL" "Publisher" "VEXPL Contributors"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VEXPL" "DisplayIcon" "$INSTDIR\vexpl.ico"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VEXPL" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VEXPL" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VEXPL" "NoRepair" 1
SectionEnd

Section "Desktop Shortcut" SecDesktop
  CreateShortcut "$DESKTOP\VEXPL.lnk" "$INSTDIR\vexpl.exe" "" "$INSTDIR\vexpl.ico"
SectionEnd

Section "Uninstall"
  ; Note: User config & Encrypted Secrets Vault in %APPDATA%\VoxelExplorer are preserved safely!
  Delete "$INSTDIR\vexpl.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\vexpl.ico"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$DESKTOP\VEXPL.lnk"
  Delete "$SMPROGRAMS\VEXPL\VEXPL.lnk"
  Delete "$SMPROGRAMS\VEXPL\VEXPL (Safe Mode Recovery).lnk"
  Delete "$SMPROGRAMS\VEXPL\Uninstall VEXPL.lnk"
  RMDir "$SMPROGRAMS\VEXPL"

  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\VEXPL"
  DeleteRegKey HKCU "Software\VEXPL"
SectionEnd
