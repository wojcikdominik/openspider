# Nutzer-Abnahme 1.1 (M4-A11): Build

Stand: _(Datum, Uhrzeit)_. Füllt der Orchestrator vor der Abnahme am Sonntag, 06.12.2026. Maßgeblich ist der hier
eingetragene Build; der Durchklickplan (`durchklickplan.md`) bezieht sich auf ihn.

| Feld | Wert |
|---|---|
| Build-Kennung | _(z. B. Version und Kandidat)_ |
| Zweig / Stand | _(Zweig, aus dem gebaut wurde)_ |
| Commit | _(vollständiger Hash)_ |
| Build-Weg | _(Workflow, Lauf-ID, Ziele; signiert/notarisiert ja/nein)_ |
| Schalter „KI“ im Build | Standard an (UI-004, Nachtrag K4-19); _(bestätigen)_ |
| macOS: Datei | _(Dateiname des DMG)_ |
| macOS: Größe | _(Byte)_ |
| macOS: SHA-256 | _(Prüfsumme)_ |
| Windows: Datei | _(Dateiname des Setups, falls mit abgenommen)_ |
| Windows: SHA-256 | _(Prüfsumme)_ |
| CLI (für Schritt MCP/CLI) | _(Pfad in der App bzw. Archiv und Prüfsumme)_ |
| Lokale Prüfung | _(z. B. `spctl`, `stapler validate`, Version im Über-Dialog)_ |
| Ausgangsstand für das Update | _(installierte Version, z. B. 1.0.4, und wie sie installiert wurde)_ |

## Hinweise zum Öffnen

_(z. B. DMG öffnen, App nach „Programme“ ziehen; bei einem Update-Test stattdessen den Weg über die Update-Prüfung beschreiben)_

## Abweichungen gegenüber dem Release-Kandidaten

_(leer lassen, wenn der Build dem Kandidaten entspricht)_
