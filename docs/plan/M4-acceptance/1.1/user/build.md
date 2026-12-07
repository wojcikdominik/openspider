# Nutzer-Abnahme 1.1 (M4-A11): Build

Stand: 07.12.2026, 10:40 MEZ. Füllt der Orchestrator vor der Abnahme (geplant Sonntag, 06.12.2026; verschoben auf Montag, 07.12.2026 früh). Maßgeblich ist der hier
eingetragene Build; der Durchklickplan (`durchklickplan.md`) bezieht sich auf ihn.

| Feld | Wert |
|---|---|
| Build-Kennung | 1.1.0, Build-Nummer 4226 (Release-Kandidat aus dem zweiten Trockenlauf) |
| Zweig / Stand | `rel/1.1` |
| Commit | `fd4a040fd90b1d4fe260eab40298176be6659299` |
| Build-Weg | Workflow „Release orchestration“ (`release.yml`), Lauf 47462283471 vom 05.12.2026, `release_tag=v1.1.0`, `dry_run=true`; alle Jobs grün (Tests macOS arm64 in drei Gruppen, Intel, Windows, Linux-Kern, Smoke-Tests am installierten Build auf macOS arm64/Intel und Windows x64/ARM). macOS: signiert und notarisiert (`spctl`: accepted, Notarized Developer ID; `stapler validate` bestanden). Windows: signiert (`signtool`: VALID für Setup, MSI und enthaltene Programme). |
| Schalter „KI“ im Build | Standard an (UI-004, Nachtrag K4-19); am installierten Build im ersten Schritt der Abnahme zu bestätigen |
| macOS: Datei | `OpenSpider_1.1.0_universal.dmg` (Artefakt `openspider-macos-universal` bzw. `release-assets` des Laufs) |
| macOS: Größe | 143 303 279 Byte (136,7 MiB) |
| macOS: SHA-256 | `dc69241ae0a9f364bfdba75b6a627a052e5c3715d8190e97685aaed32e5a391b` (aus `SHA256SUMS` im Artefakt `release-assets`, am 07.12.2026 nach dem Herunterladen nachgerechnet; alle 17 Einträge stimmen) |
| Windows: Datei | `OpenSpider_1.1.0_x64-setup.exe` (Artefakt `openspider-windows-x86_64` bzw. `release-assets`) |
| Windows: SHA-256 | `b00501d3dfafe50b05a945553e52356d9747e9d758d15103327503f1f89f8d25` (44 186 600 Byte) |
| CLI (für Schritt MCP/CLI) | `openspider_1.1.0_darwin-universal.tar.gz`, SHA-256 `7886e59d6530eba2bd6e2357e735d3141c89f76d0bc20895917782cfbd1abe0c` (59 995 117 Byte); Windows: `openspider_1.1.0_windows-x86_64.zip`, `476c10eb522a6b9dd36dd29f1406d56aa6c35d702b64861f3098ce5b44f535b8` |
| Lokale Prüfung | Im Lauf bestanden: `spctl` und `stapler validate` für App und DMG, Smoke-Test des Universal-Builds auf arm64 und Intel. Am 07.12.2026 am heruntergeladenen DMG auf dem Abnahme-Mac wiederholt: `spctl` accepted (Notarized Developer ID), `stapler validate` bestanden. Noch offen: Version 1.1.0 und Build 4226 im Über-Dialog. |
| Ausgangsstand für das Update | _(bei der Abnahme eintragen: installierte Version und Installationsweg)_ |

## Hinweise zum Öffnen

Artefakt `openspider-macos-universal` des Laufs 47462283471 herunterladen und entpacken, `OpenSpider_1.1.0_universal.dmg` öffnen, App nach „Programme“ ziehen (eine vorhandene 1.0.x wird ersetzt; Einstellungen und Crawls bleiben erhalten). Die Update-Prüfung in der App findet 1.1.0 vor der Veröffentlichung nicht; der Update-Weg lässt sich an diesem Build deshalb nicht abnehmen.

## Abweichungen gegenüber dem Release-Kandidaten

Keine. Der Build stammt aus dem Kandidaten-Commit; der Tag-Lauf am Veröffentlichungstag baut denselben Stand neu.
