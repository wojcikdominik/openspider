# fix-ai-tabs-startup – Kontextmenü „KI → Vorschläge …“ findet den Tab „AI Suggestions“ nicht (E2E v01c-start:159)

Stand: `int/w6n-1202` (245fb182), Zweig `fix/ai-tabs-startup`. Läufe nur auf dem Mac mini (Baum `wt/fix-ai-preview-stale`).

## Befund und Reproduktion

CI: `e2e/acceptance/v01c-start.spec.ts:159` rot auf macOS WebKit (int/w6m-1202, Lauf 46866590001 Versuch 1, beide Versuche) und
einmal auf Windows Chromium; Zeile 177 `element(s) not found` für den Tab „AI Suggestions“ im `tablist`.

| Lauf | Bedingungen | v01c:159 | d05:88 |
|---|---|---|---|
| 1 (vorher) | webkit, 1 Worker, `--repeat-each=40 --retries=0` | 40/40 grün | 40/40 grün |
| 2 (vorher) | webkit, 3 Worker + 4 CPU-Brenner (`yes`) | **5/40 rot** | 40/40 grün |
| 3 (vorher, Zeitleiste) | wie 2, nur v01c | **7/40 rot** | – |
| 6 (nachher) | wie 2 | 39/40 grün (1 rot an anderer Stelle, s. u.), 0× Zeile 177 | 40/40 grün |
| 6 (nachher) | chromium, 3 Worker | 40/40 grün | 40/40 grün |
| 7 (nachher) | webkit, 1 Worker | 40/40 grün | 40/40 grün |

Diagnose (nur lokal auf dem Mini in der Spec, nicht committet): Zustand von `useTabs`/`usePrefs` beim Klick auf den Eintrag und
eine Zeitleiste der Ereignisse. Ein typischer Fehlschlag (ms seit Seitenstart):

```
2415 event settingsChanged       2418 prefs preview=true      2462 settings.set (Test) zurück
2546 load start (useAiTabsSync, nach dem ersten Laden der Tab-Leiste)   2546 catalog len=30 ai=false (erstes Laden)
3002 load start (TopTabs, neue crawlId nach crawl.open) – überholt den Sync-Ladevorgang
3715 Klick auf „AI → Generate suggestions for selected URLs…“: prefs an, catalog ohne „AI Suggestions“, active=Page Titles
3889 catalog len=33 ai=true      3895 load end (beide)
```

Nach dem Fehlschlag: Katalog im Frontend mit den KI-Tabs, `catalog.tabs` und `settings.get` über die Bridge an.

## Ursache

- Der Kontextmenüeintrag erscheint, sobald `usePrefs` den Schalter „KI“ an zeigt (`features/ai/suggestions/menu.ts`,
  `aiPreviewNow()`); die KI-Tabs kommen dagegen erst mit dem nächsten Katalog (`features/ai/tabs.ts` `useAiTabsSync` →
  `useTabs.load()`). Überholt ein neuerer Ladevorgang (TopTabs nach neuer crawlId, `state/tabs.ts` `loadGeneration`), wartet der
  ältere auf ihn – unter Last 1–1,5 s, in denen Schalter und Katalog auseinanderliegen.
- In dieser Lücke ruft der Eintrag `useTabs.select("AI Suggestions")`; `select` ignoriert Tabs, die nicht im Katalog stehen
  (`state/tabs.ts`, `if (!get().catalog.some(...)) return`). Der Wechsel ging verloren, der Tab blieb „Page Titles“, der Dialog
  wurde im nicht gezeigten Bereich des Tabs „AI Suggestions“ geöffnet. Der Katalog kam danach richtig an – der Test sah den Tab
  trotzdem nie, weil die aktive Gruppe nicht gewechselt hatte (die Leiste zeigt nur die Tabs der aktiven Gruppe).
- Die Vermutung „Frontend sieht den Schalter als aus / veralteter Stand gewinnt“ trifft nicht zu: `usePrefs` war in allen
  Fehlschlägen an und geladen, `readGeneration`/`pendingPatches` spielen keine Rolle; Tab-Überlauf ebenfalls nicht.

## Betrifft es echte Nutzer?

Kaum. Mit dem Standard „an“ (1.1) liefert der Kern die KI-Tabs schon im ersten Katalog; nach dem App-Start fehlen sie nicht. Die
Lücke gibt es nur unmittelbar nach dem Einschalten des Schalters (bzw. einer Änderung von außen, z. B. in einem anderen Fenster),
typisch Millisekunden, unter Last gut eine Sekunde. Wer genau dann den Eintrag wählt, sah bisher nichts passieren (kein Tabwechsel,
kein sichtbarer Dialog). Nach der Änderung wartet der Eintrag auf den Katalog.

## Änderung

- `apps/desktop/src/features/ai/suggestions/menu.ts`: Steht der Tab nach dem Wechselversuch weder aktiv noch im Katalog, wartet der
  Eintrag auf `useTabs.load()` (liefert erst, wenn der neueste Ladevorgang übernommen ist), wechselt dann und öffnet den Dialog.
  Sonst unverändert (sofortiger Wechsel, Dialog nach dem Schließen des Menüs).
- Test `apps/desktop/src/features/ai/suggestions/menu-catalog.test.ts` (`// spec: AI-070 [M4]`, `UI-004 [M4]`; MockCore-Fixture mit
  `catalog.tabs`): Wechsel und Dialog nach dem Nachladen; Katalog ohne Tab → Tab bleibt; Tab schon da → kein Nachladen. Der erste
  Fall scheitert ohne die Änderung (Tab bleibt „Page Titles“).

## Offen: d05.spec.ts:88

Im Mini nicht reproduziert (0/160 vorher, auch unter Last). Code-Befund: `ConfigDialog` legt seine Seiten beim Öffnen fest
(`useMemo(() => resolvePages(), [])`, Schalter über `aiPreviewNow()`); der Test öffnet den Dialog direkt nach `settings.set` über
die Bridge. Kommt `settingsChanged` → `settings.get` erst nach `openConfig` an, fehlt die Seite KI für die ganze Lebensdauer des
Dialogs. In der Zeitleiste kam das Ereignis stets vor der Antwort auf `settings.set` an; auf dem CI-Runner (derselbe Job war
langsam, beide Tests rot) ist die umgekehrte Reihenfolge möglich. Nicht geändert (nicht belegt). Vorschlag für eine Entscheidung:
im Test nach `aiOn` auf `usePrefs` „an“ warten, oder den Dialog die Seitenliste mit `useAiPreview()` neu bilden lassen.

## Läufe (Mac mini, unter `heavy.lock`)

- Lauf 1: Bau Bridge/Tools Exit 0; Playwright webkit 1 Worker 80/80, Exit 0.
- Lauf 2: webkit 3 Worker + Last: 5 failed / 75 passed (alle v01c:159), Exit 1.
- Lauf 3: webkit 3 Worker + Last, nur v01c: 7 failed / 33 passed, Exit 1 (Zeitleiste oben).
- Lauf 4 (erste Fassung des Fixes): Playwright webkit Last 80/80, webkit 1 Worker 80/80, chromium 80/80, je Exit 0; Vitest aber
  3 bestehende Tests rot (die erste Fassung öffnete den Dialog ohne Tab im Katalog nicht mehr) → Fassung überarbeitet.
- Lauf 6 (endgültige Fassung): `npm run typecheck` Exit 0; Vitest (`menu-catalog`, `menu-race`, `start`, `acceptance-v01c`,
  `--maxWorkers=1`) 29/29 Exit 0; `check:static` Exit 0; Playwright webkit 3 Worker + Last 79/80 Exit 1 – der eine Fehlschlag
  liegt vor dem geänderten Code (Zeile 171: nach Klick + 6× Shift+ArrowDown nur 1 statt 7 URLs markiert; Tastaturfokus der
  Tabelle unter künstlicher Last, in den 160 Läufen vorher nicht aufgetreten, nicht Gegenstand dieses Pakets); chromium 3 Worker
  80/80 Exit 0.

## Ergebnis

Rate vorher (webkit, 3 Worker + Last): 12/80 v01c:159 rot an Zeile 177 (5/40, 7/40). Nachher: 0/40 an Zeile 177 unter
derselben Last (erste Fassung ebenfalls 0/40), webkit 1 Worker 40/40, chromium 40/40.
- Lauf 7 (endgültige Fassung): Playwright webkit 1 Worker `--repeat-each=40 --retries=0` 80/80 Exit 0.
