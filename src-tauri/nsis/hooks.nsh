; Kerno Custom NSIS Installer Hooks
; Full Windows file association registration (.md, .markdown, .mdown, .mkd, .mkdn, .mdwn, .txt),
; Windows 10/11 Default Apps Capabilities registration, Explorer right-click menu,
; and immediate SHChangeNotify icon refresh.

!macro KERNO_REGISTER_MD_EXT EXT
  WriteRegStr SHCTX "Software\Classes\${EXT}" "" "Kerno.Markdown"
  WriteRegStr SHCTX "Software\Classes\${EXT}\OpenWithProgids" "Kerno.Markdown" ""
  WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\${EXT}\shell\OpenWithKerno" "" "使用 Kerno 打开"
  WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\${EXT}\shell\OpenWithKerno" "Icon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\${EXT}\shell\OpenWithKerno\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  WriteRegStr SHCTX "Software\Classes\Applications\${MAINBINARYNAME}.exe\SupportedTypes" "${EXT}" ""
  WriteRegStr SHCTX "Software\Kerno\Capabilities\FileAssociations" "${EXT}" "Kerno.Markdown"
!macroend

!macro KERNO_UNREGISTER_MD_EXT EXT
  DeleteRegValue SHCTX "Software\Classes\${EXT}\OpenWithProgids" "Kerno.Markdown"
  DeleteRegKey SHCTX "Software\Classes\SystemFileAssociations\${EXT}\shell\OpenWithKerno"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; 1. Dedicated ProgID for Kerno Markdown documents
  WriteRegStr SHCTX "Software\Classes\Kerno.Markdown" "" "Markdown 文档 (Kerno)"
  WriteRegStr SHCTX "Software\Classes\Kerno.Markdown\DefaultIcon" "" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr SHCTX "Software\Classes\Kerno.Markdown\shell\open" "" "使用 Kerno 打开"
  WriteRegStr SHCTX "Software\Classes\Kerno.Markdown\shell\open" "Icon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr SHCTX "Software\Classes\Kerno.Markdown\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'

  ; 2. Application entry for Windows "Open With"
  WriteRegStr SHCTX "Software\Classes\Applications\${MAINBINARYNAME}.exe" "FriendlyAppName" "Kerno"
  WriteRegStr SHCTX "Software\Classes\Applications\${MAINBINARYNAME}.exe\DefaultIcon" "" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr SHCTX "Software\Classes\Applications\${MAINBINARYNAME}.exe\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'

  ; 3. Windows 10/11 RegisteredApplications & Capabilities (for Settings -> Default Apps)
  WriteRegStr SHCTX "Software\Kerno\Capabilities" "ApplicationName" "Kerno"
  WriteRegStr SHCTX "Software\Kerno\Capabilities" "ApplicationDescription" "Minimalist Rust-powered Markdown Editor"
  WriteRegStr SHCTX "Software\RegisteredApplications" "Kerno" "Software\Kerno\Capabilities"

  ; 4. Register Markdown extensions (.md, .markdown, .mdown, .mkd, .mkdn, .mdwn)
  !insertmacro KERNO_REGISTER_MD_EXT ".md"
  !insertmacro KERNO_REGISTER_MD_EXT ".markdown"
  !insertmacro KERNO_REGISTER_MD_EXT ".mdown"
  !insertmacro KERNO_REGISTER_MD_EXT ".mkd"
  !insertmacro KERNO_REGISTER_MD_EXT ".mkdn"
  !insertmacro KERNO_REGISTER_MD_EXT ".mdwn"

  ; 5. Register .txt in OpenWith & Default Apps (without overriding Notepad default)
  WriteRegStr SHCTX "Software\Classes\.txt\OpenWithProgids" "Kerno.Markdown" ""
  WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\.txt\shell\OpenWithKerno" "" "使用 Kerno 打开"
  WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\.txt\shell\OpenWithKerno" "Icon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\.txt\shell\OpenWithKerno\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  WriteRegStr SHCTX "Software\Classes\Applications\${MAINBINARYNAME}.exe\SupportedTypes" ".txt" ""
  WriteRegStr SHCTX "Software\Kerno\Capabilities\FileAssociations" ".txt" "Kerno.Markdown"

  ; 6. Immediately notify Windows Explorer to refresh file icons and associations
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  !insertmacro KERNO_UNREGISTER_MD_EXT ".md"
  !insertmacro KERNO_UNREGISTER_MD_EXT ".markdown"
  !insertmacro KERNO_UNREGISTER_MD_EXT ".mdown"
  !insertmacro KERNO_UNREGISTER_MD_EXT ".mkd"
  !insertmacro KERNO_UNREGISTER_MD_EXT ".mkdn"
  !insertmacro KERNO_UNREGISTER_MD_EXT ".mdwn"
  !insertmacro KERNO_UNREGISTER_MD_EXT ".txt"

  DeleteRegKey SHCTX "Software\Classes\Kerno.Markdown"
  DeleteRegKey SHCTX "Software\Classes\Applications\${MAINBINARYNAME}.exe"
  DeleteRegValue SHCTX "Software\RegisteredApplications" "Kerno"
  DeleteRegKey SHCTX "Software\Kerno"

  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
!macroend
