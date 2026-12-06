# Änderungen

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
