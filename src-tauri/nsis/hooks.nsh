; NSIS installer hooks. MailBridge lives in the notification area: if it still runs during an update or an uninstall,
; Windows locks its executable ("Error opening file for writing"). Stop it before copying and before uninstalling.
!macro NSIS_HOOK_PREINSTALL
  nsExec::Exec 'taskkill /F /T /IM mailbridge.exe'
  Sleep 800
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec 'taskkill /F /T /IM mailbridge.exe'
  Sleep 800
!macroend

; After install or update: ask Explorer to reload icons (SHCNE_ASSOCCHANGED) so the desktop shortcut, Start menu and taskbar show the new icon.
!macro NSIS_HOOK_POSTINSTALL
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend
