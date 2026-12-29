; 安装程序是 32 位的，用 sysnative 才能启动 64 位的 PowerShell。
!macro PCUC_SETUP SCRIPT ACTION
  nsExec::ExecToLog '"$WINDIR\sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "${SCRIPT}" -Action ${ACTION}'
  Pop $0
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; 更新时旧版本还在运行。
  ${If} ${FileExists} "$INSTDIR\recorder-agent.exe"
    DetailPrint "正在停止旧版本…"
    !insertmacro PCUC_SETUP "$INSTDIR\setup.ps1" "Stop"
    ; 界面文件每个版本名称不同，不清理会越积越多。
    RMDir /r "$INSTDIR\web"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "正在安装驱动并启动…"
  !insertmacro PCUC_SETUP "$INSTDIR\setup.ps1" "Install"
  ${If} $0 != 0
    SetErrorLevel 1
    MessageBox MB_OK|MB_ICONEXCLAMATION "已安装，但没有启动成功。请重新启动电脑再打开 PCUC。$\r$\n原因记录在 $LOCALAPPDATA\PCUC\setup.log" /SD IDOK
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DetailPrint "正在停止…"
  !insertmacro PCUC_SETUP "$INSTDIR\setup.ps1" "Uninstall"
!macroend