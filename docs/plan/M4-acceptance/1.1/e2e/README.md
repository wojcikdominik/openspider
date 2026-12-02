# M4-Q11 – E2E-A und axe der 1.1-Oberflächen

Quelle: GitHub-Workflow `ui-e2e` auf `int/w6j-1202`, Lauf **46780845725** (Commit `afd57dc3`), alle 13 Jobs `success`.
Der Kopf des Messstands `f64a408d` ändert gegenüber `afd57dc3` nur zwei Rust-Testdateien
(`crates/os-analyze/tests/acceptance_v01_tab.rs`, `tests/fixtures/ai/v01-acceptance/states.rs`); `ui-e2e` lief dafür wegen
seines Pfadfilters nicht neu. Ausgewertet wurden nur die Text-Logs der Jobs (`gh api …/actions/jobs/<id>/logs`), keine
Artefakte.

Jobs: `linux-chromium-1/-2`, `linux-webkit-1/-2`, `macos-webkit-1/-2/-3`, `windows-chromium-1/-2`, dazu je Plattform ein
`*-zeitbudget`-Job (Projekt `<engine>-perf`, keine KI-Spezifikation darin). Gezählt ist der Endstand je Test und Projekt
(Wiederholung nach Fehlschlag = „flaky“). Kein Job ist ohne Schritte abgebrochen.

## Ergebnis je Oberfläche

Zahlen: bestandene Tests je Plattform/Engine (L-Cr = Linux Chromium, L-Wk = Linux WebKit, M-Wk = macOS WebKit,
W-Cr = Windows Chromium). „axe“ = der Test prüft axe ohne critical/serious (Titel bzw. Quelltext), „de/en“ = beide Sprachen
im Test.

| Oberfläche (Paket) | Spec-Dateien | Tests | L-Cr | L-Wk | M-Wk | W-Cr | axe | de/en |
|---|---|---|---|---|---|---|---|---|
| Fragenbibliothek / Fragen-Editor (D06) | `ai-questions/d06.spec.ts`, `acceptance/d06-questions.spec.ts` | 2 + 2 | 4 | 4 | 4 | 4 | ja (Bibliotheksdialog) | ja |
| KI-Protokoll (U02) | `ai-log/log.spec.ts`, `acceptance/u02-log.spec.ts` | 4 + 3 | 7 | 7 | 7 | 7 | ja | de (Bau), de/en (Abnahme) |
| KI-Konten (U03) | `ai-accounts/accounts.spec.ts` | 6 | 6 | 6 | 6 (1 flaky) | 6 | ja | ja |
| Ergebnisse AI Decisions (D02a) | `ai-decisions/decisions.spec.ts` | 1 | 1 | 1 | 1 | 1 | ja | – (nur en) |
| Laufsteuerung (D02b, mit D05) | `ai-decisions-run/d02b.spec.ts`, `ai-decisions-run/host-layout.spec.ts`, `acceptance/d02b-run.spec.ts`, `ai-run/d05.spec.ts` | 2 + 1 + 2 + 2 | 7 | 7 | 7 | 7 | ja (Start, D05) | ja (d02b) |
| Vorschläge starten (V01c) | `ai-suggestions/start.spec.ts`, `acceptance/v01c-start.spec.ts` | 2 + 5 | 7 | 7 | 7 | 7 | ja | ja |
| Vorschläge prüfen (V01) | `ai-suggestions/suggestions.spec.ts`, `ai-suggestions/acceptance-v01.spec.ts`, `ai-suggestions/review-a11y.spec.ts` | 7 + 7 + 2 | 16 | 16 | 16 | 16 | ja | ja |
| KI-Einstellungen, Kosten, Einwilligung (U01) | `ai-cost/u01.spec.ts`, `ai-cost/acceptance-u01.spec.ts` | 5 (+1 fixme) + 6 | 11 | 11 | 11 | 11 | ja | ja |
| AI Search (S02/S02b) | `ai-search/search.spec.ts` | 3 | 3 | 3 | 3 | 3 | ja | de (axe), en |
| Schalter „KI“ (F02, F01b, K4-19) | `acceptance/f02-ai-switch.spec.ts`, `acceptance/k4-19-ai-switch.spec.ts` | 5 + 2 | 7 | 7 | 7 | 7 | – | ja |

Summe der KI-Spezifikationen: 69 Tests je Plattform, 276 Ausführungen, **276 grün**, davon 1 flaky
(`ai-accounts/accounts.spec.ts:195` „Konten: Preis eingeben und zurücksetzen, Fähigkeitsmatrix; axe de/en“, macOS WebKit,
grün in der Wiederholung). Übersprungen: `ai-cost/u01.spec.ts:203` (`test.fixme`, „wartet auf M4-K07 (1.2): AI-019“,
1.2-Platzhalter nach E4 im Ordner `e2e/ai-*`). `acceptance/d06-questions.spec.ts` überspringt seine zwei Tests nur ohne
Bridge (`test.skip(app.mode !== "bridge", …)`); in allen Jobs liefen sie (Bridge-Modus).

Vitest (CI-Job `ci` auf `afd57dc3`, macOS und Windows): 208 Dateien, 1 660 bestanden, 2 übersprungen; Zeitbudget-Spur 4/4
und 35/35. Auf dem Mac mini (Lauf q11-run2, Stand `f64a408d`): 208 Dateien grün.

## Befunde aus der E2E-Auswertung

- D02a (Tab „AI Decisions“) hat nur einen E2E-Test, ohne deutsche Fassung; die de/en-Prüfung der Ergebnisansicht liegt in
  Vitest (`features/ai/decisions/*.test.tsx`). Für B10 („de/en“) reicht das nach Lesart des Plans (E2E-A + axe + i18n),
  ist aber dünn → Q11-08 (nicht blockierend).
- Mehrere Testtitel nennen noch „Schalter KI (Vorschau)“ bzw. „four AI tabs“; die Prüfungen selbst arbeiten mit dem
  Schalter „KI“ und den drei KI-Tabs aus K4-106 (`acceptance/f02-ai-switch.spec.ts:15`). Nur Beschriftung, kein Befund.
