; Dynamic Atrio installer (NSIS 3). Per-user install, no admin rights needed.
;
; Its own names everywhere ("DynamicAtrio" folder, uninstall key, Run value and
; window class), so it never touches an Oyenza Studio install. poni.exe keeps
; upstream's file name to keep merges easy.
;
; Build (Linux/macOS/Windows with makensis):
;   makensis -DEXE=/abs/path/poni.exe -DOUTDIR=/abs/path/dist installer/poni.nsi
; tools/package.sh does this for you.

; Native 64-bit installer (the app itself is x64-only).
Target amd64-unicode
SetCompressor /SOLID lzma

!define APPNAME "Dynamic Atrio"
!define VERSION "0.13.0"
!define PUBLISHER "RA Studio"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\DynamicAtrio"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

!ifndef EXE
  !error "Pass -DEXE=<path to poni.exe>"
!endif
!ifndef OUTDIR
  !define OUTDIR "."
!endif

Name "${APPNAME}"
OutFile "${OUTDIR}/Dynamic-Atrio-Setup-${VERSION}.exe"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\DynamicAtrio"
InstallDirRegKey HKCU "Software\DynamicAtrio" "InstallDir"
BrandingText "${APPNAME} ${VERSION}"

VIProductVersion "0.13.0.0"
VIAddVersionKey "ProductName" "${APPNAME}"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "FileDescription" "Instalador de Dynamic Atrio"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (C) 2026 ${PUBLISHER}"

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "WinMessages.nsh"
!include "FileFunc.nsh"
!include "Sections.nsh"

; Ask a running copy to quit (it saves its data on WM_CLOSE), wait up to 3 s,
; then force-close with the fully qualified system taskkill.
!macro StopPoni
  FindWindow $0 "DynamicAtrio.Island"
  ${If} $0 <> 0
    SendMessage $0 ${WM_CLOSE} 0 0 /TIMEOUT=2000
    StrCpy $1 0
    ${DoWhile} $0 <> 0
      ${If} $1 >= 30
        ${Break}
      ${EndIf}
      Sleep 100
      FindWindow $0 "DynamicAtrio.Island"
      IntOp $1 $1 + 1
    ${Loop}
  ${EndIf}
  nsExec::Exec '"$SYSDIR\taskkill.exe" /IM poni.exe /F'
  Sleep 200
!macroend
!define MUI_ICON "../crates/poni/res/poni.ico"
!define MUI_UNICON "../crates/poni/res/poni.ico"
; Atrio's mark on the welcome and finish pages and in the header (tools/make_installer_art.py).
!define MUI_WELCOMEFINISHPAGE_BITMAP "art/nsis-welcome.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "art/nsis-header.bmp"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\poni.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Abrir Dynamic Atrio ahora"
!define MUI_WELCOMEPAGE_TITLE "Te damos la bienvenida a Dynamic Atrio"
!define MUI_WELCOMEPAGE_TEXT "Dynamic Atrio pone una isla viva arriba de tu pantalla: música con letras, tu día, enfoque, archivos, tareas y más, conectada con Atrio.$\r$\n$\r$\nSe instala solo para ti. Windows solo pide permiso para dejarla leer tus avisos, y puedes quitar esa opción."

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Spanish"

Section "Dynamic Atrio" SecMain
  SectionIn RO
  ; Close a running copy so the exe can be replaced.
  !insertmacro StopPoni
  SetOutPath "$INSTDIR"
  File "/oname=poni.exe" "${EXE}"
  ; The licenses of what poni.exe is built from (mecab-ipadic asks for its notice in every copy).
  File "../THIRD-PARTY-NOTICES.txt"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${APPNAME}.lnk" "$INSTDIR\poni.exe" "" "$INSTDIR\poni.exe" 0
  WriteRegStr HKCU "Software\DynamicAtrio" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APPNAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\poni.exe"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" 7680
  ; An installer downloaded from Atrio carries a one-time sign-in in its file name
  ; (Atrio's docs/isla.md, "Installer already signed in"): the island reads the name
  ; once at start and deletes it (crates/poni/src/paths.rs, installer_name_path).
  CreateDirectory "$LOCALAPPDATA\DynamicAtrio"
  FileOpen $0 "$LOCALAPPDATA\DynamicAtrio\instalador.txt" w
  FileWrite $0 "$EXEFILE"
  FileClose $0
SectionEnd

Section "Iniciar Dynamic Atrio con Windows" SecAutostart
  ; Same value the app's own "Start with Windows" toggle writes.
  WriteRegStr HKCU "${RUN_KEY}" "DynamicAtrio" '"$INSTDIR\poni.exe"'
SectionEnd

; Windows' notifications (WhatsApp, Telegram...) on the island: the signed package with
; external location gives the installed poni.exe the identity Windows asks for
; (docs/avisos-windows.md). Windows may ask once to trust its certificate for the PC.
Section "Leer avisos de Windows (WhatsApp, Telegram)" SecAvisos
  SetOutPath "$INSTDIR\avisos"
  File "sparse/DynamicAtrio-avisos.msix"
  File "sparse/DynamicAtrio-avisos.cer"
  File "../tools/avisos-windows.ps1"
  SetOutPath "$INSTDIR"
  DetailPrint "Activando los avisos de Windows..."
  nsExec::ExecToLog 'powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\avisos\avisos-windows.ps1" -Registrar "$INSTDIR"'
  Pop $0
  ${If} $0 != 0
    DetailPrint "Los avisos de Windows no se activaron. La isla funciona igual; vuelve a instalar para intentarlo otra vez."
  ${EndIf}
SectionEnd

; The app's own update runs this Setup silently: `/S /reopen` (crates/poni/src/services/update.rs).
Function .onInit
  ; Silent: Start with Windows stays as the person set it (the Run value already points here).
  ${If} ${Silent}
    !insertmacro UnselectSection ${SecAutostart}
    ; The identity stays registered for this folder through an update: no question from Windows.
    !insertmacro UnselectSection ${SecAvisos}
  ${EndIf}
FunctionEnd

Function .onInstSuccess
  ; The finish page's "Abrir Dynamic Atrio ahora" never shows in silent mode: /reopen starts it.
  ${If} ${Silent}
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "/reopen" $R1
    ${IfNot} ${Errors}
      Exec '"$INSTDIR\poni.exe"'
    ${EndIf}
  ${EndIf}
FunctionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "La app Dynamic Atrio y un acceso directo en el menú Inicio."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecAutostart} "Abre Dynamic Atrio al iniciar sesión. Puedes cambiarlo después desde su menú."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecAvisos} "Deja que la isla muestre los avisos de WhatsApp, Telegram y otras apps. Windows puede pedir permiso una vez."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  !insertmacro StopPoni
  ; The notifications identity (tools/avisos-windows.ps1), if it was registered for this folder.
  nsExec::Exec 'powershell.exe -NoProfile -NonInteractive -Command "Get-AppxPackage RAStudio.DynamicAtrio | Remove-AppxPackage"'
  Delete "$INSTDIR\poni.exe"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  Delete "$INSTDIR\avisos\DynamicAtrio-avisos.msix"
  Delete "$INSTDIR\avisos\DynamicAtrio-avisos.cer"
  Delete "$INSTDIR\avisos\avisos-windows.ps1"
  Delete "$INSTDIR\avisos\registro.txt"
  RMDir "$INSTDIR\avisos"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APPNAME}.lnk"
  DeleteRegValue HKCU "${RUN_KEY}" "DynamicAtrio"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\DynamicAtrio"
  ; Cache and log (lyrics lookups name the songs you played) go too.
  RMDir /r "$LOCALAPPDATA\DynamicAtrio"
  ; Your settings and data (tasks, shelf, focus history) in %APPDATA%\DynamicAtrio are kept.
SectionEnd
