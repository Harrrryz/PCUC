; 安装程序是 32 位的，用 sysnative 才能启动 64 位的 PowerShell。
!macro PCUC_SETUP SCRIPT ACTION
  nsExec::ExecToLog '"$WINDIR\sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "${SCRIPT}" -Action ${ACTION}'
  Pop $0
!macroend

; 按安装时选的语言显示，2052 是简体中文。
!macro PCUC_TEXT ENGLISH CHINESE
  ${If} $LANGUAGE == 2052
    StrCpy $1 "${CHINESE}"
  ${Else}
    StrCpy $1 "${ENGLISH}"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; 更新时旧版本还在运行。
  ${If} ${FileExists} "$INSTDIR\recorder-agent.exe"
    !insertmacro PCUC_TEXT "Stopping the old version..." "正在停止旧版本…"
    DetailPrint $1
    !insertmacro PCUC_SETUP "$INSTDIR\setup.ps1" "Stop"
    ; 界面文件每个版本名称不同，不清理会越积越多。
    RMDir /r "$INSTDIR\web"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro PCUC_TEXT "Installing the driver and starting..." "正在安装驱动并启动…"
  DetailPrint $1
  !insertmacro PCUC_SETUP "$INSTDIR\setup.ps1" "Install"
  ${If} $0 != 0
    SetErrorLevel 1
    !insertmacro PCUC_TEXT "PCUC is installed but could not start. Restart your PC, then open PCUC.$\r$\nDetails are in $LOCALAPPDATA\PCUC\setup.log" "已安装，但没有启动成功。请重新启动电脑再打开 PCUC。$\r$\n原因记录在 $LOCALAPPDATA\PCUC\setup.log"
    MessageBox MB_OK|MB_ICONEXCLAMATION $1 /SD IDOK
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro PCUC_TEXT "Stopping..." "正在停止…"
  DetailPrint $1
  !insertmacro PCUC_SETUP "$INSTDIR\setup.ps1" "Uninstall"
!macroend