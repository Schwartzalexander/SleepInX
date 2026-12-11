# Sleep In X

Portables, natives Windows-Tray-Tool in Rust/Win32. Keine Installation oder
zusätzliche Runtime erforderlich. Die `config.json` liegt neben der EXE; der
einzige eigene Registry-Schreibzugriff ist der optionale Autostart-Eintrag.

## Bedienung

- Linksklick: Minuten eingeben, **Sleep**, **Hibernate** oder **Shutdown** auswählen
  und mit Enter oder **Start** bestätigen.
- Der zuletzt gültige Minutenwert wird automatisch gespeichert (1–10080).
- Die zuletzt gewählte Aktion wird ebenfalls in `config.json` gespeichert.
  Ohne gespeicherte Auswahl ist **Sleep** voreingestellt.
- **Stop** bricht ab. Start/Stop ändern weder Position noch Größe des Fensters.
- Rechtsklick: Einstellungen und **Beenden**.
- Klick außerhalb oder Esc schließt das Popup, nicht den laufenden Timer.
- Während des Timers beträgt der Display-Timeout eine Minute (Netz/Akku).
  Abbruch, Beenden und Ablauf stellen den konfigurierten Wert wieder her
  (Standard: 10 Minuten). Bei Ablauf wird ausschließlich die gewählte Aktion
  ausgeführt: Sleep (Energiesparen), Hibernate (Ruhezustand) oder Shutdown
  (Herunterfahren). Fehler werden als Tray-Benachrichtigung gemeldet; es gibt
  keinen automatischen Wechsel auf eine andere Aktion.
- Helles/dunkles Erscheinungsbild entsprechend der Windows-Einstellung beim Start.

## Philips Hue Sync Desktop

Die Hue-Integration ist **optional** und nur für Nutzer von **Philips Hue Sync
Desktop** gedacht. Sleep In X funktioniert vollständig ohne Hue Sync; wer die
Integration nicht einschaltet, muss nichts konfigurieren.

Wenn die Option **„Philips Hue Sync während Timer pausieren“** in den
Einstellungen aktiviert ist, pausiert Sleep In X die Lichtsynchronisierung,
während der Timer läuft. So werden die Lampen nicht weiter passend zum
Bildschirminhalt synchronisiert, obwohl der Bildschirm während des Timers
gegebenenfalls ausgeschaltet wird. War Hue Sync vor dem Timer aktiv, wird es
beim Abbruch, Beenden oder Ablauf des Timers wieder gestartet. War es vorher
aus, bleibt es aus.

Dafür muss in Hue Sync unter **Einstellungen → Allgemein →
App-Konnektivität** die **Fernsteuerung** aktiviert sein. Die Verbindung bleibt
lokal (`127.0.0.1`, Port aus der Hue-Sync-Konfiguration). Sleep In X bestätigt
den Zustand über Hue Sync; es friert keine Prozesse ein. Fehler werden über
eine Tray-Benachrichtigung gemeldet. Die Hue-Sync-Konfiguration wird lediglich
gelesen, nicht verändert.

## Build und Tests

Rust MSVC-Toolchain und Windows SDK:

```powershell
cargo build --release
cargo test
python tests/windows_smoke.py target/release/sleep-in-x.exe
```

## GitHub Release erstellen

Das Skript benötigt die GitHub CLI (`gh`). Falls sie noch nicht installiert
ist, installiere sie unter Windows mit:

```powershell
winget install --id GitHub.cli
```

Öffne nach der Installation ein neues PowerShell-Fenster und melde dich bei
GitHub an:

```powershell
gh auth login
```

Das Skript baut die Release-Version und lädt die EXE als Download zum GitHub
Release hoch. Der Tag wird standardmäßig aus der Version in `Cargo.toml`
gebildet (z. B. `v1.0.0`).

```powershell
.\release.ps1 -ReleaseNote "Fehlerbehebungen und Verbesserungen"
```

Optional kann ein eigener Tag angegeben werden:

```powershell
.\release.ps1 -ReleaseNote "Fehlerbehebungen" -Tag v1.0.1
```

Der Windows-Smoke-Test verwendet eine temporäre Kopie und einen separaten Desktop,
prüft Timer, Speicherung von Eingabe und Aktion, bündige Eingabezeile,
unveränderte Fenstergeometrie und Beenden.
Dabei werden die Display-Timeouts kurz verändert und anschließend wiederhergestellt.
Keine der drei Energieaktionen wird im Test ausgelöst.

Optionaler Hue-Live-Test (pausiert die Synchronisierung kurz und stellt sie wieder her):

```powershell
cargo test live_pause_and_restore -- --ignored
```
