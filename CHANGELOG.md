# Änderungen

## 1.2.0

- **Lendr-Zentrale:** Weboberfläche für den llama.cpp-Server (`lendr-zentrale` für Linux,
  amd64 und arm64). Sie findet Lendr-Rechner im Netz, schaltet ihre Freigabe, stellt Build
  und Fassung ein und baut daraus den Verbund: je Modell ein Abschnitt mit `rpc = ...`, den
  llama-server im Router-Betrieb übernimmt. Geht ein Rechner an oder aus, passt sie den
  Verbund auf Wunsch selbst an. Dazu GGUF-Downloads (auch geteilte Modelle) und Anmeldung
  per OpenID Connect oder eigenem Konto.
- **Fernverwaltung in Lendr** (Einstellungen, aus bis man sie einschaltet): Port
  RPC-Port + 1, nur für die erlaubten Server, jede Anfrage mit HMAC-SHA256 über einen
  Schlüssel signiert, der nie übertragen wird, Signaturen gelten einmal und 60 Sekunden.
- Lendr meldet sich per mDNS als `_lendr._tcp`.
- `--ohne-fenster` läuft mit Fernverwaltung weiter, auch wenn die Zentrale die Freigabe beendet.

## 1.1.0

- Installer für Windows (`Lendr-Setup.exe`): pro Benutzer ohne Administratorrechte, mit
  Eintrag im Startmenü und unter Apps zum Deinstallieren. Ein Update ersetzt die laufende
  Version und biegt einen eingeschalteten Autostart auf die neue Datei um.
- Symbol im Infobereich (Windows) bzw. in der Menüleiste (macOS) mit Freigabe an/aus,
  Öffnen und Beenden. Schließt man das Fenster während der Freigabe, läuft Lendr dort weiter.
- Autostart startet unter Windows ohne Fenster direkt im Infobereich.
- Nur noch eine Instanz: ein zweiter Start holt das vorhandene Fenster nach vorn.
- Hinweis in der App, wenn auf GitHub eine neuere Version erschienen ist.
- Protokoll mit Datum und Ortszeit.

## 1.0.1

- macOS: ein Wächterprozess beendet den RPC-Dienst, wenn Lendr verschwindet (auch nach
  einem Absturz). Unter Windows erledigt das ein Job-Objekt.

## 1.0.0

- Erste Version: llama.cpp passend zur Grafikkarte herunterladen, RPC-Dienst nur für
  eingetragene Server freigeben, tote Verbindungen trennen, Rechner wach halten, Autostart.
