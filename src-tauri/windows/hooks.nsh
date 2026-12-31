; The app was called TinyFlow up to v0.4.4, and Windows lists it apart from this one.
; Its silent uninstaller keeps the user's data, which both names share.
!macro NSIS_HOOK_POSTINSTALL
  ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\TinyFlow" "UninstallString"
  ${If} $R0 != ""
    ExecWait '$R0 /S'
  ${EndIf}
!macroend
