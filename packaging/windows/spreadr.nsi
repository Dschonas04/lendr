; Installer für Spreadr: pro Benutzer, ohne Administratorrechte.
; Bauen: makensis /DVERSION=1.2.3 /DQUELLE=..\..\target\release\spreadr.exe spreadr.nsi

Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef QUELLE
  !define QUELLE "..\..\target\release\spreadr.exe"
!endif

!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\Spreadr"

Name "Spreadr"
OutFile "Spreadr-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Spreadr"
InstallDirRegKey HKCU "Software\Spreadr" "Ordner"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "Spreadr ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Spreadr"
VIAddVersionKey "FileDescription" "Spreadr Installation"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT, Dschonas04"

!define MUI_ICON "..\..\assets\spreadr.ico"
!define MUI_UNICON "..\..\assets\spreadr.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\Spreadr.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Spreadr jetzt starten"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\..\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "German"

Function SpreadrBeenden
  ; Laufendes Spreadr beenden, sonst lässt sich die Datei nicht ersetzen.
  nsExec::Exec 'taskkill /f /im Spreadr.exe'
  Sleep 800
FunctionEnd

Function un.SpreadrBeenden
  nsExec::Exec 'taskkill /f /im Spreadr.exe'
  Sleep 800
FunctionEnd

Section "Spreadr"
  Call SpreadrBeenden
  ; Bis 1.5 hieß Spreadr Lendr: altes Programm beenden, Autostart übernehmen, Reste entfernen.
  ; Einstellungen und Kopplung zieht Spreadr beim ersten Start selbst um.
  nsExec::Exec 'taskkill /f /im Lendr.exe'
  Sleep 800
  ReadRegStr $1 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Lendr"
  StrCmp $1 "" +3
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Spreadr" '"$INSTDIR\Spreadr.exe" --hintergrund'
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Lendr"
  nsExec::Exec 'schtasks /delete /tn Lendr-Agent /f'
  Delete "$SMPROGRAMS\Lendr.lnk"
  Delete "$LOCALAPPDATA\Programs\Lendr\Lendr.exe"
  Delete "$LOCALAPPDATA\Programs\Lendr\Deinstallieren.exe"
  RMDir "$LOCALAPPDATA\Programs\Lendr"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Lendr"
  DeleteRegKey HKCU "Software\Lendr"
  SetOutPath "$INSTDIR"
  File "/oname=Spreadr.exe" "${QUELLE}"
  WriteUninstaller "$INSTDIR\Deinstallieren.exe"

  CreateShortcut "$SMPROGRAMS\Spreadr.lnk" "$INSTDIR\Spreadr.exe"

  WriteRegStr HKCU "Software\Spreadr" "Ordner" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "DisplayName" "Spreadr"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "Publisher" "Dschonas04"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\Spreadr.exe"
  WriteRegStr HKCU "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "URLInfoAbout" "https://github.com/Dschonas04/spreadr"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\Deinstallieren.exe"'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1

  ; Ein eingeschalteter Autostart soll nach einem Update auf die neue Datei zeigen.
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Spreadr"
  StrCmp $0 "" +2
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Spreadr" '"$INSTDIR\Spreadr.exe" --hintergrund'

  ; Aus der Zentrale heruntergeladen? Dann hängt am Installer eine Einladung: übernehmen und
  ; gleich beitreten (klappt das jetzt nicht, versucht Spreadr es beim Start wieder).
  nsExec::Exec '"$INSTDIR\Spreadr.exe" --einladung "$EXEPATH"'

  ; Agent ohne Anmeldung wieder starten, falls eingerichtet (sonst schlägt das still fehl).
  nsExec::Exec 'schtasks /run /tn Spreadr-Agent'
SectionEnd

Section "Uninstall"
  Call un.SpreadrBeenden
  ; Aufgabe für den Start beim Hochfahren entfernen (klappt nur mit Administratorrechten).
  nsExec::Exec 'schtasks /delete /tn Spreadr-Agent /f'
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Spreadr"
  Delete "$SMPROGRAMS\Spreadr.lnk"
  Delete "$INSTDIR\Spreadr.exe"
  Delete "$INSTDIR\Deinstallieren.exe"
  RMDir "$INSTDIR"
  ; Heruntergeladenes llama.cpp (mehrere hundert MB) mit entfernen, Einstellungen behalten.
  RMDir /r "$LOCALAPPDATA\Spreadr"
  DeleteRegKey HKCU "${UNINST}"
  DeleteRegKey HKCU "Software\Spreadr"
SectionEnd
