# Nutzer-Abnahme 1.1 (M4-A11): Build

Stand: 05.12.2026, 06:30 MEZ. Füllt der Orchestrator vor der Abnahme am Sonntag, 06.12.2026. Maßgeblich ist der hier
eingetragene Build; der Durchklickplan (`durchklickplan.md`) bezieht sich auf ihn.

| Feld | Wert |
|---|---|
| Build-Kennung | 1.1.0, Build-Nummer 4226 (Release-Kandidat aus dem zweiten Trockenlauf) |
| Zweig / Stand | `rel/1.1` |
| Commit | `fd4a040fd90b1d4fe260eab40298176be6659299` |
| Build-Weg | Workflow „Release orchestration“ (`release.yml`), Lauf 47462283471 vom 05.12.2026, `release_tag=v1.1.0`, `dry_run=true`; alle Jobs grün (Tests macOS arm64 in drei Gruppen, Intel, Windows, Linux-Kern, Smoke-Tests am installierten Build auf macOS arm64/Intel und Windows x64/ARM). macOS: signiert und notarisiert (`spctl`: accepted, Notarized Developer ID; `stapler validate` bestanden). Windows: signiert (`signtool`: VALID für Setup, MSI und enthaltene Programme). |
| Schalter „KI“ im Build | Standard an (UI-004, Nachtrag K4-19); am installierten Build im ersten Schritt der Abnahme zu bestätigen |
| macOS: Datei | `OpenSpider_1.1.0_universal.dmg` (Artefakt `openspider-macos-universal` bzw. `release-assets` des Laufs) |
| macOS: Größe | _(offen: wird nach dem Herunterladen des Artefakts eingetragen)_ |
| macOS: SHA-256 | _(offen: aus `SHA256SUMS` im Artefakt `release-assets`; Prüfsumme des Artefakt-Archivs `openspider-macos-universal`: `83206831c684f2db5ac9d732c49655b87a63a04acb579ea535e127f4a19ad83e`)_ |
| Windows: Datei | `OpenSpider_1.1.0_x64-setup.exe` (Artefakt `openspider-windows-x86_64` bzw. `release-assets`) |
| Windows: SHA-256 | _(offen: aus `SHA256SUMS` im Artefakt `release-assets`)_ |
| CLI (für Schritt MCP/CLI) | _(offen: Archivname und Prüfsumme aus `SHA256SUMS` im Artefakt `release-assets`)_ |
| Lokale Prüfung | Im Lauf bestanden: `spctl` und `stapler validate` für App und DMG, Smoke-Test des Universal-Builds auf arm64 und Intel. Auf dem Abnahme-Mac noch offen: Version 1.1.0 und Build 4226 im Über-Dialog. |
| Ausgangsstand für das Update | _(bei der Abnahme eintragen: installierte Version und Installationsweg)_ |

## Hinweise zum Öffnen

Artefakt `openspider-macos-universal` des Laufs 47462283471 herunterladen und entpacken, `OpenSpider_1.1.0_universal.dmg` öffnen, App nach „Programme“ ziehen (eine vorhandene 1.0.x wird ersetzt; Einstellungen und Crawls bleiben erhalten). Die Update-Prüfung in der App findet 1.1.0 vor der Veröffentlichung nicht; der Update-Weg lässt sich an diesem Build deshalb nicht abnehmen.

## Abweichungen gegenüber dem Release-Kandidaten

Keine. Der Build stammt aus dem Kandidaten-Commit; der Tag-Lauf am Veröffentlichungstag baut denselben Stand neu.
