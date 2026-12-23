; Что установщик делает сверх обычного. Саму запись он останавливает руками новой программы:
; она дождётся, пока допишется последний клип, и понимает прежние версии.

!macro KLIPIN_RUN PROGRAM ARGS
  nsExec::Exec '"${PROGRAM}" ${ARGS}'
  Pop $0
!macroend

; Кто не закрылся по-хорошему, мешает заменить файлы.
!macro KLIPIN_CLEAR
  nsExec::Exec 'taskkill /F /IM klipin.exe /IM klipin-window.exe'
  Pop $0
!macroend

!macro NSIS_HOOK_PREINSTALL
  InitPluginsDir
  File "/oname=$PLUGINSDIR\klipin.exe" "${MAINBINARYSRCPATH}\..\klipin.exe"
  !insertmacro KLIPIN_RUN "$PLUGINSDIR\klipin.exe" "stop --wait"
  !insertmacro KLIPIN_CLEAR
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Первые версии ставились скриптом в другую папку.
  Delete "$LOCALAPPDATA\Programs\Klipin\klipin.exe"
  Delete "$LOCALAPPDATA\Programs\Klipin\klipin-window.exe"
  RMDir "$LOCALAPPDATA\Programs\Klipin"
  Delete "$SMPROGRAMS\Клипин.lnk"

  !insertmacro KLIPIN_RUN "$INSTDIR\klipin.exe" "installed"
  ; Запись должна идти сразу, даже если окно открывать не стали.
  nsis_tauri_utils::RunAsUser "$INSTDIR\klipin.exe" ""
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro KLIPIN_RUN "$INSTDIR\klipin.exe" "stop --wait"
  ${If} $UpdateMode <> 1
    !insertmacro KLIPIN_RUN "$INSTDIR\klipin.exe" "removed"
  ${EndIf}
  !insertmacro KLIPIN_CLEAR
!macroend
