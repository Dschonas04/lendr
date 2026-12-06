<p align="center"><img src="assets/spreadr.svg" width="96" alt="Spreadr"></p>

# Spreadr

Spreadr leiht die Grafikkarte eines Windows-PCs oder Macs an einen
[llama.cpp](https://github.com/ggml-org/llama.cpp)-Server im lokalen Netz. Der Server
verteilt ein Sprachmodell dann über seine eigenen Grafikkarten und die des geliehenen
Rechners, so passen größere Modelle in den gemeinsamen Grafikspeicher.

<p align="center"><img src="docs/freigabe.png" width="640" alt="Spreadr: Freigabe"></p>

Spreadr nutzt dafür den RPC-Dienst von llama.cpp und nimmt dir alles drumherum ab:

- **Lädt llama.cpp selbst herunter**, passend zur Grafikkarte (NVIDIA CUDA 13 oder 12,
  Vulkan, Apple Metal oder nur Prozessor) und auf Wunsch genau in der Build-Nummer des Servers.
- **Lässt nur erlaubte Server durch.** Der RPC-Dienst von llama.cpp hat keine Anmeldung.
  Spreadr startet ihn nur auf `127.0.0.1` und reicht Verbindungen von außen nur weiter, wenn
  die Adresse in der Liste steht. Ohne eingetragenen Server gibt Spreadr nichts frei.
- **Trennt tote Verbindungen.** Stürzt der Server ab oder fällt das Netz weg, bliebe der
  RPC-Dienst sonst hängen und nähme keine neue Verbindung mehr an.
- **Hält den Rechner wach**, solange freigegeben ist. Der Bildschirm darf trotzdem ausgehen.
- **Startet auf Wunsch beim Anmelden** (Windows: Run-Schlüssel des Benutzers, macOS:
  LaunchAgent, beides ohne Administratorrechte).
- **Läuft im Hintergrund weiter:** Schließt du das Fenster während der Freigabe, bleibt Spreadr
  als Symbol im Infobereich (Windows) bzw. in der Menüleiste (macOS). Dort lässt sich die
  Freigabe auch an- und ausschalten.
- **Meldet Updates** in der App, sobald auf GitHub eine neue Version erscheint.
- **Räumt auf:** Beendest du Spreadr, endet auch der RPC-Dienst.

## Installation

Unter [Releases](https://github.com/Dschonas04/spreadr/releases):

- **Windows:** `Spreadr-Setup.exe` herunterladen und ausführen. Installiert wird pro Benutzer
  nach `%LOCALAPPDATA%\Programs\Spreadr`, ohne Administratorrechte, mit Eintrag im Startmenü.
  Deinstallieren über Einstellungen, Apps. Wer nichts installieren will, nimmt `Spreadr.exe`.
  Beim ersten Freigeben fragt die Windows-Firewall, ob Spreadr im privaten Netz erreichbar sein darf.
- **macOS:** `Spreadr.dmg` öffnen und Spreadr nach Programme ziehen. Die App ist nicht von
  Apple beglaubigt: beim ersten Start mit Rechtsklick auf Spreadr, dann Öffnen.

## Benutzung

<p align="center"><img src="docs/einstellungen.png" width="640" alt="Spreadr: Einstellungen"></p>

1. Spreadr öffnen, unter **Einstellungen** die Adresse des Servers bei **Erlaubte Server**
   eintragen (z. B. `10.0.2.16`) und bei **Build** dieselbe llama.cpp-Build-Nummer wie
   auf dem Server (z. B. `b13019`). Speichern.
2. Auf **Grafikkarte freigeben** klicken. Beim ersten Mal lädt Spreadr llama.cpp herunter.
3. Die angezeigte Zeile `--rpc <Adresse>:50052` auf dem Server anhängen, zum Beispiel:

   ```sh
   llama-server -m modell.gguf -ngl 999 --rpc 192.168.1.20:50052
   ```

   Der Server muss mit RPC-Unterstützung gebaut sein (`-DGGML_RPC=ON`, in den fertigen
   Paketen von llama.cpp ist sie enthalten).

### Ohne Fenster

```sh
Spreadr --ohne-fenster
```

gibt mit den gespeicherten Einstellungen frei und schreibt das Protokoll auf die Konsole,
praktisch per SSH. Weitere Schalter: `--hintergrund` (ohne Fenster im Infobereich starten
und sofort freigeben, so startet auch der Autostart), `--version`.

### Schon beim Hochfahren (Windows)

In den Einstellungen „Schon beim Hochfahren starten, ohne Anmeldung (Agent)“ anhaken
(oder als Administrator `Spreadr --hochfahren an`). Dann startet die Aufgabenplanung Spreadr
beim Hochfahren und nach jedem Abmelden als Agent ohne Fenster: der Rechner steht der
Zentrale zur Verfügung, auch wenn sich niemand anmeldet, etwa nach dem Wecken per WOL.
Öffnet jemand nach dem Anmelden Spreadr, beendet sich der Agent und das Fenster übernimmt.
Windows fragt beim Einrichten einmal nach Administratorrechten. `Spreadr --hochfahren aus`
entfernt die Aufgabe wieder.

## Mehrere Rechner

Der Server kann beliebig viele Spreadr-Rechner gleichzeitig nutzen, die Adressen werden mit
Komma getrennt:

```sh
llama-server -m modell.gguf -ngl 999 --rpc 192.168.1.20:50052,192.168.1.21:50052
```

llama.cpp verteilt die Schichten nach freiem Grafikspeicher. Rechner im WLAN bremsen dabei
spürbar, ein Kabel lohnt sich.

## Spreadr-Zentrale

Statt die `--rpc`-Zeile von Hand zu pflegen, läuft auf dem Server die Spreadr-Zentrale, eine
Weboberfläche:

<p align="center"><img src="docs/zentrale.png" width="720" alt="Spreadr-Zentrale: Verbund"></p>

- **Findet Spreadr-Rechner im Netz** (mDNS) und koppelt sie mit dem Schlüssel aus Spreadr.
- **Steuert die Rechner:** Freigabe an und aus, Build, Fassung, Geräte, wach halten.
- **Baut den Verbund:** Modelle, die über alle Karten laufen sollen, nimmt man in den
  Verbund. Die Zentrale schreibt dafür eine `verbund.ini` mit `rpc = ...` je Modell und
  startet llama-server neu. Geht ein Rechner an oder aus, passt sie das selbst an
  (abschaltbar). Die übrigen Modelle des Servers bleiben auf seinen eigenen Karten.
- **Lädt Modelle** von Hugging Face, auch in Teile geteilte.
- **Anmeldung** per OpenID Connect (Keycloak & Co.) oder eigenen Konten.

Spreadr ist dabei der Agent, die Zentrale der Kopf.

### Agenten aus der Zentrale (ohne Code)

Unter **Rechner → Agenten herunterladen** bietet die Zentrale Spreadr für Windows (Installer
oder einzelne Datei), macOS und Linux an. Jeder Download trägt eine eigene Einladung (7 Tage,
ein Rechner): installieren und starten genügt, Spreadr tritt der Zentrale selbst bei und
erscheint dort unter **Rechner**.

- **Windows/Linux:** Die Einladung hängt hinten an der Datei, Spreadr liest sich beim Start
  selbst (der Installer reicht sie mit `--einladung` weiter). Linux ohne Bildschirm läuft
  gleich als Agent; `spreadr --hochfahren an` richtet einen systemd-Benutzerdienst ein.
- **macOS:** Zip mit Spreadr.app und `Spreadr-Einladung.spreadr` daneben (die App bleibt
  unverändert signiert). Spreadr sucht die Datei neben der App und im Download-Ordner, man kann
  sie auch ins Fenster ziehen. Weil dort jeder Dateien ablegen kann, zeigt Spreadr solche
  Einladungen mit Name und Fingerabdruck an und tritt erst nach „Verbinden“ bei.
- Findet Spreadr die Zentrale unter den Adressen der Einladung nicht mehr, sucht es sie per
  mDNS über ihren Fingerabdruck.

**Post-Quantum:** Die Zentrale erzeugt beim ersten Start eine Identität mit ML-DSA-65
(FIPS 204); ihr Fingerabdruck steckt in jeder Einladung. Beim Beitritt schickt Spreadr X25519-
und ML-KEM-768-Schlüssel (FIPS 203) und weist per HMAC nach, dass es das 256-Bit-Geheimnis der
Einladung kennt, ohne es zu senden. Die Zentrale antwortet mit ihrer Kapsel und einer
ML-DSA-Signatur über den ganzen Austausch. Der Schlüssel für die Fernverwaltung hängt von
Geheimnis, X25519 und ML-KEM zugleich ab. Auch die Kopplung mit Code ist ab 1.5.0 hybrid
(X25519 + ML-KEM-768), die Weboberfläche spricht TLS 1.3 mit X25519MLKEM768.

### Kopplung mit Code

Ohne Download wird von Spreadr aus gekoppelt:

<p align="center"><img src="docs/server.png" width="640" alt="Spreadr: Server"></p>

- Unter **Server** zeigt Spreadr die Zentralen im LAN (mDNS), sonst trägt man die Adresse von
  Hand ein. **Koppeln** schickt eine Anfrage an die Zentrale (Port 50054).
- Beide Seiten zeigen denselben sechsstelligen Code. In Spreadr „Code stimmt“ und in der
  Zentrale unter **Rechner** bestätigen, fertig: Spreadr trägt die Zentrale bei „Erlaubte Server“ ein und schaltet die
  Fernverwaltung an. Der gemeinsame Schlüssel entsteht per X25519 auf beiden Seiten und geht
  nie über die Leitung. Spreadr legt seinen öffentlichen Schlüssel erst offen, wenn die Zentrale
  ihren festgelegt hat (vorher nur als Hash), deshalb verrät der Code einen Mann in der Mitte.
- Ohne Fenster: `Spreadr --koppeln 192.168.1.10`.
- Weiter möglich: in Spreadr die Fernverwaltung einschalten, den Schlüssel kopieren und in der
  Zentrale unter **Von Hand koppeln** eintragen. Oder ganz ohne Zentrale den Server unter
  Einstellungen eintragen und die `--rpc`-Zeile selbst pflegen.

### Als Container

```sh
docker run -d --name spreadr-zentrale --network host --restart unless-stopped \
  -v spreadr-zentrale:/daten -v /srv/llama:/llama \
  -e LLAMA_URL=http://127.0.0.1:8080 \
  ghcr.io/dschonas04/spreadr-zentrale
```

- Weboberfläche auf `https://<server>:8430`, Agenten-Port 50054. Host-Netz, damit Agenten die
  Zentrale per mDNS finden (sonst `-p 8430:8430 -p 50054:50054 -e ZENTRALE_IP=<Server-IP>`).
- Beim ersten Start entstehen Identität (ML-DSA-65), ein selbst signiertes Zertifikat
  (ECDSA P-384, alle eigenen Adressen; der SHA-256 steht im Protokoll und in der Oberfläche)
  und das Konto `admin`: `docker exec spreadr-zentrale cat /daten/erstes-passwort.txt`.
  Eigenes Zertifikat: `ZENTRALE_ZERTIFIKAT` und `ZENTRALE_ZERTIFIKAT_SCHLUESSEL`.
  `ZENTRALE_NUR_PQ=1` lässt nur Post-Quantum-Schlüsselaustausch zu.
- Das Image enthält Spreadr für alle Systeme in derselben Version; ihre SHA-256 stecken in der
  Zentrale. Das Programm ohne Container lädt sie aus dem Release nach und prüft sie dagegen.
- `/llama` ist der Ordner mit `verbund.ini` und `models/`. llama-server neu starten muss der
  Host, wenn sich `verbund.ini` ändert (etwa eine systemd-Pfadeinheit, siehe unten).

### Einrichten (ohne Container)

1. In Spreadr unter **Server** koppeln oder Spreadr aus der Zentrale herunterladen.
2. Auf dem Server `spreadr-zentrale-linux-amd64` aus den Releases nach
   `/usr/local/bin/spreadr-zentrale` legen und als Dienst starten (Beispiel unten).
3. llama-server im Router-Betrieb mit einer Voreinstellungsdatei, an die `verbund.ini`
   angehängt wird:

   ```ini
   # in der Unit von llama-server
   ExecStartPre=/bin/sh -c 'cat /srv/llama/modelle.ini /srv/llama/verbund.ini > /srv/llama/gesamt.ini'
   ExecStart=/opt/llama.cpp/llama-server --models-preset /srv/llama/gesamt.ini ...
   ```

   Mit `--models-memory-margin` misst der Router beim Start jedes Modell und räumt nach
   Bedarf. Ein Modell mit `load-on-startup = true` lädt aber schon während der Messungen
   und belegt die Karten: dann scheitert die Messung des Verbund-Modells, und der Router
   räumt später nicht dafür (`CUDA error: out of memory`). Das Hauptmodell deshalb erst nach
   den Messungen laden, etwa per `POST /models/load`, sobald `GET /models` kein Modell mehr
   als `unmeasured` oder `measuring` meldet.

4. Die Zentrale lauscht auf `127.0.0.1:28430`. Davor gehört ein Proxy mit TLS. In der
   Zentrale unter **Rechner** den gefundenen Rechner mit seinem Schlüssel koppeln, unter
   **Modelle** ein Modell in den Verbund nehmen.

```ini
[Service]
Environment=ZENTRALE_ADRESSE=127.0.0.1:28430
Environment=LLAMA_URL=http://127.0.0.1:8080
Environment=LLAMA_MODELLE=/srv/llama/models
Environment=VERBUND_INI=/srv/llama/verbund.ini
Environment=LLAMA_BUILD=b13019
Environment=LLAMA_RPC_KOPF=/opt/llama.cpp-src/ggml/include/ggml-rpc.h
ExecStart=/usr/local/bin/spreadr-zentrale
StateDirectory=spreadr-zentrale
```

Mit `LLAMA_DIENST=` (leer) läuft die Zentrale ohne Rechte als Benutzer des llama-servers;
den Neustart übernimmt dann eine Pfadeinheit:

```ini
# llama-verbund.path
[Path]
PathChanged=/srv/llama/verbund.ini
Unit=llama-verbund.service
# llama-verbund.service
[Service]
Type=oneshot
ExecStart=/usr/bin/systemctl restart llama-server
```

Für die Kopplung lauscht sie auf `ZENTRALE_AGENTEN` (Standard `0.0.0.0:50054`). `ZENTRALE_SSO_AUS=1` hebt
die Anmeldung auf, falls man sich ausgesperrt hat.

## Was bringt das?

Die Leitung bremst: jede Schicht auf dem geliehenen Rechner kostet eine Netzwerk-Runde. Mit
einem Modell, das schon auf den Server passt, wird es eher langsamer. Spreadr lohnt sich für
Modelle, die erst mit dem zusätzlichen Grafikspeicher ganz auf Grafikkarten laufen, statt
teilweise auf dem Prozessor.

Messung im Heimnetz (1 Gbit/s), gemma4 26B A4B, nur die geliehene RTX 5080 über Spreadr:

| | Einlesen (Token/s) | Antwort (Token/s) |
|---|---|---|
| direkt am RPC-Dienst | 4085 | 65 |
| über Spreadr | 3577 | 61 |

## Sicherheit

- Beitritt und Kopplung sind Post-Quantum (ML-KEM-768 hybrid mit X25519, Signatur der
  Zentrale mit ML-DSA-65). Eine heruntergeladene Datei ist eine Einladung: wer sie hat, kann
  einen Rechner beitreten lassen, einmal und 7 Tage lang. Offene Einladungen lassen sich in
  der Zentrale widerrufen.
- Die Verbindung zwischen Server und Spreadr ist nicht verschlüsselt und hat keine Anmeldung,
  geschützt wird nur über die Absenderadresse. Spreadr gehört deshalb in ein vertrauenswürdiges
  Heimnetz, nicht ins Internet.
- Die Fernverwaltung (aus, bis man sie einschaltet) nimmt nur Anfragen der erlaubten Server
  an, signiert mit HMAC-SHA256. Der Schlüssel geht nie über die Leitung, jede Signatur gilt
  einmal und höchstens 60 Sekunden. Mitlesen kann man im Heimnetz trotzdem, verschlüsselt ist
  die Verbindung nicht.
- Der RPC-Dienst lauscht intern auf `127.0.0.1`. Programme, die auf demselben Rechner laufen,
  können ihn erreichen. Wer dort schon Programme ausführt, hat die Grafikkarte aber ohnehin.

## Dateien

| | Windows | macOS |
|---|---|---|
| Einstellungen | `%APPDATA%\Spreadr\einstellungen.json` | `~/Library/Application Support/Spreadr/einstellungen.json` |
| llama.cpp und Protokoll | `%LOCALAPPDATA%\Spreadr` | `~/Library/Application Support/Spreadr` |

## Änderungen

Siehe [CHANGELOG.md](CHANGELOG.md).

## Selbst bauen

```sh
cargo build --release
```

Rust 1.88 oder neuer. Unter Linux läuft Spreadr ebenfalls (ohne Autostart).

## Lizenz

MIT
