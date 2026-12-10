# Sleep In X

Portables, natives Windows-Tray-Tool in Rust/Win32. Keine Installation oder
zusätzliche Runtime erforderlich. Die `config.json` liegt neben der EXE; der
einzige eigene Registry-Schreibzugriff ist der optionale Autostart-Eintrag.

## Bedienung

- Linksklick: Minuten eingeben und mit Enter oder **Start** bestätigen.
- Der zuletzt gültige Minutenwert wird automatisch gespeichert (1–10080).
- **Stop** bricht ab. Start/Stop ändern weder Position noch Größe des Fensters.
- Rechtsklick: Einstellungen und **Beenden**.
- Klick außerhalb oder Esc schließt das Popup, nicht den laufenden Timer.
- Während des Timers beträgt der Display-Timeout eine Minute (Netz/Akku).
  Abbruch, Beenden und Ablauf stellen den konfigurierten Wert wieder her
  (Standard: 10 Minuten). Bei Ablauf wird anschließend Windows-Sleep aufgerufen.
- Helles/dunkles Erscheinungsbild entsprechend der Windows-Einstellung beim Start.

## Philips Hue Sync Desktop

In Hue Sync unter **Einstellungen → Allgemein → App-Konnektivität** die
**Fernsteuerung** aktivieren. Dann die Hue-Option in Sleep In X einschalten.
Die Verbindung bleibt lokal (`127.0.0.1`, Port aus der Hue-Sync-Konfiguration).
Sleep In X nutzt `stop_sync`/`start_sync` mit Zustandsbestätigung; es friert
keine Prozesse mehr ein. Nur zuvor aktive Synchronisierung wird wieder gestartet.
Fehler werden über eine Tray-Benachrichtigung gemeldet. Die externe
Hue-Sync-Konfiguration wird lediglich gelesen, nicht verändert.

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
prüft Timer, Eingabe-Speicherung, unveränderte Fenstergeometrie und Beenden.
Dabei werden die Display-Timeouts kurz verändert und anschließend wiederhergestellt.
Der PC wird nicht in Sleep versetzt.

Optionaler Hue-Live-Test (pausiert die Synchronisierung kurz und stellt sie wieder her):

```powershell
cargo test live_pause_and_restore -- --ignored
```
