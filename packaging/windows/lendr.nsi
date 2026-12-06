; Installer für Lendr: pro Benutzer, ohne Administratorrechte.
; Bauen: makensis /DVERSION=1.2.3 /DQUELLE=..\..\target\release\lendr.exe lendr.nsi

Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef QUELLE
  !define QUELLE "..\..\target\release\lendr.exe"
!endif

!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\Lendr"

Name "Lendr"
OutFile "Lendr-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Lendr"
InstallDirRegKey HKCU "Software\Lendr" "Ordner"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "Lendr ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Lendr"
VIAddVersionKey "FileDescription" "Lendr Installation"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT, Dschonas04"

!define MUI_ICON "..\..\assets\lendr.ico"
!define MUI_UNICON "..\..\assets\lendr.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\Lendr.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Lendr jetzt starten"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\..\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "German"

Function LendrBeenden
  ; Laufendes Lendr beenden, sonst lässt sich die Datei nicht ersetzen.
  nsExec::Exec 'taskkill /f /im Lendr.exe'
  Sleep 800
FunctionEnd

Function un.LendrBeenden
  nsExec::Exec 'taskkill /f /im Lendr.exe'
  Sleep 800
FunctionEnd

Section "Lendr"
  Call LendrBeenden
  SetOutPath "$INSTDIR"
  File "/oname=Lendr.exe" "${QUELLE}"
  WriteUninstaller "$INSTDIR\Deinstallieren.exe"

  CreateShortcut "$SMPROGRAMS\Lendr.lnk" "$INSTDIR\Lendr.exe"

  WriteRegStr HKCU "Software\Lendr" "Ordner" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "DisplayName" "Lendr"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "Publisher" "Dschonas04"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\Lendr.exe"
  WriteRegStr HKCU "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "URLInfoAbout" "https://github.com/Dschonas04/lendr"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\Deinstallieren.exe"'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1

  ; Ein eingeschalteter Autostart soll nach einem Update auf die neue Datei zeigen.
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Lendr"
  StrCmp $0 "" +2
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Lendr" '"$INSTDIR\Lendr.exe" --hintergrund'

  ; Aus der Zentrale heruntergeladen? Dann hängt am Installer eine Einladung: übernehmen und
  ; gleich beitreten (klappt das jetzt nicht, versucht Lendr es beim Start wieder).
  nsExec::Exec '"$INSTDIR\Lendr.exe" --einladung "$EXEPATH"'

  ; Agent ohne Anmeldung wieder starten, falls eingerichtet (sonst schlägt das still fehl).
  nsExec::Exec 'schtasks /run /tn Lendr-Agent'
SectionEnd

Section "Uninstall"
  Call un.LendrBeenden
  ; Aufgabe für den Start beim Hochfahren entfernen (klappt nur mit Administratorrechten).
  nsExec::Exec 'schtasks /delete /tn Lendr-Agent /f'
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Lendr"
  Delete "$SMPROGRAMS\Lendr.lnk"
  Delete "$INSTDIR\Lendr.exe"
  Delete "$INSTDIR\Deinstallieren.exe"
  RMDir "$INSTDIR"
  ; Heruntergeladenes llama.cpp (mehrere hundert MB) mit entfernen, Einstellungen behalten.
  RMDir /r "$LOCALAPPDATA\Lendr"
  DeleteRegKey HKCU "${UNINST}"
  DeleteRegKey HKCU "Software\Lendr"
SectionEnd
