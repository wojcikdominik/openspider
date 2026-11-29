# Fix ai-preview-stale – Bericht

Zweig `fix/ai-preview-stale` (ab `main` acd0db47). Stand: **fertig**. Der erste Prüflauf wurde wegen Platte (51 GB frei, Grenze 60 GB) abgebrochen; nach dem Aufräumen durch den Orchestrator lief der zweite Prüflauf vollständig grün.

## Bestätigte Ursache

Befund aus der CI: `e2e/ai-suggestions/suggestions.spec.ts:87`, WebKit.

**Symptom 2 (`Showing: 7 of –`)** – bestätigt.
- `apps/desktop/src/features/table/UpperTable.tsx:113`: Die Gesamtzahl ist der Filter `All` aus `controller.counts`. Fehlt diese Zeile, zeigt `:401` „–“. Die Katalogfilter haben keinen Zähler (`TabInfo`: „Zähler leer“).
- `crates/os-app/src/commands/catalog.rs:381–388`: `catalog.filterCounts` lässt bei ausgeschaltetem Schalter die KI-Tabs weg.
- `crates/os-app/src/runtime/mod.rs:695–713` (`apply_settings_patch`): meldet nur `SettingsChanged`. Es gibt kein Zähler-Announce und keine neue `countsVersion`.
- Das Frontend holt die Zähler nur in drei Fällen neu: bei Crawl- oder Segmentwechsel (`UpperTable.tsx:177` auf `main`) oder bei einer neuen `Tick.countsVersion` (`controller.ts:366`).
- Folge: Wurden die Zähler vor dem Einschalten geholt, fehlt die Zeile `AI Suggestions/All`, bis zufällig ein Tick mit neuer `countsVersion` kommt. Bei `All` verdeckt die Live-Gesamtzahl den Fehler (`12 of 12`), deshalb erscheint er erst beim Filter `Titles`.

**Symptom 1 (Tab erscheint nicht)** – zwei Wege bestätigt.
- (a) `apps/desktop/src/state/tabs.ts:113–132` (`main`): `load()` hatte keine Generationssperre. `TopTabs.tsx:37` lädt nach dem `crawlId`-Wechsel (`crawl.open`), `useAiTabsSync` lädt nach dem Schalter. Kommt die Antwort der älteren Ladung (Katalog ohne KI-Tabs) zuletzt, überschreibt sie den neuen Katalog. Danach lädt niemand mehr, weil `sync` nur bei Änderungen von `usePrefs.dto` läuft.
- (b) `apps/desktop/src/features/ai/tabs.ts:67` (`main`): Steht der Schalter um, solange die Tab-Leiste noch nicht geladen ist (`!tabs.loaded`), überspringt `sync` das Laden. Liefert das erste Laden den Katalog von vor dem Schalter, bleibt er stehen.
- Welcher der beiden Wege im CI-Lauf gegriffen hat, lässt sich aus dem Befund nicht belegen. Beide werden behoben.

## Lösung und Begründung

1. **`state/tabs.ts`:** Jede `load()` bekommt eine Generation. Nur die zuletzt gestartete Ladung setzt Katalog, Layout oder Fehler. Eine überholte Ladung übernimmt nichts und gibt erst zurück, wenn die neueste fertig ist. Wer `await load()` aufruft, sieht also nie einen älteren Stand.
2. **`features/ai/tabs.ts`:** Wenn `loaded` von falsch auf wahr wechselt, prüft `sync` den Katalog einmal gegen den Schalter. Das geschieht genau einmal, eine Schleife ist ausgeschlossen.
3. **`features/table/UpperTable.tsx`:** Ändert sich die Menge der KI-Tabs im Katalog, holt die Tabelle die Zähler neu (`controller.refreshCounts()`). Neu laden ohne Änderung der KI-Tabs fragt nicht erneut ab.

Warum der Katalog den Anlass gibt und nicht der Schalterwert in `usePrefs`:
- `usePrefs.patch` und der BroadcastChannel zeigen den Schalter optimistisch an, bevor der Kern ihn übernommen hat (`state/prefs.ts:170–192`, `:111–131`). Eine Zählerabfrage zu diesem Zeitpunkt könnte noch ohne KI-Filter antworten.
- Ein Katalog mit bzw. ohne KI-Tabs beweist dagegen, dass der Kern umgeschaltet hat. Eine danach gestellte Zählerabfrage antwortet mit demselben Schalterstand.
- Laufen Zählerabfragen schon, fasst `refreshCounts` sie über `countsRequest` zusammen und stellt eine weitere.

Mehrere Fenster:
- Jedes Fenster erhält `settingsChanged` oder die Broadcast-Bestätigung und lädt dann seinen Katalog über `useAiTabsSync`. Damit holt auch jede obere Tabelle ihre Zähler neu.
- Eine Kernänderung (`settings.set` meldet den Schalter, neue `countsVersion`) ist deshalb nicht nötig. Sie würde außerdem von Ticks abhängen. Der Kern bleibt unverändert, es gibt keinen Rust-Test.

Was nicht geändert wurde: keine DTO-, Manifest- oder Lockfile-Änderung, keine neue Abhängigkeit, kein Warten oder Schlafen. Bestehende Tests sind unverändert.

## Tests

Spec-IDs: UI-004 [M4], AI-070 [M4]. Fixture: `apps/desktop/src/features/table/fixtures/ai-preview-stale.json` (Katalogeintrag `AI Suggestions`, Zähler All 12 / Titles 7) und `fixtures/core.ts`.

| Datei | Prüft |
|---|---|
| `apps/desktop/src/state/fix-ai-preview-stale-tabs.test.ts` | Zwei überlappende `load()`, Antworten in umgekehrter Reihenfolge: Es gilt der Katalog der zuletzt gestarteten Ladung. Eine überholte Ladung löst erst nach der neuesten auf. |
| `apps/desktop/src/features/ai/fix-ai-preview-stale-sync.test.tsx` | Schalter an, während die erste Ladung läuft; diese liefert den alten Katalog: Die Leiste lädt erneut und zeigt `AI Suggestions`. |
| `apps/desktop/src/features/table/fix-ai-preview-stale-counts.test.tsx` | Zähler zuerst ohne KI-Filter, dann Schalter an: Die Tabelle fragt die Zähler erneut ab und zeigt `Showing: 7 of 12`. Neu laden ohne Änderung der KI-Tabs löst keine Abfrage aus. |

Gegenprobe: dieselben Dateien auf dem Mini gegen die Produktdateien von `main`. Ergebnis 3 rot (die drei Kernfälle), 2 grün. Die beiden grünen prüfen nur neue Eigenschaften.

## Läufe (Mac mini, `/Volumes/osbuild/openspider/wt/fix-ai-preview-stale`)

Logs unter `/Volumes/osbuild/openspider/`, Präfix `fix-ai-preview-stale-`.

| Lauf | Ergebnis | Log |
|---|---|---|
| Vitest, 3 neue Dateien (ohne Sperre) | 3 Dateien, 5 Tests grün | Konsole |
| Gegenprobe gegen die Produktdateien von `main` | 3 rot / 2 grün (erwartet) | Konsole |
| Gate 1 unter `heavy.lock` (14:49) | abgebrochen: Typecheck rot (TS6133 in neuer Testdatei, behoben in dc0754ad), Platte 51 GB | `…-gate.log` |
| Gate 2 unter `heavy.lock`, 14:53:58 – 15:13:49, Platte durchgehend 152–153 GB frei | siehe unten | `…-gate2.log` |
| `cargo fmt --all --check` | Exit 0 | `…-fmt.log` |
| `npm run -w apps/desktop typecheck` | Exit 0 | `…-typecheck.log` |
| `npm run -w apps/desktop test` (voll) | Exit 0; 183 Dateien grün, 1450 Tests grün, 2 übersprungen | `…-vitest.log` |
| `cargo build -p os-app --bin os-app-bridge --features e2e-bridge --locked` | Exit 0 (51,4 s; eine Linker-Warnung `__eh_frame section too large`, nicht aus diesem Paket) | `…-bridge.log` |
| `e2e/ai-suggestions`, WebKit, 1 Worker, 20-mal | **20/20 grün**, je 16 Tests, 0 flaky (45,3–56,4 s); enthält `suggestions.spec.ts:87` | `…-sugg-1.log` … `…-sugg-20.log` |
| `e2e/ai`, WebKit | Exit 0, 1 bestanden | `…-e2e-ai.log` |
| `e2e/ai-cost`, WebKit | Exit 0, 11 bestanden, 3 übersprungen | `…-e2e-ai-cost.log` |
| `e2e/ai-run`, WebKit | Exit 0, 2 bestanden | `…-e2e-ai-run.log` |

Rust: `git diff acd0db47..HEAD -- crates` ist **leer** (0 Zeilen). Deshalb laufen für den Rust-Teil nur `cargo fmt --all --check`, kein Clippy und kein Workspace-Test (Absprache Orchestrator).

## Dateien außerhalb des Auftrags

| Datei | Grund |
|---|---|
| `apps/desktop/src/state/fix-ai-preview-stale-tabs.test.ts` | neue Testdatei neben `state/tabs.ts` (vom Auftrag gedeckt, nur der Vollständigkeit halber genannt) |
| `apps/desktop/src/features/ai/fix-ai-preview-stale-sync.test.tsx` | neue Testdatei neben `features/ai/tabs.ts` (ebenso) |

Keine Produktdatei außerhalb des Auftrags.

## Ungeprüft

- Linux/WebKit und Chromium: nur in der CI. Auf dem Mini lief Playwright nur mit WebKit unter macOS.
- Die 3 übersprungenen Tests in `e2e/ai-cost` und die 2 übersprungenen Vitest-Tests: Gründe nicht untersucht; sie werden schon im bestehenden Code übersprungen.
- Den vollen Playwright-Lauf macht die CI.
