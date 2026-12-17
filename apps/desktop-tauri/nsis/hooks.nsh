; MapleOS NSIS Installer & Uninstaller Hooks
!macro NSIS_HOOK_PREINSTALL
  nsExec::ExecToLog 'taskkill /IM magpie-deck.exe /T /F'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "是否同时删除 MapleOS 个人历史账本与配对配置 (~/.magpie-deck)？$\n选「否」将安全保留您的历史数据（推荐）。$\n$\nDelete MapleOS personal ledger & pairing data (~/.magpie-deck)? Click No to keep your data (recommended)." IDNO keep_user_data
    RMDir /r "$PROFILE\.magpie-deck"
  keep_user_data:
!macroend
