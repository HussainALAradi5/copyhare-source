; CopyHare's own registry entries go with it. An update runs the old uninstaller too, and keeps them.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "CopyHare"
    DeleteRegKey HKCU "Software\Classes\Directory\shell\CopyHare.Send"
    DeleteRegKey HKCU "Software\Classes\Directory\shell\CopyHare.Move"
    DeleteRegKey HKCU "Software\Classes\*\shell\CopyHare.Send"
    DeleteRegKey HKCU "Software\Classes\*\shell\CopyHare.Move"
  ${EndIf}
!macroend

; "Delete the application data" also removes what CopyHare keeps itself: its database, logs, ADB, and
; the answers for the command line.
; Each by name, because the program was in the same folder and the user may keep something else there.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    ; CopyHare's own adb.exe may still run and would keep its folder. Only that one is ended, by its path:
    ; `adb kill-server` would also stop the server of Android Studio or an emulator, which share one port.
    ${If} ${FileExists} "$LOCALAPPDATA\CopyHare\platform-tools\adb.exe"
      nsExec::Exec `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "Get-CimInstance Win32_Process | Where-Object { $$_.ExecutablePath -eq ($$env:LOCALAPPDATA + '\CopyHare\platform-tools\adb.exe') } | ForEach-Object { Stop-Process -Id $$_.ProcessId -Force }"`
      Pop $0
      Sleep 500
    ${EndIf}
    ; The web view closes a moment after CopyHare and holds its files until then: try again for up to 10 seconds.
    ${For} $0 1 20
      ${IfNot} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\*.*"
        ${ExitFor}
      ${EndIf}
      Sleep 500
      RMDir /r "$LOCALAPPDATA\${BUNDLEID}"
    ${Next}
    RMDir /r "$LOCALAPPDATA\CopyHare\platform-tools"
    RMDir /r "$LOCALAPPDATA\CopyHare\logs"
    RMDir /r "$LOCALAPPDATA\CopyHare\cli"
    Delete "$LOCALAPPDATA\CopyHare\copyhare.db*"
    Delete "$LOCALAPPDATA\CopyHare\copyhare-damaged-*"
    RMDir "$LOCALAPPDATA\CopyHare"
  ${EndIf}
!macroend

; Over an older version the page "Already installed" starts with updating instead of uninstalling first.
; Tauri has no setting for it, but keeps the choice in $ReinstallPageCheck. This hook runs after that
; variable is known and before the window is made.
!macro NSIS_HOOK_PREFINISHPAGE
  !define MUI_CUSTOMFUNCTION_GUIINIT PreferUpdate
  Function PreferUpdate
    ReadRegStr $0 SHCTX "${UNINSTKEY}" "DisplayVersion"
    ${If} $0 != ""
      nsis_tauri_utils::SemverCompare "${VERSION}" $0
      Pop $0
      ${If} $0 = 1
        StrCpy $ReinstallPageCheck 2
      ${EndIf}
    ${EndIf}
  FunctionEnd
!macroend

; Windows can hold copyhare.exe for a moment after CopyHare has ended. Without a window the installer then skips the
; file and still reports success, so the old version would stay: try again for up to 20 seconds, then fail openly.
!macro NSIS_HOOK_POSTINSTALL
  SetOverwrite try
  ${For} $0 1 40
    ClearErrors
    File "/oname=$INSTDIR\${MAINBINARYNAME}.exe" "${MAINBINARYSRCPATH}"
    ${IfNot} ${Errors}
      ${ExitFor}
    ${EndIf}
    Sleep 500
  ${Next}
  SetOverwrite on
  ; Reading the error flag clears it, so the count tells that every try failed.
  ${If} $0 > 40
    ; An update starts CopyHare again itself, here the old version, which then says that the update failed.
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "/R" $R1
    ${IfNot} ${Errors}
      ${GetOptions} $R0 "/ARGS" $R1
      nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" "$R1"
    ${EndIf}
    SetErrorLevel 1
    Abort "CopyHare's program file is in use. Close CopyHare and run the installer again."
  ${EndIf}
!macroend
