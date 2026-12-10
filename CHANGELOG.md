# Änderungen

## 2.3.0

- App und Zentrale nur noch in Schwarz, Grau und Weiß. Die Akzentfarbe in der Zentrale ist nicht mehr wählbar.
- App: Abschnitte ohne Rahmen, Ecken mit 4 px, die Bildlaufleiste hat eine eigene Spur und liegt nicht mehr über dem Inhalt.
- Abhängigkeiten aktualisiert, Go 1.27.5.

## 2.2.1

- Zentrale: Ein gescheiterter Modellstart steht jetzt in der Tabelle („Start gescheitert“) und im Protokoll, mit Grund. Vorher passierte scheinbar nichts.
- Zentrale: Kontext eines Cluster-Modells per Klick auf die Zahl ändern.

## 2.2.0

- Zentrale neu gestaltet: Übersicht zeigt den Grafikspeicher als Karte je Grafikkarte statt Kennzahlkacheln, Listen statt Kartenstapel, Zustände als Wort statt Pillen.
- Modelle per Knopf starten oder ein schlafendes wecken.
- „Verbund“ heißt jetzt „Cluster“.

## 2.1.0

Zentrale:
- Neue Übersicht: was gerade geladen ist oder schläft, Grafikspeicher, Rechner kompakt; Technik zum Aufklappen.
- Modelle: eine Tabelle für alle Modelle des Servers und des Verbunds mit Live-Status (geladen, schläft, aus) und Knopf „Entladen“.
- Zeigt die Ruhezeit des llama-servers (`sleep-idle-seconds`), nach der ein Modell den Grafikspeicher freigibt.
- Rechner: Karten zuerst und breiter, Download und Kopplung von Hand eingeklappt, kein Doppeleintrag mehr für Rechner, die sich über mehrere Adressen melden; Namen ohne `.fritz.box`.

Spreadr:
- Seite Freigabe aufgeräumt: Verbindung in der Freigabe-Karte, Auslastung mit Grafikkarten statt eigener Liste, Server-Angaben bei Zentrale eingeklappt.

## 2.0.4

- Auslastung im Fenster als eigene Balken: Beschriftung links, Wert rechts, sichtbare Spur.

## 2.0.3

- Zentrale steuert wieder Rechner mit Lendr 1.5: sie schickt die Anmeldung zusätzlich unter den
  alten Headernamen (X-Lendr-*), Spreadr nimmt beide an. Durch die Umbenennung in 2.0.0 hatten
  Lendr-Agenten jede Anfrage mit „Schlüssel passt nicht“ abgelehnt.

## 2.0.2

- Zentrale: weitere Modell-Einstellungen nur noch aus einer festen Liste (Stichproben-, Speicher- und
  Tokenwerte wie override-kv), keine Pfade oder Adressen.

## 2.0.1

- Zentrale: je Modell weitere llama-server-Einstellungen (`extra`, im Formular „Weitere
  llama-server-Einstellungen“), etwa `override-kv` für FIM-Token, damit `/infill`
  (Code-Vervollständigung im Editor) auch bei Modellen ohne diese Angabe in der Datei geht.

## 2.0.0

- Lendr heißt jetzt **Spreadr** (Programm, Zentrale, Installer, Container-Image
  `ghcr.io/dschonas04/spreadr-zentrale`, Repository). Beim ersten Start übernimmt Spreadr
  Einstellungen, Kopplung und Downloads aus dem alten Lendr-Ordner, der Windows-Installer
  entfernt das alte Lendr und übernimmt den Autostart. Kopplungen bleiben gültig: die
  Protokollkennungen (mDNS-Dienste, Schlüsselableitung, Einladungsformat) sind unverändert.
- Auslastung: Spreadr zeigt Speicher und Last der Grafikkarten (NVIDIA über nvidia-smi, Mac
  über den gemeinsamen Speicher), Arbeitsspeicher und Prozessor an und meldet sie der
  Zentrale, die sie bei jedem Rechner anzeigt.
- Geräteliste auf dem Mac ohne Metal-Meldungen („allocating“, „found device“ …).

## 1.5.3

- Fenster: Nach dem Beitritt blieb die Fernverwaltung aus („Port 50053 belegt“), weil Lendr
  sie neu startete, bevor der alte Port frei war. Sie läuft jetzt einfach weiter.

## 1.5.2

- Zentrale vergleicht die Zieladresse des Beitritts mit der echten lokalen Adresse der
  Verbindung (samt Port); Loopback zählt nur über Loopback, hinter Portweiterleitung gilt
  zusätzlich `ZENTRALE_IP`.
- Lendr bestätigt genau die angezeigte Einladung; eine ungeprüfte ersetzt keine offene.

## 1.5.1

- Sicherheit: Nur eine Einladung in der eigenen Programmdatei (oder vom Installer übergeben)
  gilt sofort. Gefundene Dateien (macOS neben der App oder im Download-Ordner, ins Fenster
  gezogen) zeigt Lendr erst mit Name und Fingerabdruck der Zentrale an, beigetreten wird nach
  „Verbinden“. Sonst könnte eine Webseite eine fremde Einladung in den Download-Ordner legen.
- Beitritt: Die Adresse, mit der Lendr verbunden ist, steckt im Nachweis und in der signierten
  Mitschrift; die Zentrale prüft, dass sie ihr gehört. Weiterreichen über einen anderen
  Rechner fällt so auf. mDNS meldet den vollen Fingerabdruck.
- Herunterladen geht wie Ändern nur, wenn die Zentrale eine Anmeldung hat.

## 1.5.0

- **Agenten aus der Zentrale:** Unter Rechner → Agenten herunterladen gibt es Lendr für
  Windows (Installer oder einzelne Datei), macOS und Linux mit eingebauter Einladung. Starten
  genügt, Lendr tritt ohne Code bei (auch per Ziehen der Datei ins Fenster oder
  `--einladung <datei>`). Einladungen gelten 7 Tage für einen Rechner und lassen sich widerrufen.
- **Post-Quantum:** Die Zentrale hat eine ML-DSA-65-Identität und signiert damit den
  Beitritt; Schlüsselaustausch hybrid X25519 + ML-KEM-768, auch bei der Kopplung mit Code.
  Lendr 1.4 und älter koppelt mit dieser Zentrale nicht mehr, bestehende Kopplungen bleiben.
- **Zentrale als Container:** `ghcr.io/dschonas04/lendr-zentrale` (amd64, arm64) mit allen
  Agenten. Ohne Proxy davor spricht sie selbst HTTPS (TLS 1.3, X25519MLKEM768, Zertifikat
  wird beim ersten Start erzeugt) und legt ein erstes Konto mit Zufallspasswort an.
- **Linux:** fertige Programmdatei `lendr-linux-x86_64`, Autostart, `--hochfahren an` als
  systemd-Benutzerdienst, ohne Bildschirm gleich als Agent.

## 1.4.2

- Installer startet den Agenten nach einem Update wirklich wieder (die Zeile fehlte in 1.4.0
  und 1.4.1).

## 1.4.1

- Windows: der eigene Benutzer darf die Agent-Aufgabe starten, damit der Installer den
  Agenten nach einem Update wieder anwirft (bisher scheiterte das ohne Administratorrechte).
  Bestehende Aufgabe einmal neu einrichten (Haken aus und an, oder `Lendr --hochfahren an`).
- Der Agent macht nur einem Fenster Platz, das den Schlüssel aus den Einstellungen kennt
  (HMAC über eine Zufallszahl). Vorher konnte jedes lokale Programm ihn beenden. Belegt ein
  fremdes Programm den lokalen Port, läuft der Agent trotzdem.

## 1.4.0

- Windows: „Schon beim Hochfahren starten, ohne Anmeldung (Agent)“. Eine Aufgabe der
  Aufgabenplanung startet Lendr beim Hochfahren und nach dem Abmelden ohne Fenster, damit
  die Zentrale den Rechner auch ohne Anmeldung nutzen kann (etwa nach WOL). Öffnet jemand
  Lendr, macht der Agent dem Fenster Platz. Auch per `Lendr --hochfahren an|aus`.
- Der Installer entfernt die Agent-Aufgabe beim Deinstallieren.
- README: Verbund-Modelle brauchen eine Speichermessung im Router, dazu das Modell mit
  `load-on-startup` erst nach den Messungen laden (siehe Zentrale).

## 1.3.2

- Zentrale: auch abgelehnte Kopplungsanfragen zählen für die Obergrenze je Absender. Vorher
  konnte ein Rechner im LAN mit absichtlich falschen Anfragen alle 50 Plätze belegen.

## 1.3.1

- Kopplung sicherer: Lendr sagt seinen Schlüssel zuerst nur als Hash zu und legt ihn erst
  offen, wenn die Zentrale ihren geschickt hat. So kann niemand dazwischen Schlüssel würfeln,
  bis beide Codes gleich aussehen. Lendr 1.3.0 koppelt mit dieser Zentrale nicht mehr.
- Der Code muss jetzt auch in Lendr bestätigt werden („Code stimmt“, bei `--koppeln` mit j),
  erst dann übernimmt Lendr den Schlüssel. Eine falsche Zentrale im LAN kommt so nicht durch.
- Zentrale zählt offene Anfragen bei IPv6 je /64.

## 1.3.0

- **Agent und Kopf:** Lendr findet Lendr-Zentralen im LAN (neue Seite **Server**) oder
  bekommt die Adresse von Hand und koppelt sich selbst. Beide Seiten tauschen X25519-Schlüssel,
  der gemeinsame Schlüssel der Fernverwaltung geht nie über die Leitung. Beide zeigen einen
  sechsstelligen Code, erst die Bestätigung in der Zentrale schließt die Kopplung ab. Danach
  stehen die Zentrale bei „Erlaubte Server“ und die Fernverwaltung an.
- `--koppeln <Adresse>` koppelt ohne Fenster (etwa per SSH).
- Zentrale: Agenten-Port 50054 nur für Kopplungsanfragen, meldet sich per mDNS als
  `_lendr-zentrale._tcp`, zeigt Anfragen mit Code zum Bestätigen oder Ablehnen. Sie kann ohne
  Rechte laufen: ist `LLAMA_DIENST` leer, startet eine systemd-Pfadeinheit llama-server neu.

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
