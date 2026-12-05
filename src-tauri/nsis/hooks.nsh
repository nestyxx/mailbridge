; Crochets de l'installeur NSIS (commentaires sans accent : makensis lit ce fichier sans BOM).
; MailBridge vit dans la zone de notification : s'il tourne encore pendant une mise a jour ou une desinstallation, Windows verrouille
; son executable (« Error opening file for writing »). On l'arrete avant de copier et avant de desinstaller.
!macro NSIS_HOOK_PREINSTALL
  nsExec::Exec 'taskkill /F /T /IM mailbridge.exe'
  Sleep 800
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec 'taskkill /F /T /IM mailbridge.exe'
  Sleep 800
!macroend

; Apres l'installation ou la mise a jour : demande a l'Explorateur de relire les icones (SHCNE_ASSOCCHANGED), pour que le raccourci du
; bureau, le menu Demarrer et la barre des taches montrent la nouvelle icone.
!macro NSIS_HOOK_POSTINSTALL
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend
