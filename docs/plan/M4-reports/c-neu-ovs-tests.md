# Neuigkeiten nach einem Update und Suche in der Übersicht – unabhängige Abnahmetests (OUT-257, UI-149)

Testagent ohne Kontext des Bauers; Erwartungen nur aus `docs/spec` (OUT-257 mit OUT-255 und UI-126; UI-149 mit UI-018, UI-060,
UI-061, UI-062, UI-102). Bericht, Tests und Fixtures des Bauers zu beiden Funktionen nicht gelesen; Produktcode gelesen (auch den
der beiden Funktionen), um Aufruf, Beschriftungen und Rollen zu kennen, nicht geändert.

Ergebnis: alles grün bis auf einen Test. **Befund:** Die 50-ms-Grenze aus UI-149 ist in WebKit überschritten (unten).

| Datei | Tests | Ergebnis |
|---|---|---|
| `crates/os-app/tests/acceptance_whatsnew_independent.rs` | 9 | grün (GitHub, Linux) |
| `crates/os-cli/tests/acceptance_whatsnew_cli.rs` | 1 | grün (GitHub, Linux) |
| `apps/desktop/src/features/update/whatsnew.acceptance.test.tsx` | 25 | grün (GitHub) |
| `apps/desktop/src/features/sidebar/overview/overview-search.acceptance.test.tsx` | 46 | grün (GitHub) |
| `apps/desktop/e2e/acceptance/whatsnew.independent.spec.ts` | 15 je Engine | grün (Mac mini, Chromium und WebKit) |
| `apps/desktop/e2e/acceptance/overview-search.independent.spec.ts` | 9 je Engine | grün (Mac mini, Chromium und WebKit) |
| dieselbe Datei, `@zeitbudget` | 1 je Engine | **rot** |

Fixtures: `tests/fixtures/out-whatsnew-acceptance/`, `tests/fixtures/ui/fx-overview-search-acceptance/`.

## OUT-257

| Kriterium | Geprüft in | Ergebnis |
|---|---|---|
| beta.3 → beta.4 einmal, nach OK und Neustart nicht mehr | Rust, Vitest, E2E | grün |
| Übersprungene Versionen, neueste zuerst; beta.10 nach beta.4; Beta → rc → stabil; stabil → Beta | Rust, Vitest, E2E | grün |
| Erstinstallation: kein Dialog, Version gespeichert | Rust | grün |
| Einstellungen oder Crawl-Verwaltungsdaten ohne gespeicherte Version → nur aktuelle Notes | Rust, Vitest | grün |
| Gleiche oder ältere Version: kein Dialog; ältere Version wird gespeichert | Rust | grün |
| Fehlende Notes der aktuellen Version: kein Dialog, Log-Eintrag | Vitest | grün |
| de → deutscher Teil; en, es, fr, it → englischer Teil | Vitest, E2E | grün |
| Hilfe → „Neuigkeiten“, auch ohne Update und wiederholt | Vitest, E2E | grün |
| Nur Tastatur, Scrollen, Esc, Enter auf OK, Fokusrückgabe, axe hell/dunkel | E2E | grün |
| Kein Netzwerkzugriff, keine Update-Prüfung | Vitest, E2E | grün |
| Erst nach Bereitschaft, nie über einem offenen Dialog | Vitest, E2E | grün |
| Listen, Fettdruck, kein HTML, Links im Standardbrowser, kein Schalter | Vitest | grün |
| Die CLI zeigt nichts an und ändert die Einstellungen nicht | Rust | grün |

## UI-149

| Kriterium | Geprüft in | Ergebnis |
|---|---|---|
| Teilstring, Groß-/Kleinschreibung, Rand-Leerraum, angezeigter und kanonischer Name, Umlaute, Sonderzeichen | Vitest | grün |
| Treffer in Filter, Tab-Kopfzeile, Summary; Blöcke auf- und wieder zugeklappt | Vitest | grün |
| Zähler unverändert, Live-Aktualisierung bei stabiler Trefferliste, Tippen im laufenden Crawl | Vitest, E2E | grün |
| Kein Treffer: Hinweis und „Suche löschen“ (de/en) | Vitest, E2E | grün |
| Auswahl und Diagramm bleiben erhalten | Vitest, E2E | grün |
| Pfeiltasten überspringen ausgeblendete Zeilen; Enter navigiert | Vitest, E2E | grün |
| Strg/Cmd+F je nach Fokus, Esc leert nur diese Suche | E2E | grün |
| Hervorhebung fett und mit Hintergrund, axe hell/dunkel | E2E | grün |
| Suchbegriff bleibt beim Tab-Wechsel, nicht über Neustart | Vitest, E2E | grün |
| Crawl-Wechsel: Feld und Baum passen zusammen, Auswahl verworfen (UI-102) | Vitest | grün |
| Ergebnis innerhalb von 50 ms, kein IPC-Aufruf | E2E `@zeitbudget` | **rot** (Zeit) |

## Befund: 50 ms bei sehr breiten Treffern überschritten (UI-149, letztes Kriterium)

Alle 30 Tabs, 395 Filterzeilen, Mac mini M1. Suchbegriff „e“ (370 Treffer), fünf Wiederholungen je Zeile, in ms:

| Build | Chromium | WebKit |
|---|---|---|
| Produktion | 27,7 – 34,7 | **51 – 57** |
| Entwicklungsserver (so läuft der Test) | **48,7 – 50,6, ein Ausreißer 146,9** | **69 – 71** |

Im Produktionsbuild ist „e“ in WebKit der einzige Begriff über 50 ms (nächster: „i“, 345 Treffer, 33 – 46 ms). Auf dem
Entwicklungsserver liegt in WebKit auch „i“ mit 49 – 57 ms darüber. Begriffe mit bis zu 29 Treffern brauchen überall höchstens
28 ms. Gemessen wird vom Eingabeereignis bis zum nächsten Bild; darin steckt die Wartezeit bis zu diesem Bild. Den Test nicht gelockert.

## Lücken der Spec

- UI-149: Bleibt der Suchbegriff bei einem anderen Crawl stehen? Nicht festgelegt; geprüft ist nur, dass Feld und Baum zusammenpassen.
- UI-149: Die 50 ms nennen weder Build-Profil noch Referenzrechner, Wiederholungen oder Median (UI-102 tut das).
- OUT-257: Nach einem Rückfall auf eine ältere Version wird diese gespeichert und das nächste Update erneut angekündigt. Das folgt aus
  „zuletzt gestartete Version“, steht aber nicht ausdrücklich da.
- OUT-257: Verhalten bei unlesbarer gespeicherter Version ist nicht festgelegt; kein Test.

## Nicht geprüft

- Echte Desktop-App: natives Menü, Startaufruf mit der echten Paketversion, Öffnen von Links über das Betriebssystem, Windows.
- `gen-ui-large` selbst: Die Messung nutzt den Filterkatalog `fx-ui-basic-catalog.json` mit künstlichen Zählern.
- Türkische Schreibweise (UI-152), Vergleichsmodus.
