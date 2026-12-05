<p align="center"><img src="assets/lendr.svg" width="96" alt="Lendr"></p>

# Lendr

Lendr leiht die Grafikkarte eines Windows-PCs oder Macs an einen
[llama.cpp](https://github.com/ggml-org/llama.cpp)-Server im lokalen Netz. Der Server
verteilt ein Sprachmodell dann über seine eigenen Grafikkarten und die des geliehenen
Rechners, so passen größere Modelle in den gemeinsamen Grafikspeicher.

Lendr nutzt dafür den RPC-Dienst von llama.cpp und nimmt dir alles drumherum ab:

- **Lädt llama.cpp selbst herunter**, passend zur Grafikkarte (NVIDIA CUDA 13 oder 12,
  Vulkan, Apple Metal oder nur Prozessor) und auf Wunsch genau in der Build-Nummer des Servers.
- **Lässt nur erlaubte Server durch.** Der RPC-Dienst von llama.cpp hat keine Anmeldung.
  Lendr startet ihn nur auf `127.0.0.1` und reicht Verbindungen von außen nur weiter, wenn
  die Adresse in der Liste steht. Ohne eingetragenen Server gibt Lendr nichts frei.
- **Trennt tote Verbindungen.** Stürzt der Server ab oder fällt das Netz weg, bliebe der
  RPC-Dienst sonst hängen und nähme keine neue Verbindung mehr an.
- **Hält den Rechner wach**, solange freigegeben ist. Der Bildschirm darf trotzdem ausgehen.
- **Startet auf Wunsch beim Anmelden** (Windows: Run-Schlüssel des Benutzers, macOS:
  LaunchAgent, beides ohne Administratorrechte).
- **Räumt auf:** Beendest du Lendr, endet auch der RPC-Dienst.

## Installation

Unter [Releases](https://github.com/Dschonas04/lendr/releases):

- **Windows:** `Lendr.exe` herunterladen und starten. Beim ersten Freigeben fragt die
  Windows-Firewall, ob Lendr im privaten Netz erreichbar sein darf.
- **macOS:** `Lendr.dmg` öffnen und Lendr nach Programme ziehen. Die App ist nicht von
  Apple beglaubigt: beim ersten Start mit Rechtsklick auf Lendr, dann Öffnen.

## Benutzung

1. Lendr öffnen, unter **Einstellungen** die Adresse des Servers bei **Erlaubte Server**
   eintragen (z. B. `10.0.2.16`) und bei **Build** dieselbe llama.cpp-Build-Nummer wie
   auf dem Server (z. B. `b13019`). Speichern.
2. Auf **Grafikkarte freigeben** klicken. Beim ersten Mal lädt Lendr llama.cpp herunter.
3. Die angezeigte Zeile `--rpc <Adresse>:50052` auf dem Server anhängen, zum Beispiel:

   ```sh
   llama-server -m modell.gguf -ngl 999 --rpc 192.168.1.20:50052
   ```

   Der Server muss mit RPC-Unterstützung gebaut sein (`-DGGML_RPC=ON`, in den fertigen
   Paketen von llama.cpp ist sie enthalten).

### Ohne Fenster

```sh
Lendr --ohne-fenster
```

gibt mit den gespeicherten Einstellungen frei und schreibt das Protokoll auf die Konsole,
praktisch per SSH. Weitere Schalter: `--hintergrund` (minimiert starten und sofort
freigeben), `--version`.

## Was bringt das?

Die Leitung bremst: jede Schicht auf dem geliehenen Rechner kostet eine Netzwerk-Runde. Mit
einem Modell, das schon auf den Server passt, wird es eher langsamer. Lendr lohnt sich für
Modelle, die erst mit dem zusätzlichen Grafikspeicher ganz auf Grafikkarten laufen, statt
teilweise auf dem Prozessor.

Messung im Heimnetz (1 Gbit/s), gemma4 26B A4B, nur die geliehene RTX 5080 über Lendr:

| | Einlesen (Token/s) | Antwort (Token/s) |
|---|---|---|
| direkt am RPC-Dienst | 4085 | 65 |
| über Lendr | 3577 | 61 |

## Sicherheit

- Die Verbindung zwischen Server und Lendr ist nicht verschlüsselt und hat keine Anmeldung,
  geschützt wird nur über die Absenderadresse. Lendr gehört deshalb in ein vertrauenswürdiges
  Heimnetz, nicht ins Internet.
- Der RPC-Dienst lauscht intern auf `127.0.0.1`. Programme, die auf demselben Rechner laufen,
  können ihn erreichen. Wer dort schon Programme ausführt, hat die Grafikkarte aber ohnehin.

## Dateien

| | Windows | macOS |
|---|---|---|
| Einstellungen | `%APPDATA%\Lendr\einstellungen.json` | `~/Library/Application Support/Lendr/einstellungen.json` |
| llama.cpp und Protokoll | `%LOCALAPPDATA%\Lendr` | `~/Library/Application Support/Lendr` |

## Selbst bauen

```sh
cargo build --release
```

Rust 1.88 oder neuer. Unter Linux läuft Lendr ebenfalls (ohne Autostart).

## Lizenz

MIT
