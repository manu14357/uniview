; "Open with UniView" in the Explorer. The app writes it itself, as its settings
; can also switch it off, and never becomes the usual program of a kind of file.
!macro NSIS_HOOK_POSTINSTALL
  ; An update leaves it switched off for those who did so.
  ${If} $UpdateMode = 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --register-again'
  ${Else}
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --register'
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --unregister'
  ${EndIf}
!macroend
