; Kerno Custom NSIS Installer Hooks
; Adds clean "使用 Kerno 打开" Windows Explorer context menu for Markdown files
; and removes it cleanly on uninstall.

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\.md\shell\OpenWithKerno" "" "使用 Kerno 打开"
  WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\.md\shell\OpenWithKerno" "Icon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\.md\shell\OpenWithKerno\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'

  WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\.markdown\shell\OpenWithKerno" "" "使用 Kerno 打开"
  WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\.markdown\shell\OpenWithKerno" "Icon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\.markdown\shell\OpenWithKerno\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey SHCTX "Software\Classes\SystemFileAssociations\.md\shell\OpenWithKerno"
  DeleteRegKey SHCTX "Software\Classes\SystemFileAssociations\.markdown\shell\OpenWithKerno"
!macroend
