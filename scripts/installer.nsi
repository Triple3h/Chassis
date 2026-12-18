; Chassis Windows 安装器（NSIS，由 scripts/pack-win.mjs 通过 makensis 调用）。
;
; 设计：
;   - 每用户安装（%LOCALAPPDATA%\Programs\Chassis），不要管理员权限、不弹 UAC；
;     与壳自更新兼容（helper 在安装目录同卷 rename 整个目录，用户目录天然可写）。
;   - 覆盖更新：已装过则沿用旧安装目录；先结束运行中的 Chassis / 内核，再清空旧目录后写入。
;     数据在 %APPDATA%\Chassis，不在安装目录，覆盖安装不碰。
;   - 静默安装：`Chassis-x.y.z-win-x64-setup.exe /S`（可选 `/D=<目录>` 指定安装位置）。
;
; 由 pack-win.mjs 传入：-DVERSION -DARCH -DSRC_DIR -DOUT_FILE -DICON_FILE
Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"

!define APP_NAME "Chassis"
!define APP_EXE "Chassis.exe"
!define REG_UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}"
!define REG_APP "Software\${APP_NAME}"

Name "${APP_NAME}"
OutFile "${OUT_FILE}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\${APP_NAME}"
InstallDirRegKey HKCU "${REG_APP}" "InstallLocation"
SetCompressor /SOLID lzma
BrandingText "${APP_NAME} ${VERSION}"

VIProductVersion "${VERSION_QUAD}"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "FileDescription" "${APP_NAME} 安装程序"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

!define MUI_ICON "${ICON_FILE}"
!define MUI_UNICON "${ICON_FILE}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

; 识别「zip 绿色版」旧安装：它没有注册表登记，只能从侧面找到所在目录——
;   1. 正在运行的 Chassis.exe 的路径；
;   2. 开机自启项 HKCU\...\Run\Chassis 指向的 exe。
; 找到的目录必须同时有 Chassis.exe 与 resources\（和壳自更新认安装位的口径一致），
; 且当前用户可写（装在 Program Files 之类需要管理员的位置就放弃，走默认目录）。
; 已有安装器登记（InstallLocation）时不做探测，沿用登记的位置。
Function .onInit
  ReadRegStr $0 HKCU "${REG_APP}" "InstallLocation"
  StrCmp $0 "" 0 done
  InitPluginsDir
  nsExec::ExecToStack `powershell -NoProfile -NonInteractive -Command "$$q=[char]34; $$c=@(); $$p=Get-Process -Name Chassis -ErrorAction SilentlyContinue | Select-Object -First 1; if($$p){$$c+=$$p.Path}; $$r=(Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue).Chassis; if($$r){ if($$r -match ('^\s*'+$$q+'([^'+$$q+']+)')){$$c+=$$matches[1]} else {$$c+=($$r -split ' --')[0].Trim()} }; foreach($$e in $$c){ $$d=Split-Path $$e -Parent; if((Test-Path (Join-Path $$d 'Chassis.exe')) -and (Test-Path (Join-Path $$d 'resources'))){ [Console]::Out.Write($$d); break } }"`
  Pop $1
  Pop $2
  StrCmp $1 "0" 0 done
  StrCmp $2 "" done
  ; 可写性探测
  ClearErrors
  FileOpen $3 "$2\.chassis-write-test" w
  IfErrors done
  FileClose $3
  Delete "$2\.chassis-write-test"
  StrCpy $INSTDIR $2
done:
FunctionEnd

; 结束运行中的壳与内核（覆盖更新前必须：运行中的 exe 与所在目录在 Windows 上都被锁）
Function KillRunning
  nsExec::Exec 'taskkill /F /T /IM "${APP_EXE}"'
  Pop $0
  nsExec::Exec 'taskkill /F /T /IM "launcher-kernel.exe"'
  Pop $0
  Sleep 800
FunctionEnd

Section "Install"
  Call KillRunning

  ; 覆盖更新：清掉旧文件再写入，避免旧版本残留（资源 / 插件目录结构会变）
  RMDir /r "$INSTDIR\resources"
  Delete "$INSTDIR\${APP_EXE}"

  SetOutPath "$INSTDIR"
  File /r "${SRC_DIR}\*.*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}"
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}"

  WriteRegStr HKCU "${REG_APP}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REG_UNINST}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${REG_UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${REG_UNINST}" "Publisher" "${APP_NAME}"
  WriteRegStr HKCU "${REG_UNINST}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "${REG_UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REG_UNINST}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${REG_UNINST}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${REG_UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${REG_UNINST}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${REG_UNINST}" "EstimatedSize" "$0"

  ; 静默安装（/S，含被壳自更新之外的手动静默升级）结束后自动拉起
  IfSilent 0 +2
  Exec '"$INSTDIR\${APP_EXE}"'
SectionEnd

Section "Uninstall"
  Call un.KillRunning
  RMDir /r "$INSTDIR"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  DeleteRegKey HKCU "${REG_UNINST}"
  DeleteRegKey HKCU "${REG_APP}"
  ; 用户数据（%APPDATA%\Chassis）有意保留
SectionEnd

Function un.KillRunning
  nsExec::Exec 'taskkill /F /T /IM "${APP_EXE}"'
  Pop $0
  nsExec::Exec 'taskkill /F /T /IM "launcher-kernel.exe"'
  Pop $0
  Sleep 800
FunctionEnd
