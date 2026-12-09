# Nutzer-Abnahme 1.1 (M4-A11): Build

Stand: 09.12.2026, 08:47 MEZ. Maßgeblich ist der hier eingetragene Build; der Durchklickplan (`durchklickplan.md`) bezieht sich auf ihn.
Die erste Abnahme am 07.12.2026 lief mit Build 4226 (`fd4a040f`, Lauf 47462283471), die zweite am 08.12.2026 mit Build 4237
(`6e36656d`, Lauf 47909135191). Nach den Fixes der Befunde A4-14 bis A4-16 gilt für die dritte Abnahme der folgende Build.

| Feld | Wert |
|---|---|
| Build-Kennung | 1.1.0, Build-Nummer 4252 (dritter Release-Kandidat) |
| Zweig / Stand | `rel/1.1` |
| Commit | `40a09709bdbbd36a5245bacd0b58f16d857921c5` |
| Build-Weg | Workflow „Release orchestration“ (`release.yml`), Lauf 48080046447 vom 08.12.2026, `release_tag=v1.1.0`, `dry_run=true`; im vierten Anlauf um 21:26 alle Jobs grün. Die drei Anläufe davor endeten jeweils an einem macOS-Job, dem GitHub keinen Runner zuteilte; ein Testfehler war nicht dabei. macOS: signiert und notarisiert. |
| Schalter „KI“ im Build | Standard an (UI-004, Nachtrag K4-19) |
| macOS: Datei | `OpenSpider_1.1.0_aarch64.dmg` (Artefakt `openspider-macos-aarch64` des Laufs) |
| macOS: Größe | 71 159 073 Byte (67,9 MiB) |
| macOS: SHA-256 | `5dfc3c6641c8bfc2a287be6290cd99e0ca1588a932801e42a7c0b0c7f8f78a88` (am 08.12.2026 nach dem Herunterladen berechnet, am 09.12.2026 vor der Installation erneut) |
| Windows | `OpenSpider_1.1.0_x64-setup.exe` und MSI im Artefakt `openspider-windows-x86_64` bzw. `release-assets` des Laufs; für die Abnahme nicht heruntergeladen, Prüfsummen in `SHA256SUMS` des Artefakts `release-assets`. Im Lauf signiert und auf Windows x64 und ARM installiert geprüft. |
| CLI (für Schritt MCP/CLI) | in der App enthalten; einzeln `openspider_1.1.0_darwin-aarch64.tar.gz`, SHA-256 `9486f7571896dba1cddec2b93512c81100683d271be88a2d08b18c4ce55a992b` (28 794 254 Byte) |
| Lokale Prüfung | Am 08.12.2026 am heruntergeladenen DMG auf dem Abnahme-Mac: Signatur gültig, notarisiert, Ticket geheftet. Am 09.12.2026 nach der Installation: `codesign --verify --deep --strict` gültig, `spctl` accepted (Notarized Developer ID), `stapler validate` bestanden. `openspider --version`: `openspider 1.1.0 (Build 4252, 40a09709bd, macos-aarch64)`. |
| Ausgangsstand für das Update | Build 4237 (aus dem DMG installiert) am 09.12.2026 durch Build 4252 ersetzt; Einstellungen, Konten und Crawls der früheren Abnahmen bleiben erhalten. |

## Hinweise zum Öffnen

Artefakt `openspider-macos-aarch64` des Laufs 48080046447 herunterladen und entpacken, `OpenSpider_1.1.0_aarch64.dmg` öffnen, App nach „Programme“ ziehen (eine vorhandene 1.0.x wird ersetzt; Einstellungen und Crawls bleiben erhalten). Die Update-Prüfung in der App findet 1.1.0 vor der Veröffentlichung nicht; der Update-Weg lässt sich an diesem Build deshalb nicht abnehmen.

## Abweichungen gegenüber dem Release-Kandidaten

Keine. Der Build stammt aus dem Kandidaten-Commit; der Tag-Lauf am Veröffentlichungstag baut denselben Stand neu.
