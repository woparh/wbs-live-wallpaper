; WBS Live Wallpaper — установщик Windows (NSIS 3, Unicode, MUI2)
; Per-user установка в %LOCALAPPDATA%\Programs\WBS Live Wallpaper, без прав администратора.
; Сборка: tools\build-installer.ps1 (makensis setup.nsi из папки installer).

Unicode True

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"

!ifndef VERSION
  !define VERSION "1.1.0"
!endif
!ifndef SOURCE_EXE
  !define SOURCE_EXE "..\target\release\wbs-live-wallpaper.exe"
!endif
!ifndef LICENSE_FILE
  !define LICENSE_FILE "..\LICENSE.txt"
!endif

!define APP_NAME "WBS Live Wallpaper"
!define APP_EXE "wbs-live-wallpaper.exe"
!define APP_ID "WBSLiveWallpaper"
!define COMPANY "WopBlockStudio (WBS)"
!define WEBSITE "https://wopblockstudio.ru"
!define SHORTCUT_NAME "WBS Live Wallpaper"
!define REG_UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}"
!define REG_APP "Software\WopBlockStudio\WBS Live Wallpaper"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define RUN_VALUE "WBS Live Wallpaper"

Name "${APP_NAME}"
Caption "${APP_NAME} — установка"
OutFile "..\dist\WBS-Live-Wallpaper-Setup-${VERSION}-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\${APP_NAME}"
InstallDirRegKey HKCU "${REG_APP}" "InstallDir"
RequestExecutionLevel user
BrandingText "${APP_NAME} · WopBlockStudio (WBS)"
ShowInstDetails show
ShowUninstDetails show
SetCompressor /SOLID lzma

; ───────────── Оформление MUI2 в стиле WBS ─────────────
!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_ABORTWARNING
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "header.bmp"
!define MUI_HEADERIMAGE_RIGHT
!define MUI_WELCOMEFINISHPAGE_BITMAP "banner.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "banner.bmp"
!define MUI_COMPONENTSPAGE_SMALLDESC
; Запуск через ShellExecute (как двойной клик по ярлыку): NSIS `Exec` передаёт
; процессу состояние окна, из-за которого eframe/winit стартует свёрнутым.
; MUI_FINISHPAGE_RUN нужен для галочки, RUN_FUNCTION — для самого запуска.
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_FUNCTION RunApp
!define MUI_FINISHPAGE_NOREBOOTSUPPORT
!define MUI_UNCONFIRMPAGE_TEXT_TOP "$(UnconfirmText)"

; ───────────── Строки на русском и английском ─────────────
!ifndef LANG_RUSSIAN
  !define LANG_RUSSIAN 1049
!endif
!ifndef LANG_ENGLISH
  !define LANG_ENGLISH 1033
!endif

LangString SecMainName ${LANG_RUSSIAN} "WBS Live Wallpaper — программа"
LangString SecMainName ${LANG_ENGLISH} "WBS Live Wallpaper application"
LangString SecMainDesc ${LANG_RUSSIAN} "Сама программа, лицензионное соглашение и ярлык в меню «Пуск»."
LangString SecMainDesc ${LANG_ENGLISH} "The application, license agreement and Start menu shortcut."
LangString SecDesktopName ${LANG_RUSSIAN} "Ярлык на рабочем столе"
LangString SecDesktopName ${LANG_ENGLISH} "Desktop shortcut"
LangString SecDesktopDesc ${LANG_RUSSIAN} "Ярлык «WBS Live Wallpaper» на рабочем столе."
LangString SecDesktopDesc ${LANG_ENGLISH} "A WBS Live Wallpaper shortcut on the desktop."
LangString UnconfirmText ${LANG_RUSSIAN} "Программа, ярлыки и автозапуск будут удалены. Настройки, обновления и видео останутся в вашем профиле.$\r$\n$\r$\nНажмите «Удалить», чтобы продолжить."
LangString UnconfirmText ${LANG_ENGLISH} "The application, shortcuts and autostart entry will be removed. Settings, updates and videos stay in your profile.$\r$\n$\r$\nClick Uninstall to continue."
LangString LnkDesc ${LANG_RUSSIAN} "WBS Live Wallpaper — живые видео-обои для Windows"
LangString LnkDesc ${LANG_ENGLISH} "WBS Live Wallpaper — live video wallpapers for Windows"
LangString UninstDone ${LANG_RUSSIAN} "WBS Live Wallpaper удалён. Настройки сохранены в профиле пользователя."
LangString UninstDone ${LANG_ENGLISH} "WBS Live Wallpaper has been removed. Settings are kept in your user profile."

; ───────────── Страницы ─────────────
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "English"

; ───────────── Секции установки ─────────────
Section "$(SecMainName)" SecMain
  SectionIn RO
  SetShellVarContext current

  ; Если программа уже запущена — вежливо просим её закрыться (вернёт обои рабочего стола).
  Call StopRunning

  SetOutPath "$INSTDIR"
  SetOverwrite on
  File "${SOURCE_EXE}"
  File "${LICENSE_FILE}"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Ярлык в меню «Пуск».
  CreateDirectory "$SMPROGRAMS"
  CreateShortcut "$SMPROGRAMS\${SHORTCUT_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0 SW_SHOWNORMAL "" "$(LnkDesc)"

  ; Сведения о программе (для переустановки и деинсталлятора).
  WriteRegStr HKCU "${REG_APP}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${REG_APP}" "Version" "${VERSION}"

  ; «Установленные приложения» Windows.
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegStr HKCU "${REG_UNINSTALL}" "DisplayName" "${APP_NAME} — WopBlockStudio"
  WriteRegStr HKCU "${REG_UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${REG_UNINSTALL}" "Publisher" "${COMPANY}"
  WriteRegStr HKCU "${REG_UNINSTALL}" "DisplayIcon" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "${REG_UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REG_UNINSTALL}" "UninstallString" "$\"$INSTDIR\Uninstall.exe$\""
  WriteRegStr HKCU "${REG_UNINSTALL}" "QuietUninstallString" "$\"$INSTDIR\Uninstall.exe$\" /S"
  WriteRegStr HKCU "${REG_UNINSTALL}" "URLInfoAbout" "${WEBSITE}"
  WriteRegDWORD HKCU "${REG_UNINSTALL}" "EstimatedSize" $0
  WriteRegDWORD HKCU "${REG_UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${REG_UNINSTALL}" "NoRepair" 1

  ; Автозапуск при первом запуске установленной копии включает сама программа
  ; (тумблер в настройках и в меню трея), поэтому установщик реестр Run не трогает.
SectionEnd

Section "$(SecDesktopName)" SecDesktop
  SetShellVarContext current
  CreateShortcut "$DESKTOP\${SHORTCUT_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0 SW_SHOWNORMAL "" "$(LnkDesc)"
SectionEnd

; ───────────── Описания компонентов ─────────────
!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "$(SecMainDesc)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "$(SecDesktopDesc)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; ───────────── Функции ─────────────
Function .onInit
  SetShellVarContext current
FunctionEnd

; Запуск программы на странице «Готово».
Function RunApp
  ExecShell "open" "$INSTDIR\${APP_EXE}"
FunctionEnd

; Мягко закрыть запущенную программу через `--exit`; если за 3 секунды не вышла —
; завершить процесс (только этот exe, не трогая остальные файлы).
Function StopRunning
  IfFileExists "$INSTDIR\${APP_EXE}" 0 done
  nsExec::Exec '"$INSTDIR\${APP_EXE}" --exit'
  Pop $0
  StrCpy $1 0
  loop:
    Sleep 500
    nsExec::Exec `cmd /c tasklist /FI "IMAGENAME eq ${APP_EXE}" /NH | find /I "${APP_EXE}" >nul`
    Pop $0
    ${If} $0 != 0
      Goto done
    ${EndIf}
    IntOp $1 $1 + 1
    ${If} $1 < 6
      Goto loop
    ${EndIf}
  nsExec::Exec `cmd /c taskkill /F /IM ${APP_EXE} >nul 2>&1`
  Pop $0
  Sleep 700
  done:
FunctionEnd

; ───────────── Деинсталлятор ─────────────
Section "Uninstall"
  SetShellVarContext current

  Call un.StopRunning

  Delete "$SMPROGRAMS\${SHORTCUT_NAME}.lnk"
  Delete "$DESKTOP\${SHORTCUT_NAME}.lnk"

  ; Запись автозапуска удаляем, только если она указывает на нашу папку.
  ReadRegStr $0 HKCU "${RUN_KEY}" "${RUN_VALUE}"
  ${If} $0 != ""
    ReadRegStr $1 HKCU "${REG_APP}" "InstallDir"
    ${If} $1 == ""
      StrCpy $1 "$INSTDIR"
    ${EndIf}
    ${If} $0 == "$\"$1\${APP_EXE}$\" --minimized"
    ${OrIf} $0 == "$\"$1\${APP_EXE}$\""
      DeleteRegValue HKCU "${RUN_KEY}" "${RUN_VALUE}"
    ${EndIf}
  ${EndIf}

  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${REG_UNINSTALL}"
  DeleteRegKey HKCU "${REG_APP}"

  DetailPrint "$(UninstDone)"
SectionEnd

Function un.onInit
  SetShellVarContext current
FunctionEnd

; Копия функции для деинсталлятора (un.StopRunning).
Function un.StopRunning
  IfFileExists "$INSTDIR\${APP_EXE}" 0 done
  nsExec::Exec '"$INSTDIR\${APP_EXE}" --exit'
  Pop $0
  StrCpy $1 0
  loop:
    Sleep 500
    nsExec::Exec `cmd /c tasklist /FI "IMAGENAME eq ${APP_EXE}" /NH | find /I "${APP_EXE}" >nul`
    Pop $0
    ${If} $0 != 0
      Goto done
    ${EndIf}
    IntOp $1 $1 + 1
    ${If} $1 < 6
      Goto loop
    ${EndIf}
  nsExec::Exec `cmd /c taskkill /F /IM ${APP_EXE} >nul 2>&1`
  Pop $0
  Sleep 700
  done:
FunctionEnd
