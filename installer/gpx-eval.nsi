; Installer for GPX Eval. Installs for the current user, without admin rights.
;
;   makensis -DVERSION=0.1.0 -DBIN=<folder with both programs> installer/gpx-eval.nsi

Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"

!ifndef VERSION
  !error "Please pass -DVERSION=x.y.z"
!endif
!ifndef BIN
  !define BIN "..\target\release"
!endif
!ifndef OUT
  !define OUT "gpx-eval-${VERSION}-setup.exe"
!endif

!define APP "GPX Eval"
!define PROGID "GPXEval.Track"
!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\GPXEval"

Name "${APP}"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\GPX Eval"
InstallDirRegKey HKCU "${UNINST}" "InstallLocation"
SetCompressor /SOLID lzma
ManifestDPIAware true

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "FileDescription" "${APP} Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Apache License 2.0"

!define MUI_ICON "gpx-eval.ico"
!define MUI_UNICON "gpx-eval.ico"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_WELCOMEFINISHPAGE_BITMAP "welcome.bmp"
!define MUI_FINISHPAGE_RUN "$INSTDIR\gpx-eval.exe"

!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; The Windows language is chosen automatically, English for all others.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "Polish"
!insertmacro MUI_LANGUAGE "Norwegian"

LangString DESKTOP ${LANG_ENGLISH} "Desktop shortcut"
LangString DESKTOP ${LANG_SPANISH} "Acceso directo en el escritorio"
LangString DESKTOP ${LANG_GERMAN} "Verknüpfung auf dem Desktop"
LangString DESKTOP ${LANG_FRENCH} "Raccourci sur le Bureau"
LangString DESKTOP ${LANG_POLISH} "Skrót na pulpicie"
LangString DESKTOP ${LANG_NORWEGIAN} "Snarvei på skrivebordet"

LangString OPENWITH ${LANG_ENGLISH} "GPX files: entry under “Open with”"
LangString OPENWITH ${LANG_SPANISH} "Archivos GPX: entrada en «Abrir con»"
LangString OPENWITH ${LANG_GERMAN} "GPX-Dateien: Eintrag unter „Öffnen mit“"
LangString OPENWITH ${LANG_FRENCH} "Fichiers GPX : entrée dans « Ouvrir avec »"
LangString OPENWITH ${LANG_POLISH} "Pliki GPX: pozycja w „Otwórz za pomocą”"
LangString OPENWITH ${LANG_NORWEGIAN} "GPX-filer: oppføring under «Åpne med»"

LangString TRACK ${LANG_ENGLISH} "GPX track"
LangString TRACK ${LANG_SPANISH} "Recorrido GPX"
LangString TRACK ${LANG_GERMAN} "GPX-Strecke"
LangString TRACK ${LANG_FRENCH} "Parcours GPX"
LangString TRACK ${LANG_POLISH} "Trasa GPX"
LangString TRACK ${LANG_NORWEGIAN} "GPX-spor"

LangString RUNNING ${LANG_ENGLISH} "GPX Eval is still running. Please close its window, wait a few seconds and try again."
LangString RUNNING ${LANG_SPANISH} "GPX Eval sigue en marcha. Cierra su ventana, espera unos segundos e inténtalo de nuevo."
LangString RUNNING ${LANG_GERMAN} "GPX Eval läuft noch. Bitte schließe das Fenster, warte einige Sekunden und versuche es erneut."
LangString RUNNING ${LANG_FRENCH} "GPX Eval est encore ouvert. Fermez sa fenêtre, attendez quelques secondes et réessayez."
LangString RUNNING ${LANG_POLISH} "GPX Eval nadal działa. Zamknij jego okno, odczekaj kilka sekund i spróbuj ponownie."
LangString RUNNING ${LANG_NORWEGIAN} "GPX Eval kjører fortsatt. Lukk vinduet, vent noen sekunder og prøv igjen."

LangString SETTINGS ${LANG_ENGLISH} "Also delete your settings and the stored surface data? Your GPX files are not touched."
LangString SETTINGS ${LANG_SPANISH} "¿Borrar también tus ajustes y los datos de terreno guardados? Tus archivos GPX no se tocan."
LangString SETTINGS ${LANG_GERMAN} "Auch deine Einstellungen und die gespeicherten Bodendaten löschen? Deine GPX-Dateien bleiben unberührt."
LangString SETTINGS ${LANG_FRENCH} "Supprimer aussi vos réglages et les données de terrain enregistrées ? Vos fichiers GPX ne sont pas touchés."
LangString SETTINGS ${LANG_POLISH} "Usunąć także ustawienia i zapisane dane o podłożu? Twoje pliki GPX pozostaną nietknięte."
LangString SETTINGS ${LANG_NORWEGIAN} "Slette også innstillingene og de lagrede dataene om underlaget? GPX-filene dine røres ikke."

; A running program cannot be replaced. Opening it for writing shows whether
; it runs.
!macro WaitUntilClosed
  ${If} ${FileExists} "$INSTDIR\gpx-eval.exe"
    ${Do}
      ClearErrors
      FileOpen $0 "$INSTDIR\gpx-eval.exe" a
      ${IfNot} ${Errors}
        FileClose $0
        ${ExitDo}
      ${EndIf}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(RUNNING)" /SD IDCANCEL IDRETRY +2
      Abort
    ${Loop}
  ${EndIf}
!macroend

!macro RefreshShell
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

Section "${APP}" SecApp
  SectionIn RO
  !insertmacro WaitUntilClosed
  SetOutPath "$INSTDIR"
  File "${BIN}\gpx-eval.exe"
  File "${BIN}\gpx-eval-cli.exe"
  File "..\README.md"
  File "..\LICENSE"
  File "..\NOTICE"
  File "..\THIRD-PARTY-LICENSES.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\gpx-eval.exe"

  WriteRegStr HKCU "${UNINST}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\gpx-eval.exe"
  WriteRegStr HKCU "${UNINST}" "Publisher" "btx-007"
  WriteRegStr HKCU "${UNINST}" "URLInfoAbout" "https://github.com/btx-007/GPX-Eval"
  WriteRegStr HKCU "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINST}" "EstimatedSize" "$0"
SectionEnd

Section "$(OPENWITH)" SecOpen
  ; Only adds an entry. The program that opens GPX files now stays the default.
  WriteRegStr HKCU "Software\Classes\${PROGID}" "" "$(TRACK)"
  WriteRegStr HKCU "Software\Classes\${PROGID}\DefaultIcon" "" "$INSTDIR\gpx-eval.exe,0"
  WriteRegStr HKCU "Software\Classes\${PROGID}\shell\open\command" "" '"$INSTDIR\gpx-eval.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.gpx\OpenWithProgids" "${PROGID}" ""
  !insertmacro RefreshShell
SectionEnd

Section /o "$(DESKTOP)" SecDesktop
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\gpx-eval.exe"
SectionEnd

Section "Uninstall"
  !insertmacro WaitUntilClosed
  Delete "$INSTDIR\gpx-eval.exe"
  Delete "$INSTDIR\gpx-eval-cli.exe"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\NOTICE"
  Delete "$INSTDIR\THIRD-PARTY-LICENSES.txt"
  Delete "$INSTDIR\uninstall.exe"
  ; Not recursive: anything else in the folder belongs to the user.
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegValue HKCU "Software\Classes\.gpx\OpenWithProgids" "${PROGID}"
  DeleteRegKey HKCU "Software\Classes\${PROGID}"
  DeleteRegKey HKCU "${UNINST}"
  !insertmacro RefreshShell
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "$(SETTINGS)" /SD IDNO IDNO keep
    Delete "$APPDATA\gpx-eval\settings.json"
    Delete "$APPDATA\gpx-eval\osm-*.json"
    RMDir "$APPDATA\gpx-eval"
  keep:
SectionEnd
