; Halowake Windows NSIS installer hooks.
; A matching filename does not establish ownership. Leave earlier installations,
; their uninstall records, user data and shortcuts in place on every path.
!macro NSIS_HOOK_PREINSTALL
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Respect the installer's shell context and any existing desktop entry.
  IfFileExists "$INSTDIR\${MAINBINARYNAME}.exe" 0 halowake_hook_done
  IfFileExists "$DESKTOP\${PRODUCTNAME}.lnk" halowake_hook_done 0
  ClearErrors
  CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
  IfErrors halowake_hook_done
  !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
  halowake_hook_done:
!macroend
