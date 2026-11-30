# M4-V01b – unabhängige Abnahmetests

Stand: 30.11.2026, Zweig `ai/v01b-tests` (auf der Lieferung `ai/v01b`, `b15d1527`). Testagent ohne Bauer-Kontext;
Erwartungen nur aus `docs/spec/08-ai.md` (AI-070 mit Nachtrag 29.11.2026 / K4-61, AI-071 Nachtrag K4-33, AI-072,
AI-037, AI-030 Nachtrag K4-45, AI-031 Nachtrag K4-63, AI-054/AI-055 Nachträge K4-62) sowie dem Paketeintrag `M4-V01b`
und `docs/plan/M4.md` Abschnitt 7 (K4-61, K4-72). Läufe auf dem Mac mini (`wt/ai-s02`, unter `heavy.lock`).

## Aufbau

- Testdatei: `crates/os-app/tests/acceptance_v01b_scope.rs` (10 Tests, alle `// acceptance: independent`).
- Fixtures (neu, eigene): `tests/fixtures/ai/v01b-acceptance/`
  - `site/scenario.toml` – Host `ai.test`, |G| = 22, |S| = 20 (`/noindex-low` noindex, `/gone` 404); Tabelle der Seiten
    mit den Mock-Wahrscheinlichkeiten im Kopf der Datei. Seiten ohne Problemfilter, damit nur der KI-Weg sie in den
    Geltungsbereich bringt; Kontrollseiten mit Problemfilter (`/t-short`, `/t-long-low`, `/m-short`).
  - `mock-answers/v01b.json` – eigenes Antwortbuch des ai-mock (`AiMock::from_fragments`), nicht in `mock-answers.d`.
  - `questions/v01b-title-strict.question.json` (Benutzerfrage mit eigener `id`, `true_at` 0,05),
    `profile/*-true-at-*.json` (Profileinträge mit der `id` der Systemfragen und abweichendem `true_at`).
- Weg: Crawl → `ai.decisionsRun` (bestätigt) mit den mitgelieferten Systemfragen AI-054/AI-055, **nur über ihre `id`**
  aktiv (K4-63), gegen den ai-mock → `ai.suggestPlan` (Standard-Geltungsbereich) bzw. `ai.suggestRun` /
  `ai.suggestReview`. Die Antworten in der Crawl-Datei stammen vom Lauf (Form der Engine
  `{"type":"predicate","probability":p}`, im Test geprüft).
- Wo der öffentliche Weg den Zustand nicht erreicht, wird die **vom Lauf geschriebene** Antwortzeile in der
  geschlossenen Crawl-Datei kopiert bzw. umgesetzt und die Datei wieder geöffnet (Tests zu Punkt 2, 3, 6b; jeweils im
  Testkommentar benannt).

## Ergebnisse

| Test | Spec | Punkt | Lieferung | Stand vor dem Paket (`main:ai_suggest.rs`) |
|---|---|---|---|---|
| `title_false_answer_enters_default_scope_edge_and_true_do_not` | AI-070 [M4], AI-071, AI-037, AI-030, AI-054 | 1 (0,08 / 0,4999 / 0,4 drin; 0,5 / 0,6 / 0,95 nicht; jede URL einmal) | grün | **rot** (KI-Teil leer) |
| `meta_false_answer_enters_meta_scope_only_and_elements_stay_separate` | AI-072 [M4], AI-070, AI-037, AI-055 | 1, 4 (Elemente getrennt) | grün | **rot** |
| `only_success_answers_count` | AI-070 [M4], AI-038, AI-020 | 2 (`Refusal`, Fehler aus dem Lauf; `Error: 500 …`, `Error: Invalid output`, `Skipped (empty input)`, `Pending` mit `false`-Antwort nicht; `Success (cached)` drin) | grün | **rot** (Positivkontrolle) |
| `element_without_answers_keeps_its_previous_scope` | AI-070 [M4], AI-054, AI-055, AI-030 | 2 (ohne Antwort), 4 | grün | **rot** (Title-Teil) |
| `false_answers_outside_s_stay_outside` | AI-070 [M4], AI-072 | 3 (noindex und 404 mit `Success`/`false` bleiben draußen) | grün | **rot** (Positivkontrolle) |
| `with_preview_off_scope_is_the_onpage_union` | AI-070 [M4], AI-072, UI-004 | 4 (Schalter aus: kein Lauf, kein Voranschlag, kein Request; danach ohne Lauf nur Problemfilter) | grün | grün – **Regressionswächter** |
| `ai_part_appears_only_after_an_ai_run` | AI-070 [M4], AI-072 | 4 (ohne KI-Lauf nur Problemfilter, nach dem Lauf mit KI-Teil) | grün | **rot** (zweiter Teil) |
| `plan_and_run_match_and_accepted_url_stays_out` | AI-070 [M4], AI-071, AI-072 | 5 (Voranschlag = Lauf je Element; nach „Übernehmen“ weder im Voranschlag noch im Lauf, kein Request, bleibt `accepted`) | grün | **rot** |
| `profile_entries_and_user_question_do_not_change_the_system_filter` | AI-070 [M4], AI-031, AI-037 | 6 (Profileinträge mit System-`id` und `true_at` 0,05 / 0,99 nicht verwendet; Benutzerfrage mit eigener `id` ohne Einfluss) | grün | **rot** |
| `thresholds_in_the_stored_copy_are_not_used` | AI-070 [M4], AI-031 | 6 (`true_at` 0,99 / 0,05 in der Kopie in `ai_questions` ohne Wirkung) | grün | **rot** |

Summe: 10 Tests, 10 grün auf der Lieferung. Gegenprobe: 9 rot gegen den alten Stand (alle aus demselben Grund: der
KI-Teil des Standard-Geltungsbereichs bleibt leer, z. B. Title `{t-long-low, t-short}` statt zusätzlich `t-low`,
`t-below`, `t-unsure-false`), 1 grün (als Regressionswächter gekennzeichnet). Die alte Datei kompilierte; sie lag nur
im Mini-Baum über der neuen und wurde danach per rsync wiederhergestellt (`touch`, erneuter Lauf grün).
Abschlussprüfungen: `cargo fmt --all --check` grün; `cargo clippy -p os-app --all-targets --locked -- -D warnings`:
grün (ohne Warnung); erneuter Testlauf nach der Wiederherstellung 10/10 grün.

Logs auf dem Mini: `/Volumes/osbuild/openspider/ai-v01b-tests-run3.log` (Lieferung),
`ai-v01b-tests-run4-old.log` (Gegenprobe), `ai-v01b-tests-run5.log` (nach Wiederherstellung, mit clippy).

## Befunde

Keine. Alle aus der Spec abgeleiteten Erwartungen zu den Punkten 1–6 hält die Lieferung ein.

## Beobachtung außerhalb des Pakets (kein Befund zu V01b)

- Wird ein Crawl mit Schalter „KI (Vorschau)“ **aus** gestartet und der Schalter danach eingeschaltet, lehnt
  `ai.decisionsRun` mit `err-ai-run-no-questions` ab, obwohl das Profil beim Crawl-Start `ai.enabled = true` und aktive
  Fragen hatte (Lauf 2, im ersten Entwurf des Tests zu Punkt 4). Ob die KI-Einstellungen eines bei ausgeschaltetem
  Schalter gestarteten Crawls so behandelt werden sollen, sagt 08 nicht ausdrücklich; der Test prüft diesen Fall nicht
  mehr. Zur Klärung an den Orchestrator (betrifft F02/N01, nicht V01b).

## Unklarheiten der Spec

1. **K4-61, zweites Kriterium „mit `true_at` = 0,05 nicht mehr“:** In 1.1 hat ein Schwellwert der Systemfragen keinen
   einstellbaren Ort: Die Bibliotheksfragen haben keine `thresholds` (Standard 0,5, K4-45), ein Profileintrag mit ihrer
   `id` wird nach K4-63 nicht verwendet, die Ablage kommt mit D02a (K4-72). Das Kriterium ist damit in 1.1 über Profil
   und Commands **nicht prüfbar**; geprüft ist stattdessen, dass Profileinträge, eine Benutzerfrage und die Kopie in
   `ai_questions` den Schwellwert nicht ändern. Nach D02a nachzuholen.
2. **Version mehrerer Antworten:** `ai_answers` kann je URL und Frage mehrere Versionen halten (Schlüssel mit
   `question_version`). Welche Version für den KI-Filter zählt, wenn ein Crawl Antworten aus zwei Fragenversionen hat
   (AI-031 „Frage aktualisiert … neu analysieren?“), legt AI-070 nicht fest. Nicht geprüft.
3. **„aktive Frage“:** Ist die Systemfrage im Crawl nicht (mehr) in `ai.active_questions`, aber Antworten liegen vor,
   sagt K4-61 nicht, ob diese Antworten zählen (und mit welchem Schwellwert). Nicht geprüft.

## Nicht geprüft

- Kriterium „mit `true_at` = 0,05 nicht mehr“ (Unklarheit 1; in 1.1 nicht einstellbar, K4-72/D02a).
- `Skipped (empty input)` über den Lauf selbst: Eine Seite ohne Title bzw. Meta Description steht ohnehin im Filter
  `Missing`; ihr Beitrag über den KI-Weg ist am Geltungsbereich nicht beobachtbar. Geprüft über eine umgesetzte
  Antwortzeile mit diesem Status (Punkt 2). Die Pflichtfelder selbst prüft die Abnahme D01b.
- `Success (cached)` über einen echten Cache-Treffer (nur über eine umgesetzte Antwortzeile geprüft).
- Andere Geltungsbereiche (Segment, markierte URLs, alle indexierbaren) – betrifft V01b nicht.
- Oberfläche (Tab, Dialog): nur Command-Schicht.

## Gelesene fremde Dateien

| Datei | Zweck |
|---|---|
| `CLAUDE.md` | Regeln |
| `docs/spec/08-ai.md` (AI-030, AI-031, AI-037, AI-038, AI-054, AI-055, AI-070 – AI-072, Konventionen) | Erwartungen |
| `docs/plan/M4-packages.json` (Eintrag `M4-V01b`), `docs/plan/M4.md` (K4-61, K4-63, K4-72) | Auftrag, Abgrenzung |
| `crates/os-app/src/commands/ai_suggest.rs` (und `git diff main` dieser Datei) | Schnittstellen `ai.suggestPlan`/`ai.suggestRun`/`ai.suggestReview`, Quelle der Antworten |
| `crates/os-ai/src/run/items.rs` | Auflösung aktiver Fragen (Schnittstelle) |
| `crates/os-ai/src/decisions/exec/mod.rs` (`answer_value`), `crates/os-ai/src/adapters/openai_decisions/answer.rs` | Form der gespeicherten Antwort, Prüfung der Wahrscheinlichkeit (für die Fixture `/t-invalid`) |
| `crates/os-store/src/ai/suggestions.rs`, `crates/os-store/migrations/0006_ai.sql` | Tabellen `ai_answers`, `ai_questions`, `ai_suggestions` |
| `crates/os-testsite/src/mocks/ai/{mod,answers,response}.rs` | Antwortbuch und Decisions-/Responses-Antworten des ai-mock |
| `resources/ai/questions/library/*.question.json`, `resources/ai/questions/schema/question.schema.json` | Systemfragen (keine `thresholds`) |
| `crates/os-app/tests/acceptance_d05_support/mod.rs`, `acceptance_d01b_run.rs`, `acceptance_n01_suggest.rs`, `acceptance_v01_app.rs` (Kopf) | Technik (App, Einwilligung, Crawl, Commands) |
| `tests/fixtures/ai/d01b-acceptance/site/scenario.toml`, `tests/fixtures/ai/mock-answers.d/{d03,v01}.json` | Format von Site und Antwortbuch |

Nicht gelesen: `docs/plan/M4-reports/v01b.md`, `crates/os-app/tests/ai_suggest_mismatch.rs`,
`crates/os-app/tests/ai_suggest_mismatch_threshold.rs`.
