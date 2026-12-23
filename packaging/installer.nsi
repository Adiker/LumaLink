; SPDX-License-Identifier: GPL-3.0-only
Unicode True
RequestExecutionLevel user
Name "LumaLink"
OutFile "LumaLink-${VERSION}-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\LumaLink"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\LumaLink"
Page license
LicenseData "payload\COPYING"
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles
Section
  SetShellVarContext current
  SetRegView 64
  SetOutPath "$INSTDIR"
  SetOverwrite on
  File /r "payload\*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\LumaLink.lnk" "$INSTDIR\lumalink.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "LumaLink"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd
Section "Uninstall"
  SetShellVarContext current
  SetRegView 64
  Delete "$SMPROGRAMS\LumaLink.lnk"
  DeleteRegKey HKCU "${KEY}"
  !include "remove.nsh"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR\LICENSES"
  RMDir "$INSTDIR"
SectionEnd
