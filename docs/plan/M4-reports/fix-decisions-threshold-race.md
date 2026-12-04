# fix-decisions-threshold-race – sporadisch verworfene Schwellwert-Eingabe (AI-037)

Stand: `main` = `a50cd83c`, Zweig `fix/decisions-threshold-race`, 04.12.2026. Läufe auf dem Mac mini
(`/Volumes/osbuild/openspider/wt/fix-review-test`, `--maxWorkers=1`, unter `heavy.lock`).

## Befund und Reproduktion

Die Windows-Fehler vom 02.12. (`decisions.test.tsx`, „speichert den Schwellwert einer Systemfrage im Profil“) und
04.12. (`acceptance-d02a-panel.test.tsx`, „gültiger Schwellwert wird für die Frage-id gespeichert“, danach „von > bis“)
lassen sich auch auf macOS reproduzieren – sie sind nicht Windows-spezifisch, nur lastabhängig.

| Lauf (beide Dateien, je ein vitest-Aufruf) | vor dem Fix | mit Fix |
|---|---|---|
| 100× ohne Last | **5/100 rot** | 0/100 |
| 100× mit 6 CPU-Brennern (`yes`) | **8/100 rot** | 0/100 |

Betroffen waren alle vier Tests, die nach dem Erscheinen des Felds eine Eingabe machen: „speichert den Schwellwert …“
(7×, 5,1 s = Wartefrist), „gültiger Schwellwert …“ (2×, 5,0 s), „von > bis …“ (3×) und „außerhalb von [0, 1] …“ (1×). Bei
den beiden Ungültig-Tests fehlt die Feldmeldung, weil statt des Eingabewerts der gültige gespeicherte Wert geprüft wurde.

## Ursache

`apps/desktop/src/features/ai/decisions/DecisionsPanel.tsx`, `Slider` (vor dem Fix):

```tsx
const [draft, setDraft] = useState(value);
useEffect(() => setDraft(value), [value]);
```

Der Effekt läuft nicht nur, wenn sich der gespeicherte Wert ändert, sondern auch **beim Einhängen** des Felds. Ablauf
im Fehlerfall:

1. `loadConfig` liefert die Konfiguration außerhalb von `act`; React rendert und committet die Felder in einer
   Scheduler-Aufgabe. Dauert das länger als ein Zeitabschnitt des Schedulers (5 ms – ausgelasteter Runner), gibt React ab
   und führt die Effekte dieses Commits erst in einer **eigenen** späteren Aufgabe aus.
2. `findByLabelText` findet das Feld schon nach dem Commit (MutationObserver); der Test macht `change` + `Enter`/`blur`,
   bevor die Effekte gelaufen sind.
3. `onChange` setzt `draft = 0.45`. Am Ende des Ereignisses verarbeitet React die synchrone Aktualisierung; dabei führt
   `performSyncWorkOnRoot` zuerst die ausstehenden Effekte aus (`flushPendingEffects`, react-dom 19.3) – der
   Einhänge-Effekt setzt `draft` wieder auf den gespeicherten Wert 0.50. Das gesteuerte Feld wird auf „0.50“
   zurückgesetzt.
4. `Enter`/`blur` liest „0.50“; `commit` sieht `v === value` und speichert nichts. Die Eingabe ist still verworfen.

Ausgeschlossen: ein zweiter Ladeschritt (es gibt nur `loadConfig`; ein erneutes Laden mit gleichem Wert ändert `value`
nicht und löst den Effekt nicht aus), ein veralteter Wert im Enter-Handler (er liest den DOM-Wert, der aber schon
zurückgesetzt ist), `setLanguage`/Store-Reste aus vorigen Tests (die Regression tritt deterministisch in einer frischen
Datei auf), Windows-Timerauflösung (macOS reproduziert).

Die Regression ist ohne Fix **deterministisch rot** (10/10): `threshold-draft.test.tsx` verlängert das Rendern über 5 ms
(blockierender Wrapper um `activeQuestions`, wie ein ausgelasteter Runner) und gibt im MutationObserver-Rückruf ein,
also nach dem Commit, vor den Effekten. Eine Vorbedingung im Test prüft, dass die Effekte zu diesem Zeitpunkt wirklich
noch ausstanden (`storedVersions`, das im Effekt `useOutdated` aufgerufen wird, wurde noch nicht gerufen).

## Sind echte Nutzer betroffen?

Praktisch nein. Das Fenster liegt zwischen dem Commit und der nächsten Scheduler-Aufgabe (Millisekunden); im Browser
läuft dazwischen höchstens ein Paint. Ein Nutzer müsste das neu erschienene Feld fokussieren und eine Eingabe abschließen,
bevor diese Aufgabe läuft. Theoretisch kann eine Eingabe aber verloren gehen (z. B. bei einem Rendern, das sehr lange
blockiert), und der Einhänge-Effekt hat keinen Zweck (er setzt den Entwurf auf den Wert, mit dem er initialisiert wurde).
Deshalb Fix im Produkt statt im Test; die Tests bleiben unverändert (keine Frist, keine Prüfung gelockert).

## Änderung

- `DecisionsPanel.tsx`, `Slider`: Der Entwurf folgt dem gespeicherten Wert nur noch, **wenn dieser sich ändert** –
  erkannt beim Rendern (`shown`-Zustand, Vergleich mit `Object.is`), nicht in einem Effekt. Kein Zurücksetzen beim
  Einhängen; ein neu gespeicherter Wert (Antwort von `saveThresholds`, anderes Fenster) ersetzt den Entwurf weiterhin.
- Neu `threshold-draft.test.tsx` (`// spec: AI-037 [M4]`): (1) Eingabe nach dem Commit, vor den Effekten, wird
  gespeichert und bleibt im Feld stehen (ohne Fix rot); (2) ein abweichender neu geladener Wert ersetzt den Entwurf.
  Kein Wanduhr-Budget (die 30-ms-Blockade erzwingt nur das Abgeben des Schedulers; keine Dauer wird gegen eine Grenze
  geprüft).

Gleiches Muster außerhalb des Auftrags: `features/ai/log/LogView.tsx:153`
(`useEffect(() => setDraft({ from: filter.from, to: filter.to }), [filter.from, filter.to])`) – dort kann eine Eingabe in
die Datumsfelder direkt nach dem Einhängen ebenso überschrieben werden. Nicht geändert; Vorschlag für ein eigenes Paket.

## Läufe (Mac mini, Exit-Codes)

| Lauf | Schritt | Exit |
|---|---|---|
| thr-run1 (vor Fix) | 2 Dateien 100× ohne Last | 1 (5 rot) |
| thr-run1 (vor Fix) | 2 Dateien 100× mit 6 CPU-Brennern | 1 (8 rot) |
| thr-run2 (vor Fix) | `threshold-draft.test.tsx` 1× + 10× | 1, 1 (10/10 rot) |
| thr-run3 (Fix) | `npm run -w apps/desktop typecheck` | 0 |
| thr-run3 (Fix) | `npm run check:static` | 0 |
| thr-run3 (Fix) | `threshold-draft.test.tsx` 10× | 0 |
| thr-run3 (Fix) | 2 Dateien 100× ohne Last / mit 6 CPU-Brennern | 0 / 0 |
| thr-run3 (Fix) | `npx vitest run --maxWorkers=1 src/features/ai` | 1 – 67 Fehler in fremden Dateien (s. u.) |
| thr-run4 (`main` ohne Fix) | dasselbe auf unverändertem `main` | 1 – dieselben 67 Fehler |
| thr-run5 (Fix) | Cache geleert, `npx vitest run --maxWorkers=1 src/features/ai` | 0 (39 Dateien, 281 bestanden, 2 übersprungen) |
| thr-run5 (Fix) | 3 Dateien (beide + Regression) 50× in Folge | 0 (50/50 grün) |

Die 67 Fehler in thr-run3/4 (u. a. `decisions/run/*`, `log/*`: Texte wie „Ai Run Bar Start“ statt der Übersetzung) kamen
aus einem veralteten vitest-Transform-Cache im gemeinsam genutzten Mini-Baum: `import.meta.glob` in `i18n/index.ts` sah
neuere Kataloge nicht (bekannt aus `docs/plan/M2-reports/u34.md`). Nach Leeren von `node_modules/.vitest-cache` und
`apps/desktop/node_modules/.vite` (thr-run5) ist der ganze KI-Ordner mit Fix grün. Kein Produkt- oder Testfehler; in der CI (frischer Checkout) tritt das nicht auf.
