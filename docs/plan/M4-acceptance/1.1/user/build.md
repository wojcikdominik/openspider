# Nutzer-Abnahme 1.1 (M4-A11): Build

Stand: 08.12.2026, 03:20 MEZ. Maßgeblich ist der hier eingetragene Build; der Durchklickplan (`durchklickplan.md`) bezieht sich auf ihn.
Die erste Abnahme am 07.12.2026 lief mit Build 4226 (`fd4a040f`, Lauf 47462283471); nach den Fixes der Befunde A4-01 bis A4-07, A4-10 und
A4-13 gilt für die zweite Abnahme der folgende Build.

| Feld | Wert |
|---|---|
| Build-Kennung | 1.1.0, Build-Nummer 4237 (Release-Kandidat aus dem dritten Trockenlauf) |
| Zweig / Stand | `rel/1.1` |
| Commit | `6e36656dad78027407880d9fb39fbdd24ca0d516` |
| Build-Weg | Workflow „Release orchestration“ (`release.yml`), Lauf 47909135191 vom 07./08.12.2026, `release_tag=v1.1.0`, `dry_run=true`; im vierten Anlauf alle Jobs grün (Tests macOS arm64 in drei Gruppen, Intel, Windows, Linux-Kern, Smoke-Tests am installierten Build auf macOS arm64/Intel und Windows x64/ARM). Die Anläufe davor: 1 rot an einem laufzeitabhängigen Test (`lifecycle_crash`, CRAWL-125), 2 ohne macOS-Runner abgebrochen, 3 rot im Vergleich der Smoke-Exporte (Windows ARM, NSIS, JavaScript-Export wich einmal von der x64-Referenz ab; beim Wiederholen des ARM-Jobs byte-identisch). macOS: signiert und notarisiert. |
| Schalter „KI“ im Build | Standard an (UI-004, Nachtrag K4-19) |
| macOS: Datei | `OpenSpider_1.1.0_aarch64.dmg` (Artefakt `openspider-macos-aarch64` des Laufs); die erste Abnahme lief mit dem Universal-DMG |
| macOS: Größe | 71 160 715 Byte (67,9 MiB) |
| macOS: SHA-256 | `38702c2cdc89b0eae14a669f53b5ac0cde6dcaec72fe142b2af620366afb2530` (am 08.12.2026 nach dem Herunterladen berechnet) |
| Windows | `OpenSpider_1.1.0_x64-setup.exe` und MSI im Artefakt `openspider-windows-x86_64` bzw. `release-assets` des Laufs; für die Abnahme nicht heruntergeladen, Prüfsummen in `SHA256SUMS` des Artefakts `release-assets`. Im Lauf signiert und auf Windows x64 und ARM installiert geprüft. |
| CLI (für Schritt MCP/CLI) | in der App enthalten; einzeln `openspider_1.1.0_darwin-aarch64.tar.gz`, SHA-256 `8b37946c72a3dbe6a49fc03d1f63d63318ca1794a71319aa4295122050790385` (28 794 640 Byte) |
| Lokale Prüfung | Am 08.12.2026 am heruntergeladenen DMG auf dem Abnahme-Mac: `codesign --verify` gültig, `spctl` accepted (Notarized Developer ID), `stapler validate` bestanden; App im DMG und nach der Installation: `codesign --verify --deep --strict` gültig, `spctl` accepted. `openspider --version`: `openspider 1.1.0 (Build 4237, 6e36656dad, macos-aarch64)`. |
| Ausgangsstand für das Update | Build 4226 (aus dem DMG installiert) durch Build 4237 ersetzt; Einstellungen, Konten und Crawls der ersten Abnahme bleiben erhalten. |

## Hinweise zum Öffnen

Artefakt `openspider-macos-aarch64` des Laufs 47909135191 herunterladen und entpacken, `OpenSpider_1.1.0_aarch64.dmg` öffnen, App nach „Programme“ ziehen (eine vorhandene 1.0.x wird ersetzt; Einstellungen und Crawls bleiben erhalten). Die Update-Prüfung in der App findet 1.1.0 vor der Veröffentlichung nicht; der Update-Weg lässt sich an diesem Build deshalb nicht abnehmen.

## Abweichungen gegenüber dem Release-Kandidaten

Keine. Der Build stammt aus dem Kandidaten-Commit; der Tag-Lauf am Veröffentlichungstag baut denselben Stand neu.
