# Unabhängige Abnahmetests fix-ai-preview-stale

Zweig `fix/ai-preview-stale-tests` (ab `ba51dcfa`, Stand des Fix-Zweigs), Testagent Claude Opus 5.5, 29.11.2026. Soll nur aus `docs/spec/*` und dem Auftrag; Bericht, Tests und Commit-Texte des Bauers nicht gelesen.

## Dateien

- `apps/desktop/src/features/ai/acceptance-fix-ai-preview-stale-tabs.test.tsx` (3 Tests, Store `useTabs` + `useAiTabsSync` gegen `MockCore`)
- `apps/desktop/src/features/table/acceptance-fix-ai-preview-stale-counts.test.tsx` (1 Test, `UpperTable` + `useAiTabsSync` gegen `tableFixture`)
- Fixture `apps/desktop/src/features/ai/fixtures/acceptance-fix-ai-preview-stale/core.json` (Tabs, Filter, Zähler je Schalterstand, erwartete Anzeige) und Lader `core.ts` (Kern-Attrappe: `catalog.tabs`/`catalog.filterCounts` mit dem Schalterstand zum Zeitpunkt der Anfrage; Antworten auf `catalog.tabs` zurückhaltbar und in gewählter Reihenfolge auslieferbar)

Der Kern liefert in `catalog.tabs` Filter ohne Zähler (`count: null`, wie `os-app` `commands/catalog.rs`); Zähler kommen nur über `catalog.filterCounts`.

## Kriterium → Test → Ergebnis

| Spec-Kriterium | Test | mit Fix | Gegenprobe (`acd0db47`) |
|---|---|---|---|
| UI-004 [M4] KI-Tabs; Schalter an → KI-Tabs da, ohne Neustart, Tab-Leiste am Ende wie der Schalter: ältere Ladung (vor dem Einschalten gestartet) trifft nach der neueren ein | tabs: „Einschalten: … entfernt die KI-Tabs nicht wieder“ | grün | rot (Katalog `Internal, External, Custom Search, Link Metrics`, KI-Tabs fehlen) |
| UI-004 [M4]; Schalter aus → keine KI-Oberfläche (OUT-203, AGENT-030, `aiApp.previewEnabled`): ältere Ladung mit KI-Tabs trifft zuletzt ein; gewählter KI-Tab fällt auf vorhandenen Tab zurück | tabs: „Ausschalten: … bringt die KI-Tabs nicht zurück“ | grün | rot (KI-Tabs wieder im Katalog) |
| UI-004 [M4]: Schalter wechselt vor dem ersten Laden der Tab-Leiste | tabs: „Schalter wechselt, bevor die Tab-Leiste zum ersten Mal geladen ist …“ | grün | rot (KI-Tabs erscheinen nicht, `waitFor` 1 s) |
| AI-070 [M4] / UI-004 [M4] / UI-014 („Angezeigt: N von M“, M = Gesamtzahl „All“ des Tabs): nach dem Einschalten bei geöffnetem Crawl zeigt Tab „AI“, Filter „Errors“, `Showing: 3 of 3` ohne Tick/Crawl-/Segmentwechsel | counts: „nach dem Einschalten … „Showing: N of M“ mit Gesamtzahl“ | grün | rot (`Showing: 3 of –`) |

Summe: mit Fix 4/4 grün; Gegenprobe 4/4 rot. Typecheck mit Fix: Exit 0.

## Befunde

Keine gegen den Fix.

Beobachtung (kein Befund, nur Hinweis für Fable): Mit Filter „All“ zeigt schon `main` keine Lücke, weil die Zählerzeile ohne Gesamtzahl auf die Zeilenzahl der Ansicht zurückfällt (`Showing: 3 of 3` im Diagnoselauf gegen `acd0db47`). Der Fehler (3) zeigt sich bei jedem anderen Filter eines KI-Tabs; der Test prüft deshalb „Errors“.

## Spec-Unklarheiten

1. **Kein Spec-Kriterium für das Umschalten in der App.** `docs/spec/*` enthält zum Schalter „KI (Vorschau)“ nur CLI (OUT-203), MCP (AGENT-030), Profil (AI-032) und die Schema-Beschreibung; UI-004 nennt die KI-Tabs [M4], hat aber kein [M4]-Kriterium und keinen Nachtrag zum Schalter. „Ohne Neustart, in beiden Richtungen, auch bei geöffnetem Crawl“ steht nur im Plan (M4 3.3 (5), E-2 b) und im Auftrag. Die drei Tab-Tests stützen sich darauf. Vorschlag: UI-004 um ein [M4]-Kriterium ergänzen (Schalter an/aus → KI-Tabs erscheinen/verschwinden ohne Neustart, Auswahl fällt auf einen vorhandenen Tab zurück).
2. **Rückfall-Tab beim Ausschalten** ist nicht spezifiziert; der Test verlangt nur „kein KI-Tab, ein Tab des Katalogs“.
3. **Filter des Tabs „AI“ unter 1.1:** Dass jeder KI-Tab einen Filter „Errors“ hat, steht in AI-020 (Kriterium „Ein Filter „Errors“ je KI-Tab“); die übrigen Filter von „AI“/„AI Decisions“/„AI Search“ hat die Fixture nicht nachgebildet.
4. UI-014 nennt die Anzeige de „Angezeigt: N von M“; die englische Form „Showing: N of M“ ist aus der App übernommen (Testsprache en), nicht aus der Spec.

## Ungeprüft

- Echte Tauri-App, echter Kern, mehrere Fenster (Schalter in einem anderen Fenster umgelegt); nur jsdom mit gemockter IPC.
- Umschalten über `setAiPreview`/`settings.set` mit Ereignis `settingsChanged`: die Tests setzen Kernzustand und Einstellungsspeicher direkt (Kern zuerst, dann Fenster).
- Zählanzeige der Filter-Chips und der Liste; nur die Zählerzeile (`role=status`) ist geprüft.
- Laufzeitbudget (UI-141) und voller Vitest-Lauf.

## Läufe (Mac mini, `/Volumes/osbuild/openspider/`)

| Lauf | Stand | Ergebnis | Log |
|---|---|---|---|
| fix1 | Fix-Zweig, erste Testfassung (Filter „All“) | 4/4 grün | `fix-ai-preview-stale-tests-fix1.log` |
| probe1 | drei Produktdateien aus `acd0db47`, erste Fassung | 3 rot, Zählertest grün → Test auf Filter „Errors“ umgestellt | `fix-ai-preview-stale-tests-probe1.log` |
| dbg1 | wie probe1, Diagnose (nicht eingecheckt) | Zählerzeile `Showing: 3 of 3` bei „All“ ohne zweites `catalog.filterCounts` | `fix-ai-preview-stale-tests-dbg1.log` |
| probe2 | drei Produktdateien aus `acd0db47` (SHA-1 `e55d0378…`, `a08d4b0a…`, `7bf349c1…`), Endfassung | 4/4 rot, Exit 1 | `fix-ai-preview-stale-tests-probe2.log` |
| fix2 | Fix-Zweig nach rsync-Wiederherstellung (SHA-1 `17e9a435…`, `e67e9879…`, `9c3bda36…`, gleich dem Worktree) | 4/4 grün, Typecheck Exit 0 | `fix-ai-preview-stale-tests-fix2.log` |
| repeat | Fix-Zweig, Endfassung, 3 Wiederholungen | 3 × 4/4 grün, Exit 0 | `fix-ai-preview-stale-tests-repeat.log` |
