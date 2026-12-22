; Uninstalling the app takes its microphone along, but updating it doesn't.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" remove-mic'
  ${EndIf}
!macroend
