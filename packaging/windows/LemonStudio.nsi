Unicode true
!include "MUI2.nsh"
!include "x64.nsh"
!ifndef PAYLOAD
!error "Pass /DPAYLOAD=staged payload directory"
!endif
!ifndef OUTPUT
!error "Pass /DOUTPUT=installer path"
!endif
Name "ML Studio - Michael Lane Edition"
OutFile "${OUTPUT}"
!ifdef TEST_INSTALL
InstallDir "$EXEDIR\package-test-default"
!else
InstallDir "$LOCALAPPDATA\Programs\ML Studio"
!endif
RequestExecutionLevel user
SetCompressor /SOLID lzma
!define MUI_ABORTWARNING
!define MUI_ICON "..\..\crates\os-app\assets\ml-studio.ico"
!define MUI_WELCOMEPAGE_TEXT "Install the free Michael Lane customized edition of ML Studio.$\r$\n$\r$\nIncludes a native-only starter template, built-in instruments and effects, and the matching source code.$\r$\n$\r$\nClose ML Studio before installing. Existing projects and preferences are preserved."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\..\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!ifdef TEST_INSTALL
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MLStudio-Package-Test"
!define LEGACY_REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MLStudio-Package-Legacy-Test"
!define SHORTCUT "$INSTDIR\ML Studio.lnk"
!define STARTMENU "$INSTDIR\Start Menu\ML Studio"
!else
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MLStudio-MichaelLane"
!define LEGACY_REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\LemonStudio-MichaelLane"
!define SHORTCUT "$DESKTOP\ML Studio.lnk"
!define STARTMENU "$SMPROGRAMS\ML Studio"
!endif
!macro AddProjectAssociation EXT PROGID
  WriteRegStr HKCU "Software\Classes\${PROGID}" "" "ML Studio project"
  WriteRegStr HKCU "Software\Classes\${PROGID}\DefaultIcon" "" '$\"$INSTDIR\ML Studio.exe$\",0'
  WriteRegStr HKCU "Software\Classes\${PROGID}\shell\open\command" "" '$\"$INSTDIR\ML Studio.exe$\" $\"%1$\"'
  WriteRegStr HKCU "Software\Classes\.${EXT}\OpenWithProgids" "${PROGID}" ""
  ReadRegStr $0 HKCR ".${EXT}" ""
  StrCmp $0 "" 0 +2
  WriteRegStr HKCU "Software\Classes\.${EXT}" "" "${PROGID}"
!macroend

!macro RemoveProjectAssociation EXT PROGID
  ReadRegStr $0 HKCU "Software\Classes\${PROGID}\shell\open\command" ""
  StrCmp $0 '$\"$INSTDIR\ML Studio.exe$\" $\"%1$\"' 0 assoc_${EXT}_done
  DeleteRegValue HKCU "Software\Classes\.${EXT}\OpenWithProgids" "${PROGID}"
  ReadRegStr $0 HKCU "Software\Classes\.${EXT}" ""
  ${If} $0 == "${PROGID}"
    ReadRegStr $0 HKCU "Software\Classes\${PROGID}" "Previous"
    ${If} $0 == ""
      DeleteRegValue HKCU "Software\Classes\.${EXT}" ""
    ${Else}
      WriteRegStr HKCU "Software\Classes\.${EXT}" "" "$0"
    ${EndIf}
  ${EndIf}
  DeleteRegKey HKCU "Software\Classes\${PROGID}"
  assoc_${EXT}_done:
!macroend

InstallDirRegKey HKCU "${REGKEY}" "InstallLocation"
Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "This installer requires 64-bit Windows."
    Abort
  ${EndIf}
  ; Preserve a previously chosen install directory when upgrading.
  ReadRegStr $0 HKCU "${REGKEY}" "InstallLocation"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "${LEGACY_REGKEY}" "InstallLocation"
    ${If} $0 != ""
      ${If} ${FileExists} "$0\ML Studio.exe"
      ${OrIf} ${FileExists} "$0\lemonstudio.exe"
        StrCpy $INSTDIR $0
      ${EndIf}
    ${EndIf}
  ${EndIf}
!ifndef TEST_INSTALL
  nsExec::ExecToStack '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -WindowStyle Hidden -Command "if (Get-Process lemonstudio,ML?Studio,ML?Studio?Update,ML?Studio?Restart -ErrorAction SilentlyContinue) { exit 1 } else { exit 0 }"'
  Pop $0
  Pop $1
  ${If} $0 != 0
    IfSilent +2
    MessageBox MB_ICONEXCLAMATION "Save your work and close ML Studio before installing."
    Abort
  ${EndIf}
!endif
FunctionEnd
Section "ML Studio"
  SetOutPath "$INSTDIR"
  File "${PAYLOAD}\ML Studio.exe"
  File "${PAYLOAD}\LICENSE"
  File "${PAYLOAD}\THIRD-PARTY-NOTICES.txt"
  File "${PAYLOAD}\READ ME.txt"
  File "${PAYLOAD}\ML Studio Source.zip"
  File "${PAYLOAD}\ML Mix Template.mls"
  File "${PAYLOAD}\runtime\*.dll"
  ReadRegStr $0 HKCU "${REGKEY}" "InstallLocation"
  ReadRegStr $1 HKCU "${LEGACY_REGKEY}" "InstallLocation"
  ${If} $0 == $INSTDIR
  ${OrIf} $1 == $INSTDIR
    ; Retire the old copies shipped beside the executable in this installation.
    Delete "$INSTDIR\Lemon Studio Source.zip"
    Delete "$INSTDIR\Lemon Starter.lmn"
    Delete "$INSTDIR\lemonstudio.exe"
  ${EndIf}
!ifndef TEST_INSTALL
  !insertmacro AddProjectAssociation "mls" "MLStudio.MlsProject"
  !insertmacro AddProjectAssociation "lmn" "MLStudio.LmnProject"
  WriteRegStr HKCU "Software\Classes\.mls" "MLStudio.MlsAssociationInitialized" "1"
!endif
  WriteUninstaller "$INSTDIR\Uninstall.exe"
!ifndef TEST_INSTALL
  ; Retire the old shortcut name when upgrading the same installation.
  ReadRegStr $0 HKCU "${REGKEY}" "InstallLocation"
  ReadRegStr $1 HKCU "${LEGACY_REGKEY}" "InstallLocation"
  ${If} $0 == $INSTDIR
  ${OrIf} $1 == $INSTDIR
    ${If} ${FileExists} "$DESKTOP\Lemon Studio.lnk"
    ${AndIfNot} ${FileExists} "${SHORTCUT}"
      Rename "$DESKTOP\Lemon Studio.lnk" "${SHORTCUT}"
    ${EndIf}
  ${EndIf}
!endif
  CreateShortcut "${SHORTCUT}" "$INSTDIR\ML Studio.exe"
  CreateDirectory "${STARTMENU}"
  CreateShortcut "${STARTMENU}\ML Studio.lnk" "$INSTDIR\ML Studio.exe"
  WriteRegStr HKCU "${REGKEY}" "DisplayName" "ML Studio - Michael Lane Edition"
  WriteRegStr HKCU "${REGKEY}" "DisplayVersion" "1.2"
  WriteRegStr HKCU "${REGKEY}" "Publisher" "Michael Lane"
  WriteRegStr HKCU "${REGKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REGKEY}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
  WriteRegStr HKCU "${REGKEY}" "QuietUninstallString" '$\"$INSTDIR\Uninstall.exe$\" /S'
  WriteRegDWORD HKCU "${REGKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${REGKEY}" "NoRepair" 1
  ReadRegStr $0 HKCU "${LEGACY_REGKEY}" "InstallLocation"
  ${If} $0 == $INSTDIR
    DeleteRegKey HKCU "${LEGACY_REGKEY}"
  ${EndIf}
  ; Use the installed app's validated cleanup, including during silent installation.
  nsExec::ExecToLog '"$INSTDIR\ML Studio.exe" --cleanup-updates'
SectionEnd
Section "Uninstall"
!ifndef TEST_INSTALL
  !insertmacro RemoveProjectAssociation "mls" "MLStudio.MlsProject"
  !insertmacro RemoveProjectAssociation "lmn" "MLStudio.LmnProject"
!endif
  Delete "${SHORTCUT}"
  Delete "${STARTMENU}\ML Studio.lnk"
  RMDir "${STARTMENU}"
  Delete "$INSTDIR\lemonstudio.exe"
  Delete "$INSTDIR\ML Studio.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  Delete "$INSTDIR\READ ME.txt"
  Delete "$INSTDIR\Lemon Studio Source.zip"
  Delete "$INSTDIR\ML Studio Source.zip"
  Delete "$INSTDIR\Lemon Starter.lmn"
  Delete "$INSTDIR\ML Mix Template.lmn"
  Delete "$INSTDIR\ML Mix Template.mls"
  Delete "$INSTDIR\concrt140.dll"
  Delete "$INSTDIR\msvcp140.dll"
  Delete "$INSTDIR\msvcp140_1.dll"
  Delete "$INSTDIR\msvcp140_2.dll"
  Delete "$INSTDIR\msvcp140_atomic_wait.dll"
  Delete "$INSTDIR\msvcp140_codecvt_ids.dll"
  Delete "$INSTDIR\vccorlib140.dll"
  Delete "$INSTDIR\vcruntime140.dll"
  Delete "$INSTDIR\vcruntime140_1.dll"
  Delete "$INSTDIR\vcruntime140_threads.dll"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${REGKEY}"
SectionEnd
